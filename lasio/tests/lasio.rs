//! Integration tests: validation, read-back through `las`, independent raw-header checks,
//! LAZ determinism. Files go to `CARGO_TARGET_TMPDIR` (inside `target/`, not in git).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;

use proptest::prelude::*;
use rustation_lasio::{LasioError, Options, Point, QUANTIZATION_TOL_M, SCALE_M, Writer};
use rustation_time::GpsTime;

const OFFSET: [f64; 3] = [500_000.0, 9_000_000.0, 0.0];
const WKT: &str = "PROJCS[\"WGS 84 / UTM zone 48S\",GEOGCS[\"WGS 84\"]]";
const T0_NS: i64 = 1_481_683_046_389_659_000;

fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn options(color: bool) -> Options {
    Options {
        color,
        offset_m: OFFSET,
        wkt: WKT.to_string(),
        creation_date: (2026, 355),
    }
}

fn point(i: u64, color: bool) -> Point {
    // Small deterministic LCG-style spread; values stay well inside the i32 grid range.
    let h = i
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    let f = |shift: u32, span: f64| ((h >> shift) & 0xFFFF) as f64 / 65_535.0 * span;
    let ret = (h >> 8) as u8 % 3 + 1;
    Point {
        x: 500_000.0 + f(0, 400.0) + i as f64 * 1e-4,
        y: 9_000_000.0 + f(16, 400.0),
        z: f(32, 60.0) - 5.0,
        gps_time: GpsTime::from_ns(T0_NS + i as i64 * 25_000),
        intensity: (h >> 20) as u16,
        return_number: ret,
        number_of_returns: 3,
        scan_angle_rad: (f(40, 1.0) - 0.5) * 1.2,
        point_source_id: (h >> 48) as u16,
        rgb: color.then_some([(h >> 3) as u16, (h >> 19) as u16, (h >> 35) as u16]),
    }
}

fn write_all(path: &PathBuf, color: bool, pts: &[Point]) {
    let mut w = Writer::create(path, options(color)).unwrap();
    for p in pts {
        w.write(p).unwrap();
    }
    assert_eq!(w.finish().unwrap().points, pts.len() as u64);
}

fn adjusted(ns: i64) -> f64 {
    (ns - 1_000_000_000_000_000_000) as f64 / 1e9
}

/// Reads the file back with `las` and checks every field against the points written.
fn check_readback(path: &PathBuf, color: bool, pts: &[Point]) {
    let mut reader = las::Reader::from_path(path).unwrap();
    let data = reader.read_all().unwrap();
    assert_eq!(data.len(), pts.len());
    for (got, want) in data.points().zip(pts) {
        let got = got.unwrap();
        assert!((got.x - want.x).abs() <= QUANTIZATION_TOL_M);
        assert!((got.y - want.y).abs() <= QUANTIZATION_TOL_M);
        assert!((got.z - want.z).abs() <= QUANTIZATION_TOL_M);
        assert_eq!(
            got.gps_time.unwrap().to_bits(),
            adjusted(want.gps_time.as_ns()).to_bits()
        );
        assert_eq!(got.intensity, want.intensity);
        assert_eq!(got.return_number, want.return_number);
        assert_eq!(got.number_of_returns, want.number_of_returns);
        assert_eq!(got.point_source_id, want.point_source_id);
        let units = (want.scan_angle_rad.to_degrees() / 0.006).round() as i64;
        assert_eq!((f64::from(got.scan_angle) / 0.006).round() as i64, units);
        let rgb = got.color.map(|c| [c.red, c.green, c.blue]);
        assert_eq!(rgb, want.rgb);
        assert_eq!(rgb.is_some(), color);
    }
}

// ---- validation ----

fn write_err(color: bool, pts: &[Point]) -> (u64, &'static str) {
    let path = tmp("validation.las");
    let mut w = Writer::create(&path, options(color)).unwrap();
    for p in pts {
        if let Err(e) = w.write(p) {
            return match e {
                LasioError::Point { index, reason } => (index, reason),
                other => panic!("unexpected error {other}"),
            };
        }
    }
    panic!("no error");
}

#[test]
fn validation_rules_report_point_index() {
    let good = point(1, false);
    let cases: Vec<(&str, Point)> = vec![
        (
            "nan x",
            Point {
                x: f64::NAN,
                ..good
            },
        ),
        (
            "inf y",
            Point {
                y: f64::INFINITY,
                ..good
            },
        ),
        (
            "z beyond i32",
            Point {
                z: 3.0e6 + 1.0,
                ..good
            },
        ),
        (
            "x beyond i32 negative",
            Point {
                x: OFFSET[0] - 3.0e6,
                ..good
            },
        ),
        (
            "return 0",
            Point {
                return_number: 0,
                ..good
            },
        ),
        (
            "return 16",
            Point {
                return_number: 16,
                number_of_returns: 16,
                ..good
            },
        ),
        (
            "returns below return",
            Point {
                return_number: 3,
                number_of_returns: 2,
                ..good
            },
        ),
        (
            "returns above 15",
            Point {
                number_of_returns: 16,
                ..good
            },
        ),
        (
            "rgb when no color",
            Point {
                rgb: Some([1, 2, 3]),
                ..good
            },
        ),
        (
            "nan angle",
            Point {
                scan_angle_rad: f64::NAN,
                ..good
            },
        ),
        (
            "angle too large",
            Point {
                scan_angle_rad: 3.2,
                ..good
            },
        ),
        (
            "angle too small",
            Point {
                scan_angle_rad: -3.2,
                ..good
            },
        ),
        (
            "time out of range",
            Point {
                gps_time: GpsTime::from_ns(i64::MIN),
                ..good
            },
        ),
    ];
    for (name, bad) in cases {
        let (index, _reason) = write_err(false, &[good, good, bad]);
        assert_eq!(index, 2, "{name}");
    }
    // Missing rgb with the color option.
    let (index, _) = write_err(true, &[point(0, true), point(1, false)]);
    assert_eq!(index, 1);
}

#[test]
fn errors_never_contain_point_values() {
    let bad = Point {
        x: 123_456_789.123_456,
        ..point(0, false)
    };
    let path = tmp("novalue.las");
    let mut w = Writer::create(&path, options(false)).unwrap();
    let msg = w.write(&bad).unwrap_err().to_string();
    assert!(!msg.contains("123456789"), "{msg}");
}

#[test]
fn create_rejects_bad_options() {
    let ok = tmp("opts.las");
    assert!(Writer::create(tmp("x.txt"), options(false)).is_err());
    assert!(Writer::create(tmp("noext"), options(false)).is_err());
    let bad = |f: &dyn Fn(&mut Options)| {
        let mut o = options(false);
        f(&mut o);
        assert!(Writer::create(&ok, o).is_err());
    };
    bad(&|o| o.wkt.clear());
    bad(&|o| o.wkt = "A\0B".into());
    bad(&|o| o.offset_m[1] = f64::NAN);
    bad(&|o| o.creation_date = (2026, 0));
    bad(&|o| o.creation_date = (2026, 400));
    bad(&|o| o.creation_date = (2026, 366)); // 2026 is not a leap year
    // Extension is case-insensitive.
    let up = tmp("upper.LAZ");
    write_all(&up, false, &[point(0, false)]);
    assert_eq!(fs::read(&up).unwrap()[104] & 0x80, 0x80);
}

#[test]
fn empty_file_is_valid() {
    let path = tmp("empty.las");
    let w = Writer::create(&path, options(false)).unwrap();
    let s = w.finish().unwrap();
    assert_eq!((s.points, s.min, s.max), (0, [0.0; 3], [0.0; 3]));
    let r = las::Reader::from_path(&path).unwrap();
    assert_eq!(r.header().number_of_points(), 0);
}

// ---- roundtrip ----

fn arb_point(color: bool) -> impl Strategy<Value = Point> {
    (
        (-2.0e5..2.0e5f64, -2.0e5..2.0e5f64, -500.0..5_000.0f64),
        1_300_000_000_000_000_000i64..1_700_000_000_000_000_000i64,
        (any::<u16>(), 1u8..=15, any::<u16>(), -3.1..3.1f64),
        any::<[u16; 3]>(),
    )
        .prop_flat_map(move |((dx, dy, z), ns, (intensity, ret, src, ang), rgb)| {
            (ret..=15u8).prop_map(move |nret| Point {
                x: OFFSET[0] + dx,
                y: OFFSET[1] + dy,
                z,
                gps_time: GpsTime::from_ns(ns),
                intensity,
                return_number: ret,
                number_of_returns: nret,
                scan_angle_rad: ang,
                point_source_id: src,
                rgb: color.then_some(rgb),
            })
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn roundtrip_las(color in any::<bool>(), pts in proptest::collection::vec(arb_point(false), 0..120)) {
        // Rebuild with the right rgb setting: strategy above is colorless.
        let pts: Vec<Point> = pts.into_iter().enumerate().map(|(i, p)| Point {
            rgb: color.then_some([i as u16, 7, 65_535]),
            ..p
        }).collect();
        let path = tmp("prop.las");
        write_all(&path, color, &pts);
        check_readback(&path, color, &pts);
    }

    #[test]
    fn roundtrip_laz_equals_las(pts in proptest::collection::vec(arb_point(true), 1..80)) {
        let (las, laz) = (tmp("prop_a.las"), tmp("prop_a.laz"));
        write_all(&las, true, &pts);
        write_all(&laz, true, &pts);
        check_readback(&las, true, &pts);
        check_readback(&laz, true, &pts);
    }

    #[test]
    fn adjusted_time_is_monotonic(a in 1_000_000_000_000_000_000i64..2_000_000_000_000_000_000i64, d in 0i64..1_000_000_000_000) {
        prop_assert!(adjusted(a) <= adjusted(a + d));
    }
}

#[test]
fn laz_roundtrip_multi_chunk() {
    // More than one LAZ chunk (50000 points) with a partial last chunk.
    let pts: Vec<Point> = (0..120_000).map(|i| point(i, true)).collect();
    let path = tmp("chunks.laz");
    write_all(&path, true, &pts);
    check_readback(&path, true, &pts);
}

// ---- independent raw header check (no `las`) ----

fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn f64at(b: &[u8], o: usize) -> f64 {
    f64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn text(b: &[u8]) -> &str {
    std::str::from_utf8(b).unwrap().trim_end_matches('\0')
}

fn check_raw_header(color: bool, laz: bool) {
    let n = 1_000u64;
    let pts: Vec<Point> = (0..n).map(|i| point(i, color)).collect();
    let path = tmp(&format!("raw_{color}.{}", if laz { "laz" } else { "las" }));
    let mut w = Writer::create(&path, options(color)).unwrap();
    for p in &pts {
        w.write(p).unwrap();
    }
    let summary = w.finish().unwrap();
    let b = fs::read(&path).unwrap();

    assert_eq!(&b[0..4], b"LASF");
    assert_eq!((b[24], b[25]), (1, 4));
    assert_eq!(u16at(&b, 94), 375);
    let (fmt, len) = if color { (7u8, 36u16) } else { (6, 30) };
    // Bit 7 marks LAZ compression; bit 6 must stay clear in both.
    assert_eq!(b[104], if laz { fmt | 0x80 } else { fmt });
    assert_eq!(u16at(&b, 105), len);
    // Global encoding: bit 0 adjusted standard GPS time, bit 4 WKT; nothing else.
    assert_eq!(u16at(&b, 6), 0b1_0001);
    // Legacy counts are zero for PDRF 6+; the real counts are the u64 fields.
    assert_eq!(u32at(&b, 107), 0);
    assert!((111..131).step_by(4).all(|o| u32at(&b, o) == 0));
    assert_eq!(u64at(&b, 247), n);
    let mut by_return = [0u64; 15];
    for p in &pts {
        by_return[usize::from(p.return_number) - 1] += 1;
    }
    for (i, want) in by_return.iter().enumerate() {
        assert_eq!(u64at(&b, 255 + 8 * i), *want, "return {}", i + 1);
    }
    assert_eq!(u32at(&b, 243), 0); // no EVLRs
    // Scale, offset.
    for (axis, offset) in OFFSET.iter().enumerate() {
        assert_eq!(f64at(&b, 131 + 8 * axis).to_bits(), SCALE_M.to_bits());
        assert_eq!(f64at(&b, 155 + 8 * axis).to_bits(), offset.to_bits());
    }
    // Bounds (x max, x min, y max, y min, z max, z min): on the 1 mm grid, covering all points.
    let ext =
        |f: fn(f64, f64) -> f64, init: f64, g: fn(&Point) -> f64| pts.iter().map(g).fold(init, f);
    let xs = [
        ext(f64::max, f64::MIN, |p| p.x),
        ext(f64::min, f64::MAX, |p| p.x),
    ];
    let ys = [
        ext(f64::max, f64::MIN, |p| p.y),
        ext(f64::min, f64::MAX, |p| p.y),
    ];
    let zs = [
        ext(f64::max, f64::MIN, |p| p.z),
        ext(f64::min, f64::MAX, |p| p.z),
    ];
    for (k, v) in [xs[0], xs[1], ys[0], ys[1], zs[0], zs[1]]
        .into_iter()
        .enumerate()
    {
        let h = f64at(&b, 179 + 8 * k);
        let is_max = k % 2 == 0;
        assert!(if is_max { h >= v } else { h <= v }, "bound {k}");
        assert!((h - v).abs() < 1.5 * SCALE_M, "bound {k} loose");
    }
    assert_eq!(
        summary_min_max(&summary),
        ([xs[1], ys[1], zs[1]], [xs[0], ys[0], zs[0]])
    );
    // Dates and strings.
    assert_eq!(u16at(&b, 90), 355);
    assert_eq!(u16at(&b, 92), 2026);
    assert_eq!(text(&b[26..58]), "RUSTATION");
    assert_eq!(
        text(&b[58..90]),
        format!("rustation {}", env!("CARGO_PKG_VERSION"))
    );
    // VLRs: find LASF_Projection / 2112 and read the WKT.
    let nvlr = u32at(&b, 100);
    let mut off = 375usize;
    let mut found = false;
    for _ in 0..nvlr {
        let user = text(&b[off + 2..off + 18]);
        let record = u16at(&b, off + 18);
        let dlen = usize::from(u16at(&b, off + 20));
        let data = &b[off + 54..off + 54 + dlen];
        if user == "LASF_Projection" && record == 2112 {
            assert_eq!(data.last(), Some(&0), "WKT must be NUL terminated");
            assert_eq!(text(data), WKT);
            found = true;
        }
        off += 54 + dlen;
    }
    assert!(found);
    assert_eq!(u32at(&b, 96) as usize, off, "offset to point data");
    if laz {
        assert!(b.len() > off);
        return;
    }
    // Raw first point record (PDRF 6/7 layout), independent of `las`.
    let p = &pts[0];
    let r = &b[off..off + usize::from(len)];
    let q = |v: f64, o: f64| ((v - o) / SCALE_M).round() as i32;
    assert_eq!(
        i32::from_le_bytes(r[0..4].try_into().unwrap()),
        q(p.x, OFFSET[0])
    );
    assert_eq!(
        i32::from_le_bytes(r[4..8].try_into().unwrap()),
        q(p.y, OFFSET[1])
    );
    assert_eq!(
        i32::from_le_bytes(r[8..12].try_into().unwrap()),
        q(p.z, OFFSET[2])
    );
    assert_eq!(u16at(r, 12), p.intensity);
    assert_eq!(r[14], (p.number_of_returns << 4) | p.return_number);
    assert_eq!(u16at(r, 20), p.point_source_id);
    assert_eq!(
        f64at(r, 22).to_bits(),
        adjusted(p.gps_time.as_ns()).to_bits()
    );
    if let Some(rgb) = p.rgb {
        assert_eq!([u16at(r, 30), u16at(r, 32), u16at(r, 34)], rgb);
    }
    assert_eq!(
        b.len(),
        off + usize::from(len) * n as usize,
        "no stray bytes"
    );
}

fn summary_min_max(s: &rustation_lasio::Summary) -> ([f64; 3], [f64; 3]) {
    (s.min, s.max)
}

#[test]
fn raw_header_pdrf6_las() {
    check_raw_header(false, false);
}
#[test]
fn raw_header_pdrf7_las() {
    check_raw_header(true, false);
}
#[test]
fn raw_header_pdrf6_laz() {
    check_raw_header(false, true);
}
#[test]
fn raw_header_pdrf7_laz() {
    check_raw_header(true, true);
}

// ---- LAZ determinism ----

fn write_laz_in_pool(threads: usize, name: &str, pts: &[Point]) -> Vec<u8> {
    let path = tmp(name);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap();
    pool.install(|| write_all(&path, true, pts));
    fs::read(&path).unwrap()
}

#[test]
fn laz_bytes_equal_across_thread_counts() {
    let pts: Vec<Point> = (0..300_000).map(|i| point(i, true)).collect();
    let one = write_laz_in_pool(1, "det1.laz", &pts);
    let four = write_laz_in_pool(4, "det4.laz", &pts);
    let again = write_laz_in_pool(1, "det1b.laz", &pts);
    assert!(one == four, "1 thread vs 4 threads differ");
    assert!(one == again, "two 1-thread runs differ");
}

/// `Writer::write` feeds `las` one point at a time, which never fans out to rayon. This
/// covers the path that does: batched `las::Writer::write_points` (parallel chunks).
#[test]
fn las_batched_parallel_compression_is_deterministic() {
    fn run(threads: usize) -> Vec<u8> {
        let mut b = las::Builder::from((1, 4));
        b.point_format = las::point::Format::new(6).unwrap();
        b.point_format.is_compressed = true;
        let header = b.into_header().unwrap();
        let points: Vec<las::Point> = (0..300_000u64)
            .map(|i| las::Point {
                x: (i % 1000) as f64 * 0.01,
                y: (i / 1000) as f64 * 0.01,
                z: (i % 77) as f64 * 0.1,
                gps_time: Some(i as f64 * 1e-5),
                return_number: 1,
                number_of_returns: 1,
                ..Default::default()
            })
            .collect();
        let data = las::PointDataBuilder::new()
            .for_header(&header)
            .build_from_points(points)
            .unwrap();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let mut w = las::Writer::new(std::io::Cursor::new(Vec::new()), header).unwrap();
            w.write_points(&data).unwrap();
            w.into_inner().unwrap().into_inner()
        })
    }
    assert!(
        run(1) == run(4),
        "las batched LAZ differs between 1 and 4 threads"
    );
}
