//! Decimating LAS/LAZ reader for display. See `SPEC.md`.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use rustation_time::GpsTime;

use crate::{ADJUSTED_GPS_OFFSET_NS, LasioError, NS_PER_S, backend};

/// Points decoded per step; also the progress and cancel granularity. Large enough for the
/// parallel LAZ decompressor to work on several 50000-point chunks at once.
const BATCH_POINTS: usize = 200_000;
/// Bounds the decode buffer when a header declares very long records.
const BATCH_BYTES: usize = 16 << 20;

/// One kept point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudPoint {
    /// Metres relative to [`Cloud::origin`].
    pub pos: [f32; 3],
    /// Seconds since the GPS time of the first kept point; 0 without GPS time.
    pub time_s: f32,
    pub intensity: u16,
    pub return_number: u8,
    /// `point_source_id`.
    pub flight_line: u16,
    /// Zeros when [`Cloud::has_color`] is false.
    pub rgb: [u16; 3],
}

/// A decimated cloud. With no points in the file, `origin`, `min` and `max` are zeros.
#[derive(Debug, Clone, PartialEq)]
pub struct Cloud {
    /// Centre of the header bounds.
    pub origin: [f64; 3],
    /// Header bounds.
    pub min: [f64; 3],
    pub max: [f64; 3],
    /// Points in the file (header count), not the number kept.
    pub total: u64,
    pub has_color: bool,
    /// GPS time of `time_s == 0`; `None` without points or for GPS week time.
    pub time_origin: Option<GpsTime>,
    pub points: Vec<CloudPoint>,
}

/// Reads a `.las`/`.laz` file, keeping every k-th point so that at most `max_points` remain.
/// `progress(points_done, points_total)` runs before the first batch and after each one;
/// returning `false` stops with [`LasioError::Cancelled`].
pub fn read_cloud(
    path: impl AsRef<Path>,
    max_points: usize,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Cloud, LasioError> {
    let path = path.as_ref();
    if max_points == 0 {
        return Err(LasioError::Options("max_points must be at least 1"));
    }
    // `las` and `laz` can panic on corrupt input (arithmetic overflow, slice indexing).
    catch_unwind(AssertUnwindSafe(|| read(path, max_points, progress))).unwrap_or_else(|_| {
        Err(LasioError::Backend {
            path: path.to_path_buf(),
            reason: "corrupt file",
        })
    })
}

fn read(
    path: &Path,
    max_points: usize,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Cloud, LasioError> {
    let io_err = |source| LasioError::Io {
        path: path.to_path_buf(),
        source,
    };
    let bad = |reason| LasioError::Backend {
        path: path.to_path_buf(),
        reason,
    };
    let mut file = File::open(path).map_err(io_err)?;
    if !evlr_length_fits(&mut file).map_err(io_err)? {
        return Err(bad("extended record longer than the file"));
    }
    file.seek(SeekFrom::Start(0)).map_err(io_err)?;
    let mut reader = las::Reader::new(io::BufReader::new(file)).map_err(|e| backend(path, e))?;

    let header = reader.header();
    let total = header.number_of_points();
    let format = *header.point_format();
    let standard_time = header.gps_time_type() == las::GpsTimeType::Standard;
    let bounds = header.bounds();
    let t = header.transforms();
    let finite = [t.x, t.y, t.z]
        .iter()
        .all(|t| t.scale.is_finite() && t.offset.is_finite());
    let (mut min, mut max) = (
        [bounds.min.x, bounds.min.y, bounds.min.z],
        [bounds.max.x, bounds.max.y, bounds.max.z],
    );
    if total == 0 {
        (min, max) = ([0.0; 3], [0.0; 3]);
    } else if !finite
        || !(0..3).all(|i| min[i].is_finite() && max[i].is_finite() && min[i] <= max[i])
    {
        return Err(bad("invalid header bounds or transforms"));
    }
    let origin: [f64; 3] = std::array::from_fn(|i| min[i] / 2.0 + max[i] / 2.0);
    let mut cloud = Cloud {
        origin,
        min,
        max,
        total,
        has_color: format.has_color,
        time_origin: None,
        points: Vec::new(),
    };

    let step = total.div_ceil(max_points as u64).max(1);
    let batch = (BATCH_BYTES / usize::from(format.len()).max(1)).clamp(1, BATCH_POINTS) as u64;
    let mut data = las::PointDataBuilder::new()
        .for_header(reader.header())
        .build();
    let mut t0 = None;
    let mut done = 0u64;
    loop {
        if !progress(done, total) {
            return Err(LasioError::Cancelled);
        }
        if done >= total {
            return Ok(cloud);
        }
        let n = reader
            .fill_points(batch, &mut data)
            .map_err(|e| backend(path, e))?;
        if n == 0 || data.len() as u64 != n {
            return Err(bad("fewer points than the header count"));
        }
        // Index within this batch of the first point whose file index is a multiple of `step`.
        let first = ((step - done % step) % step) as usize;
        let keep = (n as usize).saturating_sub(first).div_ceil(step as usize);
        cloud
            .points
            .try_reserve(keep)
            .map_err(|_| bad("not enough memory"))?;
        let (mut x, mut y, mut z) = (data.x(), data.y(), data.z());
        let mut intensity = data.intensity();
        let mut returns = data.return_number();
        let mut source = data.point_source_id();
        let mut time = data.gps_time();
        let mut rgb = data.rgb();
        let mut skip = first;
        for _ in 0..keep {
            let (Some(x), Some(y), Some(z), Some(intensity), Some(return_number), Some(line)) = (
                x.nth(skip),
                y.nth(skip),
                z.nth(skip),
                intensity.nth(skip),
                returns.nth(skip),
                source.nth(skip),
            ) else {
                return Err(bad("short point buffer"));
            };
            let pos = [
                (x - origin[0]) as f32,
                (y - origin[1]) as f32,
                (z - origin[2]) as f32,
            ];
            if !pos.iter().all(|v| v.is_finite()) {
                return Err(bad("coordinate not finite"));
            }
            let t = time
                .as_mut()
                .and_then(|i| i.nth(skip))
                .filter(|t| t.is_finite());
            if t0.is_none() {
                t0 = t;
                cloud.time_origin = t.filter(|_| standard_time).and_then(gps_time);
            }
            let color = rgb.as_mut().and_then(|i| i.nth(skip));
            cloud.points.push(CloudPoint {
                pos,
                time_s: t.zip(t0).map_or(0.0, |(t, t0)| (t - t0) as f32),
                intensity,
                return_number,
                flight_line: line,
                rgb: color.map_or([0; 3], |(r, g, b)| [r, g, b]),
            });
            skip = step as usize - 1;
        }
        done += n;
    }
}

/// Adjusted Standard GPS Time back to [`GpsTime`].
fn gps_time(adjusted_s: f64) -> Option<GpsTime> {
    // The float-to-int cast saturates, and the checked add then rejects it.
    let ns = ((adjusted_s * NS_PER_S).round() as i64).checked_add(ADJUSTED_GPS_OFFSET_NS)?;
    Some(GpsTime::from_ns(ns))
}

/// `las` allocates the declared length of the first extended VLR before reading it, and a
/// failed allocation aborts the process, so the length is checked against the file first.
fn evlr_length_fits(file: &mut File) -> io::Result<bool> {
    let len = file.metadata()?.len();
    let mut head = Vec::new();
    file.by_ref().take(247).read_to_end(&mut head)?;
    // Version minor at 25; start of first EVLR at 235, EVLR count at 243 (LAS 1.4).
    if head.len() < 247 || !head.starts_with(b"LASF") || head[25] < 4 || head[243..247] == [0; 4] {
        return Ok(true);
    }
    let mut start = [0; 8];
    start.copy_from_slice(&head[235..243]);
    // The record length sits 20 bytes into the EVLR header.
    let Some(at) = u64::from_le_bytes(start)
        .checked_add(20)
        .filter(|&at| at < len)
    else {
        return Ok(true); // `las` fails on end of file there.
    };
    file.seek(SeekFrom::Start(at))?;
    let mut record_len = Vec::new();
    file.by_ref().take(8).read_to_end(&mut record_len)?;
    Ok(<[u8; 8]>::try_from(record_len).map_or(true, |b| u64::from_le_bytes(b) <= len))
}
