//! `Orthomosaic` on synthetic GeoTIFFs written here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use proptest::prelude::*;
use rustation_camera::{OrthoError, Orthomosaic};
use tiff::encoder::compression::{CompressionAlgorithm, Deflate, Lzw};
use tiff::encoder::{TiffEncoder, TiffKind};
use tiff::tags::Tag;

const EPSG: u32 = 32748;
const E0: f64 = 500_000.0;
const N0: f64 = 9_000_000.0;

/// A new path on every call: tests run in parallel and share fixture names.
fn scratch(name: &str) -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let n = CALLS.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("ortho-{name}-{}-{n}.tif", std::process::id()))
}

/// What the file says; the default is a 5 x 3 RGB8 north-up raster with 0.5 m pixels.
#[derive(Clone)]
struct Tif {
    size: [u32; 2],
    bits: u16,
    samples: u16,
    extra: Vec<u16>,
    photometric: u16,
    compression: u16,
    predictor: bool,
    tile: Option<[u32; 2]>,
    rows_per_strip: u32,
    planar: u16,
    sample_format: u16,
    /// `(key, value)` of the GeoKeyDirectory; `None` leaves the tag out.
    keys: Option<Vec<(u16, u16)>>,
    scale: Option<[f64; 3]>,
    tie: Option<Vec<f64>>,
    matrix: Option<[f64; 16]>,
    nodata: Option<&'static str>,
    /// Encoded strips or tiles, instead of `pixel`.
    chunks: Option<Vec<Vec<u8>>>,
    jpeg_tables: Option<Vec<u8>>,
    big_tiff: bool,
    pixel: fn(u32, u32, u16) -> u16,
}

impl Default for Tif {
    fn default() -> Self {
        Self {
            size: [5, 3],
            bits: 8,
            samples: 3,
            extra: vec![],
            photometric: 2,
            compression: 1,
            predictor: false,
            tile: None,
            rows_per_strip: 2,
            planar: 1,
            sample_format: 1,
            keys: Some(vec![(1024, 1), (1025, 1), (3072, 32748)]),
            scale: Some([0.5, 0.5, 0.0]),
            tie: Some(vec![0.0, 0.0, 0.0, E0, N0, 0.0]),
            matrix: None,
            nodata: None,
            chunks: None,
            jpeg_tables: None,
            big_tiff: false,
            pixel: |col, row, c| match c {
                0 => col as u16,
                1 => row as u16,
                _ => 7,
            },
        }
    }
}

impl Tif {
    fn encode_chunks(&self) -> Vec<Vec<u8>> {
        let [w, h] = self.size;
        let [cw, ch] = self.tile.unwrap_or([w, self.rows_per_strip.min(h)]);
        let mut chunks = Vec::new();
        for y in (0..h).step_by(ch as usize) {
            for x in (0..w).step_by(cw as usize) {
                // tiles are padded to their full size, strips end with the image
                let rows = if self.tile.is_some() {
                    ch
                } else {
                    ch.min(h - y)
                };
                let mut raw = Vec::new();
                for row in y..y + rows {
                    let mut line = Vec::new();
                    for col in x..x + cw {
                        for c in 0..self.samples {
                            let inside = col < w && row < h;
                            line.push(if inside { (self.pixel)(col, row, c) } else { 0 });
                        }
                    }
                    if self.predictor {
                        for i in (usize::from(self.samples)..line.len()).rev() {
                            line[i] = line[i].wrapping_sub(line[i - usize::from(self.samples)]);
                        }
                    }
                    for v in line {
                        match self.bits {
                            16 => raw.extend(v.to_le_bytes()),
                            _ => raw.push(v as u8),
                        }
                    }
                }
                let mut out = Vec::new();
                match self.compression {
                    5 => {
                        Lzw.write_to(&mut out, &raw).unwrap();
                    }
                    8 => {
                        Deflate::default().write_to(&mut out, &raw).unwrap();
                    }
                    _ => out = raw,
                }
                chunks.push(out);
            }
        }
        chunks
    }

    fn write(&self, path: &PathBuf) {
        let file = File::create(path).unwrap();
        if self.big_tiff {
            self.write_to(TiffEncoder::new_big(file).unwrap());
        } else {
            self.write_to(TiffEncoder::new(file).unwrap());
        }
    }

    fn write_to<K: TiffKind>(&self, mut tiff: TiffEncoder<File, K>) {
        let mut d = tiff.image_directory().unwrap();
        let chunks = self.chunks.clone().unwrap_or_else(|| self.encode_chunks());
        let (mut offsets, mut counts) = (Vec::new(), Vec::new());
        for c in &chunks {
            offsets.push(u32::try_from(d.write_data(&c[..]).unwrap()).unwrap());
            counts.push(c.len() as u32);
        }
        let bits = vec![self.bits; usize::from(self.samples)];
        let format = vec![self.sample_format; usize::from(self.samples)];
        d.write_tag(Tag::ImageWidth, self.size[0]).unwrap();
        d.write_tag(Tag::ImageLength, self.size[1]).unwrap();
        d.write_tag(Tag::BitsPerSample, &bits[..]).unwrap();
        d.write_tag(Tag::SamplesPerPixel, self.samples).unwrap();
        d.write_tag(Tag::SampleFormat, &format[..]).unwrap();
        d.write_tag(Tag::Compression, self.compression).unwrap();
        d.write_tag(Tag::PhotometricInterpretation, self.photometric)
            .unwrap();
        d.write_tag(Tag::PlanarConfiguration, self.planar).unwrap();
        if self.predictor {
            d.write_tag(Tag::Predictor, 2_u16).unwrap();
        }
        if !self.extra.is_empty() {
            d.write_tag(Tag::ExtraSamples, &self.extra[..]).unwrap();
        }
        if let Some([w, h]) = self.tile {
            d.write_tag(Tag::TileWidth, w).unwrap();
            d.write_tag(Tag::TileLength, h).unwrap();
            d.write_tag(Tag::TileOffsets, &offsets[..]).unwrap();
            d.write_tag(Tag::TileByteCounts, &counts[..]).unwrap();
        } else {
            d.write_tag(Tag::RowsPerStrip, self.rows_per_strip).unwrap();
            d.write_tag(Tag::StripOffsets, &offsets[..]).unwrap();
            d.write_tag(Tag::StripByteCounts, &counts[..]).unwrap();
        }
        if let Some(keys) = &self.keys {
            let mut dir = vec![1, 1, 0, keys.len() as u16];
            for &(k, v) in keys {
                dir.extend([k, 0, 1, v]);
            }
            d.write_tag(Tag::GeoKeyDirectoryTag, &dir[..]).unwrap();
        }
        if let Some(s) = self.scale {
            d.write_tag(Tag::ModelPixelScaleTag, &s[..]).unwrap();
        }
        if let Some(t) = &self.tie {
            d.write_tag(Tag::ModelTiepointTag, &t[..]).unwrap();
        }
        if let Some(m) = self.matrix {
            d.write_tag(Tag::ModelTransformationTag, &m[..]).unwrap();
        }
        if let Some(n) = self.nodata {
            d.write_tag(Tag::GdalNodata, n).unwrap();
        }
        if let Some(t) = &self.jpeg_tables {
            d.write_tag(Tag::JPEGTables, &t[..]).unwrap();
        }
        d.finish().unwrap();
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        let path = scratch(name);
        self.write(&path);
        let b = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        b
    }

    fn open(&self, name: &str) -> Result<Orthomosaic, OrthoError> {
        let path = scratch(name);
        self.write(&path);
        let out = Orthomosaic::open(&path, EPSG);
        fs::remove_file(&path).unwrap();
        out
    }
}

fn open_bytes(name: &str, b: &[u8]) -> Result<Orthomosaic, OrthoError> {
    let path = scratch(name);
    fs::write(&path, b).unwrap();
    let out = Orthomosaic::open(&path, EPSG);
    fs::remove_file(&path).unwrap();
    out
}

/// Centre of pixel `(col, row)` of the default raster.
fn centre(m: &Orthomosaic, col: u32, row: u32) -> Option<[u8; 3]> {
    m.sample(
        E0 + (f64::from(col) + 0.5) * 0.5,
        N0 - (f64::from(row) + 0.5) * 0.5,
    )
}

fn assert_all(m: &Orthomosaic, [w, h]: [u32; 2]) {
    for row in 0..h {
        for col in 0..w {
            let want = [col as u8, row as u8, 7];
            assert_eq!(centre(m, col, row), Some(want), "{col} {row}");
        }
    }
}

#[test]
fn pixel_is_area_corners_edges_and_outside() {
    let m = Tif::default().open("area").unwrap();
    assert_all(&m, [5, 3]);
    // the upper left corner belongs to pixel (0, 0); right and lower edges are outside
    assert_eq!(m.sample(E0, N0), Some([0, 0, 7]));
    assert_eq!(m.sample(E0 + 2.499, N0 - 1.499), Some([4, 2, 7]));
    assert_eq!(m.sample(E0 + 0.5, N0 - 0.5), Some([1, 1, 7]));
    assert_eq!(m.sample(E0 + 0.499, N0 - 0.499), Some([0, 0, 7]));
    for (e, n) in [
        (E0 - 0.001, N0),
        (E0, N0 + 0.001),
        (E0 + 2.5, N0),
        (E0, N0 - 1.5),
        (f64::NAN, N0),
        (E0, f64::INFINITY),
    ] {
        assert_eq!(m.sample(e, n), None, "{e} {n}");
    }
}

#[test]
fn pixel_is_point_puts_centres_on_integer_coordinates() {
    let t = Tif {
        keys: Some(vec![(1025, 2), (3072, 32748)]),
        ..Tif::default()
    };
    let m = t.open("point").unwrap();
    // the tie point is now the centre of pixel (0, 0): half a pixel to the upper left of "area"
    assert_eq!(m.sample(E0, N0), Some([0, 0, 7]));
    assert_eq!(m.sample(E0 - 0.25, N0 + 0.25), Some([0, 0, 7]));
    assert_eq!(m.sample(E0 - 0.251, N0), None);
    assert_eq!(m.sample(E0 + 0.249, N0 - 0.249), Some([0, 0, 7]));
    assert_eq!(m.sample(E0 + 0.25, N0 - 0.25), Some([1, 1, 7]));
    assert_eq!(m.sample(E0 + 2.249, N0), Some([4, 0, 7]));
    assert_eq!(m.sample(E0 + 2.25, N0), None);
}

#[test]
fn tie_point_away_from_the_origin() {
    let t = Tif {
        tie: Some(vec![2.0, 1.0, 0.0, E0 + 1.0, N0 - 0.5, 0.0]),
        ..Tif::default()
    };
    assert_all(&t.open("tie").unwrap(), [5, 3]);
}

#[test]
fn rotated_and_sheared_transformation() {
    // column grows to the north, row to the east: 2 m and 4 m per pixel
    let mut m = [0.0; 16];
    [m[0], m[1], m[3], m[4], m[5], m[7]] = [0.0, 4.0, E0, 2.0, 0.0, N0];
    let t = Tif {
        scale: None,
        tie: None,
        matrix: Some(m),
        ..Tif::default()
    };
    let o = t.open("rotated").unwrap();
    assert_eq!(o.sample(E0 + 2.0, N0 + 7.0), Some([3, 0, 7]));
    assert_eq!(o.sample(E0 + 9.0, N0 + 1.0), Some([0, 2, 7]));
    assert_eq!(o.sample(E0 - 0.1, N0 + 1.0), None);
    // shear: easting = 2 col + 1 row
    [m[0], m[1], m[4], m[5]] = [2.0, 1.0, 0.0, -2.0];
    let o = Tif {
        matrix: Some(m),
        ..t
    }
    .open("sheared")
    .unwrap();
    // col 3.5, row 1.5
    assert_eq!(o.sample(E0 + 8.5, N0 - 3.0), Some([3, 1, 7]));
}

#[test]
fn georeferencing_errors() {
    let base = Tif::default();
    let georef = |t: Tif| match t.open("georef") {
        Err(OrthoError::Georeference(_)) => {}
        other => panic!("{other:?}"),
    };
    let with_scale = |s: [f64; 3]| Tif {
        scale: Some(s),
        ..base.clone()
    };
    georef(Tif {
        keys: None,
        ..base.clone()
    });
    georef(Tif {
        keys: Some(vec![(1025, 3), (3072, 32748)]),
        ..base.clone()
    });
    georef(with_scale([0.5, -0.5, 0.0]));
    georef(with_scale([-0.5, 0.5, 0.0]));
    georef(with_scale([0.0, 0.5, 0.0]));
    georef(with_scale([f64::NAN, 0.5, 0.0]));
    georef(Tif {
        tie: None,
        ..base.clone()
    });
    georef(Tif {
        scale: None,
        ..base.clone()
    });
    let mut singular = [0.0; 16];
    [singular[0], singular[1], singular[4], singular[5]] = [0.1, 0.2, 0.3, 0.6];
    let matrix = |m| Tif {
        scale: None,
        tie: None,
        matrix: Some(m),
        ..base.clone()
    };
    georef(matrix(singular));
    georef(matrix([0.0; 16]));
    // both a matrix and a scale
    georef(Tif {
        matrix: Some(singular),
        ..base.clone()
    });
}

#[test]
fn crs_must_be_the_output_zone() {
    for (keys, found) in [
        (vec![(3072, 32648)], Some(32648)),
        (vec![(3072, 32767)], Some(32767)),
        (vec![(1024, 2)], None),
    ] {
        let t = Tif {
            keys: Some(keys),
            ..Tif::default()
        };
        let e = t.open("crs").unwrap_err();
        assert_eq!(
            e,
            OrthoError::Crs {
                found,
                expected: EPSG
            }
        );
        let text = e.to_string();
        assert!(text.contains("EPSG:32748"), "{text}");
        assert!(found.is_none_or(|c| text.contains(&c.to_string())));
    }
}

#[test]
fn strips_tiles_and_compression() {
    let size = [37, 23];
    for compression in [1, 5, 8] {
        for tile in [None, Some([16, 16])] {
            for predictor in [false, true] {
                let t = Tif {
                    size,
                    compression,
                    predictor,
                    tile,
                    rows_per_strip: 4,
                    ..Tif::default()
                };
                let m = t.open("layout");
                let what = format!("{compression} {tile:?} {predictor}");
                assert_all(&m.expect(&what), size);
            }
        }
    }
    // one strip for the whole raster, as some writers say it
    let t = Tif {
        rows_per_strip: u32::MAX,
        ..Tif::default()
    };
    assert_all(&t.open("onestrip").unwrap(), [5, 3]);
}

#[test]
fn sixteen_bit_takes_the_high_byte() {
    for tile in [None, Some([16, 16])] {
        let t = Tif {
            bits: 16,
            compression: 8,
            predictor: true,
            tile,
            pixel: |col, row, c| match c {
                0 => (col as u16) << 8 | 0xff,
                1 => (row as u16) << 8,
                _ => 0x07ab,
            },
            ..Tif::default()
        };
        assert_all(&t.open("rgb16").unwrap(), [5, 3]);
    }
}

#[test]
fn alpha_zero_and_extra_samples() {
    for bits in [8, 16] {
        let t = Tif {
            bits,
            samples: 4,
            extra: vec![2],
            pixel: |col, row, c| match c {
                0 => 9,
                3 => u16::from(!(col == 1 && row == 2)),
                _ => 0,
            },
            ..Tif::default()
        };
        let m = t.open("alpha").unwrap();
        assert_eq!(centre(&m, 1, 2), None);
        assert!(centre(&m, 0, 0).is_some());
    }
    // a fourth band that is not alpha is ignored, even where it is zero
    let t = Tif {
        samples: 4,
        extra: vec![0],
        pixel: |col, row, c| [col as u16, row as u16, 7, 0][usize::from(c)],
        ..Tif::default()
    };
    assert_all(&t.open("extra").unwrap(), [5, 3]);
    let predicted = Tif {
        predictor: true,
        ..t
    };
    assert!(matches!(
        predicted.open("extrapred"),
        Err(OrthoError::Unsupported(_))
    ));
}

#[test]
fn gdal_nodata_needs_every_band() {
    for bits in [8, 16] {
        let t = Tif {
            bits,
            nodata: Some("0"),
            // (0,0) is all zero, (1,0) only two bands
            pixel: |col, row, c| match c {
                0 => col as u16,
                1 => row as u16,
                _ => 0,
            },
            ..Tif::default()
        };
        let m = t.open("nodata").unwrap();
        assert_eq!(centre(&m, 0, 0), None);
        assert!(centre(&m, 1, 0).is_some() && centre(&m, 0, 1).is_some());
    }
    // a value no sample can have, or no number at all, marks nothing
    for text in ["-9999", "nan", "0.5", "none"] {
        let t = Tif {
            nodata: Some(text),
            pixel: |_, _, _| 0,
            ..Tif::default()
        };
        assert_eq!(centre(&t.open("nodata2").unwrap(), 0, 0), Some([0; 3]));
    }
}

/// Baseline JPEG of one MCU: 2 x 2 flat luma blocks and one flat block per chroma channel.
fn jpeg_mcu(luma: [u8; 4], cb: u8, cr: u8) -> Vec<u8> {
    let (tables, frame) = jpeg_parts(luma, cb, cr);
    [&tables[..tables.len() - 2], &frame[2..]].concat()
}

/// The same stream as TIFF splits it: a tables-only stream (tag 347) and an abbreviated image.
fn jpeg_parts(luma: [u8; 4], cb: u8, cr: u8) -> (Vec<u8>, Vec<u8>) {
    let mut b = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
    b.extend([1; 64]); // quantisation by 1
    // DC: the categories 0..=11 as 4-bit codes. AC: only "end of block", code 0.
    b.extend([0xff, 0xc4, 0, 31, 0, 0, 0, 0, 12]);
    b.extend([0; 12]);
    b.extend(0..12);
    b.extend([0xff, 0xc4, 0, 20, 0x10, 1]);
    b.extend([0; 15]);
    b.push(0);
    let mut tables = std::mem::replace(&mut b, vec![0xff, 0xd8]);
    tables.extend([0xff, 0xd9]);
    b.extend([0xff, 0xc0, 0, 17, 8, 0, 16, 0, 16, 3]);
    b.extend([1, 0x22, 0, 2, 0x11, 0, 3, 0x11, 0]);
    b.extend([0xff, 0xda, 0, 12, 3, 1, 0, 2, 0, 3, 0, 0, 63, 0]);

    let mut bits = Vec::new();
    let mut put = |value: i32, n: u32| bits.extend((0..n).rev().map(|i| (value >> i) & 1 == 1));
    let mut last = [0_i32; 3];
    let blocks = luma.map(|v| (0, v)).into_iter().chain([(1, cb), (2, cr)]);
    for (component, v) in blocks {
        let dc = (i32::from(v) - 128) * 8;
        let diff = dc - std::mem::replace(&mut last[component], dc);
        let size = 32 - diff.unsigned_abs().leading_zeros();
        put(size as i32, 4);
        put(if diff < 0 { diff - 1 } else { diff }, size);
        put(0, 1);
    }
    while bits.len() % 8 != 0 {
        bits.push(true);
    }
    for byte in bits.chunks(8) {
        let v = byte.iter().fold(0_u8, |a, &bit| a << 1 | u8::from(bit));
        b.push(v);
        if v == 0xff {
            b.push(0);
        }
    }
    b.extend([0xff, 0xd9]);
    (tables, b)
}

#[test]
fn jpeg_ycbcr_is_converted_to_rgb() {
    // JFIF conversion by hand for luma 50, 100, 150, 200 with Cb 90 and Cr 170.
    let want = [[109, 33, 0], [159, 83, 33], [209, 133, 83], [255, 183, 133]];
    let mcu = jpeg_mcu([50, 100, 150, 200], 90, 170);
    for tile in [None, Some([16, 16])] {
        let t = Tif {
            size: if tile.is_some() { [32, 16] } else { [16, 16] },
            photometric: 6,
            compression: 7,
            tile,
            rows_per_strip: 16,
            chunks: Some(vec![mcu.clone(); if tile.is_some() { 2 } else { 1 }]),
            ..Tif::default()
        };
        let m = t.open("jpeg").unwrap();
        for (i, [col, row]) in [[3, 3], [11, 3], [3, 11], [11, 11]].into_iter().enumerate() {
            assert_eq!(centre(&m, col, row), Some(want[i]), "block {i}");
            if tile.is_some() {
                assert_eq!(centre(&m, col + 16, row), Some(want[i]), "tile 2");
            }
        }
    }
}

/// One 16 x 16 JPEG strip holding `mcu`.
fn jpeg_tif(mcu: Vec<u8>, photometric: u16) -> Tif {
    Tif {
        size: [16, 16],
        photometric,
        compression: 7,
        rows_per_strip: 16,
        chunks: Some(vec![mcu]),
        ..Tif::default()
    }
}

#[test]
fn jpeg_shared_tables_and_rgb_components() {
    let (tables, frame) = jpeg_parts([50, 100, 150, 200], 90, 170);
    let t = Tif {
        jpeg_tables: Some(tables),
        ..jpeg_tif(frame, 6)
    };
    let m = t.open("tables").unwrap();
    assert_eq!(centre(&m, 3, 3), Some([109, 33, 0]));
    assert_eq!(centre(&m, 11, 11), Some([255, 183, 133]));
    // photometric RGB: the three JPEG components are the colour, unconverted
    let m = jpeg_tif(jpeg_mcu([50, 100, 150, 200], 90, 170), 2)
        .open("jpegrgb")
        .unwrap();
    assert_eq!(centre(&m, 3, 3), Some([50, 90, 170]));
    assert_eq!(centre(&m, 11, 11), Some([200, 90, 170]));
}

#[test]
fn jpeg_frame_size_must_match_the_strip_or_tile() {
    let mcu = || jpeg_mcu([50; 4], 128, 128);
    let base = jpeg_tif(mcu(), 6);
    let corrupt = |t: Tif| assert_eq!(t.open("frame").unwrap_err(), OrthoError::Corrupt);
    // frame 16 x 16: wrong width, too low, no frame at all
    for size in [[15, 16], [17, 16], [16, 17]] {
        corrupt(Tif {
            size,
            rows_per_strip: size[1],
            ..base.clone()
        });
    }
    corrupt(jpeg_tif(vec![0xff, 0xd8, 0xff, 0xd9], 6));
    // a strip cut by the image, and a last strip coded at the full strip height
    for (size, rows_per_strip, strips) in [([16, 10], 16, 1), ([16, 20], 16, 2)] {
        let t = Tif {
            size,
            rows_per_strip,
            chunks: Some(vec![mcu(); strips]),
            ..base.clone()
        };
        assert!(t.open("laststrip").is_ok(), "{size:?}");
    }
}

#[test]
fn jpeg_over_the_decoder_limit_is_refused_before_decoding() {
    for (size, tile) in [([16_385, 1], None), ([16, 16], Some([16_400, 16]))] {
        let t = Tif {
            size,
            tile,
            rows_per_strip: u32::MAX,
            chunks: Some(vec![vec![0; 8]]),
            ..jpeg_tif(vec![], 6)
        };
        let e = t.open("jpegwide").unwrap_err();
        assert!(e.to_string().contains("16384"), "{e}");
        assert!(matches!(e, OrthoError::Unsupported(_)));
    }
}

#[test]
fn fourth_sample_is_alpha_only_when_declared() {
    // the fourth sample is zero everywhere and must not hide anything
    let t = Tif {
        samples: 4,
        pixel: |col, row, c| [col as u16, row as u16, 7, 0][usize::from(c)],
        ..Tif::default()
    };
    for predictor in [false, true] {
        let t = Tif {
            predictor,
            ..t.clone()
        };
        assert_all(&t.open("undeclared").unwrap(), [5, 3]);
    }
    // declared alpha behind another extra sample, or behind an undeclared fourth
    for (samples, extra) in [(5, vec![0, 2]), (5, vec![0, 1]), (5, vec![2])] {
        let t = Tif {
            samples,
            extra,
            ..Tif::default()
        };
        let e = t.open("latealpha").unwrap_err();
        assert!(matches!(e, OrthoError::Unsupported(_)), "{e:?}");
    }
}

#[test]
fn big_tiff() {
    let t = Tif {
        big_tiff: true,
        compression: 8,
        predictor: true,
        ..Tif::default()
    };
    let bytes = t.bytes("bigtiff-head");
    assert_eq!(bytes[2], 43);
    assert_all(&t.open("bigtiff").unwrap(), [5, 3]);
}

/// Big-endian 5 x 3 RGB16 raster in one strip; the encoder of `tiff` writes native order only.
fn big_endian_rgb16(predictor: bool) -> Vec<u8> {
    let be16 = |v: &[u16]| v.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
    let be64 = |v: &[f64]| v.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
    let mut pixels = Vec::new();
    for row in 0..3_u16 {
        let mut line: Vec<u16> = (0..5)
            .flat_map(|col| [col << 8 | 0xff, row << 8, 0x07ab])
            .collect();
        if predictor {
            for i in (3..line.len()).rev() {
                line[i] = line[i].wrapping_sub(line[i - 3]);
            }
        }
        pixels.extend(be16(&line));
    }
    let long = |v: u32| v.to_be_bytes().to_vec();
    // (tag, type, count, value), in tag order; type 3 SHORT, 4 LONG, 12 DOUBLE
    let entries: [(u16, u16, u32, Vec<u8>); 13] = [
        (256, 4, 1, long(5)),
        (257, 4, 1, long(3)),
        (258, 3, 3, be16(&[16; 3])),
        (259, 3, 1, be16(&[1])),
        (262, 3, 1, be16(&[2])),
        (273, 4, 1, long(8)),
        (277, 3, 1, be16(&[3])),
        (279, 4, 1, long(pixels.len() as u32)),
        (284, 3, 1, be16(&[1])),
        (317, 3, 1, be16(&[if predictor { 2 } else { 1 }])),
        (33550, 12, 3, be64(&[0.5, 0.5, 0.0])),
        (33922, 12, 6, be64(&[0.0, 0.0, 0.0, E0, N0, 0.0])),
        (34735, 3, 8, be16(&[1, 1, 0, 1, 3072, 0, 1, 32748])),
    ];
    let ifd = 8 + pixels.len();
    let mut tail_at = ifd + 2 + 12 * entries.len() + 4;
    let (mut head, mut tail) = (be16(&[entries.len() as u16]), Vec::new());
    for (tag, kind, count, mut value) in entries {
        head.extend(be16(&[tag, kind]));
        head.extend(long(count));
        if value.len() <= 4 {
            value.resize(4, 0);
            head.extend(value);
        } else {
            head.extend(long(tail_at as u32));
            tail_at += value.len();
            tail.extend(value);
        }
    }
    [
        b"MM\0*".to_vec(),
        long(ifd as u32),
        pixels,
        head,
        long(0),
        tail,
    ]
    .concat()
}

#[test]
fn big_endian_sixteen_bit() {
    for predictor in [false, true] {
        let m = open_bytes("bigendian", &big_endian_rgb16(predictor)).unwrap();
        assert_all(&m, [5, 3]);
    }
}

#[test]
fn unsupported_forms_are_typed_errors() {
    let base = Tif::default();
    let cases = [
        Tif {
            planar: 2,
            rows_per_strip: 3,
            chunks: Some(vec![vec![0; 15]; 3]),
            ..base.clone()
        },
        // float, signed, grey, palette, CMYK, raw YCbCr, 32 bit
        Tif {
            sample_format: 3,
            ..base.clone()
        },
        Tif {
            sample_format: 2,
            ..base.clone()
        },
        Tif {
            samples: 1,
            photometric: 1,
            ..base.clone()
        },
        Tif {
            samples: 1,
            photometric: 3,
            ..base.clone()
        },
        Tif {
            samples: 4,
            photometric: 5,
            ..base.clone()
        },
        Tif {
            photometric: 6,
            ..base.clone()
        },
        Tif {
            bits: 32,
            ..base.clone()
        },
        // sparse tile
        Tif {
            tile: Some([16, 16]),
            chunks: Some(vec![vec![]]),
            ..base.clone()
        },
    ];
    for (i, t) in cases.iter().enumerate() {
        let e = t.open("unsupported").unwrap_err();
        assert!(matches!(e, OrthoError::Unsupported(_)), "case {i}: {e:?}");
    }
}

#[test]
fn over_limit_headers_are_refused_before_allocating() {
    let huge = |size: [u32; 2], tile: Option<[u32; 2]>| Tif {
        size,
        tile,
        rows_per_strip: u32::MAX,
        chunks: Some(vec![vec![0; 8]]),
        ..Tif::default()
    };
    for t in [
        // 4.8 GB decoded
        huge([40_000, 40_000], None),
        huge([u32::MAX, 1], None),
        huge([1, u32::MAX], None),
        huge([16, 16], Some([1 << 17, 16])),
    ] {
        assert_eq!(t.open("huge").unwrap_err(), OrthoError::TooLarge);
    }
}

#[test]
fn missing_garbage_and_truncated_files() {
    assert!(matches!(
        Orthomosaic::open(&scratch("missing"), EPSG),
        Err(OrthoError::Io(_))
    ));
    assert_eq!(
        open_bytes("garbage", b"not a tiff").unwrap_err(),
        OrthoError::Corrupt
    );
    assert!(open_bytes("empty", &[]).is_err());
    let whole = sample_bytes();
    // the directory is last: every cut loses part of it
    for len in 0..whole.len() {
        assert!(open_bytes("cut", &whole[..len]).is_err(), "length {len}");
    }
    assert!(open_bytes("whole", &whole).is_ok());
}

fn sample_bytes() -> Vec<u8> {
    Tif {
        size: [20, 18],
        compression: 5,
        tile: Some([16, 16]),
        nodata: Some("0"),
        ..Tif::default()
    }
    .bytes("sample")
}

proptest! {
    #[test]
    fn random_bytes_never_panic(mut b in prop::collection::vec(any::<u8>(), 0..400), head in any::<bool>()) {
        if head && b.len() >= 8 {
            b[..8].copy_from_slice(&[b'I', b'I', 42, 0, 8, 0, 0, 0]);
        }
        let _ = open_bytes("random", &b);
    }

    #[test]
    fn damaged_files_never_panic(
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6),
        deflate in any::<bool>(),
    ) {
        let mut b = if deflate {
            Tif { compression: 8, ..Tif::default() }.bytes("damage-src")
        } else {
            sample_bytes()
        };
        for (at, v) in changes {
            let i = at.index(b.len());
            b[i] = v;
        }
        if let Ok(m) = open_bytes("damaged", &b) {
            let _ = m.sample(E0 + 1.0, N0 - 1.0);
        }
    }
}

/// `cargo test --release -p rustation-camera --test ortho -- --ignored --nocapture`. With
/// `ORTHO_READ_ONLY` set, the file of an earlier run is reused (to measure memory of the read).
#[test]
#[ignore = "timing: writes and reads a 1.2 GB raster"]
fn time_20000_square() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ortho-big.tif");
    if std::env::var_os("ORTHO_READ_ONLY").is_none() {
        Tif {
            size: [20_000, 20_000],
            compression: 8,
            predictor: true,
            tile: Some([256, 256]),
            pixel: |col, row, c| ((col / 3 + row / 5 + u32::from(c)) % 251) as u16,
            ..Tif::default()
        }
        .write(&path);
    }
    let start = std::time::Instant::now();
    let m = Orthomosaic::open(&path, EPSG).unwrap();
    println!(
        "open: {:.2} s, file {} MB",
        start.elapsed().as_secs_f64(),
        fs::metadata(&path).unwrap().len() / 1_000_000
    );
    assert!(m.sample(E0 + 1.0, N0 - 1.0).is_some());
}
