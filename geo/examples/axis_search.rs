//! Measures which lidar axis map (`R_nominal`) and which packet-time hypothesis (UTC or GPST) make
//! overlapping returns agree best. Prints a table of indices and spread numbers only.
//!
//! Usage: `axis_search <flight_dir> <calib_lidar_dir> [packet_stride] [radius_m]`
//!
//! Never prints positions, calibration values, or file names.
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

use rustation_geo::qc::spread_metric;
use rustation_geo::{AxisMap, Body, Georeferencer, LocalNed, Sensor, Vec3, trajectory_from_sbg};
use rustation_parse::calib::LidarCalibration;
use rustation_parse::hesai::{DEFAULT_MIN_RANGE_M, HesaiReader, LidarReturn};
use rustation_time::GpsTime;

const DEFAULT_STRIDE: usize = 1;
/// Aircraft distance from the flight's middle position, metres, within which packets are used.
const DEFAULT_RADIUS_M: f64 = 150.0;
/// Largest `.profile` read, bytes.
const MAX_PROFILE_BYTES: u64 = 2 << 20;
/// A candidate must point the sensor's -Y (middle of the stored half turn) at least this far down.
const MIN_DOWN: f64 = 0.5;

fn find_one(dir: &Path, ext: &str) -> Result<PathBuf, Box<dyn Error>> {
    let mut hits = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext));
    match (hits.next(), hits.next()) {
        (Some(p), None) => Ok(p),
        _ => Err(format!("expected exactly one *.{ext} file in the folder").into()),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let (Some(flight), Some(calib)) = (args.get(1), args.get(2)) else {
        return Err(
            "usage: axis_search <flight_dir> <calib_lidar_dir> [packet_stride] [radius_m]".into(),
        );
    };
    let stride: usize = args
        .get(3)
        .map_or(Ok(DEFAULT_STRIDE), |s| s.parse())?
        .max(1);
    let radius: f64 = args.get(4).map_or(Ok(DEFAULT_RADIUS_M), |s| s.parse())?;
    let (flight, calib) = (Path::new(flight), Path::new(calib));
    let start = Instant::now();

    let (traj, report) =
        trajectory_from_sbg(BufReader::new(File::open(find_one(flight, "sbg")?)?))?;
    let leap = report.clock.leap_seconds;
    let mut yaml = String::new();
    File::open(find_one(calib, "profile")?)?
        .take(MAX_PROFILE_BYTES)
        .read_to_string(&mut yaml)?;
    let lidar = LidarCalibration::from_yaml(&yaml)?;

    // Physical filter: the sensor looks down through its -Y side.
    let kept: Vec<usize> = (0..AxisMap::ALL.len())
        .filter(|&i| {
            let v = AxisMap::ALL[i].to_rot() * Vec3::<Sensor>::new(0.0, -1.0, 0.0);
            let down: Vec3<Body> = v;
            down.z() > MIN_DOWN
        })
        .collect();
    println!("leap seconds: {leap}; candidates kept: {kept:?}");
    for &i in &kept {
        let m = AxisMap::ALL[i].to_rot().matrix();
        let r = |k: usize| {
            [
                m[(k, 0)].round() as i32,
                m[(k, 1)].round() as i32,
                m[(k, 2)].round() as i32,
            ]
        };
        println!("  {i}: {:?} {:?} {:?}", r(0), r(1), r(2));
    }

    // Packets taken while the aircraft is within `radius` of the middle of the flight, every
    // `stride`-th of them: all passes over one area, so strips overlap. Done once per hypothesis
    // (A: packet time is UTC, so GPST = UTC + leap; B: it is already GPST).
    let (t0, t1) = traj.span();
    let mid = traj
        .pose(GpsTime::from_ns(t0.as_ns() + (t1.as_ns() - t0.as_ns()) / 2))
        .ok_or("no pose at the middle of the trajectory")?;
    let local = LocalNed::new(&mid);
    let mut reader = HesaiReader::new(BufReader::with_capacity(
        1 << 20,
        File::open(find_one(flight, "hesai")?)?,
    ))?;
    let angles = reader.angles().clone();
    let (mut a, mut b): (Vec<LidarReturn>, Vec<LidarReturn>) = (Vec::new(), Vec::new());
    let (mut n, mut near_a, mut near_b) = (0usize, 0usize, 0usize);
    while let Some(p) = reader.next_packet()? {
        n += 1;
        for (hyp_leap, near, out) in [(leap, &mut near_a, &mut a), (0, &mut near_b, &mut b)] {
            let Ok(t) = GpsTime::from_utc(&p.utc, hyp_leap) else {
                continue;
            };
            let Some(pose) = traj.pose(t) else { continue };
            if (pose.position - mid.position).norm() > radius {
                continue;
            }
            *near += 1;
            if (*near - 1).is_multiple_of(stride)
                && let Ok(r) = p.returns(&angles, hyp_leap, DEFAULT_MIN_RANGE_M)
            {
                out.extend(r);
            }
        }
    }
    println!(
        "packets read: {n}; near the centre: UTC {near_a} GPST {near_b}; stride {stride}; radius {radius} m; returns stored: UTC {} GPST {}",
        a.len(),
        b.len()
    );

    println!("cand  time  points   cells  median_m   p25_m   p75_m");
    for &i in &kept {
        let g = Georeferencer::new(&traj, &lidar, AxisMap::ALL[i])
            .ok_or("calibration lacks a channel")?;
        for (name, returns) in [("UTC", &a), ("GPST", &b)] {
            let pts: Vec<_> = returns
                .iter()
                .filter_map(|r| g.point(r))
                .map(|p| local.to_ned(p))
                .collect();
            match spread_metric(&pts) {
                Some(s) => println!(
                    "{i:>4}  {name:<4}  {:>7}  {:>6}  {:>8.3}  {:>6.3}  {:>6.3}",
                    s.points, s.cells, s.median_m, s.p25_m, s.p75_m
                ),
                None => println!("{i:>4}  {name:<4}  no cell with enough points"),
            }
        }
    }
    println!("runtime: {:.1} s", start.elapsed().as_secs_f64());
    Ok(())
}
