//! A small, evenly thinned copy of a cloud, gathered while the cloud is written.

use std::path::Path;

use rustation_time::GpsTime;

use crate::{LasioError, Options, Point, SCALE_M, Writer};

/// Keeps at most `max` items spread evenly over a stream of unknown length, in stream order.
struct Decimator<T> {
    max: usize,
    stride: u64,
    seen: u64,
    kept: Vec<T>,
}

impl<T: Copy> Decimator<T> {
    fn new(max: usize) -> Self {
        Self {
            max: max.max(1),
            stride: 1,
            seen: 0,
            kept: Vec::new(),
        }
    }

    fn push(&mut self, item: T) {
        if self.seen.is_multiple_of(self.stride) {
            let full = self.max.saturating_mul(2);
            if self.kept.len() == self.kept.capacity() {
                // Never past `full`: plain `push` would double beyond it.
                let more = self.kept.len().max(1024).min(full - self.kept.len());
                self.kept.reserve_exact(more);
            }
            self.kept.push(item);
            if self.kept.len() == full {
                // every other one stays: the multiples of the doubled stride
                for i in 0..self.max {
                    self.kept[i] = self.kept[2 * i];
                }
                self.kept.truncate(self.max);
                self.stride *= 2;
            }
        }
        self.seen += 1;
    }

    fn finish(self) -> impl ExactSizeIterator<Item = T> {
        let (len, max) = (self.kept.len(), self.max.min(self.kept.len()));
        let kept = self.kept;
        (0..max).map(move |i| kept[(i as u128 * len as u128 / max as u128) as usize])
    }
}

/// A point as the file stores it, in 40 bytes.
#[derive(Clone, Copy)]
struct Stored {
    /// Coordinates in steps of `SCALE_M` from the offset.
    xyz: [i32; 3],
    gps_ns: i64,
    scan_angle_rad: f64,
    intensity: u16,
    point_source_id: u16,
    return_number: u8,
    number_of_returns: u8,
    /// Zeros without colour.
    rgb: [u16; 3],
}

const _: () = assert!(size_of::<Stored>() == 40);

/// An evenly thinned copy of at most `max_points` of the points given to [`ViewSample::push`],
/// written by [`ViewSample::write`]. The same points give the same file.
pub struct ViewSample {
    offset_m: [f64; 3],
    points: Decimator<Stored>,
}

impl ViewSample {
    /// `offset_m` is the coordinate offset of the file the points also go to.
    pub fn new(max_points: usize, offset_m: [f64; 3]) -> Self {
        Self {
            offset_m,
            points: Decimator::new(max_points),
        }
    }

    /// Takes a point the writer has accepted.
    pub fn push(&mut self, p: &Point) {
        let xyz = [p.x, p.y, p.z];
        self.points.push(Stored {
            xyz: std::array::from_fn(|i| ((xyz[i] - self.offset_m[i]) / SCALE_M).round() as i32),
            gps_ns: p.gps_time.as_ns(),
            scan_angle_rad: p.scan_angle_rad,
            intensity: p.intensity,
            point_source_id: p.point_source_id,
            return_number: p.return_number,
            number_of_returns: p.number_of_returns,
            rgb: p.rgb.unwrap_or_default(),
        });
    }

    /// Writes the sample with `options`, whose offset must be the one given to `new`, and gives the
    /// number of points. On failure no file is left.
    pub fn write(self, path: impl AsRef<Path>, options: Options) -> Result<u64, LasioError> {
        let (path, offset, color) = (path.as_ref(), self.offset_m, options.color);
        let mut writer = Writer::create(path, options)?;
        let written = self
            .points
            .finish()
            .try_for_each(|s| {
                let [x, y, z] = std::array::from_fn(|i| offset[i] + f64::from(s.xyz[i]) * SCALE_M);
                writer.write(&Point {
                    x,
                    y,
                    z,
                    gps_time: GpsTime::from_ns(s.gps_ns),
                    intensity: s.intensity,
                    return_number: s.return_number,
                    number_of_returns: s.number_of_returns,
                    scan_angle_rad: s.scan_angle_rad,
                    point_source_id: s.point_source_id,
                    rgb: color.then_some(s.rgb),
                })
            })
            .and_then(|()| writer.finish());
        written.map(|w| w.points).inspect_err(|_| {
            let _ = std::fs::remove_file(path);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(max: usize, n: u64) -> Vec<u64> {
        let mut d = Decimator::new(max);
        (0..n).for_each(|i| d.push(i));
        d.finish().collect()
    }

    #[test]
    fn a_small_stream_is_complete() {
        for n in [0, 1, 99, 100] {
            assert_eq!(sample(100, n), (0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_long_stream_gives_exactly_the_maximum_evenly() {
        for max in [1, 2, 7, 100] {
            for n in [101, 199, 200, 201, 399, 400, 10_000, 65_537] {
                let got = sample(max, n);
                assert_eq!(got.len(), max, "{max} of {n}");
                assert!(got.windows(2).all(|w| w[0] < w[1]));
                assert_eq!(got, sample(max, n));
                // no gap wider than twice the even spacing, the end included
                let limit = 2 * n.div_ceil(max as u64);
                let ends = got.iter().copied().skip(1).chain([n]);
                assert!(
                    got.iter().zip(ends).all(|(a, b)| b - a <= limit),
                    "{max} of {n}"
                );
                assert_eq!(got[0], 0);
            }
        }
    }

    #[test]
    fn the_kept_points_never_outgrow_twice_the_maximum() {
        let mut d = Decimator::new(3000);
        (0..50_000u32).for_each(|i| d.push(i));
        assert!(d.kept.capacity() <= 6000, "{}", d.kept.capacity());
    }

    #[test]
    fn the_file_of_a_whole_sample_equals_the_cloud() {
        for (color, ext) in [(false, "las"), (true, "laz")] {
            let path = |name: &str| {
                std::env::temp_dir().join(format!(
                    "rustation-view-{}-{name}.{ext}",
                    std::process::id()
                ))
            };
            let (full, view) = (path("full"), path("view"));
            let options = Options {
                color,
                offset_m: [500_000.0, 9_000_000.0, 0.0],
                wkt: "LOCAL_CS[\"synthetic\"]".to_owned(),
                creation_date: (2026, 1),
            };
            let mut writer = Writer::create(&full, options.clone()).unwrap();
            let mut sample = ViewSample::new(100, options.offset_m);
            for i in 0..50 {
                let v = f64::from(i) * 0.123_456_7;
                let p = Point {
                    x: 500_010.0 + v,
                    y: 8_999_990.0 - v,
                    z: -3.000_5 + v,
                    gps_time: GpsTime::from_ns(1_400_000_000_000_000_000 + i64::from(i)),
                    intensity: i,
                    return_number: 1,
                    number_of_returns: 2,
                    scan_angle_rad: (v - 3.0) * 0.1,
                    point_source_id: 3,
                    rgb: color.then_some([i, 2, 3]),
                };
                writer.write(&p).unwrap();
                sample.push(&p);
            }
            writer.finish().unwrap();
            assert_eq!(sample.write(&view, options).unwrap(), 50);
            // all but the header bounds (bytes 179..227), which follow the stored coordinates here
            let bytes = |p| {
                let mut b = std::fs::read(p).unwrap();
                b[179..227].fill(0);
                b
            };
            assert_eq!(bytes(&full), bytes(&view));
            std::fs::remove_file(&full).unwrap();
            std::fs::remove_file(&view).unwrap();
        }
    }
}
