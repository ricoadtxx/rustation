//! Axis map and packet-time check on the real sample flights. Skipped when `RUSTATION_DATA` is
//! unset. Prints spread statistics only, never positions or calibration.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::File;
use std::io::BufReader;

use rustation_geo::qc::spread_metric;
use rustation_geo::{
    AxisMap, Body, Georeferencer, LocalNed, QUBE640_AXIS_MAP, Sensor, Vec3, trajectory_from_sbg,
};
use rustation_parse::calib::LidarCalibration;
use rustation_parse::hesai::{DEFAULT_MIN_RANGE_M, HesaiReader};
use rustation_testdata::data_file_with_ext;
use rustation_time::GpsTime;

/// Every `STRIDE`-th packet near the flight's middle is used: enough points for the metric, shorter run.
const STRIDE: usize = 4;
/// Aircraft distance from the flight's middle position, metres, within which packets are used.
const RADIUS_M: f64 = 150.0;
/// The expected axis map must have a median spread below this fraction of the runner-up's.
/// Measured ratios are 0.04 (sample1) and 0.10 (sample6), see `docs/research/georef-axis.md`.
const AXIS_MARGIN_RATIO: f64 = 0.3;
/// Same physical filter as `examples/axis_search.rs`: sensor -Y points at least this far down.
const MIN_DOWN: f64 = 0.5;

/// Median spread (m) of (axis index, packet time is UTC) for one flight.
fn medians(dir: &str) -> Option<Vec<(usize, bool, f64)>> {
    let sbg = data_file_with_ext(dir, "sbg")?;
    let hesai = data_file_with_ext(dir, "hesai")?;
    let profile = data_file_with_ext("calibration/LiDAR", "profile")?;
    let (traj, report) = trajectory_from_sbg(BufReader::new(File::open(sbg).unwrap())).unwrap();
    let leap = report.clock.leap_seconds;
    let lidar = LidarCalibration::from_yaml(&std::fs::read_to_string(profile).unwrap()).unwrap();

    let mut reader = HesaiReader::new(BufReader::new(File::open(hesai).unwrap())).unwrap();
    let angles = reader.angles().clone();
    let (t0, t1) = traj.span();
    let mid = traj
        .pose(GpsTime::from_ns(t0.as_ns() + (t1.as_ns() - t0.as_ns()) / 2))
        .unwrap();
    let local = LocalNed::new(&mid);
    // Packets while the aircraft is near the middle of the flight, as in `examples/axis_search.rs`.
    let (mut utc, mut gpst) = (Vec::new(), Vec::new());
    let (mut near_utc, mut near_gpst) = (0usize, 0usize);
    while let Some(p) = reader.next_packet().unwrap() {
        for (hyp_leap, near, out) in [
            (leap, &mut near_utc, &mut utc),
            (0, &mut near_gpst, &mut gpst),
        ] {
            let Ok(t) = GpsTime::from_utc(&p.utc, hyp_leap) else {
                continue;
            };
            let Some(pose) = traj.pose(t) else { continue };
            if (pose.position - mid.position).norm() > RADIUS_M {
                continue;
            }
            *near += 1;
            if (*near - 1).is_multiple_of(STRIDE) {
                out.extend(p.returns(&angles, hyp_leap, DEFAULT_MIN_RANGE_M).unwrap());
            }
        }
    }

    let mut out = Vec::new();
    for i in 0..AxisMap::ALL.len() {
        let down: Vec3<Body> = AxisMap::ALL[i].to_rot() * Vec3::<Sensor>::new(0.0, -1.0, 0.0);
        if down.z() <= MIN_DOWN {
            continue;
        }
        let g = Georeferencer::new(&traj, &lidar, AxisMap::ALL[i]).unwrap();
        for (is_utc, returns) in [(true, &utc), (false, &gpst)] {
            let pts: Vec<_> = returns
                .iter()
                .filter_map(|r| g.point(r))
                .map(|p| local.to_ned(p))
                .collect();
            let s = spread_metric(&pts).unwrap();
            println!(
                "{dir}: axis {i} {} points={} cells={} median={:.3} m p25={:.3} p75={:.3}",
                if is_utc { "UTC " } else { "GPST" },
                s.points,
                s.cells,
                s.median_m,
                s.p25_m,
                s.p75_m
            );
            out.push((i, is_utc, s.median_m));
        }
    }
    Some(out)
}

fn check(dir: &str) {
    let Some(all) = medians(dir) else {
        println!("skip {dir}: data not available");
        return;
    };
    let expected = AxisMap::ALL
        .iter()
        .position(|m| *m == QUBE640_AXIS_MAP)
        .unwrap();
    let ours = all
        .iter()
        .find(|(i, utc, _)| *i == expected && *utc)
        .expect("QUBE640_AXIS_MAP passes the physical filter")
        .2;
    let runner_up = all
        .iter()
        .filter(|(i, utc, _)| !(*i == expected && *utc))
        .map(|x| x.2)
        .fold(f64::INFINITY, f64::min);
    println!(
        "{dir}: expected {ours:.3} m, runner-up {runner_up:.3} m, ratio {:.3}",
        ours / runner_up
    );
    assert!(ours < AXIS_MARGIN_RATIO * runner_up);
}

#[test]
fn sample1_axis_map_and_utc_win() {
    check("sample1");
}

#[test]
fn sample6_axis_map_and_utc_win() {
    check("sample6");
}
