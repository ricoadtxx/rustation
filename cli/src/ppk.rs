//! `rustation ppk`: flight folder to a PPK solution (`.pos`) and fix % per survey line. Only wires
//! the core crates together (gnss, geo); the math lives there.
//!
//! Sensitive data: the base position (`--base-llh`), `.pos` coordinates, and trajectory positions
//! are never printed, not even in usage errors. The summary holds counts and percentages only.
//! The intermediate folder `<out_stem>_ppk/` holds the base position (in `solution.pos.conf`): treat
//! it like the flight data.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustation_geo::wgs84::{Geodetic, ecef_to_geodetic};
use rustation_geo::{Trajectory, survey_lines, trajectory_from_sbg};
use rustation_gnss::{
    BasePosition, PpkConfig, Quality, Rtklib, antenna_delta, convbin, extract_ubx, has_snr,
    l1_snr_below, obs_span, read_pos, rnx2rtkp_with_progress, summarize, summarize_window,
};
use rustation_parse::summary::sbg_undulation_m;

use crate::CliError;
use crate::info::{fail, find_one, open, usage};
use crate::process::parse_f64;

/// Limit for each RTKLIB tool. A 30-minute flight runs in about 30 s; 10 minutes leaves room for
/// slow disks.
const TOOL_TIMEOUT: Duration = Duration::from_secs(600);
const NS_PER_S: f64 = 1e9;
/// SNR mask bounds, dB-Hz (exclusive).
const SNR_MAX_DBHZ: f64 = 100.0;

/// Percent reached at the end of each stage of `sbet --progress`, from the times of a real run.
/// Only [`stage::PPK_READ`] to [`stage::PPK`] follows real progress (the epoch RTKLIB prints).
pub(crate) mod stage {
    pub(crate) const UBX: i64 = 2;
    pub(crate) const RINEX: i64 = 7;
    /// RTKLIB reads its input and prints no epoch: an estimate from the elapsed time.
    pub(crate) const PPK_READ: i64 = 45;
    pub(crate) const PPK: i64 = 86;
    pub(crate) const IMU: i64 = 88;
    pub(crate) const FORWARD: i64 = 92;
    pub(crate) const SMOOTH: i64 = 95;
    pub(crate) const SBET: i64 = 97;
    pub(crate) const SMRMSG: i64 = 98;
    pub(crate) const REPORT: i64 = 99;
}

/// Time constant of the estimate while RTKLIB reads, seconds.
const READ_TAU_S: f64 = 10.0;
/// A printed epoch this far outside the rover observations is not believed.
const SPAN_MARGIN_NS: i64 = 1_000_000_000;

/// Percent of the whole run while `rnx2rtkp` runs. The caller keeps it from going back.
struct PpkPercent {
    /// First and last rover epoch; `None`: only the estimate.
    span: Option<(i64, i64)>,
    last: Option<i64>,
    backward: bool,
}

impl PpkPercent {
    fn new(span: Option<(i64, i64)>) -> Self {
        Self {
            span,
            last: None,
            backward: false,
        }
    }

    /// `epoch` is the latest printed one, `elapsed_s` the time since `rnx2rtkp` started. The
    /// combined solution runs forward over the span (first half), then backward (second half).
    /// Before the first epoch the value creeps towards [`stage::PPK_READ`] without reaching it.
    fn at(&mut self, epoch: Option<i64>, elapsed_s: f64) -> i64 {
        if let (Some(t), Some((t0, t1))) = (epoch, self.span)
            && t >= t0.saturating_sub(SPAN_MARGIN_NS)
            && t <= t1.saturating_add(SPAN_MARGIN_NS)
        {
            self.backward |= self.last.is_some_and(|l| t < l);
            self.last = Some(t);
        }
        match (self.last, self.span) {
            (Some(t), Some((t0, t1))) => {
                let len = t1.saturating_sub(t0).max(1) as f64;
                let half = (t.saturating_sub(t0) as f64 / len).clamp(0.0, 1.0) / 2.0;
                let done = if self.backward { 1.0 - half } else { half };
                stage::PPK_READ + (done * (stage::PPK - stage::PPK_READ) as f64) as i64
            }
            _ => {
                let share = 1.0 - (-elapsed_s.max(0.0) / READ_TAU_S).exp();
                let read = (share * (stage::PPK_READ - stage::RINEX) as f64) as i64;
                (stage::RINEX + read).min(stage::PPK_READ - 1)
            }
        }
    }
}

pub(crate) struct Args<'a> {
    pub(crate) flight: &'a Path,
    pub(crate) out: &'a Path,
    base: BasePosition,
    base_obs: Option<&'a Path>,
    snr: Option<Option<f64>>,
    /// `None` = read the base RINEX header.
    ant_h: Option<f64>,
    /// `--geoid-n` when `--base-height orthometric`.
    geoid_n: Option<GeoidN>,
    /// `--progress`, of `sbet` only.
    pub(crate) progress: bool,
    /// `--base-name`, of `sbet` only: shown in the report.
    pub(crate) base_name: Option<&'a str>,
    /// The typed base height when it is orthometric.
    typed_h_m: Option<f64>,
}

#[derive(Clone, Copy)]
enum GeoidN {
    Manual(f64),
    /// Median EKF_NAV undulation of the flight's `.sbg`.
    Sbg,
}

/// Longest `--base-name`, characters.
const BASE_NAME_MAX: usize = 64;
/// Base antenna height limit, metres.
const ANT_H_MAX_M: f64 = 100.0;
/// Geoid undulation limit, metres (the real range is about -107..+86).
const GEOID_N_MAX_M: f64 = 150.0;
/// A base farther than this from the flight is a typing mistake, metres (PPK baselines are a few
/// tens of km at most).
const BASE_MAX_DIST_M: f64 = 100_000.0;

/// Stops a base position far from the flight, naming the sign or order mistake that would put it
/// near. Positions are (latitude, longitude) in radians; the message holds no number of either.
fn check_base(base: (f64, f64), flight: (f64, f64)) -> Result<(), CliError> {
    let ecef = |(lat_rad, lon_rad): (f64, f64)| {
        Geodetic {
            lat_rad,
            lon_rad,
            h_m: 0.0,
        }
        .to_ecef()
    };
    let rover = ecef(flight);
    let near = |p| (ecef(p) - rover).norm() <= BASE_MAX_DIST_M;
    let (lat, lon) = base;
    if near(base) {
        return Ok(());
    }
    let mistakes = [
        ((-lat, lon), "the latitude sign (north/south) changed"),
        ((lat, -lon), "the longitude sign (east/west) changed"),
        (
            (-lat, -lon),
            "both the latitude and longitude signs changed",
        ),
        ((lon, lat), "latitude and longitude swapped"),
    ];
    let hint = mistakes
        .iter()
        // a swap is only a position when the longitude is a possible latitude
        .find(|(p, _)| p.0.abs() <= std::f64::consts::FRAC_PI_2 && near(*p))
        .map_or(String::new(), |(_, what)| {
            format!("; it would be near the flight with {what}")
        });
    Err(fail(format!(
        "--base-llh is more than 100 km from the flight: check the latitude and longitude{hint}"
    )))
}

fn parse_ant_h(s: &str) -> Result<Option<f64>, CliError> {
    if s == "header" {
        return Ok(None);
    }
    let v = parse_f64(s, "--base-ant-h")?;
    if v.abs() >= ANT_H_MAX_M {
        return Err(usage("--base-ant-h must be within 100 m, or header"));
    }
    Ok(Some(v))
}

/// `lat,lon,h` in degrees, degrees, metres. The error never repeats the value.
fn parse_base_llh(s: &str) -> Result<BasePosition, CliError> {
    let bad = || {
        usage(
            "--base-llh is malformed: expected <lat,lon,h_ellipsoid> (degrees, degrees, metres), lat within 90 and lon within 180",
        )
    };
    let parts: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()
        .ok_or_else(bad)?;
    match parts[..] {
        [lat, lon, h] if lat.abs() <= 90.0 && lon.abs() <= 180.0 => Ok(BasePosition::Llh {
            lat_rad: lat.to_radians(),
            lon_rad: lon.to_radians(),
            h_ellipsoid_m: h,
        }),
        _ => Err(bad()),
    }
}

fn parse_snr(s: &str) -> Result<Option<f64>, CliError> {
    if s == "off" {
        return Ok(None);
    }
    // one decimal, as in the RTKLIB configuration
    let v = (parse_f64(s, "--snr-mask")? * 10.0).round() / 10.0;
    if v <= 0.0 || v >= SNR_MAX_DBHZ {
        return Err(usage("--snr-mask must be above 0 and below 100, or off"));
    }
    Ok(Some(v))
}

/// Option name safe to echo: text after `=` is cut, and a token that looks like a number (e.g. a
/// stray `-7.5,110,1`) is not repeated, since it may be the base position.
fn shown(a: &str) -> &str {
    let name = a.split(['=', ':']).next().unwrap_or_default();
    if name
        .trim_start_matches('-')
        .starts_with(|c: char| c.is_ascii_digit() || c == '.')
    {
        "a value"
    } else {
        name
    }
}

/// `cmd` (`ppk` or `sbet`) names the command in usage errors; `-o` must have extension `ext`.
pub(crate) fn parse_args<'a>(
    args: &'a [String],
    cmd: &str,
    ext: &str,
) -> Result<Args<'a>, CliError> {
    let (mut flight, mut out, mut base, mut base_obs, mut snr) = (None, None, None, None, None);
    let mut ant_h: Option<Option<f64>> = None;
    let (mut height_type, mut geoid_n) = (None, None);
    let mut progress = false;
    let mut base_name = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if !a.starts_with('-') {
            if flight.replace(Path::new(a)).is_some() {
                return Err(usage(format!("{cmd} takes one flight folder")));
            }
            continue;
        }
        if a == "--progress" && cmd == "sbet" {
            if std::mem::replace(&mut progress, true) {
                return Err(usage("--progress given twice"));
            }
            continue;
        }
        let v = it
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or_else(|| usage(format!("{} needs a value", shown(a))))?;
        let taken = match a.as_str() {
            "-o" => out.replace(Path::new(v)).is_some(),
            "--base-name" if cmd == "sbet" => {
                if v.chars().count() > BASE_NAME_MAX || v.chars().any(char::is_control) {
                    return Err(usage(
                        "--base-name must be at most 64 characters without control characters",
                    ));
                }
                base_name.replace(v.as_str()).is_some()
            }
            "--base-llh" => base.replace(parse_base_llh(v)?).is_some(),
            "--base-obs" => base_obs.replace(Path::new(v)).is_some(),
            "--snr-mask" => snr.replace(parse_snr(v)?).is_some(),
            "--base-height" => height_type
                .replace(match v.as_str() {
                    "ellipsoid" => false,
                    "orthometric" => true,
                    _ => return Err(usage("--base-height must be ellipsoid or orthometric")),
                })
                .is_some(),
            "--geoid-n" => {
                let n = if v == "sbg" {
                    GeoidN::Sbg
                } else {
                    let n = parse_f64(v, "--geoid-n")?;
                    if n.abs() >= GEOID_N_MAX_M {
                        return Err(usage("--geoid-n must be within 150 m, or sbg"));
                    }
                    GeoidN::Manual(n)
                };
                geoid_n.replace(n).is_some()
            }
            "--base-ant-h" => ant_h.replace(parse_ant_h(v)?).is_some(),
            _ => return Err(usage(format!("unknown option: {}", shown(a)))),
        };
        if taken {
            return Err(usage(format!("{} given twice", shown(a))));
        }
    }
    let flight = flight.ok_or_else(|| usage(format!("{cmd} needs a flight folder")))?;
    let out = out.ok_or_else(|| usage(format!("{cmd} needs -o <out.{ext}>")))?;
    let mut base =
        base.ok_or_else(|| usage(format!("{cmd} needs --base-llh <lat,lon,h_ellipsoid>")))?;
    let orthometric = height_type == Some(true);
    if orthometric != geoid_n.is_some() {
        return Err(usage(if orthometric {
            "--base-height orthometric needs --geoid-n <metres>|sbg (geoid undulation N; h = H + N)"
        } else {
            "--geoid-n only applies with --base-height orthometric"
        }));
    }
    let typed_h_m = match base {
        BasePosition::Llh { h_ellipsoid_m, .. } if orthometric => Some(h_ellipsoid_m),
        _ => None,
    };
    // `sbg` is added in `run`, once the file is read
    if let (BasePosition::Llh { h_ellipsoid_m, .. }, Some(GeoidN::Manual(n))) = (&mut base, geoid_n)
    {
        *h_ellipsoid_m += n;
    }
    if !out
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        return Err(usage(format!("output extension must be .{ext}")));
    }
    Ok(Args {
        flight,
        out,
        base,
        base_obs,
        snr,
        ant_h: ant_h.flatten(),
        geoid_n,
        progress,
        base_name: base_name.filter(|n| !n.is_empty()),
        typed_h_m,
    })
}

/// The single RINEX observation file of a folder ([`rustation_gnss::find_base_obs`]).
fn find_base_obs(dir: &Path) -> Result<PathBuf, CliError> {
    let mut found = rustation_gnss::find_base_obs(dir)
        .map_err(|e| fail(format!("cannot list flight folder: {e}")))?
        .into_iter();
    match (found.next(), found.next()) {
        (Some(path), None) => Ok(path),
        (Some(_), Some(_)) => Err(fail(
            "more than one RINEX observation file in the flight folder: pick one with --base-obs",
        )),
        _ => Err(fail(
            "no RINEX observation file (*.yyo or *.obs) in the flight folder: give --base-obs",
        )),
    }
}

/// `<out_dir>/<out_stem>_ppk`
pub(crate) fn work_dir(out: &Path) -> Result<PathBuf, CliError> {
    let stem = out
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| usage("output file name must be valid Unicode"))?;
    Ok(out.with_file_name(format!("{stem}_ppk")))
}

pub(crate) fn pct(n: usize, of: usize) -> f64 {
    if of == 0 {
        0.0
    } else {
        100.0 * n as f64 / of as f64
    }
}

/// Result of the PPK chain, shared by `ppk` and `sbet`.
pub(crate) struct Solved {
    pub(crate) sbg: PathBuf,
    pub(crate) epochs: Vec<rustation_gnss::PosEpoch>,
    /// Summary lines about the base station and the SNR mask; no position.
    pub(crate) inputs: String,
    /// The `.sbg` EKF trajectory, or why there is none.
    pub(crate) traj: Result<Trajectory, String>,
    /// GPST - UTC of the trajectory's clock ties, seconds; 0 without a trajectory.
    pub(crate) leap_s: i64,
    /// The settings handed to RTKLIB (its `Debug` hides the base).
    pub(crate) config: PpkConfig,
    /// Typed orthometric height, geoid undulation and its source.
    pub(crate) orthometric: Option<(f64, f64, &'static str)>,
    /// `header` or `manual`.
    pub(crate) antenna_source: &'static str,
    /// Rover and base observation files.
    pub(crate) obs: [PathBuf; 2],
    /// The status file beside the solution is from this run.
    pub(crate) status_fresh: bool,
}

/// Flight folder to a `.pos` solution in `<out_stem>_ppk/`. `copy_to` gets a copy of `solution.pos`.
/// `report` gets the percent of the whole `sbet` run, see [`stage`].
pub(crate) fn solve(
    a: &Args<'_>,
    copy_to: Option<&Path>,
    report: &mut dyn FnMut(i64),
) -> Result<Solved, CliError> {
    report(0);
    let sbg = find_one(a.flight, "sbg", "flight folder")?
        .ok_or_else(|| fail("no *.sbg file in the flight folder"))?;
    let base_obs = match a.base_obs {
        Some(p) => p.to_path_buf(),
        None => find_base_obs(a.flight)?,
    };
    let mut base = a.base;
    let (geoid_n, geoid_source) = match a.geoid_n {
        Some(GeoidN::Manual(n)) => (Some(n), "manual"),
        Some(GeoidN::Sbg) => {
            let n = sbg_undulation_m(BufReader::new(open(&sbg, "sbg")?))
                .map_err(|e| fail(format!("sbg: {e}")))?
                .filter(|n| n.abs() < GEOID_N_MAX_M)
                .ok_or_else(|| {
                    fail("no usable EKF_NAV geoid undulation in the .sbg file: give --geoid-n <metres>")
                })?;
            if let BasePosition::Llh { h_ellipsoid_m, .. } = &mut base {
                *h_ellipsoid_m += n;
            }
            (Some(n), "sbg")
        }
        None => (None, ""),
    };
    // before RTKLIB is located: a missing antenna height is a usage error
    let (ant_enu, ant_source) = match a.ant_h {
        Some(h) => ([0.0, 0.0, h], "manual"),
        None => (
            antenna_delta(&base_obs)
                .map_err(|e| fail(e.to_string()))?
                .ok_or_else(|| {
                    usage(
                        "base RINEX header has no ANTENNA: DELTA H/E/N: give --base-ant-h <metres> (0 if --base-llh is already the antenna reference point)",
                    )
                })?,
            "header",
        ),
    };
    let mut leap_s = 0;
    let traj = trajectory_from_sbg(BufReader::new(open(&sbg, "sbg")?))
        .map(|(t, report)| {
            leap_s = report.clock.leap_seconds;
            t
        })
        .map_err(|e| format!("sbg: {e}"));
    // shortcut: without any EKF trajectory there is nothing to compare with; both commands then
    // fail on that trajectory after PPK.
    if let (
        BasePosition::Llh {
            lat_rad, lon_rad, ..
        },
        Ok(t),
    ) = (base, &traj)
        && let Some(mid) = t.samples().get(t.samples().len() / 2)
    {
        let g = ecef_to_geodetic(&mid.position);
        check_base((lat_rad, lon_rad), (g.lat_rad, g.lon_rad))?;
    }
    let rtklib = Rtklib::locate().map_err(|_| {
        fail("RTKLIB-EX not found: set RUSTATION_RTKLIB or put it in rtklib/ beside rustation")
    })?;
    let work = work_dir(a.out)?;
    fs::create_dir_all(&work).map_err(|e| fail(format!("cannot create the work folder: {e}")))?;

    let ubx = work.join("rover.ubx");
    let ubx_file =
        File::create(&ubx).map_err(|e| fail(format!("cannot create the rover.ubx file: {e}")))?;
    extract_ubx(BufReader::new(open(&sbg, "sbg")?), BufWriter::new(ubx_file))
        .map_err(|e| fail(e.to_string()))?;
    report(stage::UBX);
    let rinex = convbin(&rtklib, &ubx, &work, TOOL_TIMEOUT).map_err(|e| fail(e.to_string()))?;

    let mut config = PpkConfig {
        base,
        base_antenna_enu_m: ant_enu,
        ..PpkConfig::default()
    };
    if let Some(snr) = a.snr {
        config.snr_mask_l1_dbhz = snr;
    }
    // rnx2rtkp writes the .conf and the _events.pos beside its output: solve inside the work
    // folder, then copy the solution to the requested path.
    let solution = work.join("solution.pos");
    report(stage::RINEX);
    // only read for the percent; `rnx2rtkp` reports what is wrong with the file
    let span = a.progress.then(|| obs_span(&rinex.obs).ok()).flatten();
    let mut ppk = PpkPercent::new(span.map(|s| (s.first.as_ns(), s.last.as_ns())));
    let started = Instant::now();
    let summary = rnx2rtkp_with_progress(
        &rtklib,
        &config,
        &rinex.obs,
        &base_obs,
        std::slice::from_ref(&rinex.nav),
        &solution,
        TOOL_TIMEOUT,
        &mut |epoch| {
            let epoch = epoch.map(|t| t.as_ns());
            report(ppk.at(epoch, started.elapsed().as_secs_f64()));
        },
    )
    .map_err(|e| fail(e.to_string()))?;
    if let Some(out) = copy_to {
        fs::copy(&solution, out).map_err(|e| fail(format!("cannot write the output file: {e}")))?;
    }
    let height_type = if geoid_n.is_some() {
        "orthometric"
    } else {
        "ellipsoid"
    };
    let geoid_line = geoid_n.map_or(String::new(), |n| {
        format!("geoid_n_source: {geoid_source}\ngeoid_n_m: {n:.3}\n")
    });
    let has = |p: &Path| has_snr(p).map_err(|e| fail(e.to_string()));
    // like `rnx2rtkp`: no mask when one side has no SNR
    let mask = match config.snr_mask_l1_dbhz {
        Some(m) if has(&rinex.obs)? && has(&base_obs)? => {
            let n = l1_snr_below(&rinex.obs, m).map_err(|e| fail(e.to_string()))?;
            format!(
                "snr_mask_l1_dbhz: {m:.1}\nrover_l1_obs: {}\nrover_l1_obs_masked: {}\nrover_l1_obs_masked_pct: {:.2}\n",
                n.total,
                n.below,
                pct(n.below, n.total)
            )
        }
        Some(_) => "snr_mask_l1_dbhz: off (no SNR in the base or rover RINEX)\n".to_owned(),
        None => "snr_mask_l1_dbhz: off\n".to_owned(),
    };
    let inputs = format!(
        "base_height_type: {height_type}\n{geoid_line}base_antenna_h_m: {:.3}\nbase_antenna_source: {ant_source}\n{mask}",
        ant_enu[2]
    );
    let epochs =
        read_pos(BufReader::new(open(&solution, "pos")?)).map_err(|e| fail(e.to_string()))?;
    Ok(Solved {
        sbg,
        epochs,
        inputs,
        traj,
        leap_s,
        config,
        orthometric: a.typed_h_m.zip(geoid_n).map(|(h, n)| (h, n, geoid_source)),
        antenna_source: ant_source,
        obs: [rinex.obs, base_obs],
        status_fresh: summary.status_fresh,
    })
}

/// PPK quality inside one survey line.
pub(crate) struct LineStats {
    /// Seconds since the start of the trajectory.
    pub(crate) start_s: f64,
    pub(crate) duration_s: f64,
    pub(crate) epochs: usize,
    pub(crate) fixed: usize,
    pub(crate) fix_pct: f64,
}

pub(crate) fn line_stats(epochs: &[rustation_gnss::PosEpoch], traj: &Trajectory) -> Vec<LineStats> {
    let (traj_t0, _) = traj.span();
    survey_lines(traj)
        .iter()
        .map(|l| {
            let s = summarize_window(epochs, l.t0, l.t1);
            LineStats {
                start_s: (l.t0.as_ns() - traj_t0.as_ns()) as f64 / NS_PER_S,
                duration_s: (l.t1.as_ns() - l.t0.as_ns()) as f64 / NS_PER_S,
                epochs: s.epochs,
                fixed: s.by_quality.get(&Quality::Fix).copied().unwrap_or(0),
                fix_pct: s.fix_pct,
            }
        })
        .collect()
}

/// Fix, float and single percent of all epochs.
pub(crate) fn flight_pct(epochs: &[rustation_gnss::PosEpoch]) -> [f64; 3] {
    let all = summarize(epochs);
    let of = |q| pct(all.by_quality.get(&q).copied().unwrap_or(0), all.epochs);
    [all.fix_pct, of(Quality::Float), of(Quality::Single)]
}

pub fn run(args: &[String]) -> Result<(), CliError> {
    let a = parse_args(args, "ppk", "pos")?;
    let start = Instant::now();
    let Solved {
        epochs,
        inputs,
        traj,
        ..
    } = solve(&a, Some(a.out), &mut |_| {})?;

    let traj = traj.map_err(fail)?;
    let lines = line_stats(&epochs, &traj);
    let [fix, float, single] = flight_pct(&epochs);
    let mut out = format!(
        "epochs: {}\n{inputs}fix_pct: {fix:.2}\nfloat_pct: {float:.2}\nsingle_pct: {single:.2}\nlines: {}\n",
        epochs.len(),
        lines.len()
    );
    let (mut in_lines, mut fixed_in_lines) = (0usize, 0usize);
    for (k, l) in lines.iter().enumerate() {
        in_lines += l.epochs;
        fixed_in_lines += l.fixed;
        out.push_str(&format!(
            "line {}: start_s {:.1} duration_s {:.1} epochs {} fix_pct {:.2}\n",
            k + 1,
            l.start_s,
            l.duration_s,
            l.epochs,
            l.fix_pct
        ));
    }
    out.push_str(&format!(
        "lines_fix_pct: {:.2}\nseconds: {:.1}\n",
        pct(fixed_in_lines, in_lines),
        start.elapsed().as_secs_f64()
    ));
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_runs_forward_then_backward() {
        const S: i64 = 1_000_000_000;
        let mut p = PpkPercent::new(Some((100 * S, 200 * S)));
        let mut last = 0;
        // silent: creeps, never back, never to the end of the stage
        for ms in (0..600_000).step_by(500) {
            let v = p.at(None, f64::from(ms) / 1000.0);
            assert!((last..stage::PPK_READ).contains(&v) || v == stage::RINEX);
            last = v;
        }
        assert_eq!(last, stage::PPK_READ - 1);
        // outside the observations: ignored
        assert_eq!(p.at(Some(5 * S), 600.0), last);
        assert_eq!(p.at(Some(900 * S), 600.0), last);
        let half = (stage::PPK_READ + stage::PPK) / 2;
        for t in (100..=200).chain((100..200).rev()) {
            let v = p.at(Some(t * S), 600.0);
            assert!((last..=stage::PPK).contains(&v), "{t}: {v} after {last}");
            last = v;
            if t == 200 {
                assert!((half - 1..=half).contains(&v));
            }
        }
        assert_eq!(last, stage::PPK);
        // without the observation span only the estimate is left
        assert!(PpkPercent::new(None).at(Some(150 * S), 1e9) < stage::PPK_READ);
    }

    #[test]
    fn progress_is_a_flag_of_sbet_only() {
        let parse = |cmd, out: &str, extra: &[&str]| {
            let args: Vec<String> = ["f", "-o", out, "--base-llh", "1,2,3"]
                .iter()
                .chain(extra)
                .map(|s| (*s).to_owned())
                .collect();
            parse_args(&args, cmd, &out[2..]).map(|a| a.progress)
        };
        assert!(matches!(parse("sbet", "o.sbet", &[]), Ok(false)));
        assert!(matches!(parse("sbet", "o.sbet", &["--progress"]), Ok(true)));
        assert!(matches!(
            parse("sbet", "o.sbet", &["--progress", "--progress"]),
            Err(CliError::Usage(m)) if m == "--progress given twice"
        ));
        assert!(parse("ppk", "o.pos", &["--progress"]).is_err());
    }

    #[test]
    fn base_name_is_checked_and_of_sbet_only() {
        let parse = |cmd, extra: &[&str]| {
            let args: Vec<String> = ["f", "-o", "o.sbet", "--base-llh", "1,2,3"]
                .iter()
                .chain(extra)
                .map(|s| (*s).to_owned())
                .collect();
            parse_args(&args, cmd, "sbet").map(|a| a.base_name.map(str::to_owned))
        };
        let long = "x".repeat(65);
        assert!(matches!(parse("sbet", &[]), Ok(None)));
        assert!(
            matches!(parse("sbet", &["--base-name", &long[1..]]), Ok(Some(n)) if n.len() == 64)
        );
        for bad in [
            &["--base-name", long.as_str()][..],
            &["--base-name", "a\nb"],
            &["--base-name", "a", "--base-name", "b"],
            &["--base-name"],
        ] {
            assert!(matches!(parse("sbet", bad), Err(CliError::Usage(_))));
        }
        assert!(parse("ppk", &["--base-name", "a"]).is_err());
    }

    #[test]
    fn a_base_far_from_the_flight_names_the_mistake() {
        let rad = |lat: f64, lon: f64| (lat.to_radians(), lon.to_radians());
        let flight = rad(-12.0, 34.0);
        let check = |lat, lon| match check_base(rad(lat, lon), flight) {
            Ok(()) => String::new(),
            Err(CliError::Failure(m)) => m,
            Err(CliError::Usage(_)) => panic!("usage error"),
        };
        assert_eq!(check(-12.0, 34.0), "");
        // about 99 km north, then 101 km
        assert_eq!(check(-11.11, 34.0), "");
        for (lat, lon, hint) in [
            (-11.08, 34.0, ""),
            (12.0, 34.0, "latitude sign (north/south) changed"),
            (-12.0, -34.0, "longitude sign (east/west) changed"),
            (12.0, -34.0, "both the latitude and longitude signs"),
            (34.0, -12.0, "latitude and longitude swapped"),
            (50.0, 100.0, ""),
        ] {
            let m = check(lat, lon);
            assert!(m.contains("more than 100 km"), "{lat} {lon}");
            assert_eq!(m.contains("it would be near"), !hint.is_empty(), "{m}");
            assert!(m.contains(hint), "{m}");
            // no number but the threshold
            assert!(
                !m.replace("100 km", "")
                    .contains(|c: char| c.is_ascii_digit())
            );
        }
    }
}
