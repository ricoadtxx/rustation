//! `merge`: several results into one file; errors leave no output.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use proptest::prelude::*;
use rustation_lasio::{LasioError, Options, Point, Writer, convert, merge, read_cloud};
use rustation_time::GpsTime;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustation-merge-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn options(offset_m: [f64; 3]) -> Options {
    Options {
        color: false,
        offset_m,
        wkt: "LOCAL_CS[\"synthetic\"]".into(),
        creation_date: (2026, 100),
    }
}

fn point(x: f64, id: u16, i: u32) -> Point {
    Point {
        x,
        y: 9_000_000.0 - f64::from(i) * 0.002,
        z: 10.0 + f64::from(i % 100) * 0.01,
        gps_time: GpsTime::from_ns(1_400_000_000_000_000_000 + i64::from(i) * 1_000_003),
        intensity: (i % 65_536) as u16,
        return_number: (i % 2) as u8 + 1,
        number_of_returns: 2,
        scan_angle_rad: 0.1,
        point_source_id: id,
        rgb: None,
    }
}

/// `n` points with ids cycling through `ids`, x from `x0` in 1 mm steps.
fn sample(path: &Path, o: Options, x0: f64, ids: &[u16], n: u32) {
    let color = o.color;
    let mut w = Writer::create(path, o).unwrap();
    for i in 0..n {
        let id = ids[i as usize % ids.len()];
        let mut p = point(x0 + f64::from(i) * 0.001, id, i);
        p.rgb = color.then_some([1, 2, 3]);
        w.write(&p).unwrap();
    }
    w.finish().unwrap();
}

fn read(path: &Path) -> (las::Header, Vec<las::Point>) {
    let mut r = las::Reader::from_path(path).unwrap();
    let points = r.read_all().unwrap();
    let points = points.points().map(Result::unwrap).collect();
    (r.header().clone(), points)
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
fn merged_points_header_and_line_numbers() {
    let dir = scratch("points");
    let [a, b, c] = ["a.las", "b.laz", "c.las"].map(|n| dir.join(n));
    // more than one batch; another offset for b; c has only id 0
    sample(
        &a,
        options([500_000.0, 9_000_000.0, 0.0]),
        500_100.0,
        &[0, 1, 3],
        230_000,
    );
    sample(
        &b,
        options([499_000.0, 9_001_000.0, 5.0]),
        499_900.0,
        &[2, 0, 1],
        60_001,
    );
    sample(
        &c,
        options([500_000.0, 9_000_000.0, 0.0]),
        501_000.0,
        &[0],
        7,
    );
    let (las_out, laz_out) = (dir.join("m.las"), dir.join("m.laz"));
    let mut calls = Vec::new();
    let merged = merge(&[&a, &b, &c], &las_out, false, &mut |d, t| {
        calls.push((d, t));
        true
    })
    .unwrap();
    let total = 230_000 + 60_001 + 7;
    assert_eq!(merged.points, total);
    assert_eq!(merged.id_shifts, [0, 3, 5]);
    assert_eq!(calls.first(), Some(&(0, total)));
    assert_eq!(calls.last(), Some(&(total, total)));
    assert!(calls.windows(2).all(|w| w[0].0 <= w[1].0));

    let (header, got) = read(&las_out);
    assert_eq!(header.transforms().x.offset.to_bits(), 500_000f64.to_bits());
    let mut want = Vec::new();
    for (path, shift) in [(&a, 0), (&b, 3), (&c, 5)] {
        want.extend(read(path).1.into_iter().map(|mut p| {
            if p.point_source_id != 0 {
                p.point_source_id += shift;
            }
            p
        }));
    }
    // offsets differ by whole millimetres: coordinates are exact up to f64 decoding
    for (g, w) in got.iter().zip(&mut want) {
        for (g, w) in [(g.x, w.x), (g.y, w.y), (g.z, w.z)] {
            assert!((g - w).abs() < 1e-7, "{g} {w}");
        }
        (w.x, w.y, w.z) = (g.x, g.y, g.z);
    }
    assert!(got == want);
    assert_eq!(header.number_of_points(), total);
    for r in 1..=2 {
        let n = want.iter().filter(|p| p.return_number == r).count() as u64;
        assert_eq!(header.number_of_points_by_return(r), Some(n));
    }
    let bounds = header.bounds();
    let min = got.iter().map(|p| p.x).fold(f64::MAX, f64::min);
    let max = got.iter().map(|p| p.x).fold(f64::MIN, f64::max);
    assert!((bounds.min.x - min).abs() < 1e-7 && (bounds.max.x - max).abs() < 1e-7);
    let bytes = fs::read(&las_out).unwrap();
    assert_eq!(bytes[107..131], [0; 24], "legacy counts");
    let cloud = read_cloud(&las_out, 1000, &mut |_, _| true).unwrap();
    assert_eq!(cloud.total, total);

    // LAZ output holds the same points and is deterministic
    merge(&[&a, &b, &c], &laz_out, false, &mut |_, _| true).unwrap();
    let back = dir.join("back.las");
    convert(&laz_out, &back, false, &mut |_, _| true).unwrap();
    assert!(fs::read(&back).unwrap() == bytes);
    let again = dir.join("again.laz");
    merge(&[&a, &b, &c], &again, false, &mut |_, _| true).unwrap();
    assert!(fs::read(&again).unwrap() == fs::read(&laz_out).unwrap());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn refusals_leave_no_output() {
    let dir = scratch("refuse");
    let at = |n: &str| dir.join(n);
    let o = options([0.0, 9_000_000.0, 0.0]);
    sample(&at("a.las"), o.clone(), 1.0, &[1], 5);
    sample(&at("b.las"), o.clone(), 2.0, &[1], 5);
    let color = Options {
        color: true,
        ..o.clone()
    };
    sample(&at("color.las"), color, 1.0, &[1], 5);
    let crs = Options {
        wkt: "LOCAL_CS[\"other\"]".into(),
        ..o.clone()
    };
    sample(&at("crs.las"), crs, 1.0, &[1], 5);
    // farther from the first offset than `i32` millimetres reach
    sample(
        &at("far.las"),
        options([3.0e6, 9_000_000.0, 0.0]),
        3.0e6,
        &[1],
        5,
    );
    sample(&at("high.las"), o.clone(), 1.0, &[u16::MAX], 5);
    // the x scale factor of the header
    let mut bytes = fs::read(at("b.las")).unwrap();
    bytes[131..139].copy_from_slice(&0.01f64.to_le_bytes());
    fs::write(at("scale.las"), bytes).unwrap();
    fs::write(at("junk.las"), [b'x'; 1000]).unwrap();
    let before = names(&dir);
    for (second, reason) in [
        ("color.las", "point format"),
        ("crs.las", "coordinate reference"),
        ("scale.las", "scale"),
        ("far.las", "outside the range"),
        ("junk.las", ""),
        ("a.las", "twice"),
    ] {
        let e = merge(
            &[at("a.las"), at(second)],
            at("out.laz"),
            false,
            &mut |_, _| true,
        );
        match e {
            Err(LasioError::Backend { path, reason: r }) => {
                assert!(
                    path.ends_with(second) && r.contains(reason),
                    "{second}: {r}"
                );
            }
            other => panic!("{second}: {other:?}"),
        }
        assert_eq!(names(&dir), before, "{second}");
    }
    // ids past 65535
    let e = merge(
        &[at("high.las"), at("b.las")],
        at("out.las"),
        false,
        &mut |_, _| true,
    );
    assert!(matches!(e, Err(LasioError::Backend { reason, .. }) if reason.contains("65535")));
    let e = merge(
        &[at("a.las"), at("absent.las")],
        at("out.las"),
        false,
        &mut |_, _| true,
    );
    assert!(matches!(e, Err(LasioError::Io { .. })));
    let e = merge(&[at("a.las")], at("out.las"), false, &mut |_, _| true);
    assert!(matches!(e, Err(LasioError::Options(m)) if m.contains("two")));
    for output in ["a.las", "b.las"] {
        let e = merge(
            &[at("a.las"), at("b.las")],
            at(output),
            true,
            &mut |_, _| true,
        );
        assert!(matches!(e, Err(LasioError::Options(m)) if m.contains("same file")));
    }
    assert_eq!(names(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn overwrite_rule_and_cancel() {
    let dir = scratch("guard");
    let [a, b, out] = ["a.las", "b.las", "out.las"].map(|n| dir.join(n));
    sample(&a, options([0.0, 9_000_000.0, 0.0]), 1.0, &[1], 5);
    sample(&b, options([0.0, 9_000_000.0, 0.0]), 2.0, &[1], 5);
    fs::write(&out, b"keep").unwrap();
    let e = merge(&[&a, &b], &out, false, &mut |_, _| true);
    assert!(matches!(e, Err(LasioError::Options(m)) if m.contains("exists")));
    // cancelled before the first, between the two and after the last input
    for stop_at in [0, 5, 10] {
        let e = merge(&[&a, &b], &out, true, &mut |done, _| done != stop_at);
        assert!(matches!(e, Err(LasioError::Cancelled)), "{stop_at}");
        assert_eq!(fs::read(&out).unwrap(), b"keep");
        assert_eq!(names(&dir), ["a.las", "b.las", "out.las"]);
    }
    assert_eq!(
        merge(&[&a, &b], &out, true, &mut |_, _| true)
            .unwrap()
            .points,
        10
    );
    assert_eq!(names(&dir), ["a.las", "b.las", "out.las"]);
    fs::remove_dir_all(&dir).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Any second offset keeps coordinates within one quantisation step.
    #[test]
    fn other_offsets_keep_coordinates(dx in -1.0e5f64..1.0e5, dz in -1.0e3f64..1.0e3) {
        let dir = scratch("offset");
        let [a, b, out] = ["a.las", "b.las", "out.las"].map(|n| dir.join(n));
        sample(&a, options([500_000.0, 9_000_000.0, 0.0]), 500_000.0, &[1], 3);
        sample(&b, options([500_000.0 + dx, 9_000_000.0, dz]), 500_000.0 + dx, &[1], 20);
        merge(&[&a, &b], &out, false, &mut |_, _| true).unwrap();
        let (_, got) = read(&out);
        for (g, w) in got[3..].iter().zip(read(&b).1) {
            prop_assert!((g.x - w.x).abs() <= 0.001 && (g.y - w.y).abs() <= 0.001);
            prop_assert!((g.z - w.z).abs() <= 0.001);
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
