//! `read_cloud`: round trip through `Writer`, decimation, cancel, damaged files.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;

use rustation_lasio::{Cloud, LasioError, Options, Point, Writer, read_cloud};
use rustation_time::GpsTime;

const T0_NS: i64 = 1_481_683_046_000_000_000;

fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn point(i: u64, color: bool) -> Point {
    Point {
        x: 1000.0 + (i % 100) as f64,
        y: 2000.0 + (i / 100) as f64 * 0.5,
        z: (i % 7) as f64,
        gps_time: GpsTime::from_ns(T0_NS + i as i64 * 1_000_000),
        intensity: (i % 1000) as u16,
        return_number: (i % 3) as u8 + 1,
        number_of_returns: 3,
        scan_angle_rad: 0.0,
        point_source_id: (i % 4) as u16 + 10,
        rgb: color.then_some([i as u16, 2, 65_535]),
    }
}

fn write(name: &str, color: bool, n: u64) -> PathBuf {
    let path = tmp(name);
    let options = Options {
        color,
        offset_m: [1000.0, 2000.0, 0.0],
        wkt: "PROJCS[\"test\"]".to_string(),
        creation_date: (2026, 1),
    };
    let mut w = Writer::create(&path, options).unwrap();
    for i in 0..n {
        w.write(&point(i, color)).unwrap();
    }
    w.finish().unwrap();
    path
}

fn read(path: &PathBuf, max: usize) -> Result<Cloud, LasioError> {
    read_cloud(path, max, &mut |_, _| true)
}

fn check(cloud: &Cloud, color: bool, step: u64) {
    for (k, got) in cloud.points.iter().enumerate() {
        let i = k as u64 * step;
        let want = point(i, color);
        for (axis, v) in [want.x, want.y, want.z].into_iter().enumerate() {
            let back = cloud.origin[axis] + f64::from(got.pos[axis]);
            assert!((back - v).abs() < 1e-3, "point {i} axis {axis}");
        }
        assert_eq!(got.intensity, want.intensity);
        assert_eq!(got.return_number, want.return_number);
        assert_eq!(got.flight_line, want.point_source_id);
        assert_eq!(got.rgb, want.rgb.unwrap_or([0; 3]));
        assert!((f64::from(got.time_s) - i as f64 * 1e-3).abs() < 1e-4);
    }
}

#[test]
fn round_trip_both_formats() {
    for (name, color) in [
        ("r6.las", false),
        ("r6.laz", false),
        ("r7.las", true),
        ("r7.laz", true),
    ] {
        let cloud = read(&write(name, color, 500), 1000).unwrap();
        assert_eq!((cloud.total, cloud.points.len()), (500, 500), "{name}");
        assert_eq!(cloud.has_color, color);
        assert_eq!(cloud.time_origin, Some(GpsTime::from_ns(T0_NS)));
        assert!((cloud.min[0] - 1000.0).abs() < 2e-3 && (cloud.max[0] - 1099.0).abs() < 2e-3);
        check(&cloud, color, 1);
    }
}

#[test]
fn decimation_is_bounded_and_deterministic() {
    // More than one batch, so the step carries across batch boundaries.
    for name in ["big.las", "big.laz"] {
        let path = write(name, true, 450_001);
        for (max, step, kept) in [(150_000, 4, 112_501), (7, 64_286, 7), (1, 450_001, 1)] {
            let a = read(&path, max).unwrap();
            assert_eq!(a.points.len(), kept, "{name} {max}");
            assert!(a.points.len() <= max);
            check(&a, true, step);
            assert_eq!(a, read(&path, max).unwrap());
        }
    }
}

#[test]
fn progress_and_cancel() {
    let path = write("cancel.laz", false, 450_000);
    let mut seen = Vec::new();
    read_cloud(&path, 10, &mut |done, total| {
        seen.push((done, total));
        true
    })
    .unwrap();
    assert_eq!(seen.first(), Some(&(0, 450_000)));
    assert_eq!(seen.last(), Some(&(450_000, 450_000)));
    let mut calls = 0;
    let got = read_cloud(&path, 10, &mut |_, _| {
        calls += 1;
        calls < 2
    });
    assert!(matches!(got, Err(LasioError::Cancelled)));
    assert_eq!(calls, 2);
}

#[test]
fn empty_cloud_and_bad_arguments() {
    for name in ["none.las", "none.laz"] {
        let cloud = read(&write(name, false, 0), 10).unwrap();
        assert!(cloud.points.is_empty() && cloud.total == 0 && cloud.time_origin.is_none());
    }
    assert!(matches!(
        read(&write("zero_max.las", false, 1), 0),
        Err(LasioError::Options(_))
    ));
    assert!(matches!(
        read(&tmp("missing.las"), 10),
        Err(LasioError::Io { .. })
    ));
    let empty = tmp("empty.las");
    fs::write(&empty, []).unwrap();
    assert!(read(&empty, 10).is_err());
}

#[test]
fn truncated_files_are_errors() {
    for name in ["cut.las", "cut.laz"] {
        let path = write(name, true, 5000);
        let bytes = fs::read(&path).unwrap();
        for keep in [10, 200, 400, bytes.len() / 2, bytes.len() - 40] {
            // The end of a LAZ file is the chunk table; a short cut there may be harmless.
            fs::write(&path, &bytes[..keep]).unwrap();
            let got = read(&path, 100);
            if name == "cut.las" || keep <= bytes.len() / 2 {
                assert!(got.is_err(), "{name} cut to {keep}");
            }
        }
    }
}

#[test]
fn non_finite_bounds_are_an_error() {
    let path = write("nan.las", false, 10);
    let mut bytes = fs::read(&path).unwrap();
    // Max X of the LAS header.
    bytes[179..187].copy_from_slice(&f64::NAN.to_le_bytes());
    fs::write(&path, bytes).unwrap();
    assert!(matches!(read(&path, 10), Err(LasioError::Backend { .. })));
}

#[test]
fn huge_extended_record_length_is_an_error() {
    let path = write("evlr.las", false, 1);
    let mut bytes = fs::read(&path).unwrap();
    let start = bytes.len() as u64;
    bytes[235..243].copy_from_slice(&start.to_le_bytes());
    bytes[243..247].copy_from_slice(&1u32.to_le_bytes());
    let mut record = [0u8; 60];
    record[20..28].copy_from_slice(&(1u64 << 60).to_le_bytes());
    bytes.extend_from_slice(&record);
    fs::write(&path, bytes).unwrap();
    assert!(matches!(read(&path, 10), Err(LasioError::Backend { .. })));
}

/// Any single damaged byte run gives `Ok` or `Err`, never a panic or an abort.
#[test]
fn damaged_bytes_never_panic() {
    for name in ["fuzz.las", "fuzz.laz"] {
        let path = write(name, true, 300);
        let good = fs::read(&path).unwrap();
        for at in (0..good.len()).step_by(if name.ends_with("las") { 23 } else { 11 }) {
            for fill in [0x00, 0xFF] {
                let mut bytes = good.clone();
                let end = (at + 4).min(bytes.len());
                bytes[at..end].fill(fill);
                fs::write(&path, bytes).unwrap();
                if let Ok(cloud) = read(&path, 50) {
                    assert!(cloud.points.len() <= 50);
                }
            }
        }
    }
}
