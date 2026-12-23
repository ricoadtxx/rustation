//! What is painted with egui over and under the cloud: the trajectory, the ground grid and the
//! playhead. Projection is `f64` on the CPU; only pixel positions become `f32`.

use eframe::egui::{Pos2, Rect, pos2};
use rustation_time::GpsTime;

use super::camera::Mat4;
use super::cloud::{CLASS_COLORS, Segment};
use crate::track::TrackSegment;
use rustation_geo::SegmentKind as TrackKind;

/// Most grid lines to each side of the target.
const GRID_HALF: f64 = 25.0;
/// Grid cells wanted across the view.
const GRID_CELLS: f64 = 12.0;

/// World (relative to the scene origin) to screen.
pub struct Projector {
    pub mvp: Mat4,
    pub rect: Rect,
}

impl Projector {
    fn clip(&self, p: [f64; 3]) -> [f64; 4] {
        let m = &self.mvp;
        std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
    }

    fn screen(&self, c: [f64; 4]) -> Pos2 {
        let x = (c[0] / c[3] + 1.0) / 2.0 * f64::from(self.rect.width());
        let y = (1.0 - c[1] / c[3]) / 2.0 * f64::from(self.rect.height());
        pos2(self.rect.left() + x as f32, self.rect.top() + y as f32)
    }

    /// `None` behind the near plane (clip depth below 0).
    pub fn point(&self, p: [f64; 3]) -> Option<Pos2> {
        let c = self.clip(p);
        (c[2] >= 0.0 && c[3] > 0.0).then(|| self.screen(c))
    }

    /// The visible piece of the line from `a` to `b`: cut at the near plane, `None` if it is
    /// behind it or wholly to one side of the view.
    pub fn line(&self, a: [f64; 3], b: [f64; 3]) -> Option<[Pos2; 2]> {
        let (mut a, mut b) = (self.clip(a), self.clip(b));
        if a[2] < 0.0 && b[2] < 0.0 {
            return None;
        }
        let cut = |from: [f64; 4], to: [f64; 4]| -> [f64; 4] {
            let f = from[2] / (from[2] - to[2]);
            std::array::from_fn(|i| from[i] + f * (to[i] - from[i]))
        };
        if a[2] < 0.0 {
            a = cut(a, b);
        } else if b[2] < 0.0 {
            b = cut(b, a);
        }
        if a[3] <= 0.0 || b[3] <= 0.0 {
            return None;
        }
        let ends = [self.screen(a), self.screen(b)];
        self.rect
            .intersects(Rect::from_two_pos(ends[0], ends[1]))
            .then_some(ends)
    }
}

/// Distance from `p` to the line from `a` to `b`, pixels.
pub fn distance(p: Pos2, [a, b]: [Pos2; 2]) -> f32 {
    let d = b - a;
    let length = d.length_sq();
    let t = if length > 0.0 {
        ((p - a).dot(d) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + d * t)
}

/// The smallest of 1, 2, 5 times a power of ten that is at least `wanted` (positive).
pub fn nice_step(wanted: f64) -> f64 {
    let wanted = wanted.clamp(1e-3, 1e9);
    let ten = 10f64.powf(wanted.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * ten)
        // the power of ten is not exact
        .find(|&s| s >= wanted * (1.0 - 1e-9))
        .unwrap_or(10.0 * ten)
}

/// Grid lines on the plane `z`, as end points relative to the scene origin. Lines lie on
/// multiples of the step in map coordinates, cover `min..max` of x and y, and at most
/// `2 * GRID_HALF + 1` run each way around `target`.
pub fn grid(
    origin: [f64; 3],
    (min, max): ([f64; 3], [f64; 3]),
    target: [f64; 3],
    view_width_m: f64,
    z: f64,
) -> Vec<[[f64; 3]; 2]> {
    let step = nice_step(view_width_m / GRID_CELLS);
    // first and last line index, and their positions, per axis
    let range: [(i64, i64); 2] = std::array::from_fn(|i| {
        let half = GRID_HALF * step;
        let lo = (min[i] - step).max(target[i] - half);
        let hi = (max[i] + step).min(target[i] + half);
        (
            ((origin[i] + lo) / step).floor() as i64,
            ((origin[i] + hi) / step).ceil() as i64,
        )
    });
    let at = |i: usize, k: i64| k as f64 * step - origin[i];
    let mut out = Vec::new();
    for i in 0..2 {
        let other = 1 - i;
        let (first, last) = range[other];
        if first >= last || range[i].0 >= range[i].1 {
            continue;
        }
        for k in range[i].0..=range[i].1 {
            let mut a = [0.0, 0.0, z];
            a[i] = at(i, k);
            let mut b = a;
            a[other] = at(other, first);
            b[other] = at(other, last);
            out.push([a, b]);
        }
    }
    out
}

/// GPST of a point of the cloud.
pub fn cloud_time(origin: GpsTime, time_s: f32) -> GpsTime {
    let ns = (f64::from(time_s) * 1e9).round() as i64;
    GpsTime::from_ns(origin.as_ns().saturating_add(ns))
}

/// Every time.
pub const ALL_TIMES: [f32; 2] = [f32::MIN, f32::MAX];

/// The range of [`CloudPoint::time_s`](rustation_lasio::CloudPoint::time_s) for `t0..=t1`,
/// rounded to `f32` as the reader rounds the points, and one step wider so that a point on a
/// boundary is not lost.
pub fn time_window(origin: GpsTime, t0: GpsTime, t1: GpsTime) -> [f32; 2] {
    let at = |t: GpsTime| (t.as_ns().saturating_sub(origin.as_ns()) as f64 / 1e9) as f32;
    [at(t0).next_down(), at(t1).next_up()]
}

/// For each cloud segment the number of the track's survey line that holds most of its time.
pub fn line_numbers(
    cloud: &[Segment],
    origin: GpsTime,
    track: &[TrackSegment],
) -> Vec<Option<u16>> {
    cloud
        .iter()
        .map(|c| {
            c.line?;
            let (a, b) = (cloud_time(origin, c.start_s), cloud_time(origin, c.end_s));
            track
                .iter()
                .filter(|s| s.kind == TrackKind::Survey && s.number > 0)
                .map(|s| (b.min(s.t1).as_ns() - a.max(s.t0).as_ns(), s.number))
                .filter(|&(overlap, _)| overlap > 0)
                .max_by_key(|&(overlap, _)| overlap)
                .map(|(_, number)| number)
        })
        .collect()
}

/// Colour slot of each cloud segment, 4 bits each: that of its track line, else that of its
/// place among the lines of the cloud (`lines`, ascending).
pub fn color_slots(cloud: &[Segment], lines: &[u16], numbers: &[Option<u16>]) -> [u32; 32] {
    let mut slots = [0u32; 32];
    for (i, s) in cloud.iter().enumerate().take(256) {
        let place = s.line.and_then(|l| lines.binary_search(&l).ok());
        let slot = match numbers.get(i).copied().flatten() {
            Some(n) => usize::from(n.saturating_sub(1)),
            None => place.unwrap_or(0),
        } % CLASS_COLORS.len();
        slots[i / 8] |= (slot as u32) << (i % 8 * 4);
    }
    slots
}

/// Quad side in logical pixels for the automatic point size: the mean spacing on screen.
pub fn auto_point_size(pixels_per_metre: f64, spacing_m: f64) -> f32 {
    let size = pixels_per_metre * spacing_m;
    if size.is_finite() {
        size.clamp(1.0, 6.0) as f32
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::camera::Camera;
    use crate::viewer::cloud::SegmentKind;

    #[test]
    fn steps_are_1_2_5() {
        for (wanted, step) in [
            (0.7, 1.0),
            (1.0, 1.0),
            (1.01, 2.0),
            (3.0, 5.0),
            (6.0, 10.0),
            (240.0, 500.0),
            (0.02, 0.02),
        ] {
            assert!((nice_step(wanted) - step).abs() < 1e-9, "{wanted}");
        }
    }

    #[test]
    fn grid_is_limited_and_on_map_multiples() {
        let origin = [500_003.0, 1_000_007.0, 0.0];
        let bounds = ([-5000.0, -5000.0, 0.0], [5000.0, 5000.0, 0.0]);
        // zoomed far in on a large scene
        let lines = grid(origin, bounds, [0.0; 3], 24.0, -3.0);
        assert!(!lines.is_empty() && lines.len() <= 2 * 53);
        for [a, b] in lines {
            let i = usize::from(a[1] == b[1]);
            let k = (origin[i] + a[i]) / 2.0;
            assert!((k - k.round()).abs() < 1e-9, "{k}");
            assert_eq!((a[2], b[2]), (-3.0, -3.0));
        }
    }

    #[test]
    fn lines_are_cut_at_the_near_plane() {
        let mut camera = Camera::default();
        camera.fit([-10.0; 3], [10.0; 3], 1.0);
        camera.top();
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0));
        let p = Projector {
            mvp: camera.view_proj(1.0),
            rect,
        };
        let centre = p.point([0.0; 3]).unwrap();
        assert!(centre.distance(pos2(50.0, 50.0)) < 1e-3);
        let above = [0.0, 0.0, 1000.0];
        assert!(p.point(above).is_none());
        let [a, b] = p.line([0.0; 3], above).unwrap();
        assert!(a.distance(centre) < 1e-3 && b.distance(centre) < 1e-3);
        assert!(p.line(above, [1.0, 0.0, 900.0]).is_none());
        // wholly to the right of the view
        assert!(p.line([500.0, 0.0, 0.0], [600.0, 0.0, 0.0]).is_none());
        assert_eq!(
            distance(pos2(5.0, 3.0), [pos2(0.0, 0.0), pos2(10.0, 0.0)]),
            3.0
        );
        assert_eq!(
            distance(pos2(13.0, 4.0), [pos2(0.0, 0.0), pos2(10.0, 0.0)]),
            5.0
        );
    }

    #[test]
    fn line_colours_follow_the_track_numbers() {
        let seg = |line, start_s, end_s| Segment {
            kind: SegmentKind::Survey,
            line,
            start_s,
            end_s,
            points: 1,
        };
        // the second track line was skipped: cloud line 2 is J03
        let cloud = [
            seg(Some(1), 0.0, 10.0),
            seg(None, 10.0, 20.0),
            seg(Some(2), 40.0, 50.0),
        ];
        let origin = GpsTime::from_ns(0);
        let line = |number, a: i64, b: i64| TrackSegment {
            kind: TrackKind::Survey,
            number,
            t0: GpsTime::from_ns(a * 1_000_000_000),
            t1: GpsTime::from_ns(b * 1_000_000_000),
            length_m: 0.0,
            edited: false,
            skip: false,
            ranged: false,
        };
        let track = [line(1, 0, 10), line(2, 20, 30), line(3, 39, 52)];
        let numbers = line_numbers(&cloud, origin, &track);
        assert_eq!(numbers, [Some(1), None, Some(3)]);
        assert_eq!(color_slots(&cloud, &[1, 2], &numbers)[0], 2 << 8);
        // without a track: the place among the lines
        assert_eq!(color_slots(&cloud, &[1, 2], &[])[0], 1 << 8);
    }

    #[test]
    fn cloud_time_of_a_written_file_is_the_gpst_of_the_point() {
        use rustation_lasio::{Options, Point, Writer, read_cloud};
        let path = std::env::temp_dir().join(format!("rustation-time-{}.las", std::process::id()));
        let options = Options {
            color: false,
            offset_m: [0.0; 3],
            wkt: "LOCAL_CS[\"synthetic\"]".to_owned(),
            creation_date: (2026, 1),
        };
        let mut writer = Writer::create(&path, options).unwrap();
        // whole seconds apart, far from the adjusted-time origin
        // odd nanoseconds, and points 10 ms to either side of the boundaries
        let t = |ms: i64| 1_400_000_000_123_456_789 + ms * 1_000_000;
        let times = [
            t(0),
            t(89_990),
            t(90_000),
            t(600_000),
            t(600_010),
            t(1_800_000),
        ];
        for ns in times {
            writer
                .write(&Point {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    gps_time: GpsTime::from_ns(ns),
                    intensity: 0,
                    return_number: 1,
                    number_of_returns: 1,
                    scan_angle_rad: 0.0,
                    point_source_id: 1,
                    rgb: None,
                })
                .unwrap();
        }
        writer.finish().unwrap();
        let cloud = read_cloud(&path, 10, &mut |_, _| true).unwrap();
        std::fs::remove_file(path).unwrap();
        let origin = cloud.time_origin.unwrap();
        let [lo, hi] = time_window(
            origin,
            GpsTime::from_ns(t(90_000)),
            GpsTime::from_ns(t(600_000)),
        );
        let inside: Vec<bool> = cloud
            .points
            .iter()
            .map(|p| lo <= p.time_s && p.time_s <= hi)
            .collect();
        assert_eq!(inside, [false, false, true, true, false, false]);
        for (point, ns) in cloud.points.iter().zip(times) {
            // f32 seconds resolve 0.12 ms at half an hour
            let off = cloud_time(origin, point.time_s).as_ns() - ns;
            assert!(off.abs() < 100_000, "{off} ns");
        }
    }

    #[test]
    fn automatic_point_size_is_clamped() {
        assert_eq!(auto_point_size(10.0, 0.3), 3.0);
        assert_eq!(auto_point_size(0.1, 0.3), 1.0);
        assert_eq!(auto_point_size(1000.0, 0.3), 6.0);
        assert_eq!(auto_point_size(f64::NAN, 0.3), 1.0);
    }
}
