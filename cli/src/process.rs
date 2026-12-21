//! `rustation process`: flight folder to a georeferenced LAS/LAZ in UTM. Only wires the core crates
//! together (parse, geo, lasio); the math lives there.
//!
//! Sensitive data: the summary holds counts and the EPSG code only. Positions, bounding boxes,
//! calibration values and file names are never printed.

use std::io::{BufReader, Write};
use std::path::Path;
use std::time::Instant;

use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_geo::{Georeferencer, QUBE640_AXIS_MAP, Utm, trajectory_from_sbg};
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

struct Args<'a> {
    flight: &'a Path,
    out: &'a Path,
    calib: Option<&'a Path>,
    overrides: Option<&'a Path>,
    zone: Option<Utm>,
    scan_angle_rad: Option<f64>,
    from_s: Option<f64>,
    to_s: Option<f64>,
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
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if !a.starts_with('-') {
            if flight.replace(Path::new(a)).is_some() {
                return Err(usage("process takes one flight folder"));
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

    let (traj, report) = trajectory_from_sbg(BufReader::new(open(&sbg, "sbg")?))
        .map_err(|e| fail(format!("sbg: {e}")))?;
    let leap = report.clock.leap_seconds;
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

    let mut reader = HesaiReader::new(BufReader::with_capacity(1 << 20, open(&hesai, "hesai")?))
        .map_err(|e| fail(format!("hesai: {e}")))?;
    let angles = reader.angles().clone();
    let mut writer: Option<Writer> = None;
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
            let u = utm.forward(&ecef_to_geodetic(&ecef));
            // Created at the first point: its return lies inside the trajectory, so its packet
            // carries a real date (not a pre-lock virtual one); the system clock is never used.
            let w = match &mut writer {
                Some(w) => w,
                None => writer.insert(
                    Writer::create(
                        a.out,
                        Options {
                            color: false,
                            offset_m,
                            wkt: wkt.clone(),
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
                point_source_id: 0,
                rgb: None,
            })
            .map_err(|e| fail(e.to_string()))?;
            n.points_written += 1;
        }
    }
    let written = writer
        .ok_or_else(|| fail("no return lies inside the trajectory and the time window"))?
        .finish()
        .map_err(|e| fail(e.to_string()))?;
    if written.points != n.points_written {
        return Err(fail("point count differs from the writer's count"));
    }

    let out = format!(
        "packets: {}\npackets_bad_utc: {}\nreturns: {}\noutside_window: {}\nscan_angle_dropped: {}\noutside_trajectory: {}\npoints_written: {}\ncrs: EPSG:{}\nseconds: {:.1}\n",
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
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}
