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
fn header_bounds_are_not_trusted() {
    for bound in [0.0, f64::NAN] {
        let path = write("bounds.las", false, 500);
        let mut bytes = fs::read(&path).unwrap();
        // Max and min of X, Y and Z: six f64 from byte 179.
        for field in bytes[179..227].chunks_mut(8) {
            field.copy_from_slice(&f64::to_le_bytes(bound));
        }
        fs::write(&path, bytes).unwrap();
        let cloud = read(&path, 1000).unwrap();
        assert_eq!(cloud.origin, [1000.0, 2000.0, 0.0]);
        check(&cloud, false, 1);
        for (got, want) in cloud.min.iter().zip([1000.0, 2000.0, 0.0]) {
            assert!((got - want).abs() < 1e-3);
        }
        for (got, want) in cloud.max.iter().zip([1099.0, 2002.0, 6.0]) {
            assert!((got - want).abs() < 1e-3);
        }
    }
}

fn patch(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
}

fn rejected(name: &str, bytes: &[u8], reason: &str) {
    let path = tmp(name);
    fs::write(&path, bytes).unwrap();
    match read(&path, 10) {
        Err(LasioError::Backend { reason: got, .. }) => assert_eq!(got, reason, "{name}"),
        other => panic!("{name}: {other:?}"),
    }
}

/// Appends a 60-byte extended record header declaring `record` bytes after `gap` bytes.
fn with_evlr(good: &[u8], gap: usize, record: u64, data: usize) -> Vec<u8> {
    let mut bytes = good.to_vec();
    bytes.resize(bytes.len() + gap, 0);
    let start = bytes.len() as u64;
    patch(&mut bytes, 235, &start.to_le_bytes());
    patch(&mut bytes, 243, &1u32.to_le_bytes());
    let mut head = [0u8; 60];
    patch(&mut head, 20, &record.to_le_bytes());
    bytes.extend_from_slice(&head);
    bytes.resize(bytes.len() + data, 0);
    bytes
}

#[test]
fn lying_header_fields_are_rejected_before_las_reads_them() {
    let good = fs::read(write("lies.las", false, 3)).unwrap();
    let lie = |at: usize, value: &[u8]| {
        let mut bytes = good.clone();
        patch(&mut bytes, at, value);
        bytes
    };
    let header = "invalid header size or offset to point data";
    let records = "records overlap the point data";
    rejected("magic.las", &lie(0, b"XXXX"), "not a LAS 1.x file");
    rejected("major.las", &lie(24, &[2]), "not a LAS 1.x file");
    rejected("short.las", &good[..200], "file shorter than a LAS header");
    rejected("headersize.las", &lie(94, &100u16.to_le_bytes()), header);
    rejected("offset.las", &lie(96, &u32::MAX.to_le_bytes()), header);
    // Inside the file but above the cap.
    let mut big = lie(96, &(17u32 << 20).to_le_bytes());
    big.resize(18 << 20, 0);
    rejected("offsetcap.las", &big, header);
    rejected("vlrcount.las", &lie(100, &u32::MAX.to_le_bytes()), records);
    // The data length of the only VLR, 20 bytes into it (header size 375).
    rejected(
        "vlrlength.las",
        &lie(375 + 20, &u16::MAX.to_le_bytes()),
        records,
    );

    let evlr = "extended record too long";
    rejected("evlrhuge.las", &with_evlr(&good, 0, 1 << 60, 0), evlr);
    rejected("evlrpast.las", &with_evlr(&good, 0, 101, 100), evlr);
    rejected(
        "evlrcap.las",
        &with_evlr(&good, 0, 65 << 20, 65 << 20),
        evlr,
    );
    let mut outside = with_evlr(&good, 0, 0, 0);
    patch(&mut outside, 235, &u64::MAX.to_le_bytes());
    rejected(
        "evlrstart.las",
        &outside,
        "extended record outside the file",
    );
    let follow = "extended record does not follow the points";
    rejected("evlrgap.las", &with_evlr(&good, 17 << 20, 0, 0), follow);
    let mut count = with_evlr(&good, 0, 0, 0);
    patch(&mut count, 247, &u64::MAX.to_le_bytes());
    rejected("evlrcount.las", &count, follow);
}

#[test]
fn valid_records_and_older_versions_still_open() {
    let good = fs::read(write("valid.las", false, 3)).unwrap();
    let path = tmp("valid_evlr.las");
    for gap in [0, 1000] {
        fs::write(&path, with_evlr(&good, gap, 100, 100)).unwrap();
        assert_eq!(read(&path, 10).unwrap().points.len(), 3, "gap {gap}");
    }
    // A LAS 1.2 file (227-byte header) from another program, with a 60 kB VLR.
    let path = tmp("old.las");
    let mut builder = las::Builder::from((1, 2));
    builder.vlrs.push(las::Vlr {
        user_id: "other".to_string(),
        record_id: 1,
        description: String::new(),
        data: vec![7; 60_000],
    });
    let mut writer = las::Writer::from_path(&path, builder.into_header().unwrap()).unwrap();
    writer
        .write_point(las::Point {
            x: 5.0,
            ..Default::default()
        })
        .unwrap();
    writer.close().unwrap();
    let cloud = read(&path, 10).unwrap();
    assert_eq!((cloud.points.len(), cloud.origin), (1, [5.0, 0.0, 0.0]));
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
