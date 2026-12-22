//! Colour from a GeoTIFF orthomosaic held in memory: nearest pixel at a map position.
//! Georeferencing rules and supported pixel formats: `SPEC.md` ("Ortomosaik").

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use tiff::decoder::{ChunkType, Decoder, Limits};
use tiff::tags::{CompressionMethod, SampleFormat, Tag};
use tiff::{ColorType, TiffError};

use crate::tolerance::SINGULAR_REL;

/// Largest decoded raster (3 or 4 bytes per pixel) and largest decoded strip or tile, bytes.
// shortcut: the whole raster is in memory; reading by window is v0.2.
pub const MAX_DECODED_BYTES: u64 = 4 << 30;
/// Longest side of the raster: bounds the row buffers the decoder allocates on its own.
const MAX_SIDE_PX: u32 = 1 << 20;
const MAX_TILE_SIDE_PX: u32 = 1 << 16;
const MAX_SAMPLES: u16 = 16;
/// Default frame size limit of `zune-jpeg`, pixels per side.
const MAX_JPEG_SIDE_PX: u32 = 1 << 14;
/// Marker segments searched for the frame header of a JPEG strip or tile.
const MAX_JPEG_SEGMENTS: usize = 64;

const KEY_RASTER_TYPE: u16 = 1025;
const KEY_PROJECTED_CRS: u16 = 3072;
const RASTER_PIXEL_IS_AREA: u16 = 1;
const RASTER_PIXEL_IS_POINT: u16 = 2;
const USER_DEFINED: u16 = 32767;

/// Error of [`Orthomosaic::open`]. Never holds file content other than the EPSG code, nor a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrthoError {
    Io(io::ErrorKind),
    /// Not a TIFF, truncated, or inconsistent.
    Corrupt,
    Unsupported(&'static str),
    Georeference(&'static str),
    /// `found` is `None` without a `ProjectedCRSGeoKey`.
    Crs {
        found: Option<u16>,
        expected: u32,
    },
    TooLarge,
    OutOfMemory,
}

impl std::fmt::Display for OrthoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Io(kind) => write!(f, "cannot read the file: {kind}"),
            Self::Corrupt => f.write_str("not a readable TIFF (corrupt or truncated)"),
            Self::Unsupported(what) => write!(f, "unsupported TIFF: {what}"),
            Self::Georeference(what) => write!(f, "unusable GeoTIFF georeferencing: {what}"),
            Self::Crs { found, expected } => {
                match found {
                    None => f.write_str("the file has no projected CRS code")?,
                    Some(USER_DEFINED) => f.write_str("the file CRS is user-defined (32767)")?,
                    Some(c) => write!(f, "the file CRS is EPSG:{c}")?,
                }
                write!(
                    f,
                    ", the output is EPSG:{expected}; reprojection is not supported"
                )
            }
            Self::TooLarge => write!(
                f,
                "the orthomosaic exceeds the limit of {} GiB decoded (or {MAX_SIDE_PX} pixels per side)",
                MAX_DECODED_BYTES >> 30
            ),
            Self::OutOfMemory => f.write_str("not enough memory for the orthomosaic"),
        }
    }
}

impl std::error::Error for OrthoError {}

impl From<TiffError> for OrthoError {
    fn from(e: TiffError) -> Self {
        match e {
            TiffError::UnsupportedError(_) => Self::Unsupported("TIFF feature or compression"),
            TiffError::LimitsExceeded => Self::TooLarge,
            _ => Self::Corrupt,
        }
    }
}

/// A decoded orthomosaic.
pub struct Orthomosaic {
    width: u32,
    height: u32,
    /// 3 (RGB) or 4 (RGB and a validity byte, 0 = no data).
    bytes_per_pixel: usize,
    data: Vec<u8>,
    georef: Georef,
}

struct Georef {
    /// Easting and northing of raster coordinate (0, 0).
    origin: [f64; 2],
    /// Map offset from `origin` to raster coordinates (column, row), row-major 2 x 2.
    inverse: [f64; 4],
    /// 0.5 for `PixelIsPoint`: pixel centres lie on integer raster coordinates.
    shift: f64,
}

impl std::fmt::Debug for Orthomosaic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The georeference is a position of the survey site.
        f.write_str("Orthomosaic(..)")
    }
}

impl Orthomosaic {
    /// Reads the first (full resolution) image; its CRS must be `epsg`.
    pub fn open(path: &Path, epsg: u32) -> Result<Self, OrthoError> {
        let file = File::open(path).map_err(|e| OrthoError::Io(e.kind()))?;
        // `tiff` and its codecs hold `assert!` and `unwrap` that a corrupt file may reach.
        catch_unwind(AssertUnwindSafe(|| read(BufReader::new(file), epsg)))
            .unwrap_or(Err(OrthoError::Corrupt))
    }

    /// Nearest pixel at a map position; `None` outside the raster or without data.
    pub fn sample(&self, easting: f64, northing: f64) -> Option<[u8; 3]> {
        let g = &self.georef;
        let (de, dn) = (easting - g.origin[0], northing - g.origin[1]);
        let col = g.inverse[0] * de + g.inverse[1] * dn + g.shift;
        let row = g.inverse[2] * de + g.inverse[3] * dn + g.shift;
        let inside = |v: f64, n: u32| v >= 0.0 && v < f64::from(n);
        if !(inside(col, self.width) && inside(row, self.height)) {
            return None;
        }
        let at = (row as usize * self.width as usize + col as usize) * self.bytes_per_pixel;
        let px = self.data.get(at..at + self.bytes_per_pixel)?;
        match *px {
            [r, g, b] => Some([r, g, b]),
            [r, g, b, valid] if valid != 0 => Some([r, g, b]),
            _ => None,
        }
    }
}

type Tiff = Decoder<BufReader<File>>;

fn doubles(d: &mut Tiff, tag: Tag) -> Result<Option<Vec<f64>>, OrthoError> {
    Ok(d.find_tag(tag)?.map(|v| v.into_f64_vec()).transpose()?)
}

fn georeference(d: &mut Tiff, epsg: u32) -> Result<Georef, OrthoError> {
    let bad = OrthoError::Georeference;
    let keys = d
        .find_tag(Tag::GeoKeyDirectoryTag)?
        .map(|v| v.into_u16_vec())
        .transpose()?
        .ok_or(bad("no GeoKeyDirectory (not a GeoTIFF)"))?;
    let count = usize::from(*keys.get(3).ok_or(bad("short GeoKeyDirectory"))?);
    let entries = keys
        .get(4..4 + 4 * count)
        .ok_or(bad("short GeoKeyDirectory"))?;
    // Both keys are SHORT values stored in the entry itself (location 0).
    let key = |id: u16| {
        entries
            .as_chunks::<4>()
            .0
            .iter()
            .find(|e| e[0] == id)
            .map(|e| {
                if e[1] == 0 {
                    Ok(e[3])
                } else {
                    Err(bad("GeoKey value is not inline"))
                }
            })
            .transpose()
    };
    let found = key(KEY_PROJECTED_CRS)?;
    if found.is_none_or(|c| c == USER_DEFINED || u32::from(c) != epsg) {
        return Err(OrthoError::Crs {
            found,
            expected: epsg,
        });
    }
    let shift = match key(KEY_RASTER_TYPE)? {
        None | Some(RASTER_PIXEL_IS_AREA) => 0.0,
        Some(RASTER_PIXEL_IS_POINT) => 0.5,
        Some(_) => return Err(bad("unknown raster type")),
    };

    let scale = doubles(d, Tag::ModelPixelScaleTag)?;
    let tie = doubles(d, Tag::ModelTiepointTag)?;
    let matrix = doubles(d, Tag::ModelTransformationTag)?;
    // easting = a col + b row + c, northing = d col + e row + f.
    let [a, b, c, dd, e, f] = match (scale, tie, matrix) {
        (None, None, Some(m)) => {
            let m: [f64; 16] = m.try_into().map_err(|_| bad("transformation size"))?;
            [m[0], m[1], m[3], m[4], m[5], m[7]]
        }
        (Some(s), Some(t), None) => {
            let (Some(&[sx, sy]), Some(&[i, j, _, x, y, _])) =
                (s.first_chunk::<2>(), t.first_chunk::<6>())
            else {
                return Err(bad("pixel scale or tie point size"));
            };
            // The specification reads a negative scale as a mirrored raster, GDAL by default as
            // a north-up one written wrongly: refuse rather than guess.
            if !(sx > 0.0 && sy > 0.0) {
                return Err(bad("pixel scale is not positive (ambiguous orientation)"));
            }
            [sx, 0.0, x - i * sx, 0.0, -sy, y + j * sy]
        }
        _ => {
            return Err(bad(
                "need either a transformation, or a pixel scale and a tie point",
            ));
        }
    };
    let det = a * e - b * dd;
    let regular = det.abs() > SINGULAR_REL * ((a * e).abs() + (b * dd).abs());
    let inverse = [e / det, -b / det, -dd / det, a / det];
    if !(regular && inverse.iter().chain(&[c, f]).all(|v| v.is_finite())) {
        return Err(bad("singular or non-finite transformation"));
    }
    Ok(Georef {
        origin: [c, f],
        inverse,
        shift,
    })
}

/// GDAL_NODATA as a sample value; a number no unsigned sample can equal gives `None`.
fn no_data(d: &mut Tiff) -> Result<Option<u16>, OrthoError> {
    let Some(value) = d.find_tag(Tag::GdalNodata)? else {
        return Ok(None);
    };
    let text = value.into_string()?;
    let number = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    Ok(number
        .parse::<f64>()
        .ok()
        // exact: a fraction or an out-of-range value equals no sample
        .filter(|&v| f64::from(v as u16).total_cmp(&v).is_eq())
        .map(|v| v as u16))
}

/// Full-range BT.601 (JFIF), the convention of JPEG data.
fn ycbcr_to_rgb([y, cb, cr]: [u16; 3]) -> [u16; 3] {
    let (y, cb, cr) = (f64::from(y), f64::from(cb) - 128.0, f64::from(cr) - 128.0);
    [
        y + 1.402 * cr,
        y - 0.344_136 * cb - 0.714_136 * cr,
        y + 1.772 * cb,
    ]
    .map(|v| v.round().clamp(0.0, 255.0) as u16)
}

/// `(width, height)` in the frame header of the JPEG stream of `len` bytes at `offset`.
fn jpeg_frame_size(file: &mut BufReader<File>, offset: u64, len: u64) -> Option<(u32, u32)> {
    fn bytes<const N: usize>(r: &mut impl Read) -> Option<[u8; N]> {
        let mut b = [0; N];
        r.read_exact(&mut b).ok()?;
        Some(b)
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut r = file.take(len);
    if bytes(&mut r)? != [0xff, 0xd8] {
        return None;
    }
    for _ in 0..MAX_JPEG_SEGMENTS {
        let [0xff, mut marker] = bytes(&mut r)? else {
            return None;
        };
        // fill bytes before a marker
        while marker == 0xff {
            [marker] = bytes(&mut r)?;
        }
        let body = u16::from_be_bytes(bytes(&mut r)?).checked_sub(2)?;
        // SOF0..SOF15 without DHT, JPG and DAC
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            let [_, h0, h1, w0, w1] = bytes(&mut r)?;
            let side = |b| u32::from(u16::from_be_bytes(b));
            return Some((side([w0, w1]), side([h0, h1])));
        }
        io::copy(&mut (&mut r).take(body.into()), &mut io::sink()).ok()?;
    }
    None
}

/// `a * b * c` as a buffer length within [`MAX_DECODED_BYTES`].
fn decoded_len(a: u32, b: u32, c: usize) -> Result<usize, OrthoError> {
    u64::from(a)
        .checked_mul(u64::from(b))
        .and_then(|n| n.checked_mul(c as u64))
        .filter(|&n| n <= MAX_DECODED_BYTES)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(OrthoError::TooLarge)
}

fn zeroed(buf: &mut Vec<u8>, len: usize) -> Result<(), OrthoError> {
    buf.clear();
    buf.try_reserve_exact(len)
        .map_err(|_| OrthoError::OutOfMemory)?;
    buf.resize(len, 0);
    Ok(())
}

fn read(file: BufReader<File>, epsg: u32) -> Result<Orthomosaic, OrthoError> {
    let mut limits = Limits::default();
    // One strip may hold the whole raster.
    limits.intermediate_buffer_size = usize::try_from(MAX_DECODED_BYTES).unwrap_or(usize::MAX);
    let mut d = Decoder::new(file)?.with_limits(limits);
    let georef = georeference(&mut d, epsg)?;

    let (width, height) = d.dimensions()?;
    if width > MAX_SIDE_PX || height > MAX_SIDE_PX {
        return Err(OrthoError::TooLarge);
    }
    let compression: u16 = d.find_tag_unsigned(Tag::Compression)?.unwrap_or(1);
    // `out`: samples per pixel the decoder delivers; `bytes`: per sample.
    let (out, bytes, ycbcr) = match d.colortype()? {
        ColorType::RGB(8) => (3, 1, false),
        ColorType::RGB(16) => (3, 2, false),
        ColorType::RGBA(8) => (4, 1, false),
        ColorType::RGBA(16) => (4, 2, false),
        // The decoder returns the JPEG components unconverted.
        ColorType::YCbCr(8) if compression == CompressionMethod::ModernJPEG.to_u16() => {
            (3, 1, true)
        }
        _ => return Err(OrthoError::Unsupported("pixels are not 8/16-bit RGB(A)")),
    };
    let samples: u16 = d.find_tag_unsigned(Tag::SamplesPerPixel)?.unwrap_or(1);
    if samples > MAX_SAMPLES {
        return Err(OrthoError::Unsupported("too many samples per pixel"));
    }
    if d.find_tag_unsigned(Tag::PlanarConfiguration)?
        .unwrap_or(1_u16)
        != 1
    {
        return Err(OrthoError::Unsupported("planar sample layout"));
    }
    // Extra samples are the last ones. `tiff` takes a fourth sample for alpha even when nothing
    // declares it, and sees a declared alpha only as the first extra sample.
    let extra = d
        .find_tag_unsigned_vec::<u16>(Tag::ExtraSamples)?
        .unwrap_or_default();
    let first_extra = usize::from(samples).saturating_sub(extra.len());
    let mut alpha = false;
    for (i, &kind) in extra.iter().enumerate() {
        // 1: associated alpha, 2: unassociated alpha
        if matches!(kind, 1 | 2) {
            if first_extra + i != 3 {
                return Err(OrthoError::Unsupported("alpha is not the fourth sample"));
            }
            alpha = true;
        }
    }
    // `tiff` 0.11 applies the predictor with the wrong stride when it drops extra samples.
    if usize::from(samples) != out && d.find_tag_unsigned(Tag::Predictor)?.unwrap_or(1_u16) != 1 {
        return Err(OrthoError::Unsupported(
            "predictor with unused extra samples",
        ));
    }
    let nodata = no_data(&mut d)?;
    let bpp: usize = if alpha || nodata.is_some() { 4 } else { 3 };
    let total = decoded_len(width, height, bpp)?;

    let tiled = d.get_chunk_type() == ChunkType::Tile;
    let counts_tag = if tiled {
        Tag::TileByteCounts
    } else {
        Tag::StripByteCounts
    };
    let (chunk_w, chunk_h) = d.chunk_dimensions();
    if tiled && chunk_w.max(chunk_h) > MAX_TILE_SIDE_PX {
        return Err(OrthoError::TooLarge);
    }
    let jpeg = compression == CompressionMethod::ModernJPEG.to_u16();
    // Tiles are coded at their full size, strips end with the image.
    let (coded_w, coded_h) = if tiled {
        (chunk_w, chunk_h)
    } else {
        (width, chunk_h.min(height))
    };
    if jpeg && coded_w.max(coded_h) > MAX_JPEG_SIDE_PX {
        return Err(OrthoError::Unsupported(
            "JPEG strips or tiles over 16384 pixels per side are not supported, \
             save the file as tiled",
        ));
    }
    let offsets_tag = if tiled {
        Tag::TileOffsets
    } else {
        Tag::StripOffsets
    };
    let offsets = d
        .find_tag_unsigned_vec::<u64>(offsets_tag)?
        .ok_or(OrthoError::Corrupt)?;
    let counts = d
        .find_tag_unsigned_vec::<u64>(counts_tag)?
        .ok_or(OrthoError::Corrupt)?;
    // A sparse file marks empty blocks with length 0; uncompressed, those would read as pixels.
    if counts.contains(&0) {
        return Err(OrthoError::Unsupported(
            "sparse file (empty strips or tiles)",
        ));
    }
    // Also yields the sample format, before the raster is allocated.
    if d.image_chunk_buffer_layout(0)?.sample_format != SampleFormat::Uint {
        return Err(OrthoError::Unsupported("samples are not unsigned integers"));
    }

    let mut data = Vec::new();
    zeroed(&mut data, total)?;
    let mut buf = Vec::new();
    // Not `strip_count`: it overflows on the "one strip" value `RowsPerStrip = 2^32 - 1`.
    let across = width.div_ceil(chunk_w);
    let chunks = across
        .checked_mul(height.div_ceil(chunk_h))
        .ok_or(OrthoError::TooLarge)?;
    let row_bytes = width as usize * bpp;
    for i in 0..chunks {
        let (w, h) = d.chunk_data_dimensions(i);
        let len = decoded_len(w, h, out * bytes)?;
        if d.image_chunk_buffer_layout(i)?.len != len {
            return Err(OrthoError::Corrupt);
        }
        // The decoder takes the JPEG rows as they come: a frame of another width would shear.
        if jpeg {
            let (Some(&offset), Some(&count)) = (offsets.get(i as usize), counts.get(i as usize))
            else {
                return Err(OrthoError::Corrupt);
            };
            let fits = jpeg_frame_size(d.inner(), offset, count)
                .is_some_and(|(fw, fh)| fw == chunk_w && (h..=chunk_h).contains(&fh));
            if !fits {
                return Err(OrthoError::Corrupt);
            }
        }
        zeroed(&mut buf, len)?;
        d.read_chunk_bytes(i, &mut buf)?;

        let x = (i % across) as usize * chunk_w as usize;
        let y = (i / across) as usize * chunk_h as usize;
        for (r, src) in buf.chunks_exact(w as usize * out * bytes).enumerate() {
            let start = (y + r) * row_bytes + x * bpp;
            let dst = data
                .get_mut(start..start + w as usize * bpp)
                .ok_or(OrthoError::Corrupt)?;
            // Plain 8-bit RGB without no-data: the rows are already in the stored form.
            if (out, bytes, bpp, ycbcr) == (3, 1, 3, false) {
                dst.copy_from_slice(src);
                continue;
            }
            for (s, t) in src.chunks_exact(out * bytes).zip(dst.chunks_exact_mut(bpp)) {
                let sample = |c: usize| {
                    if bytes == 2 {
                        u16::from_ne_bytes([s[2 * c], s[2 * c + 1]])
                    } else {
                        u16::from(s[c])
                    }
                };
                let mut rgb = [sample(0), sample(1), sample(2)];
                if ycbcr {
                    rgb = ycbcr_to_rgb(rgb);
                }
                for (t, v) in t.iter_mut().zip(rgb) {
                    // 16 bit: the high byte.
                    *t = (v >> (8 * (bytes - 1))) as u8;
                }
                if bpp == 4 {
                    let transparent = alpha && sample(3) == 0;
                    let empty = nodata.is_some_and(|n| rgb.iter().all(|&v| v == n));
                    t[3] = u8::from(!(transparent || empty));
                }
            }
        }
    }
    Ok(Orthomosaic {
        width,
        height,
        bytes_per_pixel: bpp,
        data,
        georef,
    })
}
