//! `convert`: LAS to LAZ and back keeps every byte; errors leave no output.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use rustation_lasio::{LasioError, Options, Point, Writer, convert};
use rustation_time::GpsTime;

/// More than one 200000-point batch and several 50000-point LAZ chunks.
const POINTS: u32 = 230_000;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustation-convert-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample(path: &Path, color: bool, points: u32) {
    let mut w = Writer::create(
        path,
        Options {
            color,
            offset_m: [500_000.0, 9_000_000.0, 0.0],
            wkt: "LOCAL_CS[\"synthetic\"]".into(),
            creation_date: (2026, 100),
        },
    )
    .unwrap();
    for i in 0..points {
        let k = f64::from(i);
        w.write(&Point {
            // off the 1 mm grid, so bounds recomputed from stored values would differ
            x: 500_000.0 + k * 0.001_37,
            y: 9_000_000.0 - k * 0.000_91,
            z: 10.0 + (k * 0.01).sin(),
            gps_time: GpsTime::from_ns(1_400_000_000_000_000_000 + i64::from(i) * 1_000_003),
            intensity: (i % 65_536) as u16,
            return_number: (i % 3) as u8 + 1,
            number_of_returns: 3,
            scan_angle_rad: (k * 0.001).sin(),
            point_source_id: (i % 7) as u16,
            rgb: color.then_some([(i % 251) as u16, 7, 65_535]),
        })
        .unwrap();
    }
    w.finish().unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

#[test]
fn round_trip_is_byte_identical() {
    for color in [false, true] {
        let dir = scratch(if color { "rt7" } else { "rt6" });
        let [a, b, c, d] = ["a.las", "b.laz", "c.las", "d.laz"].map(|n| dir.join(n));
        sample(&a, color, POINTS);
        let mut calls = Vec::new();
        let n = convert(&a, &b, false, &mut |done, total| {
            calls.push((done, total));
            true
        })
        .unwrap();
        assert_eq!(n, u64::from(POINTS));
        assert_eq!(calls.first(), Some(&(0, n)));
        assert_eq!(calls.last(), Some(&(n, n)));
        convert(&b, &c, false, &mut |_, _| true).unwrap();
        // header, VLRs and every point record
        assert!(fs::read(&a).unwrap() == fs::read(&c).unwrap());
        convert(&b, &d, false, &mut |_, _| true).unwrap();
        assert!(fs::read(&b).unwrap() == fs::read(&d).unwrap());
        // the LAZ written by convert equals the one written directly
        let direct = dir.join("direct.laz");
        sample(&direct, color, POINTS);
        assert!(fs::read(&b).unwrap() == fs::read(&direct).unwrap());
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn bad_input_leaves_no_output_and_no_temporary_file() {
    let dir = scratch("bad");
    for ext in ["las", "laz"] {
        let whole = dir.join(format!("whole.{ext}"));
        sample(&whole, true, 60_000);
        let bytes = fs::read(&whole).unwrap();
        fs::write(dir.join(format!("cut.{ext}")), &bytes[..bytes.len() / 2]).unwrap();
        fs::remove_file(&whole).unwrap();
    }
    fs::write(dir.join("junk.las"), [b'x'; 1000]).unwrap();
    let before = names(&dir);
    for input in ["cut.las", "cut.laz", "junk.las", "absent.las"] {
        for output in ["out.las", "out.laz"] {
            let e = convert(dir.join(input), dir.join(output), false, &mut |_, _| true);
            assert!(
                matches!(e, Err(LasioError::Backend { .. } | LasioError::Io { .. })),
                "{input}: {e:?}"
            );
            assert_eq!(names(&dir), before, "{input} {output}");
        }
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn content_that_would_be_lost_is_refused() {
    let dir = scratch("unsupported");
    let (a, out) = (dir.join("a.las"), dir.join("out.laz"));
    sample(&a, false, 10);
    let good = fs::read(&a).unwrap();
    // the user id of the first VLR, a second extended record, a stale legacy count
    for (at, value, reason) in [
        (375 + 2, &b"copc\0\0\0\0\0\0\0\0\0\0\0\0"[..], "COPC"),
        (243, &[2, 0, 0, 0][..], ""),
        (107, &[9, 0, 0, 0][..], ""),
    ] {
        let mut bytes = good.clone();
        bytes[at..at + value.len()].copy_from_slice(value);
        fs::write(&a, bytes).unwrap();
        let e = convert(&a, &out, false, &mut |_, _| true);
        assert!(
            matches!(e, Err(LasioError::Backend { reason: r, .. }) if r.contains(reason)),
            "{at}: {e:?}"
        );
        assert_eq!(names(&dir), ["a.las"]);
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn same_file_existing_output_and_cancel() {
    let dir = scratch("guard");
    let (a, out) = (dir.join("a.las"), dir.join("out.laz"));
    sample(&a, false, 10);
    let original = fs::read(&a).unwrap();
    for spelling in [a.clone(), dir.join(".").join("a.las")] {
        let e = convert(&a, spelling, true, &mut |_, _| true);
        assert!(matches!(e, Err(LasioError::Options(m)) if m.contains("same file")));
    }
    assert!(fs::read(&a).unwrap() == original);

    fs::write(&out, b"keep").unwrap();
    let e = convert(&a, &out, false, &mut |_, _| true);
    assert!(matches!(e, Err(LasioError::Options(m)) if m.contains("exists")));
    // a cancelled overwrite keeps the old file
    let e = convert(&a, &out, true, &mut |_, _| false);
    assert!(matches!(e, Err(LasioError::Cancelled)));
    assert_eq!(fs::read(&out).unwrap(), b"keep");
    assert_eq!(names(&dir), ["a.las", "out.laz"]);
    assert_eq!(convert(&a, &out, true, &mut |_, _| true).unwrap(), 10);
    assert_ne!(fs::read(&out).unwrap(), b"keep");
    assert_eq!(names(&dir), ["a.las", "out.laz"]);
    fs::remove_dir_all(&dir).unwrap();
}
