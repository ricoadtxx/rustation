//! Decimating LAS/LAZ reader for display. See `SPEC.md`.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use rustation_time::GpsTime;

use crate::{ADJUSTED_GPS_OFFSET_NS, LasioError, NS_PER_S, backend};

/// Points decoded per step; also the progress and cancel granularity. Large enough for the
/// parallel LAZ decompressor to work on several 50000-point chunks at once.
pub(crate) const BATCH_POINTS: usize = 200_000;
/// Bounds the decode buffer when a header declares very long records.
const BATCH_BYTES: usize = 16 << 20;
/// Largest `offset to point data`, and largest padding between the points and the first
/// extended record: `las` reads both into memory.
const MAX_PREAMBLE_BYTES: u64 = 16 << 20;
/// Largest first extended record; `las` allocates its declared length before reading it.
const MAX_EVLR_BYTES: u64 = 64 << 20;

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
/// The header bounds are not used: other programs write them wrong.
#[derive(Debug, Clone, PartialEq)]
pub struct Cloud {
    /// The first kept point, rounded to whole metres.
    pub origin: [f64; 3],
    /// Bounds of the kept points.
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
    if let Some(reason) = check_header(&mut file).map_err(io_err)? {
        return Err(bad(reason));
    }
    file.seek(SeekFrom::Start(0)).map_err(io_err)?;
    let mut reader = las::Reader::new(io::BufReader::new(file)).map_err(|e| backend(path, e))?;

    let header = reader.header();
    let total = header.number_of_points();
    let format = *header.point_format();
    let standard_time = header.gps_time_type() == las::GpsTimeType::Standard;
    let mut cloud = Cloud {
        origin: [0.0; 3],
        min: [0.0; 3],
        max: [0.0; 3],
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
            let xyz = [x, y, z];
            if cloud.points.is_empty() {
                cloud.origin = xyz.map(f64::round);
                (cloud.min, cloud.max) = (xyz, xyz);
            }
            for (i, v) in xyz.into_iter().enumerate() {
                cloud.min[i] = cloud.min[i].min(v);
                cloud.max[i] = cloud.max[i].max(v);
            }
            let pos: [f32; 3] = std::array::from_fn(|i| (xyz[i] - cloud.origin[i]) as f32);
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
    let ns = (adjusted_s * NS_PER_S).round();
    // A float-to-int cast saturates, so the range is checked first. Also false for NaN.
    if !(ns >= i64::MIN as f64 && ns < i64::MAX as f64) {
        return None;
    }
    Some(GpsTime::from_ns(
        (ns as i64).checked_add(ADJUSTED_GPS_OFFSET_NS)?,
    ))
}

fn bytes_at<const N: usize>(file: &mut File, at: u64) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Checks every size `las` 0.11 trusts while reading the header, before it reads anything:
/// the VLRs, the bytes up to the point data, the padding after uncompressed points and the
/// first extended record (the only one it reads). `Some` is the reason to reject the file.
pub(crate) fn check_header(file: &mut File) -> io::Result<Option<&'static str>> {
    let len = file.metadata()?.len();
    // 227 bytes is the smallest header (LAS 1.0 to 1.2).
    if len < 227 {
        return Ok(Some("file shorter than a LAS header"));
    }
    let head: [u8; 227] = bytes_at(file, 0)?;
    let le = |at: usize, n: usize| {
        head[at..at + n]
            .iter()
            .rev()
            .fold(0u64, |v, &b| v << 8 | u64::from(b))
    };
    let (major, minor) = (head[24], head[25]);
    if !head.starts_with(b"LASF") || major != 1 {
        return Ok(Some("not a LAS 1.x file"));
    }
    let smallest = match minor {
        0..=2 => 227,
        3 => 235,
        _ => 375,
    };
    let (header_size, offset, vlrs) = (le(94, 2), le(96, 4), le(100, 4));
    if header_size < smallest || offset > len || offset > MAX_PREAMBLE_BYTES {
        return Ok(Some("invalid header size or offset to point data"));
    }
    // A VLR is a 54-byte header, with the data length at byte 20, then the data.
    let mut at = header_size;
    if at + 54 * vlrs > offset {
        return Ok(Some("records overlap the point data"));
    }
    for _ in 0..vlrs {
        if at + 54 > offset {
            return Ok(Some("records overlap the point data"));
        }
        at += 54 + u64::from(u16::from_le_bytes(bytes_at(file, at + 20)?));
    }
    if at > offset {
        return Ok(Some("records overlap the point data"));
    }
    if minor < 4 {
        return Ok(None);
    }
    // LAS 1.4: start of the first EVLR at 235, EVLR count at 243, 64-bit point count at 247.
    let evlr_start = u64::from_le_bytes(bytes_at(file, 235)?);
    let evlrs = u32::from_le_bytes(bytes_at(file, 243)?);
    if evlr_start == 0 || evlrs == 0 {
        return Ok(None);
    }
    // The record length is a u64 at byte 20 of the 60-byte EVLR header.
    if evlr_start.checked_add(60).is_none_or(|end| end > len) {
        return Ok(Some("extended record outside the file"));
    }
    let record = u64::from_le_bytes(bytes_at(file, evlr_start + 20)?);
    if record > MAX_EVLR_BYTES || record > len - evlr_start - 60 {
        return Ok(Some("extended record too long"));
    }
    // The top bits of the point format mark LAZ, where `las` buffers no padding.
    if head[104] & 0xC0 != 0 {
        return Ok(None);
    }
    let legacy = le(107, 4);
    let count = if legacy != 0 {
        legacy
    } else {
        u64::from_le_bytes(bytes_at(file, 247)?)
    };
    let points_end = count
        .checked_mul(le(105, 2))
        .and_then(|n| n.checked_add(offset));
    Ok(
        match points_end.and_then(|end| evlr_start.checked_sub(end)) {
            Some(gap) if gap <= MAX_PREAMBLE_BYTES => None,
            _ => Some("extended record does not follow the points"),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gps_time_rejects_out_of_range_values_of_both_signs() {
        assert_eq!(
            gps_time(0.0),
            Some(GpsTime::from_ns(ADJUSTED_GPS_OFFSET_NS))
        );
        assert_eq!(gps_time(-1.0e9), Some(GpsTime::from_ns(0)));
        for bad in [1e300, -1e300, 1e10, -1e10, f64::NAN, f64::INFINITY] {
            assert_eq!(gps_time(bad), None, "{bad}");
        }
    }
}
