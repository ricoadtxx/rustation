//! Device clock to GPST on the real sample flights. Skipped when `RUSTATION_DATA` is unset.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::File;
use std::io::BufReader;

use rustation_parse::sbg::*;
use rustation_testdata::data_file;
use rustation_time::tolerance::CLOCK_TIE_RESIDUAL_NS;
use rustation_time::{ClockModel, DeviceClock, TiePoint};

const WEEK_NS: i64 = 604_800 * 1_000_000_000;
const MARGIN_NS: i64 = 2_000_000_000;

fn check(rel: &str) {
    let Some(path) = data_file(rel) else {
        println!("skip {rel}: data not available");
        return;
    };
    let mut reader = FrameReader::new(BufReader::new(File::open(&path).unwrap()));
    let mut clock = DeviceClock::new();
    let mut ties: Vec<TiePoint> = Vec::new();
    let mut imu: Vec<u64> = Vec::new();
    while let Some(frame) = reader.next_frame().unwrap() {
        match decode(&frame).unwrap() {
            Message::UtcTime(m) => {
                let us = clock.unwrap(m.time);
                if m.is_time_reference() {
                    ties.push(m.tie_point(us));
                }
            }
            Message::ImuShort(m) => imu.push(clock.unwrap(m.time)),
            Message::EkfNav(m) => {
                clock.unwrap(m.time);
            }
            Message::EkfEuler(m) => {
                clock.unwrap(m.time);
            }
            Message::EventC(m) => {
                clock.unwrap(m.time);
            }
            _ => {}
        }
    }
    let model = ClockModel::fit(&ties).unwrap();
    let r = model.report();
    let (week, _) = model.gps(ties[0].device_us).week_sow();
    println!(
        "{rel}: tie_points={} used={} outliers={} max_abs_residual_ns={} leap={} week={week}",
        r.tie_points, r.used, r.outliers, r.max_abs_residual_ns, r.leap_seconds
    );
    assert_eq!(r.leap_seconds, 18);
    assert!(r.outliers * 100 < r.tie_points);
    assert!(r.max_abs_residual_ns <= CLOCK_TIE_RESIDUAL_NS);

    // every tie reproduces its own TOW within tolerance, except the counted outliers
    let off = ties
        .iter()
        .filter(|t| {
            let tow_ns = i64::from(t.gps_tow_ms) * 1_000_000;
            let d = (model.gps(t.device_us).as_ns() - tow_ns).rem_euclid(WEEK_NS);
            d.min(WEEK_NS - d) > CLOCK_TIE_RESIDUAL_NS
        })
        .count();
    assert_eq!(off, r.outliers);

    let first = model.gps(ties[0].device_us).as_ns();
    let last = model.gps(ties[ties.len() - 1].device_us).as_ns();
    let imu_first = model.gps(imu[0]).as_ns();
    let imu_last = model.gps(imu[imu.len() - 1]).as_ns();
    assert!(imu_first >= first - MARGIN_NS && imu_first <= last + MARGIN_NS);
    assert!(imu_last >= first - MARGIN_NS && imu_last <= last + MARGIN_NS);

    let mut steps: Vec<i64> = imu
        .windows(2)
        .map(|w| model.gps(w[1]).as_ns() - model.gps(w[0]).as_ns())
        .collect();
    steps.sort_unstable();
    assert_eq!(steps[steps.len() / 2], 5_000_000, "median IMU step in ns");
}

#[test]
fn sample1() {
    check("sample1/YS-20261126-084418.sbg");
}

#[test]
fn sample6() {
    check("sample6/YS-20261219-023708.sbg");
}
