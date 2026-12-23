//! LAS 1.4 (PDRF 6/7) and LAZ streaming writer, LAS/LAZ recompression and merging, and a
//! decimating reader and a thinned copy for display.
//! See `SPEC.md`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::fmt;
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use rustation_time::GpsTime;

mod convert;
mod merge;
mod read;
mod view;
pub use convert::convert;
pub use merge::{Merged, merge};
pub use read::{Cloud, CloudPoint, read_cloud};
pub use view::ViewSample;

/// Coordinate scale of all three axes, in metres.
pub const SCALE_M: f64 = 0.001;
/// Largest error of a stored coordinate against the value given: half a scale step plus
/// `f64` rounding headroom for coordinates up to about 1e7 m.
pub const QUANTIZATION_TOL_M: f64 = SCALE_M / 2.0 + 1e-8;

/// GPST nanoseconds of "Adjusted Standard GPS Time" zero: GPS time minus 1e9 seconds.
const ADJUSTED_GPS_OFFSET_NS: i64 = 1_000_000_000_000_000_000;
const NS_PER_S: f64 = 1e9;
/// LAS 1.4 scan angle unit, degrees. `las` truncates `deg / 0.006_f32` to `i16`.
const SCAN_STEP_DEG: f64 = 0.006;
const SCAN_STEP_F32: f32 = 0.006;
/// LAS 1.4 valid scan angle range, in units of `SCAN_STEP_DEG`.
const SCAN_UNITS_MAX: f64 = 30_000.0;
const MAX_RETURNS: u8 = 15;
/// Header offset of the legacy u32 point count, followed by five legacy u32 per-return counts.
const LEGACY_COUNTS_OFFSET: u64 = 107;
const LEGACY_COUNTS_LEN: usize = 24;

/// One point. Coordinates are map metres in the CRS named by [`Options::wkt`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub gps_time: GpsTime,
    pub intensity: u16,
    /// 1..=15.
    pub return_number: u8,
    /// `return_number..=15`.
    pub number_of_returns: u8,
    /// Radians; stored as `i16` in units of 0.006 degrees, within +-30000 units.
    pub scan_angle_rad: f64,
    pub point_source_id: u16,
    /// Must be `Some` when [`Options::color`] is set and `None` otherwise.
    pub rgb: Option<[u16; 3]>,
}

/// Writer configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// `false` writes PDRF 6, `true` writes PDRF 7 (RGB).
    pub color: bool,
    /// Coordinate offset in metres, chosen by the caller.
    pub offset_m: [f64; 3],
    /// OGC WKT of the CRS (required by LAS 1.4 PDRF 6+).
    pub wkt: String,
    /// File creation (year, day of year starting at 1). Never taken from the wall clock, so output is deterministic.
    pub creation_date: (u16, u16),
}

/// Result of [`Writer::finish`]. `min` and `max` are the exact extremes of the points given
/// (zeros when there are none); the header stores them widened to the 1 mm grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub points: u64,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

/// Read or write error. Never carries point values, only the index of the offending point.
#[derive(Debug)]
pub enum LasioError {
    /// Point number `index` (counting accepted points from 0) is invalid.
    Point {
        index: u64,
        reason: &'static str,
    },
    /// Invalid options, path, or misuse of the writer.
    Options(&'static str),
    Io {
        path: PathBuf,
        source: io::Error,
    },
    /// Failure inside the LAS/LAZ library.
    Backend {
        path: PathBuf,
        reason: &'static str,
    },
    /// The progress callback of [`read_cloud`], [`convert`] or [`merge`] asked to stop.
    Cancelled,
}

impl fmt::Display for LasioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Point { index, reason } => write!(f, "point {index}: {reason}"),
            Self::Options(reason) => write!(f, "{reason}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Backend { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for LasioError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

type Inner = las::Writer<BufWriter<File>>;

/// Streaming LAS/LAZ writer: each point goes straight to the `las` writer, nothing is kept.
pub struct Writer {
    inner: Option<Inner>,
    path: PathBuf,
    color: bool,
    offset: [f64; 3],
    next_index: u64,
    /// Set when las failed mid-write: its header counts may include a lost point.
    poisoned: bool,
}

impl Writer {
    /// Creates `path`. The extension (case-insensitive) selects LAZ (`.laz`) or LAS (`.las`).
    pub fn create(path: impl AsRef<Path>, options: Options) -> Result<Self, LasioError> {
        let path = path.as_ref().to_path_buf();
        let laz = match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("laz") => true,
            Some("las") => false,
            _ => return Err(LasioError::Options("extension must be .las or .laz")),
        };
        if !options.offset_m.iter().all(|v| v.is_finite()) {
            return Err(LasioError::Options("offset must be finite"));
        }
        if options.wkt.trim().is_empty() || options.wkt.contains('\0') {
            return Err(LasioError::Options(
                "wkt must be non-empty and contain no NUL",
            ));
        }
        let header = build_header(&options, laz).map_err(|e| backend(&path, e))?;
        if header.date().is_none() {
            return Err(LasioError::Options("invalid creation date"));
        }
        let file = File::create(&path).map_err(|source| LasioError::Io {
            path: path.clone(),
            source,
        })?;
        let inner = las::Writer::new(BufWriter::new(file), header).map_err(|e| {
            // `File::create` made or emptied the file. A failed removal does not replace `e`.
            let _ = std::fs::remove_file(&path);
            backend(&path, e)
        })?;
        Ok(Self {
            inner: Some(inner),
            path,
            color: options.color,
            offset: options.offset_m,
            next_index: 0,
            poisoned: false,
        })
    }

    /// Validates and writes one point.
    pub fn write(&mut self, p: &Point) -> Result<(), LasioError> {
        if self.poisoned {
            return Err(LasioError::Options(
                "writer failed earlier; file is incomplete",
            ));
        }
        let converted = self.convert(p).map_err(|reason| LasioError::Point {
            index: self.next_index,
            reason,
        })?;
        let Some(inner) = self.inner.as_mut() else {
            return Err(LasioError::Options("writer already finished"));
        };
        if let Err(e) = inner.write_point(converted) {
            self.poisoned = true;
            return Err(backend(&self.path, e));
        }
        self.next_index += 1;
        Ok(())
    }

    /// Flushes the points, writes the final header and returns what was written.
    pub fn finish(mut self) -> Result<Summary, LasioError> {
        if self.poisoned {
            // Drop closes the file; it is incomplete and must not be reported as written.
            return Err(LasioError::Options(
                "writer failed earlier; file is incomplete",
            ));
        }
        let Some(inner) = self.inner.take() else {
            return Err(LasioError::Options("writer already finished"));
        };
        let header = inner.header();
        let points = header.number_of_points();
        let bounds = header.bounds();
        let (min, max) = if points == 0 {
            ([0.0; 3], [0.0; 3])
        } else {
            (
                [bounds.min.x, bounds.min.y, bounds.min.z],
                [bounds.max.x, bounds.max.y, bounds.max.z],
            )
        };
        let mut file = shut(inner).map_err(|e| backend(&self.path, e))?;
        // `las` fills the legacy 32-bit counts, but LAS 1.4 requires zero for PDRF 6+.
        let io_err = |source| LasioError::Io {
            path: self.path.clone(),
            source,
        };
        file.seek(SeekFrom::Start(LEGACY_COUNTS_OFFSET))
            .map_err(io_err)?;
        file.write_all(&[0; LEGACY_COUNTS_LEN]).map_err(io_err)?;
        file.flush().map_err(io_err)?;
        Ok(Summary { points, min, max })
    }

    fn convert(&self, p: &Point) -> Result<las::Point, &'static str> {
        for (v, o) in [
            (p.x, self.offset[0]),
            (p.y, self.offset[1]),
            (p.z, self.offset[2]),
        ] {
            let q = ((v - o) / SCALE_M).round();
            // Also false for NaN.
            if !(f64::from(i32::MIN) <= q && q <= f64::from(i32::MAX)) {
                return Err("coordinate not finite or outside i32 range");
            }
        }
        if !(1..=MAX_RETURNS).contains(&p.return_number) {
            return Err("return number outside 1..=15");
        }
        if !(p.return_number..=MAX_RETURNS).contains(&p.number_of_returns) {
            return Err("number of returns below return number or above 15");
        }
        if p.rgb.is_some() != self.color {
            return Err("rgb does not match the color option");
        }
        let gps_time = adjusted_gps_seconds(p.gps_time).ok_or("gps time out of range")?;
        let units = (p.scan_angle_rad.to_degrees() / SCAN_STEP_DEG).round();
        // Also false for NaN.
        if !(-SCAN_UNITS_MAX..=SCAN_UNITS_MAX).contains(&units) {
            return Err("scan angle not finite or outside +-30000 units");
        }
        Ok(las::Point {
            x: p.x,
            y: p.y,
            z: p.z,
            intensity: p.intensity,
            return_number: p.return_number,
            number_of_returns: p.number_of_returns,
            scan_angle: scan_angle_f32(units as i16),
            point_source_id: p.point_source_id,
            gps_time: Some(gps_time),
            color: p.rgb.map(|[r, g, b]| las::Color::new(r, g, b)),
            ..Default::default()
        })
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Unfinished writer: close the file so `las` does not panic in its own drop.
        if let Some(inner) = self.inner.take() {
            let _ = shut(inner);
        }
    }
}

/// Closes the writer and returns the file positioned at the start. If closing fails the
/// writer is leaked, because `las` would panic when dropping a writer that failed to close.
fn shut(mut w: Inner) -> las::Result<BufWriter<File>> {
    match w.close() {
        Ok(()) => w.into_inner(),
        Err(e) => {
            std::mem::forget(w);
            Err(e)
        }
    }
}

fn backend(path: &Path, e: las::Error) -> LasioError {
    match e {
        las::Error::Io(source) => LasioError::Io {
            path: path.to_path_buf(),
            source,
        },
        // `las` messages may contain point values, so only a static reason is kept.
        las::Error::LasZipError(_) => LasioError::Backend {
            path: path.to_path_buf(),
            reason: "LAZ compression error",
        },
        _ => LasioError::Backend {
            path: path.to_path_buf(),
            reason: "las library error",
        },
    }
}

fn build_header(o: &Options, laz: bool) -> las::Result<las::Header> {
    // Going through a raw header is the only way to set the date without depending on chrono.
    let raw = las::raw::Header {
        file_creation_year: o.creation_date.0,
        file_creation_day_of_year: o.creation_date.1,
        ..Default::default()
    };
    let mut b = las::Builder::new(raw)?;
    b.version = las::Version::new(1, 4);
    b.point_format = las::point::Format::new(if o.color { 7 } else { 6 })?;
    b.point_format.is_compressed = laz;
    b.gps_time_type = las::GpsTimeType::Standard;
    b.has_wkt_crs = true;
    b.system_identifier = "RUSTATION".to_string();
    b.generating_software = format!("rustation {}", env!("CARGO_PKG_VERSION"));
    let t = |offset| las::Transform {
        scale: SCALE_M,
        offset,
    };
    b.transforms = las::Vector {
        x: t(o.offset_m[0]),
        y: t(o.offset_m[1]),
        z: t(o.offset_m[2]),
    };
    let mut wkt = o.wkt.as_bytes().to_vec();
    wkt.push(0);
    b.vlrs.push(las::Vlr {
        user_id: "LASF_Projection".to_string(),
        record_id: 2112,
        description: "WKT CRS".to_string(),
        data: wkt,
    });
    b.into_header()
}

/// Adjusted Standard GPS Time: GPST seconds minus 1e9. The subtraction is done in integer
/// nanoseconds so the `f64` keeps about 0.1 us at present-day values.
fn adjusted_gps_seconds(t: GpsTime) -> Option<f64> {
    Some(t.as_ns().checked_sub(ADJUSTED_GPS_OFFSET_NS)? as f64 / NS_PER_S)
}

/// An `f32` that `las` truncates back to exactly `units` (it computes `(deg / 0.006) as i16`).
fn scan_angle_f32(units: i16) -> f32 {
    let mut x = f32::from(units) * SCAN_STEP_F32;
    // Step away from zero by one ulp until the truncating division lands on `units`.
    while (x / SCAN_STEP_F32) as i16 != units {
        x = f32::from_bits(x.to_bits() + 1);
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjusted_time_known_value() {
        // Week 2449, sow 527846.389659 s -> 1_481_683_046_389_659_000 ns since the GPS epoch.
        let t = GpsTime::from_week_tow_ms(2449, 0);
        assert_eq!(t.as_ns(), 2449 * 604_800 * 1_000_000_000);
        let t = GpsTime::from_ns(1_481_683_046_389_659_000);
        let got = adjusted_gps_seconds(t).unwrap();
        assert!((got - 481_683_046.389_659).abs() < 1.5e-7, "{got}");
        // Exactly 1e9 s after the GPS epoch is adjusted zero.
        assert_eq!(
            adjusted_gps_seconds(GpsTime::from_ns(ADJUSTED_GPS_OFFSET_NS)),
            Some(0.0)
        );
        assert_eq!(adjusted_gps_seconds(GpsTime::from_ns(i64::MIN)), None);
    }

    #[test]
    fn scan_angle_f32_hits_every_unit() {
        for units in i16::MIN..=i16::MAX {
            assert_eq!((scan_angle_f32(units) / SCAN_STEP_F32) as i16, units);
        }
    }
}
