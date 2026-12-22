//! `rustation process --ortho` on a short window of a real sample flight, with a synthetic
//! orthomosaic whose colour encodes the pixel. Skipped when `RUSTATION_DATA` is unset. Only counts
//! are printed: coordinates are positions of the survey site.

use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Output};

use rustation_testdata::{data_file, data_file_with_ext};
use tiff::encoder::{TiffEncoder, colortype::RGB8};
use tiff::tags::Tag;

/// LAS 1.4 record lengths.
const PDRF6_LEN: usize = 30;
const PDRF7_LEN: usize = 36;
const PIXEL_M: f64 = 0.5;
const PIXEL_UM: i64 = 500_000;
/// Keeps the pixel edges between the millimetre steps of the LAS coordinates.
const EDGE_M: f64 = 0.0005;

fn process(flight: &Path, out: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustation"))
        .arg("process")
        .arg(flight)
        .arg("-o")
        .arg(out)
        .args(["--from", "100", "--to", "110"])
        .args(extra)
        .output()
        .expect("run rustation")
}

fn value<'a>(stdout: &'a str, key: &str) -> &'a str {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .unwrap_or_else(|| panic!("summary lacks {key}"))
}

/// Records of an uncompressed LAS 1.4 file, and its x and y offsets in micrometres.
fn las(path: &Path, len: usize) -> (Vec<Vec<u8>>, [i64; 2]) {
    let b = fs::read(path).expect("read las");
    let at = u32::from_le_bytes(b[96..100].try_into().expect("4 bytes")) as usize;
    assert_eq!(usize::from(u16::from_le_bytes([b[105], b[106]])), len);
    let n = u64::from_le_bytes(b[247..255].try_into().expect("8 bytes")) as usize;
    let f64_at = |i: usize| f64::from_le_bytes(b[i..i + 8].try_into().expect("8 bytes"));
    assert!(
        [f64_at(131), f64_at(139)]
            .iter()
            .all(|s| s.total_cmp(&0.001).is_eq())
    );
    let offset = [f64_at(155), f64_at(163)].map(|v| (v * 1e6).round() as i64);
    let records = b[at..at + n * len]
        .chunks_exact(len)
        .map(<[u8]>::to_vec)
        .collect();
    (records, offset)
}

fn xy_um(p: &[u8], offset: [i64; 2]) -> [i64; 2] {
    [0, 1].map(|k| {
        let raw = i32::from_le_bytes(p[4 * k..4 * k + 4].try_into().expect("4 bytes"));
        offset[k] + i64::from(raw) * 1000
    })
}

fn colour(col: i64, row: i64) -> [u8; 3] {
    [
        (col % 256) as u8,
        (row % 256) as u8,
        (col / 256 * 16 + row / 256 + 1) as u8,
    ]
}

/// North-up raster with its upper left corner at `(left, top)`.
fn write_ortho(path: &Path, epsg: u16, [width, height]: [u32; 2], [left, top]: [f64; 2]) {
    let data: Vec<u8> = (0..height)
        .flat_map(|row| (0..width).flat_map(move |col| colour(col.into(), row.into())))
        .collect();
    let mut tiff = TiffEncoder::new(File::create(path).expect("create tif")).expect("tiff");
    let mut image = tiff.new_image::<RGB8>(width, height).expect("image");
    let d = image.encoder();
    let keys: [u16; 12] = [1, 1, 0, 2, 1025, 0, 1, 1, 3072, 0, 1, epsg];
    d.write_tag(Tag::GeoKeyDirectoryTag, &keys[..])
        .expect("tag");
    d.write_tag(Tag::ModelPixelScaleTag, &[PIXEL_M, PIXEL_M, 0.0][..])
        .expect("tag");
    d.write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, left, top, 0.0][..])
        .expect("tag");
    image.write_data(&data).expect("pixels");
}

/// Run without and with a raster over the western half of the points, both with the extra
/// arguments `zone`, and check every colour. Returns the output EPSG code and the raster corner.
fn check_colours(flight: &Path, tmp: &Path, lidar: &str, zone: &[&str]) -> (u16, [f64; 2]) {
    let plain_path = tmp.join("plain.las");
    let o = process(flight, &plain_path, &[&["--calib", lidar], zone].concat());
    assert!(o.status.success(), "process exited with {:?}", o.status);
    let plain_out = String::from_utf8(o.stdout).expect("utf-8 output");
    assert!(!plain_out.contains("color_source"));
    let epsg: u16 = value(&plain_out, "crs")
        .strip_prefix("EPSG:")
        .and_then(|v| v.parse().ok())
        .expect("epsg");
    let (plain, offset) = las(&plain_path, PDRF6_LEN);

    // The western half of the points, on whole metres.
    let (mut lo, mut hi) = ([i64::MAX; 2], [i64::MIN; 2]);
    for p in &plain {
        let xy = xy_um(p, offset);
        for k in 0..2 {
            (lo[k], hi[k]) = (lo[k].min(xy[k]), hi[k].max(xy[k]));
        }
    }
    let left = (lo[0] / 1_000_000 - 1) as f64 + EDGE_M;
    let top = (hi[1] / 1_000_000 + 2) as f64 + EDGE_M;
    let size = [(hi[0] - lo[0]) / 2, hi[1] - lo[1] + 4_000_000].map(|um| {
        u32::try_from(um / PIXEL_UM + 1)
            .ok()
            .filter(|&n| n < 4000)
            .expect("size of the window")
    });
    let tif = tmp.join("ortho.tif");
    write_ortho(&tif, epsg, size, [left, top]);

    let path = tmp.join("ortho.las");
    let tif_arg = tif.to_str().expect("utf-8 path");
    let o = process(
        flight,
        &path,
        &[&["--calib", lidar, "--ortho", tif_arg], zone].concat(),
    );
    assert!(o.status.success(), "process exited with {:?}", o.status);
    let out = String::from_utf8(o.stdout).expect("utf-8 output");
    assert_eq!(value(&out, "color_source"), "orthomosaic");
    let (points, offset_ortho) = las(&path, PDRF7_LEN);
    assert!(offset_ortho == offset && points.len() == plain.len());

    let left_um = (left * 1e6).round() as i64;
    let top_um = (top * 1e6).round() as i64;
    let (mut colored, mut wrong, mut moved) = (0_u64, 0_u64, 0_u64);
    for (a, b) in plain.iter().zip(&points) {
        moved += u64::from(a[..] != b[..PDRF6_LEN]);
        let [e, n] = xy_um(b, offset);
        let col = (e - left_um).div_euclid(PIXEL_UM);
        let row = (top_um - n).div_euclid(PIXEL_UM);
        let inside =
            (0..i64::from(size[0])).contains(&col) && (0..i64::from(size[1])).contains(&row);
        let want = if inside {
            colored += 1;
            colour(col, row).map(|v| u16::from(v) * 257)
        } else {
            [0; 3]
        };
        let got = [30, 32, 34].map(|i| u16::from_le_bytes([b[i], b[i + 1]]));
        wrong += u64::from(got != want);
    }
    println!(
        "points={} colored={colored} wrong={wrong} moved={moved}",
        points.len()
    );
    assert!(wrong == 0 && moved == 0);
    assert!(colored > 0 && colored < points.len() as u64);
    assert_eq!(value(&out, "points_colored"), colored.to_string());
    assert_eq!(
        value(&out, "points_uncolored"),
        (points.len() as u64 - colored).to_string()
    );

    (epsg, [left, top])
}

#[test]
fn points_take_the_colour_of_their_position() {
    let Some(sbg) = data_file("sample1/YS-20261126-084418.sbg") else {
        println!("skip: data not available");
        return;
    };
    if data_file_with_ext("calibration/LiDAR", "profile").is_none() {
        println!("skip: calibration not available");
        return;
    }
    let flight = sbg.parent().expect("flight folder");
    let lidar = flight
        .parent()
        .expect("data folder")
        .join("calibration/LiDAR");
    let lidar = lidar.to_str().expect("utf-8 path");
    let tmp = std::env::temp_dir().join(format!("rustation-ortho-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create scratch dir");

    let (epsg, corner) = check_colours(flight, &tmp, lidar, &[]);
    // the neighbouring UTM zone: the raster CRS and the lookup follow `--zone`
    let next = if epsg % 100 > 1 { epsg - 1 } else { epsg + 1 };
    let name = format!(
        "{}{}",
        next % 100,
        if next / 100 == 327 { 'S' } else { 'N' }
    );
    let (chosen, _) = check_colours(flight, &tmp, lidar, &["--zone", &name]);
    assert_eq!(chosen, next);
    let tif = tmp.join("ortho.tif");
    let tif_arg = tif.to_str().expect("utf-8 path");

    // another zone: refused, and nothing is written
    let other = if epsg == 32601 { 32602 } else { 32601 };
    write_ortho(&tif, other, [4, 4], corner);
    let refused = tmp.join("refused.las");
    let o = process(flight, &refused, &["--calib", lidar, "--ortho", tif_arg]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty() && !refused.exists());
    let message = String::from_utf8_lossy(&o.stderr);
    assert!(
        message.contains(&format!("EPSG:{other}")) && message.contains(&format!("EPSG:{epsg}"))
    );
    let _ = fs::remove_dir_all(&tmp);
}
