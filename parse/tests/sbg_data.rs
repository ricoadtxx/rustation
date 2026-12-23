//! Invariants on the real sample flights. Skipped when `RUSTATION_DATA` is unset.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::File;
use std::io::BufReader;

use rustation_parse::sbg::*;
use rustation_testdata::data_file;

fn check(rel: &str) {
    let Some(path) = data_file(rel) else {
        println!("skip {rel}: data not available");
        return;
    };
    let size = std::fs::metadata(&path).unwrap().len();
    let mut reader = FrameReader::new(BufReader::new(File::open(&path).unwrap()));
    let mut imu: Vec<ImuShort> = Vec::new();
    let mut counts = [0u64; 5];
    let mut lat_ok = true;
    while let Some(frame) = reader.next_frame().unwrap() {
        assert_eq!(frame.class, 0, "non-zero class at offset {}", frame.offset);
        match decode(&frame).unwrap() {
            Message::UtcTime(_) => counts[0] += 1,
            Message::EkfNav(m) => {
                counts[1] += 1;
                // radians, not degrees; value itself is never printed
                lat_ok &= m.latitude_rad.abs() <= std::f64::consts::FRAC_PI_2;
            }
            Message::EkfEuler(_) => counts[2] += 1,
            Message::EventC(_) => counts[3] += 1,
            Message::ImuShort(m) => {
                counts[4] += 1;
                imu.push(m);
            }
            _ => {}
        }
    }
    let st = reader.stats();
    println!(
        "{rel}: frames={} bytes={size} utc={} nav={} euler={} event_c={} imu={}",
        st.valid_frames, counts[0], counts[1], counts[2], counts[3], counts[4]
    );
    assert_eq!(st.skipped_bytes, 0);
    assert_eq!(st.crc_failures, 0);
    assert_eq!(st.etx_failures, 0);
    assert_eq!(st.valid_bytes, size);

    assert!(counts.iter().all(|&c| c > 0), "every typed message present");
    assert!(lat_ok, "EKF_NAV latitude outside +-pi/2");
    let mut steps: Vec<u32> = imu
        .windows(2)
        .map(|w| w[1].time.0.wrapping_sub(w[0].time.0))
        .collect();
    steps.sort_unstable();
    assert_eq!(steps[steps.len() / 2], 5000, "median IMU step in us");

    // Quietest 1 s (200 samples, stride 100): |mean accel| must be about 1 g.
    let mut best: Option<(f64, f64)> = None; // (variance, |mean|)
    for w in imu.windows(200).step_by(100) {
        let n = w.len() as f64;
        let mean: [f64; 3] =
            std::array::from_fn(|i| w.iter().map(|s| s.accel_mps2[i]).sum::<f64>() / n);
        let var: f64 = (0..3)
            .map(|i| {
                w.iter()
                    .map(|s| (s.accel_mps2[i] - mean[i]).powi(2))
                    .sum::<f64>()
                    / n
            })
            .sum();
        let mag = mean.iter().map(|v| v * v).sum::<f64>().sqrt();
        if best.is_none_or(|(v, _)| var < v) {
            best = Some((var, mag));
        }
    }
    let (_, mag) = best.expect("at least 200 IMU samples");
    println!("{rel}: quietest-window |accel| = {mag:.4} m/s2");
    assert!((9.5..=10.1).contains(&mag), "|accel| = {mag}");
}

#[test]
fn sample1() {
    check("sample1/YS-20261126-084418.sbg");
}

#[test]
fn sample6() {
    check("sample6/YS-20261219-023708.sbg");
}
