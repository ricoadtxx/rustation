//! `rustation process`: flight folder to a georeferenced LAS/LAZ in UTM. Only wires the core crates
//! together (parse, geo, lasio); the math lives there.
//!
//! Sensitive data: the summary holds counts and the EPSG code only. Positions, bounding boxes,
//! calibration values and file names are never printed.

use std::io::{BufReader, Write};
use std::path::Path;
use std::time::Instant;

use rustation_geo::tolerance::{GCP_RADIUS_M, STRIP_CELL_M};
use rustation_geo::wgs84::{Geodetic, ecef_to_geodetic};
use rustation_geo::{
    Adjustment, Body, GcpTally, Georeferencer, Ned, QUBE640_AXIS_MAP, Rot, Sample, StripTally,
    SurveyLine, TieCollector, TiePoint, Trajectory, Utm, read_gcp, survey_lines,
    trajectory_from_sbg,
};
use rustation_ins::read_sbet;
use rustation_lasio::{Options, Point, Writer};
use rustation_parse::calib::LidarCalibration;
use rustation_parse::hesai::{DEFAULT_MIN_RANGE_M, HesaiReader};
use rustation_time::{GpsTime, UtcDateTime};

use crate::CliError;
use crate::info::{fail, find_one, load_overrides, open, read_text, usage};

const NS_PER_S: f64 = 1e9;
const NS_PER_DAY: i64 = 86_400_000_000_000;
/// Return times lie within a few milliseconds of their packet time; one second is ample.
const PACKET_MARGIN_NS: i64 = 1_000_000_000;
/// Hesai reflectivity is 0..=255; LAS 1.4 intensity is normalised to 16 bits.
const INTENSITY_SCALE: u16 = 256;
/// LAS coordinate offsets are rounded to whole kilometres of the flight's middle position.
const OFFSET_STEP_M: f64 = 1000.0;
const MAX_SCAN_ANGLE_DEG: f64 = 180.0;
const SECONDS_PER_WEEK: i64 = 604_800;

struct Args<'a> {
    flight: &'a Path,
    out: &'a Path,
    calib: Option<&'a Path>,
    overrides: Option<&'a Path>,
    zone: Option<Utm>,
    scan_angle_rad: Option<f64>,
    from_s: Option<f64>,
    to_s: Option<f64>,
    trajectory: Option<&'a Path>,
    gcp: Option<&'a Path>,
    strips: bool,
    adjust: bool,
}

#[derive(Default)]
struct Counts {
    packets: u64,
    packets_bad_utc: u64,
    returns: u64,
    outside_window: u64,
    scan_angle_dropped: u64,
    outside_trajectory: u64,
    points_written: u64,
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
        let v = it
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or_else(|| usage(format!("{a} needs a value")))?;
        let dup = || usage(format!("{a} given twice"));
        let taken = match a.as_str() {
            "-o" => out.replace(Path::new(v)).is_some(),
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
            "--from" => from_s.replace(parse_f64(v, a)?).is_some(),
            "--to" => to_s.replace(parse_f64(v, a)?).is_some(),
            _ => return Err(usage(format!("unknown option: {a}"))),
        };
        if taken {
            return Err(dup());
        }
    }
    let flight = flight.ok_or_else(|| usage("process needs a flight folder"))?;
    let out = out.ok_or_else(|| usage("process needs -o <out.laz|out.las>"))?;
    let ext = out
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("las" | "laz")) {
        return Err(usage("output extension must be .las or .laz"));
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
        calib,
        overrides,
        zone,
        scan_angle_rad: scan,
        from_s,
        to_s,
        trajectory,
        gcp,
        strips: strips || adjust,
        adjust,
    })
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

    let sbg = find_one(a.flight, "sbg", "flight folder")?
        .ok_or_else(|| fail("no *.sbg file in the flight folder"))?;
    let hesai = find_one(a.flight, "hesai", "flight folder")?
        .ok_or_else(|| fail("no *.hesai file in the flight folder"))?;
    let calib_dir = a
        .calib
        .map_or_else(|| a.flight.join("calibration/LiDAR"), Path::to_path_buf);
    let profile = find_one(&calib_dir, "profile", "calibration folder")?
        .ok_or_else(|| fail("no *.profile file in the calibration folder"))?;

    let (sbg_traj, report) = trajectory_from_sbg(BufReader::new(open(&sbg, "sbg")?))
        .map_err(|e| fail(format!("sbg: {e}")))?;
    let leap = report.clock.leap_seconds;
    let traj = match a.trajectory {
        Some(p) => sbet_trajectory(p, sbg_traj.span().0)?,
        None => sbg_traj,
    };
    let lines = survey_lines(&traj);
    let gcps = a
        .gcp
        .map(|p| read_gcp(&read_text(p, "gcp")?).map_err(|e| fail(e.to_string())))
        .transpose()?;
    let mut lidar = LidarCalibration::from_yaml(&read_text(&profile, "profile")?)
        .map_err(|e| fail(e.to_string()))?;
    if let Some(o) = a.overrides {
        load_overrides(o)?
            .apply_lidar(&mut lidar)
            .map_err(|e| fail(e.to_string()))?;
    }
    let g = Georeferencer::new(&traj, &lidar, QUBE640_AXIS_MAP)
        .ok_or_else(|| fail("calibration lacks a channel"))?;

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

    // Window in GPST ns; unset ends are open. f64 -> i64 `as` saturates.
    let at = |s: f64| t0.as_ns().saturating_add((s * NS_PER_S) as i64);
    let lo = a.from_s.map_or(i64::MIN, at);
    let hi = a.to_s.map_or(i64::MAX, at);

    let scan = Scan {
        a: &a,
        hesai: &hesai,
        leap,
        lo,
        hi,
        lines: &lines,
        utm,
        offset_m,
        wkt: &wkt,
    };
    let new_sinks = |write: bool, ties: bool| Sinks {
        gcp: gcps.as_deref().map(|g| GcpTally::new(g, GCP_RADIUS_M)),
        strip: a.strips.then(|| StripTally::new(STRIP_CELL_M)),
        ties: ties.then(|| TieCollector::new(gcps.as_deref().unwrap_or(&[]))),
        writer: None,
        write,
    };
    // Pass 1 of the adjustment: no LAS, "before" report and the ties.
    let mut before = None;
    let mut adjustment = None;
    if a.adjust {
        let mut k = new_sinks(false, true);
        scan_pass(&scan, &g, None, &mut k)?;
        let ties = k.ties.take().ok_or_else(|| fail("no ties"))?;
        before = Some((k.strip.take(), k.gcp.take()));
        adjustment = Some(ties.solve().map_err(|e| fail(e.to_string()))?);
    }
    let g = match &adjustment {
        Some(adj) => g.with_boresight_delta(adj.delta_rad),
        None => g,
    };
    let mut sinks = new_sinks(true, false);
    let n = scan_pass(&scan, &g, adjustment.as_ref(), &mut sinks)?;
    let (tally, strip_tally) = (sinks.gcp.take(), sinks.strip.take());
    let written = sinks
        .writer
        .ok_or_else(|| fail("no return lies inside the trajectory and the time window"))?
        .finish()
        .map_err(|e| fail(e.to_string()))?;
    if written.points != n.points_written {
        return Err(fail("point count differs from the writer's count"));
    }

    let mut out = format!(
        "trajectory: {}\nlines: {}\npackets: {}\npackets_bad_utc: {}\nreturns: {}\noutside_window: {}\nscan_angle_dropped: {}\noutside_trajectory: {}\npoints_written: {}\ncrs: EPSG:{}\nseconds: {:.1}\n",
        if a.trajectory.is_some() {
            "sbet"
        } else {
            "sbg"
        },
        lines.len(),
        n.packets,
        n.packets_bad_utc,
        n.returns,
        n.outside_window,
        n.scan_angle_dropped,
        n.outside_trajectory,
        n.points_written,
        utm.epsg(),
        start.elapsed().as_secs_f64()
    );
    if let Some(adj) = &adjustment {
        out.push_str(&format!(
            "adjust_iterations: {}\nadjust_lines: {}\nadjust_observations: {}\nadjust_robust_sigma_m: {:.3}\nadjust_gcp_used: {}\n",
            adj.iterations,
            adj.lines.len(),
            adj.observations,
            adj.robust_sigma_m,
            adj.gcp_used
        ));
        write_adjust_file(a.out, adj)?;
    }
    if let Some((strip, gcp)) = before {
        if let Some(t) = strip {
            out.push_str(&strip_summary(t, "strip_before"));
        }
        if let Some((_, Some(rmse))) = gcp.map(gcp_summary) {
            out.push_str(&format!("gcp_before_rmse_dz_m: {rmse:.3}\n"));
        }
    }
    if let Some(t) = tally {
        out.push_str(&gcp_summary(t).0);
    }
    if let Some(t) = strip_tally {
        out.push_str(&strip_summary(t, "strip"));
    }
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}

/// Fixed inputs of one pass over the `.hesai` file.
struct Scan<'a> {
    a: &'a Args<'a>,
    hesai: &'a Path,
    leap: i64,
    lo: i64,
    hi: i64,
    lines: &'a [SurveyLine],
    utm: Utm,
    offset_m: [f64; 3],
    wkt: &'a str,
}

/// What one pass feeds.
struct Sinks {
    gcp: Option<GcpTally>,
    strip: Option<StripTally>,
    ties: Option<TieCollector>,
    writer: Option<Writer>,
    /// Create and fill the LAS/LAZ.
    write: bool,
}

/// Georeference every return of the `.hesai` file once. With `adj` the heights get the line
/// correction `a + b tau` (the boresight correction is already in `g`).
fn scan_pass(
    c: &Scan,
    g: &Georeferencer,
    adj: Option<&Adjustment>,
    k: &mut Sinks,
) -> Result<Counts, CliError> {
    let (a, lo, hi, leap) = (c.a, c.lo, c.hi, c.leap);
    let mut reader = HesaiReader::new(BufReader::with_capacity(1 << 20, open(c.hesai, "hesai")?))
        .map_err(|e| fail(format!("hesai: {e}")))?;
    let angles = reader.angles().clone();
    let mut n = Counts::default();
    // shortcut: single-threaded; parallelism is left out until measurement shows a need.
    while let Some(p) = reader
        .next_packet()
        .map_err(|e| fail(format!("hesai: {e}")))?
    {
        n.packets += 1;
        let Ok(t_pkt) = GpsTime::from_utc(&p.utc, leap) else {
            n.packets_bad_utc += 1;
            continue;
        };
        // Returns lie up to a few ms before their packet time: stop only once well past the window.
        if t_pkt.as_ns() > hi.saturating_add(PACKET_MARGIN_NS) {
            break;
        }
        // Packets well before the window cannot hold returns in it: skip them unparsed.
        if t_pkt.as_ns() < lo.saturating_sub(PACKET_MARGIN_NS) {
            continue;
        }
        let Ok(rets) = p.returns(&angles, leap, DEFAULT_MIN_RANGE_M) else {
            n.packets_bad_utc += 1;
            continue;
        };
        for r in rets {
            n.returns += 1;
            if r.time.as_ns() < lo || r.time.as_ns() > hi {
                n.outside_window += 1;
                continue;
            }
            // A channel outside 1..=32 cannot come from the reader; it counts as outside.
            let Some(angle) = g.scan_angle_rad(&r) else {
                n.outside_trajectory += 1;
                continue;
            };
            if a.scan_angle_rad.is_some_and(|lim| angle.abs() > lim) {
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
            if let Some(adj) = adj {
                u.h_m += adj.height_m(line_id, tau);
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
                None => k.writer.insert(
                    Writer::create(
                        a.out,
                        Options {
                            color: false,
                            offset_m: c.offset_m,
                            wkt: c.wkt.to_string(),
                            creation_date: creation_date(&p.utc)?,
                        },
                    )
                    .map_err(|e| fail(e.to_string()))?,
                ),
            };
            w.write(&Point {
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
            })
            .map_err(|e| fail(e.to_string()))?;
        }
    }
    Ok(n)
}

/// `<out_stem>_adjust.txt` next to the output: calibration values, written to disk only, never printed.
fn write_adjust_file(out: &Path, adj: &Adjustment) -> Result<(), CliError> {
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    let path = out.with_file_name(format!("{stem}_adjust.txt"));
    let mut t = String::from(
        "# RUSTATION strip adjustment. Contains calibration values: do not share.\n# boresight correction in degrees (roll pitch yaw, body frame); per line a (m, offset) and b (m, drift over the line).\n",
    );
    let [r, p, y] = adj.delta_rad.map(f64::to_degrees);
    t.push_str(&format!(
        "delta_deg {r:.6} {p:.6} {y:.6}\noffset_m {:.4}\n",
        adj.offset_m
    ));
    for l in &adj.lines {
        t.push_str(&format!(
            "line {} a_m {:.4} b_m {:.4}\n",
            l.line, l.a_m, l.b_m
        ));
    }
    std::fs::write(&path, t).map_err(|e| fail(format!("cannot write the adjustment file: {e}")))
}

/// Trajectory from an SBET file. SBET time is seconds of week: the week is the one that puts the
/// first record closest to `sbg_start` (handles a start near a week boundary).
fn sbet_trajectory(path: &Path, sbg_start: GpsTime) -> Result<Trajectory, CliError> {
    let recs =
        read_sbet(BufReader::new(open(path, "sbet")?)).map_err(|e| fail(format!("sbet: {e}")))?;
    let first = recs.first().ok_or_else(|| fail("sbet: no records"))?;
    if !recs
        .iter()
        .all(|r| (0.0..SECONDS_PER_WEEK as f64).contains(&r.sow_s))
    {
        return Err(fail("sbet: time is not a second of week in [0, 604800)"));
    }
    let at = |week: i64, sow: f64| {
        GpsTime::from_ns(
            week.saturating_mul(SECONDS_PER_WEEK)
                .saturating_mul(NS_PER_S as i64)
                .saturating_add((sow * NS_PER_S).round() as i64),
        )
    };
    let w0 = sbg_start.week_sow().0;
    let week = (w0 - 1..=w0 + 1)
        .min_by_key(|&w| (at(w, first.sow_s).as_ns() - sbg_start.as_ns()).abs())
        .unwrap_or(w0);
    let samples = recs
        .iter()
        .map(|r| Sample {
            t: at(week, r.sow_s),
            position: Geodetic {
                lat_rad: r.lat_rad,
                lon_rad: r.lon_rad,
                h_m: r.h_m,
            }
            .to_ecef(),
            attitude: Rot::<Body, Ned>::from_rpy(r.roll_rad, r.pitch_rad, r.heading_rad),
        })
        .collect();
    Trajectory::from_samples(samples).map_err(|e| fail(format!("sbet: {e}")))
}

/// 1-based index of the survey line holding `t`, 0 when none. `lines` is sorted by time.
fn line_id_at(lines: &[SurveyLine], t: GpsTime) -> u16 {
    let i = lines.partition_point(|l| l.t0 <= t);
    match i.checked_sub(1).and_then(|k| lines.get(k)) {
        Some(l) if t <= l.t1 => u16::try_from(i).unwrap_or(0),
        _ => 0,
    }
}

/// Residual lines of the GCP check: counts and dz only, never coordinates.
fn gcp_summary(t: GcpTally) -> (String, Option<f64>) {
    let mut s = String::new();
    let mut medians = Vec::new();
    for r in t.finish() {
        let k = r.index + 1;
        match r.dz_median_m {
            Some(d) => {
                s.push_str(&format!("gcp {k}: points {} dz_m {d:.3}\n", r.points));
                medians.push(d);
            }
            None => s.push_str(&format!("gcp {k}: points {} dz_m none\n", r.points)),
        }
        for (line, points, d) in r.per_line {
            s.push_str(&format!(
                "gcp {k} line {line}: points {points} dz_m {d:.3}\n"
            ));
        }
    }
    s.push_str(&format!("gcp_used: {}\n", medians.len()));
    let mut rmse = None;
    if !medians.is_empty() {
        let n = medians.len() as f64;
        let mean = medians.iter().sum::<f64>() / n;
        let r = (medians.iter().map(|d| d * d).sum::<f64>() / n).sqrt();
        s.push_str(&format!(
            "gcp_mean_dz_m: {mean:.3}\ngcp_rmse_dz_m: {r:.3}\n"
        ));
        rmse = Some(r);
    }
    (s, rmse)
}

/// Strip-to-strip dz lines: counts and dz statistics only, never coordinates.
fn strip_summary(t: StripTally, prefix: &str) -> String {
    let r = t.finish();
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
    for (line, pairs, rmse) in r.per_line {
        s.push_str(&format!(
            "{prefix} line {line}: pairs {pairs} rmse_m {rmse:.3}\n"
        ));
    }
    s
}
