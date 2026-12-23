//! Trajectory of the real sample flights. Skipped when `RUSTATION_DATA` is unset.
//! Prints counts and difference statistics only, never positions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;

use rustation_geo::tolerance::MAX_GAP_NS;
use rustation_geo::{Ned, Vec3, trajectory_from_sbg};
use rustation_parse::sbg::{FrameReader, Message, decode};
use rustation_testdata::data_file;
use rustation_time::{ClockModel, DeviceClock};

/// Largest median and 90th percentile of |position difference / dt (in NED) - mean EKF NED
/// velocity|, m/s. Measured 0.002 and 0.04 on both flights (see `docs/frames.md`); a wrong ECEF,
/// `R_ne`, height or time shift would give metres per second. RMS and max are printed only: the
/// EKF position steps at GNSS updates give a heavy tail (about 1% of pairs above 2 m/s).
const VELOCITY_MEDIAN_MPS: f64 = 0.01;
const VELOCITY_P90_MPS: f64 = 0.1;
/// Largest median |yaw - course over ground - 180 deg| at more than `MIN_SPEED_MPS`, degrees.
/// Measured: on both flights the EKF yaw is the course plus 180 deg (p10..p90 within about 10 deg
/// of it, crab angle), i.e. body x points backwards along the flight. This is the IMU mounting,
/// not a sign error (a yaw sign error would split the flight lines into two groups). Loose bound:
/// it catches a yaw sign or axis error.
const HEADING_MEDIAN_DEG: f64 = 20.0;
const MIN_SPEED_MPS: f64 = 5.0;

fn wrap_pi(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}

fn check(rel: &str, accepted: usize) {
    let Some(path) = data_file(rel) else {
        println!("skip {rel}: data not available");
        return;
    };
    let (tr, rep) = trajectory_from_sbg(BufReader::new(File::open(&path).unwrap())).unwrap();
    println!("{rel}: {rep:?}");
    assert_eq!(rep.accepted, accepted);
    assert_eq!(rep.clock.leap_seconds, 18);
    assert_eq!(rep.nav + rep.euler, 2 * rep.paired + rep.unpaired);

    // second read: EKF NED velocity by GPST, for the accepted samples
    let mut reader = FrameReader::new(BufReader::new(File::open(&path).unwrap()));
    let mut clock = DeviceClock::new();
    let (mut ties, mut vel) = (Vec::new(), Vec::new());
    while let Some(frame) = reader.next_frame().unwrap() {
        // Skip undecodable frames, as trajectory_from_sbg does.
        let Ok(msg) = decode(&frame) else { continue };
        match msg {
            Message::UtcTime(m) => {
                let us = clock.unwrap(m.time);
                if m.is_time_reference() {
                    ties.push(m.tie_point(us));
                }
            }
            Message::ImuShort(m) => {
                clock.unwrap(m.time);
            }
            Message::EventC(m) => {
                clock.unwrap(m.time);
            }
            Message::EkfEuler(m) => {
                clock.unwrap(m.time);
            }
            Message::EkfNav(m) => vel.push((clock.unwrap(m.time), m.velocity_ned_mps)),
            _ => {}
        }
    }
    let model = ClockModel::fit(&ties).unwrap();
    let vel: HashMap<i64, [f64; 3]> = vel
        .into_iter()
        .map(|(us, v)| (model.gps(us).as_ns(), v))
        .collect();

    let s = tr.samples();
    let (mut sq, mut max, mut n) = (0.0f64, 0.0f64, 0usize);
    let (mut all, mut mean) = (Vec::new(), [0.0f64; 3]);
    for w in s.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let dt_ns = b.t.as_ns() - a.t.as_ns();
        if dt_ns > MAX_GAP_NS {
            continue;
        }
        let mid = tr
            .pose(rustation_time::GpsTime::from_ns(a.t.as_ns() + dt_ns / 2))
            .unwrap();
        let dt = dt_ns as f64 * 1e-9;
        let d = b.position - a.position;
        let v = mid.r_ne.inverse() * Vec3::new(d.x() / dt, d.y() / dt, d.z() / dt);
        let (va, vb) = (vel[&a.t.as_ns()], vel[&b.t.as_ns()]);
        mean[0] += v.x() - (va[0] + vb[0]) / 2.0;
        mean[1] += v.y() - (va[1] + vb[1]) / 2.0;
        mean[2] += v.z() - (va[2] + vb[2]) / 2.0;
        let diff = Vec3::<Ned>::new(
            v.x() - (va[0] + vb[0]) / 2.0,
            v.y() - (va[1] + vb[1]) / 2.0,
            v.z() - (va[2] + vb[2]) / 2.0,
        )
        .norm();
        all.push(diff);
        sq += diff * diff;
        max = max.max(diff);
        n += 1;
    }
    assert!(n > accepted / 2);
    let rms = (sq / n as f64).sqrt();
    println!("{rel}: velocity pairs={n} rms={rms:.4} m/s max={max:.4} m/s");
    all.sort_by(f64::total_cmp);
    println!(
        "{rel}: velocity diff median={:.4} p90={:.4} p99={:.4} mean NED=({:.4}, {:.4}, {:.4}) m/s",
        all[n / 2],
        all[n * 9 / 10],
        all[n * 99 / 100],
        mean[0] / n as f64,
        mean[1] / n as f64,
        mean[2] / n as f64
    );
    assert!(all[n / 2] < VELOCITY_MEDIAN_MPS && all[n * 9 / 10] < VELOCITY_P90_MPS);

    let mut yaw_err: Vec<f64> = s
        .iter()
        .filter_map(|x| {
            let v = vel[&x.t.as_ns()];
            (v[0].hypot(v[1]) > MIN_SPEED_MPS).then(|| {
                let m = x.attitude.matrix();
                let yaw = m[(1, 0)].atan2(m[(0, 0)]);
                wrap_pi(yaw - v[1].atan2(v[0]) - std::f64::consts::PI)
                    .abs()
                    .to_degrees()
            })
        })
        .collect();
    yaw_err.sort_by(f64::total_cmp);
    let median = yaw_err[yaw_err.len() / 2];
    println!(
        "{rel}: fast samples={} median |yaw - course - 180|={median:.3} deg",
        yaw_err.len()
    );
    assert!(!yaw_err.is_empty() && median <= HEADING_MEDIAN_DEG);
}

#[test]
fn sample1() {
    check("sample1/YS-20261126-084418.sbg", 85213);
}

#[test]
fn sample2() {
    check("sample2/YS-20261219-023708.sbg", 99403);
}
