//! `rustation process`: flight folder to a georeferenced LAS/LAZ in UTM. Only wires the core crates
//! together (parse, geo, lasio); the math lives there.
//!
//! Sensitive data: the summary holds counts and the EPSG code only. Positions, bounding boxes,
//! calibration values and file names are never printed.

use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use rustation_camera::{
    CameraModel, CameraMount, Colorizer, DEFAULT_PHOTO_LATENCY_S, Orthomosaic, PrincipalPoint,
    QUBE640_BORESIGHT, QUBE640_CAMERA_AXIS_MAP, photo_times, sort_photos,
};
use rustation_geo::tolerance::{GCP_RADIUS_M, OUTLIER_CELL_M, OUTLIER_MAX_OTHERS, STRIP_CELL_M};
use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_geo::{
    AdjustMethod, Adjustment, Ecef, FlightTies, GcpResidual, GcpTally, Georeferencer, LineDz,
    PointDensity, QUBE640_AXIS_MAP, StripReport, StripTally, SurveyLine, TieCollector, TiePoint,
    Ties, Trajectory, Utm, UtmPoint, Vec3, gcp_residuals, read_gcp, solve_flights_as, strip_report,
    survey_lines, trajectory_from_sbg,
};
use rustation_ins::read_sbet;
use rustation_lasio::{Options, Point, SCALE_M, ViewSample, Writer};
use rustation_parse::calib::{CameraCalibration, LidarCalibration};
use rustation_parse::hesai::{AngleTable, DEFAULT_MIN_RANGE_M, HesaiReader, LidarReturn, Packet};
use rustation_parse::summary::sbg_event_times;
use rustation_time::{GpsTime, UtcDateTime};

use crate::info::{applied, fail, find_one, load_overrides, open, read_text, usage};
use crate::report::write_report;
use crate::sbet::check_replaceable;
use crate::ties_file::{self, TiesFile};
use crate::{CliError, adjust_file, lines_file};

const NS_PER_S: f64 = 1e9;
const NS_PER_DAY: i64 = 86_400_000_000_000;
/// Return times lie within a few milliseconds of their packet time; one second is ample.
const PACKET_MARGIN_NS: i64 = 1_000_000_000;
/// Hesai reflectivity is 0..=255; LAS 1.4 intensity is normalised to 16 bits.
const INTENSITY_SCALE: u16 = 256;
/// LAS coordinate offsets are rounded to whole kilometres of the flight's middle position.
const OFFSET_STEP_M: f64 = 1000.0;
const MAX_SCAN_ANGLE_DEG: f64 = 180.0;
const MAX_PHOTO_LATENCY_S: f64 = 5.0;
/// 8-bit photo value to 16-bit LAS colour (255 becomes 65535).
const COLOR_SCALE: u16 = 257;

/// Most points of the `--view` copy: what the desktop application shows in 3D.
const VIEW_MAX_POINTS: usize = 5_000_000;

/// Packets georeferenced as one piece of work: about 6000 returns, so handing it over costs nothing.
const BATCH_PACKETS: usize = 256;
/// Batches in flight per worker; with `MAX_WORKERS` this bounds the memory of a pass.
const BATCHES_PER_WORKER: usize = 2;
/// More threads than this wait for the reading and writing thread anyway.
const MAX_WORKERS: usize = 16;

/// Points coloured together, so that photos are chosen and decoded in parallel (about 40 MB).
const COLOR_BATCH: usize = 1 << 18;

type Photos = Colorizer<Box<dyn Fn(usize) -> std::io::Result<Vec<u8>> + Sync>>;

/// Where the colour of the written points comes from.
enum ColorSource {
    Photos(Box<Photos>),
    Ortho {
        map: Orthomosaic,
        colored: u64,
        uncolored: u64,
    },
}

struct Args<'a> {
    flight: &'a Path,
    out: &'a Path,
    view: Option<&'a Path>,
    calib: Option<&'a Path>,
    overrides: Option<&'a Path>,
    zone: Option<Utm>,
    scan_angle_rad: Option<f64>,
    from_s: Option<f64>,
    to_s: Option<f64>,
    lines: Option<&'a Path>,
    trajectory: Option<&'a Path>,
    gcp: Option<&'a Path>,
    strips: bool,
    adjust: bool,
    method: AdjustMethod,
    apply_adjust: Option<&'a Path>,
    before: Option<&'a Path>,
    /// With an empty `out` only the collecting pass runs and writes this file.
    ties: Option<&'a Path>,
    color: bool,
    photos: Option<&'a Path>,
    camera_calib: Option<&'a Path>,
    photo_latency_s: Option<f64>,
    ortho: Option<&'a Path>,
    remove_outliers: bool,
    progress: bool,
}

#[derive(Default)]
struct Counts {
    packets: u64,
    packets_bad_utc: u64,
    returns: u64,
    outside_window: u64,
    scan_angle_dropped: u64,
    outside_trajectory: u64,
    outliers_removed: u64,
    points_written: u64,
}

impl Counts {
    /// The counters a worker fills; the others stay zero there.
    fn add(&mut self, o: &Counts) {
        self.packets_bad_utc += o.packets_bad_utc;
        self.returns += o.returns;
        self.outside_window += o.outside_window;
        self.scan_angle_dropped += o.scan_angle_dropped;
        self.outside_trajectory += o.outside_trajectory;
        self.outliers_removed += o.outliers_removed;
    }
}

fn parse_zone(s: &str) -> Result<Utm, CliError> {
    let bad = || usage("--zone must be <1..60><N|S>, e.g. 48S");
    let south = match s.chars().last() {
        Some('N' | 'n') => false,
        Some('S' | 's') => true,
        _ => return Err(bad()),
    };
    let digits = &s[..s.len() - 1]; // last char is ASCII N or S
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let zone: u8 = digits.parse().map_err(|_| bad())?;
    Utm::new(zone, south).map_err(|_| bad())
}

pub(crate) fn parse_f64(s: &str, name: &str) -> Result<f64, CliError> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| usage(format!("{name} needs a finite number")))
}

fn parse_args(args: &[String]) -> Result<Args<'_>, CliError> {
    let (mut flight, mut out, mut calib, mut overrides) = (None, None, None, None);
    let (mut zone, mut scan, mut from_s, mut to_s) = (None, None, None, None);
    let (mut trajectory, mut gcp, mut strips, mut adjust) = (None, None, false, false);
    let (mut apply, mut method) = (None, None);
    let (mut before, mut ties) = (None, None);
    let (mut color, mut progress, mut remove_outliers) = (false, false, false);
    let (mut photos, mut camera_calib, mut latency) = (None, None, None);
    let mut ortho = None;
    let mut lines = None;
    let mut view = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if !a.starts_with('-') {
            if flight.replace(Path::new(a)).is_some() {
                return Err(usage("process takes one flight folder"));
            }
            continue;
        }
        if a == "--strips" {
            if std::mem::replace(&mut strips, true) {
                return Err(usage("--strips given twice"));
            }
            continue;
        }
        if a == "--adjust" {
            if std::mem::replace(&mut adjust, true) {
                return Err(usage("--adjust given twice"));
            }
            continue;
        }
        if a == "--color" || a == "--progress" || a == "--remove-outliers" {
            let flag = match a.as_str() {
                "--color" => &mut color,
                "--progress" => &mut progress,
                _ => &mut remove_outliers,
            };
            if std::mem::replace(flag, true) {
                return Err(usage(format!("{a} given twice")));
            }
            continue;
        }
        let v = it
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or_else(|| usage(format!("{a} needs a value")))?;
        let dup = || usage(format!("{a} given twice"));
        let taken = match a.as_str() {
            "-o" => out.replace(Path::new(v)).is_some(),
            "--view" => view.replace(Path::new(v)).is_some(),
            "--calib" => calib.replace(Path::new(v)).is_some(),
            "--overrides" => overrides.replace(Path::new(v)).is_some(),
            "--zone" => zone.replace(parse_zone(v)?).is_some(),
            "--scan-angle" => {
                let deg = parse_f64(v, a)?;
                if deg <= 0.0 || deg > MAX_SCAN_ANGLE_DEG {
                    return Err(usage("--scan-angle must be above 0 and at most 180"));
                }
                scan.replace(deg.to_radians()).is_some()
            }
            "--trajectory" => trajectory.replace(Path::new(v)).is_some(),
            "--gcp" => gcp.replace(Path::new(v)).is_some(),
            "--apply-adjust" => apply.replace(Path::new(v)).is_some(),
            "--method" => method.replace(parse_method(v)?).is_some(),
            "--before" => before.replace(Path::new(v)).is_some(),
            "--ties" => ties.replace(Path::new(v)).is_some(),
            "--lines" => lines.replace(Path::new(v)).is_some(),
            "--ortho" => ortho.replace(Path::new(v)).is_some(),
            "--photos" => photos.replace(Path::new(v)).is_some(),
            "--camera-calib" => camera_calib.replace(Path::new(v)).is_some(),
            "--photo-latency" => {
                let s = parse_f64(v, a)?;
                if s.abs() > MAX_PHOTO_LATENCY_S {
                    return Err(usage("--photo-latency must be within -5 and 5 seconds"));
                }
                latency.replace(s).is_some()
            }
            "--from" => from_s.replace(parse_f64(v, a)?).is_some(),
            "--to" => to_s.replace(parse_f64(v, a)?).is_some(),
            _ => return Err(usage(format!("unknown option: {a}"))),
        };
        if taken {
            return Err(dup());
        }
    }
    if adjust && apply.is_some() {
        return Err(usage("--adjust and --apply-adjust cannot be combined"));
    }
    if method.is_some() && !adjust {
        return Err(usage(
            "--method needs --adjust (with --apply-adjust the adjust file names the method)",
        ));
    }
    if lines.is_some() && (from_s.is_some() || to_s.is_some()) {
        return Err(usage("--lines cannot be combined with --from or --to"));
    }
    if color && ortho.is_some() {
        return Err(usage("--ortho and --color cannot be combined"));
    }
    if !color && (photos.is_some() || camera_calib.is_some() || latency.is_some()) {
        return Err(usage(
            "--photos, --camera-calib and --photo-latency need --color",
        ));
    }
    let flight = flight.ok_or_else(|| usage("process needs a flight folder"))?;
    // `--ties` alone collects the tie points and writes no cloud.
    let collect = out.is_none() && ties.is_some();
    if collect && (adjust || apply.is_some() || view.is_some() || before.is_some()) {
        return Err(usage(
            "--ties without -o cannot be combined with --adjust, --apply-adjust, --before or --view",
        ));
    }
    if !collect && ties.is_some() && before.is_none() {
        return Err(usage("--ties with -o needs --before"));
    }
    // so that a slip never replaces a cloud
    if ties.is_some_and(|t| t.extension().is_none_or(|e| e != "ties")) {
        return Err(usage("the --ties file must end in .ties"));
    }
    if before.is_some() && apply.is_none() {
        return Err(usage("--before needs --apply-adjust"));
    }
    if before.zip(ties).is_some_and(|(b, t)| same_file_name(b, t)) {
        return Err(usage("--before and --ties must be different files"));
    }
    let out = match out {
        Some(out) => out,
        None if collect => Path::new(""),
        None => return Err(usage("process needs -o <out.laz|out.las>")),
    };
    let is_cloud = |p: &Path| {
        let ext = p.extension().and_then(|e| e.to_str());
        ext.is_some_and(|e| e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz"))
    };
    if !collect && !is_cloud(out) {
        return Err(usage("output extension must be .las or .laz"));
    }
    if let Some(view) = view {
        if !is_cloud(view) {
            return Err(usage("--view extension must be .las or .laz"));
        }
        if same_file_name(view, out) {
            return Err(usage("--view and -o must be different files"));
        }
    }
    if from_s.is_some_and(|f| f < 0.0) || to_s.is_some_and(|t| t < 0.0) {
        return Err(usage("--from and --to must be 0 or more"));
    }
    if let (Some(f), Some(t)) = (from_s, to_s)
        && f >= t
    {
        return Err(usage("--from must be below --to"));
    }
    Ok(Args {
        flight,
        out,
        view,
        calib,
        overrides,
        zone,
        scan_angle_rad: scan,
        from_s,
        to_s,
        lines,
        trajectory,
        gcp,
        strips: strips || adjust || collect || before.is_some(),
        adjust,
        method: method.unwrap_or_default(),
        apply_adjust: apply,
        before,
        ties,
        color,
        photos,
        camera_calib,
        photo_latency_s: latency,
        ortho,
        remove_outliers,
        progress,
    })
}

pub(crate) fn parse_method(word: &str) -> Result<AdjustMethod, CliError> {
    AdjustMethod::from_key(word).ok_or_else(|| usage("--method must be robust or precise"))
}

/// (line id, seconds) of every survey line.
fn line_durations(lines: &[SurveyLine]) -> Vec<(u16, f64)> {
    (1..=u16::MAX)
        .zip(lines)
        .map(|(id, l)| (id, (l.t1.as_ns() - l.t0.as_ns()) as f64 * 1e-9))
        .collect()
}

/// Whether two paths name one file, as far as the spelling tells (Windows ignores case).
fn same_file_name(a: &Path, b: &Path) -> bool {
    let name = |p: &Path| {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        if cfg!(windows) {
            p.to_string_lossy().replace('/', "\\").to_lowercase()
        } else {
            p.to_string_lossy().into_owned()
        }
    };
    name(a) == name(b)
}

/// (year, day of year from 1) of a UTC date, from the time crate's own calendar.
fn creation_date(utc: &UtcDateTime) -> Result<(u16, u16), CliError> {
    let midnight = |month, day| {
        let d = UtcDateTime {
            month,
            day,
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
            ..*utc
        };
        GpsTime::from_utc(&d, 0).map_err(|e| fail(format!("packet date: {e}")))
    };
    let days = (midnight(utc.month, utc.day)?.as_ns() - midnight(1, 1)?.as_ns()) / NS_PER_DAY;
    let doy = u16::try_from(days + 1).map_err(|_| fail("packet date: day of year"))?;
    Ok((utc.year, doy))
}

pub fn run(args: &[String]) -> Result<(), CliError> {
    let a = parse_args(args)?;
    let start = Instant::now();
    let trajectory = if a.trajectory.is_some() {
        "sbet"
    } else {
        "sbg"
    };
    let calibration = if a.calib.is_some() { "user" } else { "flight" };
    let overrides = applied(a.overrides.is_some());
    let manual = a
        .lines
        .map(|p| {
            lines_file::parse(&read_text(p, "lines")?).map_err(|e| fail(format!("lines file: {e}")))
        })
        .transpose()?;
    let lines_source = if manual.is_some() { "file" } else { "auto" };
    // The corrections hold only on the inputs they were solved with.
    let mut inputs = format!("{trajectory} {calibration} {overrides}");
    if let Some(m) = &manual {
        inputs.push_str(&format!(
            " manual-lines {} {:016x}",
            m.len(),
            lines_file::digest(m)
        ));
    }
    // Saved corrections are read first: a bad file fails before the long work.
    let saved_text = a.apply_adjust.map(|p| read_text(p, "adjust")).transpose()?;
    let mut saved = None;
    let mut joint = None;
    if let Some(text) = &saved_text {
        let (adj, j) =
            adjust_file::parse(text, &inputs).map_err(|e| fail(format!("adjust file: {e}")))?;
        saved = Some(adj);
        joint = j;
    }
    let collect = a.out.as_os_str().is_empty();
    let before_file = a.before.map(ties_file::read).transpose()?;
    if before_file.is_some() && joint.is_none() {
        return Err(fail(
            "adjust file: --before needs a file written by `adjust`",
        ));
    }
    if let (Some(b), Some(j)) = (&before_file, &joint)
        && b.digest != j.ties
    {
        return Err(fail(
            "adjust file: solved from another ties file than --before",
        ));
    }
    // Before the long work: the old reports are removed later, and a viewer may hold one open.
    let mut old_reports = Vec::new();
    if !collect {
        old_reports.push(beside(a.out, "strip_report.pdf"));
        old_reports.push(beside(a.out, "report.html"));
    }
    // an earlier view of this output would show the cloud that is about to be replaced
    old_reports.extend(a.view.map(Path::to_path_buf));
    // and an earlier step file would pass for the one of this run
    old_reports.extend(a.ties.map(Path::to_path_buf));
    for old in &old_reports {
        check_replaceable(old)?;
    }

    let sbg = find_one(a.flight, "sbg", "flight folder")?
        .ok_or_else(|| fail("no *.sbg file in the flight folder"))?;
    let hesai = find_one(a.flight, "hesai", "flight folder")?
        .ok_or_else(|| fail("no *.hesai file in the flight folder"))?;
    let calib_dir = a
        .calib
        .map_or_else(|| a.flight.join("calibration/LiDAR"), Path::to_path_buf);
    let profile = calibration_file(&calib_dir, "profile", "calibration folder")?
        .ok_or_else(|| fail("no *.profile file in the calibration folder"))?;

    let (sbg_traj, report) = trajectory_from_sbg(BufReader::new(open(&sbg, "sbg")?))
        .map_err(|e| fail(format!("sbg: {e}")))?;
    let leap = report.clock.leap_seconds;
    let traj = match a.trajectory {
        Some(p) => sbet_trajectory(p, sbg_traj.span().0)?,
        None => sbg_traj,
    };
    let lines = match &manual {
        Some(m) => {
            let (start, end) = traj.span();
            if let Some(&(row, _)) = m.iter().find(|(_, l)| l.t1 < start || l.t0 > end) {
                let e = lines_file::LinesError::OutsideTrajectory { row };
                return Err(fail(format!("lines file: {e}")));
            }
            m.iter().map(|&(_, l)| l).collect()
        }
        None => survey_lines(&traj),
    };
    // Line ids belong to one trajectory; an id past its lines means the file is for another one.
    if let Some(l) = saved.as_ref().and_then(|s| s.lines.last())
        && usize::from(l.line) > lines.len()
    {
        return Err(fail(
            "adjust file: more survey lines than this trajectory has",
        ));
    }
    let gcps = a
        .gcp
        .map(|p| read_gcp(&read_text(p, "gcp")?).map_err(|e| fail(e.to_string())))
        .transpose()?;
    let profile_text = read_text(&profile, "profile")?;
    let mut lidar = LidarCalibration::from_yaml(&profile_text).map_err(|e| fail(e.to_string()))?;
    if let Some(o) = a.overrides {
        load_overrides(o)?
            .apply_lidar(&mut lidar)
            .map_err(|e| fail(e.to_string()))?;
    }
    let g = Georeferencer::new(&traj, &lidar, QUBE640_AXIS_MAP)
        .ok_or_else(|| fail("calibration lacks a channel"))?;

    let photos = (a.color && !collect)
        .then(|| colorizer(&a, &sbg, &traj))
        .transpose()?;
    let (t0, t1) = traj.span();
    let mid = traj
        .pose(GpsTime::from_ns(t0.as_ns() + (t1.as_ns() - t0.as_ns()) / 2))
        .ok_or_else(|| fail("no pose at the middle of the trajectory"))?;
    let mid_geo = ecef_to_geodetic(&mid.position);
    let utm = a.zone.unwrap_or_else(|| Utm::for_geodetic(&mid_geo));
    let mid_utm = utm.forward(&mid_geo);
    let round_km = |v: f64| (v / OFFSET_STEP_M).round() * OFFSET_STEP_M;
    let (offset_m, wkt) = (
        [
            round_km(mid_utm.easting_m),
            round_km(mid_utm.northing_m),
            0.0,
        ],
        utm.wkt(),
    );

    // Read whole and checked before the long work and before any output.
    let mut color = match a.ortho.filter(|_| !collect) {
        Some(p) => {
            // Reports a missing file the way the other inputs do.
            open(p, "orthomosaic")?;
            let map =
                Orthomosaic::open(p, utm.epsg()).map_err(|e| fail(format!("orthomosaic: {e}")))?;
            Some(ColorSource::Ortho {
                map,
                colored: 0,
                uncolored: 0,
            })
        }
        None => photos.map(|p| ColorSource::Photos(Box::new(p))),
    };

    // Windows in GPST ns, sorted and disjoint: the manual lines, else one from --from/--to (unset
    // ends are open). f64 -> i64 `as` saturates.
    let at = |s: f64| t0.as_ns().saturating_add((s * NS_PER_S) as i64);
    let windows: Vec<(i64, i64)> = if manual.is_some() {
        lines.iter().map(|l| (l.t0.as_ns(), l.t1.as_ns())).collect()
    } else {
        vec![(a.from_s.map_or(i64::MIN, at), a.to_s.map_or(i64::MAX, at))]
    };
    let lo = windows.first().map_or(i64::MIN, |w| w.0);
    let hi = windows.last().map_or(i64::MAX, |w| w.1);

    let scan = Scan {
        a: &a,
        hesai: &hesai,
        leap,
        windows: &windows,
        lines: &lines,
        utm,
        offset_m,
        wkt: &wkt,
        // processed window: the trajectory cut by --from/--to or by the manual lines
        span: [lo.max(t0.as_ns()), hi.min(t1.as_ns())],
    };
    // the strips of the processed window, under their numbers in the whole flight
    let strips: Vec<u16> = (1..=u16::MAX)
        .zip(&lines)
        .filter(|(_, l)| {
            let (t0, t1) = (l.t0.as_ns(), l.t1.as_ns());
            windows.iter().any(|w| t0 <= w.1 && w.0 <= t1)
        })
        .map(|(id, _)| id)
        .collect();
    let camera_calibration = if a.camera_calib.is_some() {
        "user"
    } else {
        "flight"
    };
    // the inputs in words, for the report's summary
    let mut run = vec![
        ("trajectory", trajectory),
        ("calibration", calibration),
        ("overrides", overrides),
        (
            "color",
            match (a.color, a.ortho) {
                (true, _) => "photos",
                (false, Some(_)) => "orthomosaic",
                (false, None) => "none",
            },
        ),
    ];
    if manual.is_some() {
        run.push(("survey lines", lines_source));
    }
    if a.color {
        run.push(("camera calibration", camera_calibration));
    }
    // What a step file carries of this run besides its points.
    let step = if a.ties.is_some() || before_file.is_some() {
        let overrides_text = a
            .overrides
            .map(|p| read_text(p, "overrides"))
            .transpose()?
            .unwrap_or_default();
        Some(TiesFile {
            epsg: utm.epsg(),
            calibration: lines_file::fnv(
                profile_text
                    .bytes()
                    .chain([0])
                    .chain(overrides_text.bytes()),
            ),
            gcp: ties_file::gcp_digest(gcps.as_deref().unwrap_or(&[])),
            cut: lines_file::fnv(
                a.scan_angle_rad
                    .map_or(u64::MAX, f64::to_bits)
                    .to_le_bytes()
                    .into_iter()
                    .chain(
                        windows
                            .iter()
                            .flat_map(|w| [w.0, w.1])
                            .flat_map(i64::to_le_bytes),
                    ),
            ),
            inputs: inputs.clone(),
            run: run
                .iter()
                .map(|&(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            strips: strips.clone(),
            ..TiesFile::default()
        })
    } else {
        None
    };
    if let (Some(b), Some(s)) = (&before_file, &step)
        && !b.same_run(s)
    {
        return Err(fail(
            "--before was collected from other inputs, another zone, calibration, GCP list, scan angle, time window or strips",
        ));
    }
    let passes = 1 + i64::from(a.adjust) + i64::from(a.remove_outliers);
    let mut progress = a.progress.then(|| Progress::new(passes));
    let new_sinks = |write: bool, ties: bool| Sinks {
        gcp: gcps.as_deref().map(|g| GcpTally::new(g, GCP_RADIUS_M)),
        strip: a.strips.then(|| StripTally::new(STRIP_CELL_M)),
        ties: ties.then(|| TieCollector::new(gcps.as_deref().unwrap_or(&[]))),
        density: None,
        writer: None,
        view: None,
        write,
        color: None,
        pending: Default::default(),
    };
    let header = |adjust: &str, n: &Counts| {
        format!(
            "trajectory: {}\ncalibration: {calibration}\noverrides: {overrides}\nadjust: {adjust}\nlines: {}\nlines_source: {lines_source}\npackets: {}\npackets_bad_utc: {}\nreturns: {}\noutside_window: {}\nscan_angle_dropped: {}\noutside_trajectory: {}\n{}points_written: {}\ncrs: EPSG:{}\nseconds: {:.1}\n",
            trajectory,
            lines.len(),
            n.packets,
            n.packets_bad_utc,
            n.returns,
            n.outside_window,
            n.scan_angle_dropped,
            n.outside_trajectory,
            if a.remove_outliers && !collect {
                format!("outliers_removed: {}\n", n.outliers_removed)
            } else {
                String::new()
            },
            n.points_written,
            utm.epsg(),
            start.elapsed().as_secs_f64()
        )
    };
    if collect && let (Some(path), Some(mut file)) = (a.ties, step.clone()) {
        remove_old(&old_reports)?;
        let mut k = new_sinks(false, true);
        let mut progress = a.progress.then(|| Progress::new(1));
        let n = scan_pass(&scan, &g, None, &mut k, progress.as_mut().map(|p| (p, 0)))?;
        if n.points_written == 0 {
            return Err(fail(
                "no return lies inside the trajectory and the time window",
            ));
        }
        file.ties = k.ties.take().ok_or_else(|| fail("no ties"))?.reduce();
        file.ties.durations = line_durations(&lines);
        file.cells = k.strip.take().ok_or_else(|| fail("no strips"))?.cells();
        file.gcp_dz = k.gcp.take().map(GcpTally::into_points).unwrap_or_default();
        ties_file::write(path, &file)?;
        let out = header("none", &n) + "ties: written\n";
        std::io::stdout()
            .write_all(out.as_bytes())
            .map_err(|e| fail(format!("cannot write output: {e}")))?;
        if let Some(p) = &mut progress {
            p.report(100);
        }
        return Ok(());
    }
    // Pass 1 of the adjustment: no LAS, "before" report and the ties.
    let mut before = None;
    let mut adjustment = None;
    if a.adjust {
        let mut k = new_sinks(false, true);
        scan_pass(&scan, &g, None, &mut k, progress.as_mut().map(|p| (p, 0)))?;
        let mut ties = k.ties.take().ok_or_else(|| fail("no ties"))?.reduce();
        ties.durations = line_durations(&lines);
        before = Some((
            k.strip.take().map(StripTally::finish),
            k.gcp.take().map(GcpTally::finish),
        ));
        let one = FlightTies { ties, boresight: 0 };
        let adj = solve_flights_as(vec![one], a.method)
            .map_err(|e| fail(e.to_string()))?
            .pop()
            .ok_or_else(|| fail("no ties"))?;
        // Written now: a failure in pass 2 must not lose the solution.
        write_beside(a.out, "adjust.txt", adjust_file::format(&adj, &inputs))?;
        adjustment = Some(adj);
    }
    // With `--before` the saved corrections of the joint solve are this run's solution.
    if let (Some(b), Some(j), Some(mut adj)) = (&before_file, &joint, saved.clone()) {
        adj.iterations = j.iterations;
        adj.observations = j.observations;
        adj.robust_sigma_m = j.robust_sigma_m;
        adj.gcp_used = j.gcp_used;
        let target = beside(a.out, "adjust.txt");
        if let (Some(p), Some(text)) = (a.apply_adjust, &saved_text)
            && !same_file_name(p, &target)
        {
            write_beside(a.out, "adjust.txt", text)?;
        }
        before = Some((
            Some(strip_report(&b.cells)),
            a.gcp.map(|_| gcp_residuals(b.gcp_dz.clone())),
        ));
        adjustment = Some(adj);
        saved = None;
    }
    let g = match adjustment.as_ref().or(saved.as_ref()) {
        Some(adj) => g.with_boresight_delta(adj.delta_rad),
        None => g,
    };
    // A report of an earlier run would describe the cloud that is about to be replaced.
    remove_old(&old_reports)?;
    // Counted on the heights as they will be written, so after the corrections.
    let mut density = None;
    if a.remove_outliers {
        let mut k = Sinks {
            gcp: None,
            strip: None,
            density: Some(PointDensity::new(OUTLIER_CELL_M)),
            ..new_sinks(false, false)
        };
        let adj = adjustment.as_ref().or(saved.as_ref());
        let pass = i64::from(a.adjust);
        scan_pass(&scan, &g, adj, &mut k, progress.as_mut().map(|p| (p, pass)))?;
        density = k.density.take();
    }
    let mut sinks = new_sinks(true, false);
    sinks.density = density;
    sinks.color = color.take();
    let sample = |_| (ViewSample::new(VIEW_MAX_POINTS, offset_m), None);
    sinks.view = a.view.map(sample);
    let scanned = scan_pass(
        &scan,
        &g,
        adjustment.as_ref().or(saved.as_ref()),
        &mut sinks,
        progress.as_mut().map(|p| (p, passes - 1)),
    );
    let writer = sinks.writer.take();
    let created = writer.is_some();
    // The writer is closed when this returns, on success and on error.
    let cloud = scanned.and_then(|n| {
        let written = writer
            .ok_or_else(|| {
                fail(if n.outliers_removed > 0 {
                    "every return inside the trajectory and the time window is an isolated point (--remove-outliers)"
                } else {
                    "no return lies inside the trajectory and the time window"
                })
            })?
            .finish()
            .map_err(|e| fail(e.to_string()))?;
        if written.points != n.points_written {
            return Err(fail("point count differs from the writer's count"));
        }
        Ok(n)
    });
    if cloud.is_err() && created {
        // Half a cloud would look like a valid file. The first error is the one to report.
        let _ = std::fs::remove_file(a.out);
    }
    let n = cloud?;
    // Written at once, so that the report below cannot keep it from the user.
    let view = match (a.view, sinks.view.take()) {
        (Some(path), Some((sample, Some(options)))) => Some(
            sample
                .write(path, options)
                .map_err(|e| fail(format!("view: {e}"))),
        ),
        _ => None,
    };
    let gcp_dz = sinks.gcp.take().map(GcpTally::into_points);
    let gcp = gcp_dz.clone().map(gcp_residuals);
    let cells = sinks.strip.take().map(StripTally::cells);
    let strip = cells.as_deref().map(strip_report);

    let adjust = match (&adjustment, &saved) {
        (Some(_), _) => "solved",
        (None, Some(_)) => "applied",
        _ => "none",
    };
    let mut out = header(adjust, &n);
    if let Some(Ok(points)) = &view {
        let at = out.find("crs: ").unwrap_or(out.len());
        out.insert_str(at, &format!("view_points: {points}\n"));
    }
    if let Some(ColorSource::Ortho {
        colored, uncolored, ..
    }) = &sinks.color
    {
        out.push_str(&format!(
            "color_source: orthomosaic\npoints_colored: {colored}\npoints_uncolored: {uncolored}\n"
        ));
    }
    if let Some(ColorSource::Photos(c)) = &sinks.color {
        let c = c.counts();
        out.push_str(&format!(
            "photos: {}\nphotos_without_pose: {}\nphotos_used: {}\nphoto_latency_s: {}\npoints_colored: {}\npoints_uncolored: {}\ncamera_calibration: {camera_calibration}\n",
            c.photos,
            c.photos_without_pose,
            c.photos_used,
            a.photo_latency_s.unwrap_or(DEFAULT_PHOTO_LATENCY_S),
            c.points_colored,
            c.points_uncolored,
        ));
    }
    if let Some(adj) = &adjustment {
        out.push_str(&format!(
            "adjust_method: {}\nadjust_iterations: {}\nadjust_lines: {}\nadjust_observations: {}\nadjust_robust_sigma_m: {:.3}\nadjust_gcp_used: {}\n",
            adj.method.key(),
            adj.iterations,
            adj.lines.len(),
            adj.observations,
            adj.robust_sigma_m,
            adj.gcp_used
        ));
    }
    // the other flights of a joint solve that this run belongs to
    let with: &[String] = match (&before_file, &joint) {
        (Some(_), Some(j)) => &j.with,
        _ => &[],
    };
    if before_file.is_some() {
        out.push_str(&format!("adjust_flights: {}\n", with.len() + 1));
    }
    let mut report = Ok(());
    if let Some((strip_before, gcp_before)) = before {
        if let Some(r) = &strip_before {
            out.push_str(&strip_summary(r, "strip_before"));
        }
        if let Some((_, _, rmse)) = gcp_before.as_deref().and_then(gcp_stats) {
            out.push_str(&format!("gcp_before_rmse_dz_m: {rmse:.3}\n"));
        }
        if let (Some(adj), Some(b), Some(after)) = (&adjustment, &strip_before, &strip) {
            let pdf = write_report(
                &a.out.file_stem().unwrap_or_default().to_string_lossy(),
                &run,
                &strips,
                b,
                after,
                gcp_before.as_deref().zip(gcp.as_deref()),
                adj,
                with,
            );
            report = write_beside(a.out, "strip_report.pdf", pdf);
        }
    }
    if let (Some(path), Some(mut file)) = (a.ties, step) {
        file.cells = cells.unwrap_or_default();
        file.gcp_dz = gcp_dz.unwrap_or_default();
        file.ties = Ties {
            means: Vec::new(),
            gcp: vec![Vec::new(); file.gcp_dz.len()],
            durations: Vec::new(),
        };
        report = report.and(ties_file::write(path, &file));
    }
    if let Some(r) = &gcp {
        out.push_str(&gcp_summary(r));
    }
    if let Some(r) = &strip {
        out.push_str(&strip_summary(r, "strip"));
    }
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))?;
    // Last: the cloud and the summary are complete even when the report cannot be written.
    report?;
    view.transpose()?;
    if let Some(p) = &mut progress {
        p.report(100);
    }
    Ok(())
}

fn remove_old(files: &[PathBuf]) -> Result<(), CliError> {
    for old in files {
        match std::fs::remove_file(old) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(fail(format!("cannot replace the old report or view: {e}")));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Percent lines on stderr for the desktop app: `progress: <0..100>`, only when the number grows.
pub(crate) struct Progress {
    passes: i64,
    last: Option<i64>,
}

impl Progress {
    pub(crate) fn new(passes: i64) -> Self {
        Self { passes, last: None }
    }

    /// Percent of the whole run at time `t` of pass `pass`; at most 99, 100 is for success.
    fn percent(&self, pass: i64, t: i64, [t0, t1]: [i64; 2]) -> i64 {
        let len = t1.saturating_sub(t0).max(1);
        let done = t.saturating_sub(t0).clamp(0, len);
        let all = (i128::from(pass) * i128::from(len) + i128::from(done)) * 100
            / (i128::from(self.passes) * i128::from(len));
        all.min(99) as i64
    }

    /// The new value, when it is above the last one.
    fn advance(&mut self, percent: i64) -> Option<i64> {
        let new = self.last.is_none_or(|l| percent > l);
        new.then(|| *self.last.insert(percent))
    }

    pub(crate) fn report(&mut self, percent: i64) {
        if let Some(p) = self.advance(percent) {
            // A closed stderr must not stop the run.
            let _ = writeln!(std::io::stderr(), "progress: {p}");
        }
    }
}

/// `path` is the calibration file itself, or the folder that holds exactly one.
fn calibration_file(path: &Path, ext: &str, place: &str) -> Result<Option<PathBuf>, CliError> {
    let named = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext));
    if named && path.is_file() {
        return Ok(Some(path.to_path_buf()));
    }
    find_one(path, ext, place)
}

/// Camera calibration, photo list, photo times and poses: everything that can fail before the long
/// work, except decoding.
fn colorizer(a: &Args, sbg: &Path, traj: &Trajectory) -> Result<Photos, CliError> {
    let dir = a
        .camera_calib
        .map_or_else(|| a.flight.join("calibration/Camera"), Path::to_path_buf);
    let file = calibration_file(&dir, "camera", "camera calibration folder")?
        .ok_or_else(|| fail("no *.camera file in the camera calibration folder"))?;
    let mut cameras = CameraCalibration::from_yaml(&read_text(&file, "camera")?)
        .map_err(|e| fail(e.to_string()))?;
    if let Some(o) = a.overrides {
        load_overrides(o)?
            .apply_cameras(&mut cameras)
            .map_err(|e| fail(e.to_string()))?;
    }
    let [camera] = cameras.as_slice() else {
        return Err(fail("the camera calibration must hold exactly one camera"));
    };
    let model = CameraModel::from_calibration(camera, PrincipalPoint::Absolute)
        .map_err(|e| fail(e.to_string()))?;
    let mount = CameraMount::new(&camera.mounting, QUBE640_CAMERA_AXIS_MAP, QUBE640_BORESIGHT);

    let dir = a
        .photos
        .map_or_else(|| a.flight.join("EmbeddedCameraPhotos"), Path::to_path_buf);
    let list_error = |e: std::io::Error| fail(format!("cannot list the photo folder: {e}"));
    let mut photos = Vec::<PathBuf>::new();
    for entry in std::fs::read_dir(dir).map_err(list_error)? {
        let path = entry.map_err(list_error)?.path();
        let jpg = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jpg"));
        if jpg && path.is_file() {
            photos.push(path);
        }
    }
    sort_photos(&mut photos);
    let events = sbg_event_times(BufReader::new(open(sbg, "sbg")?))
        .map_err(|e| fail(format!("sbg events: {e}")))?;
    if events.overflows > 0 {
        return Err(fail(format!(
            "{} camera event messages report lost events; photos cannot be matched",
            events.overflows
        )));
    }
    let latency = a.photo_latency_s.unwrap_or(DEFAULT_PHOTO_LATENCY_S);
    let poses: Vec<_> = photo_times(&events.times, photos.len(), latency)
        .map_err(|e| fail(e.to_string()))?
        .into_iter()
        .map(|t| traj.pose(t))
        .collect();
    let load = move |i: usize| match photos.get(i) {
        Some(p) => std::fs::read(p),
        None => Err(std::io::ErrorKind::NotFound.into()),
    };
    Ok(Colorizer::new(model, mount, &poses, Box::new(load)))
}

/// Fixed inputs of one pass over the `.hesai` file.
struct Scan<'a> {
    a: &'a Args<'a>,
    hesai: &'a Path,
    leap: i64,
    windows: &'a [(i64, i64)],
    lines: &'a [SurveyLine],
    utm: Utm,
    offset_m: [f64; 3],
    wkt: &'a str,
    span: [i64; 2],
}

/// What one pass feeds.
struct Sinks {
    gcp: Option<GcpTally>,
    strip: Option<StripTally>,
    ties: Option<TieCollector>,
    /// Filled by a pass that does not write; the writing pass drops the isolated points.
    density: Option<PointDensity>,
    writer: Option<Writer>,
    /// The `--view` copy and the options of the file it copies.
    view: Option<(ViewSample, Option<Options>)>,
    /// Create and fill the LAS/LAZ.
    write: bool,
    /// Colours the written points; the file is then PDRF 7.
    color: Option<ColorSource>,
    /// Points (and their ECEF positions) waiting for a colour.
    pending: (Vec<Point>, Vec<Vec3<Ecef>>),
}

/// A georeferenced return on its way to the tallies and the file.
struct Georeffed {
    r: LidarReturn,
    angle: f64,
    ecef: Vec3<Ecef>,
    u: UtmPoint,
    line_id: u16,
    tau: f64,
    /// Time of its packet: the creation date of the file.
    utc: UtcDateTime,
}

/// What a worker makes of a run of packets: the counters of the returns it dropped, and the rest
/// in file order.
#[derive(Default)]
struct Batch {
    n: Counts,
    points: Vec<Georeffed>,
}

/// The part of a pass that depends on one return only, so it runs on the worker threads.
struct Georef<'a> {
    c: &'a Scan<'a>,
    g: &'a Georeferencer<'a>,
    angles: &'a AngleTable,
    adj: Option<&'a Adjustment>,
    /// Of the writing pass with `--remove-outliers`: the isolated points are dropped here.
    filter: Option<&'a PointDensity>,
}

impl Georef<'_> {
    fn batch(&self, packets: &[Packet]) -> Batch {
        let (c, g) = (self.c, self.g);
        let mut out = Batch::default();
        let n = &mut out.n;
        for p in packets {
            let Ok(rets) = p.returns(self.angles, c.leap, DEFAULT_MIN_RANGE_M) else {
                n.packets_bad_utc += 1;
                continue;
            };
            for r in rets {
                n.returns += 1;
                let t = r.time.as_ns();
                if next_window(c.windows, t).is_none_or(|w| t < w.0) {
                    n.outside_window += 1;
                    continue;
                }
                // A channel outside 1..=32 cannot come from the reader; it counts as outside.
                let Some(angle) = g.scan_angle_rad(&r) else {
                    n.outside_trajectory += 1;
                    continue;
                };
                if c.a.scan_angle_rad.is_some_and(|lim| angle.abs() > lim) {
                    n.scan_angle_dropped += 1;
                    continue;
                }
                let Some(ecef) = g.point(&r) else {
                    n.outside_trajectory += 1;
                    continue;
                };
                let mut u = c.utm.forward(&ecef_to_geodetic(&ecef));
                let line_id = line_id_at(c.lines, r.time);
                let line = usize::from(line_id)
                    .checked_sub(1)
                    .and_then(|i| c.lines.get(i));
                let tau = line.map_or(0.0, |l| l.tau(r.time));
                if let Some(adj) = self.adj {
                    u.h_m += adj.height_m(line_id, tau);
                }
                if self.filter.is_some_and(|d| {
                    d.is_isolated(u.easting_m, u.northing_m, u.h_m, OUTLIER_MAX_OTHERS)
                }) {
                    n.outliers_removed += 1;
                    continue;
                }
                out.points.push(Georeffed {
                    r,
                    angle,
                    ecef,
                    u,
                    line_id,
                    tau,
                    utc: p.utc,
                });
            }
        }
        out
    }
}

/// The first window that does not end before `t`.
fn next_window(windows: &[(i64, i64)], t: i64) -> Option<&(i64, i64)> {
    windows.get(windows.partition_point(|w| w.1 < t))
}

/// Georeference every return of the `.hesai` file once. With `adj` the heights get the line
/// correction `a + b tau` (the boresight correction is already in `g`).
///
/// The calling thread reads the packets and feeds the sinks; worker threads georeference. Batches
/// go round the workers and are taken back in the same turn, so everything stays in file order.
fn scan_pass(
    c: &Scan,
    g: &Georeferencer,
    adj: Option<&Adjustment>,
    k: &mut Sinks,
    mut progress: Option<(&mut Progress, i64)>,
) -> Result<Counts, CliError> {
    let leap = c.leap;
    let hi = c.windows.last().map_or(i64::MIN, |w| w.1);
    let mut reader = HesaiReader::new(BufReader::with_capacity(1 << 20, open(c.hesai, "hesai")?))
        .map_err(|e| fail(format!("hesai: {e}")))?;
    let angles = reader.angles().clone();
    let filter = if k.write { k.density.take() } else { None };
    let georef = Georef {
        c,
        g,
        angles: &angles,
        adj,
        filter: filter.as_ref(),
    };
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_WORKERS);
    let mut n = Counts::default();
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                let (send_work, work) = mpsc::channel::<Vec<Packet>>();
                let (send_done, done) = mpsc::channel();
                let georef = &georef;
                s.spawn(move || {
                    for packets in work {
                        if send_done.send(georef.batch(&packets)).is_err() {
                            break;
                        }
                    }
                });
                (send_work, done)
            })
            .collect();
        let stopped = || fail("a georeferencing thread stopped");
        // batches handed out and batches taken back
        let (mut sent, mut taken) = (0usize, 0usize);
        let take = |taken: &mut usize, n: &mut Counts, k: &mut Sinks| {
            let batch = workers[*taken % threads].1.recv().map_err(|_| stopped())?;
            *taken += 1;
            consume(c, g, k, n, batch)
        };
        let mut packets = Vec::with_capacity(BATCH_PACKETS);
        let failed = loop {
            let p = match reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => break None,
                // reported after the packets before it, as their errors come first
                Err(e) => break Some(fail(format!("hesai: {e}"))),
            };
            n.packets += 1;
            let Ok(t_pkt) = GpsTime::from_utc(&p.utc, leap) else {
                n.packets_bad_utc += 1;
                continue;
            };
            let t = t_pkt.as_ns();
            // Returns lie up to a few ms before their packet time: stop only once well past the last window.
            if t > hi.saturating_add(PACKET_MARGIN_NS) {
                break None;
            }
            // Packets well outside every window cannot hold returns in one: skip them unparsed.
            if next_window(c.windows, t.saturating_sub(PACKET_MARGIN_NS))
                .is_none_or(|w| t < w.0.saturating_sub(PACKET_MARGIN_NS))
            {
                continue;
            }
            if let Some((progress, pass)) = &mut progress {
                progress.report(progress.percent(*pass, t, c.span));
            }
            packets.push(p);
            if packets.len() == BATCH_PACKETS {
                let full = std::mem::replace(&mut packets, Vec::with_capacity(BATCH_PACKETS));
                workers[sent % threads]
                    .0
                    .send(full)
                    .map_err(|_| stopped())?;
                sent += 1;
                if sent - taken == threads * BATCHES_PER_WORKER {
                    take(&mut taken, &mut n, k)?;
                }
            }
        };
        if !packets.is_empty() {
            workers[sent % threads]
                .0
                .send(packets)
                .map_err(|_| stopped())?;
            sent += 1;
        }
        while taken < sent {
            take(&mut taken, &mut n, k)?;
        }
        failed.map_or(Ok(()), Err)
    })?;
    if let (Some(w), Some(ColorSource::Photos(c))) = (&mut k.writer, &mut k.color) {
        write_colored(w, c, &mut k.pending, &mut k.view)?;
    }
    Ok(n)
}

/// Feed one batch to the sinks: the part of a pass that depends on the order of the returns.
fn consume(
    c: &Scan,
    g: &Georeferencer,
    k: &mut Sinks,
    n: &mut Counts,
    batch: Batch,
) -> Result<(), CliError> {
    let a = c.a;
    n.add(&batch.n);
    for Georeffed {
        r,
        angle,
        ecef,
        u,
        line_id,
        tau,
        utc,
    } in batch.points
    {
        // the counting pass of `--remove-outliers`
        if !k.write
            && let Some(d) = &mut k.density
        {
            d.add(u.easting_m, u.northing_m, u.h_m);
            continue;
        }
        let single = r.number_of_returns == 1;
        if let Some(t) = &mut k.gcp {
            t.add(u.easting_m, u.northing_m, u.h_m, line_id);
        }
        // Single returns only: hard surfaces and ground, fewer vegetation points.
        if let Some(t) = k.strip.as_mut().filter(|_| single) {
            t.add(u.easting_m, u.northing_m, u.h_m, line_id);
        }
        if let Some(t) = &mut k.ties
            && t.wants(u.easting_m, u.northing_m, line_id, single)
        {
            let j = g
                .height_jacobian(&r)
                .ok_or_else(|| fail("no pose for a georeferenced return"))?;
            let p = TiePoint { tau, z_m: u.h_m, j };
            t.add(u.easting_m, u.northing_m, line_id, single, p);
        }
        n.points_written += 1;
        if !k.write {
            continue;
        }
        // Created at the first point: its return lies inside the trajectory, so its packet
        // carries a real date (not a pre-lock virtual one); the system clock is never used.
        let w = match &mut k.writer {
            Some(w) => w,
            None => {
                let options = Options {
                    color: k.color.is_some(),
                    offset_m: c.offset_m,
                    wkt: c.wkt.to_string(),
                    creation_date: creation_date(&utc)?,
                };
                if let Some((_, o)) = &mut k.view {
                    *o = Some(options.clone());
                }
                k.writer
                    .insert(Writer::create(a.out, options).map_err(|e| fail(e.to_string()))?)
            }
        };
        let mut point = Point {
            x: u.easting_m,
            y: u.northing_m,
            z: u.h_m,
            gps_time: r.time,
            intensity: u16::from(r.reflectivity) * INTENSITY_SCALE,
            return_number: r.return_number,
            number_of_returns: r.number_of_returns,
            scan_angle_rad: angle,
            point_source_id: line_id,
            rgb: None,
        };
        match &mut k.color {
            // The point before the strip height correction: consistent with the photo poses.
            Some(ColorSource::Photos(c)) => {
                k.pending.0.push(point);
                k.pending.1.push(ecef);
                if k.pending.0.len() >= COLOR_BATCH {
                    write_colored(w, c, &mut k.pending, &mut k.view)?;
                }
            }
            Some(ColorSource::Ortho {
                map,
                colored,
                uncolored,
            }) => {
                // Looked up at the position the file will hold (rounded to the LAS scale).
                let stored = |v: f64, o: f64| o + ((v - o) / SCALE_M).round() * SCALE_M;
                let rgb = map.sample(
                    stored(point.x, c.offset_m[0]),
                    stored(point.y, c.offset_m[1]),
                );
                *(if rgb.is_some() { colored } else { uncolored }) += 1;
                point.rgb = Some(las_rgb(rgb));
                write_point(w, &mut k.view, &point)?;
            }
            None => write_point(w, &mut k.view, &point)?,
        }
    }
    Ok(())
}

/// 8-bit colour as stored in LAS; black without one.
fn las_rgb(rgb: Option<[u8; 3]>) -> [u16; 3] {
    rgb.map_or([0; 3], |v| v.map(|v| u16::from(v) * COLOR_SCALE))
}

/// To the cloud and, with `--view`, to its thinned copy.
fn write_point(
    w: &mut Writer,
    view: &mut Option<(ViewSample, Option<Options>)>,
    p: &Point,
) -> Result<(), CliError> {
    w.write(p).map_err(|e| fail(e.to_string()))?;
    if let Some((sample, _)) = view {
        sample.push(p);
    }
    Ok(())
}

/// Colour the waiting points (black where no photo covers them) and write them in order.
fn write_colored(
    w: &mut Writer,
    c: &mut Photos,
    (points, ecef): &mut (Vec<Point>, Vec<Vec3<Ecef>>),
    view: &mut Option<(ViewSample, Option<Options>)>,
) -> Result<(), CliError> {
    let colors = c.colors(ecef).map_err(|e| fail(e.to_string()))?;
    ecef.clear();
    for (mut p, rgb) in points.drain(..).zip(colors) {
        p.rgb = Some(las_rgb(rgb));
        write_point(w, view, &p)?;
    }
    Ok(())
}

/// `<out_stem>_<suffix>` next to the output.
fn beside(out: &Path, suffix: &str) -> PathBuf {
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    out.with_file_name(format!("{stem}_{suffix}"))
}

fn write_beside(out: &Path, suffix: &str, content: impl AsRef<[u8]>) -> Result<(), CliError> {
    std::fs::write(beside(out, suffix), content)
        .map_err(|e| fail(format!("cannot write {suffix}: {e}")))
}

/// Trajectory from an SBET file ([`rustation_ins::sbet_trajectory`] for its time).
fn sbet_trajectory(path: &Path, sbg_start: GpsTime) -> Result<Trajectory, CliError> {
    let recs =
        read_sbet(BufReader::new(open(path, "sbet")?)).map_err(|e| fail(format!("sbet: {e}")))?;
    rustation_ins::sbet_trajectory(&recs, sbg_start).map_err(|e| fail(format!("sbet: {e}")))
}

/// 1-based index of the survey line holding `t`, 0 when none. `lines` is sorted by time.
fn line_id_at(lines: &[SurveyLine], t: GpsTime) -> u16 {
    let i = lines.partition_point(|l| l.t0 <= t);
    match i.checked_sub(1).and_then(|k| lines.get(k)) {
        Some(l) if t <= l.t1 => u16::try_from(i).unwrap_or(0),
        _ => 0,
    }
}

/// (GCPs used, mean dz, RMSE) over the GCPs that have a median; `None` with none.
fn gcp_stats(res: &[GcpResidual]) -> Option<(usize, f64, f64)> {
    let medians: Vec<f64> = res.iter().filter_map(|r| r.dz_median_m).collect();
    if medians.is_empty() {
        return None;
    }
    let n = medians.len() as f64;
    let mean = medians.iter().sum::<f64>() / n;
    let rmse = (medians.iter().map(|d| d * d).sum::<f64>() / n).sqrt();
    Some((medians.len(), mean, rmse))
}

/// Residual lines of the GCP check: counts and dz only, never coordinates.
fn gcp_summary(res: &[GcpResidual]) -> String {
    let mut s = String::new();
    for r in res {
        let k = r.index + 1;
        match r.dz_median_m {
            Some(d) => s.push_str(&format!("gcp {k}: points {} dz_m {d:.3}\n", r.points)),
            None => s.push_str(&format!("gcp {k}: points {} dz_m none\n", r.points)),
        }
        for &(line, points, d) in &r.per_line {
            s.push_str(&format!(
                "gcp {k} line {line}: points {points} dz_m {d:.3}\n"
            ));
        }
    }
    let stats = gcp_stats(res);
    s.push_str(&format!("gcp_used: {}\n", stats.map_or(0, |x| x.0)));
    if let Some((_, mean, rmse)) = stats {
        s.push_str(&format!(
            "gcp_mean_dz_m: {mean:.3}\ngcp_rmse_dz_m: {rmse:.3}\n"
        ));
    }
    s
}

/// Strip-to-strip dz lines: counts and dz statistics only, never coordinates.
fn strip_summary(r: &StripReport, prefix: &str) -> String {
    let mut s = format!("{prefix}_pairs: {}\n", r.pairs);
    for (k, v) in [
        ("mean_abs", r.mean_abs_m),
        ("std_abs", r.std_abs_m),
        ("rmse", r.rmse_m),
    ] {
        if let Some(v) = v {
            s.push_str(&format!("{prefix}_{k}_dz_m: {v:.3}\n"));
        }
    }
    for &LineDz {
        line,
        pairs,
        rmse_m: rmse,
        ..
    } in &r.per_line
    {
        s.push_str(&format!(
            "{prefix} line {line}: pairs {pairs} rmse_m {rmse:.3}\n"
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calibration_is_named_by_its_file_or_its_folder() {
        let dir = std::env::temp_dir().join(format!("rustation-calib-arg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a-1.Profile");
        std::fs::write(&file, "").unwrap();
        let find = |p: &Path| {
            calibration_file(p, "profile", "calibration folder")
                .ok()
                .flatten()
        };
        assert_eq!(find(&file), Some(file.clone()));
        assert_eq!(find(&dir), Some(file.clone()));
        assert_eq!(find(&dir.join("gone.profile")), None);
        // a second file makes the folder ambiguous, not the file
        std::fs::write(dir.join("b.profile"), "").unwrap();
        assert_eq!(find(&file), Some(file.clone()));
        let refused = calibration_file(&dir, "profile", "calibration folder");
        assert!(refused.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn progress_only_grows_over_two_passes() {
        let mut p = Progress::new(2);
        let mut seen = Vec::new();
        // packet times may lie outside the window or step back
        for pass in 0..2 {
            for t in [-50, 0, 10, 500, 400, 1000, 5000] {
                let v = p.percent(pass, t, [0, 1000]);
                seen.extend(p.advance(v));
            }
        }
        seen.extend(p.advance(100));
        assert_eq!(seen, [0, 25, 50, 75, 99, 100]);
        // an empty window does not divide by zero
        assert_eq!(Progress::new(1).percent(0, 7, [7, 7]), 0);
    }
}
