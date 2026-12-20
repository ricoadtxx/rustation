//! Invariants on the real calibration files. Skipped when `RUSTATION_DATA` is unset.
//! File names and values are never printed (both hold per-unit data); only counts and booleans.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rustation_parse::calib::{CameraCalibration, LidarCalibration, LidarSet, Mounting, Overrides};
use rustation_testdata::data_file_with_ext;

/// Single float tolerance of this file.
const TOL: f64 = 1e-12;

fn read(dir: &str, ext: &str) -> Option<String> {
    let path = data_file_with_ext(dir, ext)?;
    Some(std::fs::read_to_string(path).expect("calibration file readable as UTF-8"))
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= TOL)
}

fn same(a: &Mounting, b: &Mounting) -> bool {
    close3(a.boresight_rad, b.boresight_rad) && close3(a.lever_arm_m, b.lever_arm_m)
}

fn plausible(m: &Mounting) -> bool {
    let all = m.boresight_rad.iter().chain(&m.lever_arm_m);
    all.clone().all(|v| v.is_finite())
        && m.boresight_rad
            .iter()
            .all(|v| v.abs() < 1.0_f64.to_radians())
        && m.lever_arm_m.iter().all(|v| v.abs() < 1.0)
}

#[test]
fn profile() {
    let Some(src) = read("calibration/LiDAR", "profile") else {
        println!("skip profile: data not available");
        return;
    };
    let c = LidarCalibration::from_yaml(&src).unwrap();
    assert!(
        c.selected == LidarSet::PerBeam,
        "selected set is not per-beam"
    );
    assert!(plausible(&c.global), "global mounting out of range");
    let ok = c.per_beam.iter().filter(|m| plausible(m)).count();
    println!("profile: beams={} plausible={ok}", c.per_beam.len());
    assert_eq!(ok, 32, "per-beam mounting out of range");
    assert!(
        (1..=32).all(|ch| c.mounting_for_channel(ch).is_some()),
        "channels 1..=32 mapped"
    );

    // override on the real calibration changes only the written keys
    let mut o = c.clone();
    Overrides::from_yaml(
        "lidar:\n  calibration:\n    mounting-parameters:\n      lever-arms: [0.25, -0.5, 0.75]\n    \
         mounting-parameters-per-beam:\n      5:\n        boresights: [0.0, 0.1, 0.0]\n",
    )
    .unwrap()
    .apply_lidar(&mut o)
    .unwrap();
    assert!(close3(o.global.lever_arm_m, [0.25, -0.5, 0.75]));
    assert!(close3(o.global.boresight_rad, c.global.boresight_rad));
    assert!(close3(
        o.per_beam[5].boresight_rad,
        [0.0, 0.1_f64.to_radians(), 0.0]
    ));
    assert!(close3(o.per_beam[5].lever_arm_m, c.per_beam[5].lever_arm_m));
    let untouched = (0..32)
        .filter(|k| *k != 5)
        .filter(|k| same(&o.per_beam[*k], &c.per_beam[*k]))
        .count();
    assert_eq!(untouched, 31);
}

#[test]
fn camera() {
    let Some(src) = read("calibration/Camera", "camera") else {
        println!("skip camera: data not available");
        return;
    };
    let cams = CameraCalibration::from_yaml(&src).unwrap();
    assert_eq!(cams.len(), 1);
    let c = &cams[0];
    assert!((c.width, c.height) == (3280, 2464), "unexpected image size");
    let i = c.intrinsics;
    let finite = [
        i.f,
        i.px,
        i.py,
        i.s,
        i.a,
        i.k1,
        i.k2,
        i.k3,
        i.t1,
        i.t2,
        c.time_offset,
    ]
    .iter()
    .chain(&c.mounting.boresight_rad)
    .chain(&c.mounting.lever_arm_m)
    .all(|v| v.is_finite());
    println!("camera: count={} finite={finite}", cams.len());
    assert!(finite, "non-finite camera value");

    let mut o = cams.clone();
    Overrides::from_yaml("camera:\n  cameras:\n    0:\n      time-offset: 1.5\n")
        .unwrap()
        .apply_cameras(&mut o)
        .unwrap();
    assert!((o[0].time_offset - 1.5).abs() <= TOL);
    assert!(close3(o[0].mounting.lever_arm_m, c.mounting.lever_arm_m));
    assert!((o[0].intrinsics.f - i.f).abs() <= TOL);
    assert!(
        (o[0].width, o[0].height) == (c.width, c.height),
        "image size changed"
    );
}
