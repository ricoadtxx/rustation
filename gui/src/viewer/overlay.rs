//! What is painted with egui over and under the cloud: the trajectory, the ground grid and the
//! playhead. Projection is `f64` on the CPU; only pixel positions become `f32`.

use eframe::egui::{Pos2, Rect, pos2};
use rustation_time::GpsTime;

use super::camera::Mat4;
use super::cloud::Segment;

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

/// The bits of the cloud segments that belong to the stretch `t0..t1`: those with more than half
/// of their own time in it, or that hold more than half of it.
pub fn overlapping(cloud: &[Segment], origin: GpsTime, t0: GpsTime, t1: GpsTime) -> [u32; 8] {
    let mut bits = [0u32; 8];
    for (i, s) in cloud.iter().enumerate().take(256) {
        let (a, b) = (cloud_time(origin, s.start_s), cloud_time(origin, s.end_s));
        let overlap = b.min(t1).as_ns() - a.max(t0).as_ns();
        let inside = a == b && t0 <= a && a <= t1;
        let most = overlap > 0
            && (overlap > (b.as_ns() - a.as_ns()) / 2 || overlap > (t1.as_ns() - t0.as_ns()) / 2);
        if inside || most {
            bits[i / 32] |= 1 << (i % 32);
        }
    }
    bits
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
    fn cloud_segments_of_a_track_stretch() {
        let seg = |start_s, end_s| Segment {
            kind: SegmentKind::Turn,
            line: None,
            start_s,
            end_s,
            points: 1,
        };
        let cloud = [
            seg(0.0, 10.0),
            seg(10.0, 70.0),
            seg(70.0, 80.0),
            seg(80.0, 80.0),
        ];
        let origin = GpsTime::from_ns(1_000);
        let at = |s: f64| GpsTime::from_ns(1_000 + (s * 1e9) as i64);
        assert_eq!(cloud_time(origin, 2.5), at(2.5));
        let bits = |a, b| overlapping(&cloud, origin, at(a), at(b))[0];
        // the line itself, not the neighbours it only touches
        assert_eq!(bits(10.0, 70.0), 0b0010);
        // a short stretch inside a long segment
        assert_eq!(bits(20.0, 30.0), 0b0010);
        assert_eq!(bits(69.0, 90.0), 0b1100);
        assert_eq!(bits(200.0, 300.0), 0);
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
        let times = [1_400_000_000_i64, 1_400_000_090, 1_400_000_600].map(|s| s * 1_000_000_000);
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
        for (point, ns) in cloud.points.iter().zip(times) {
            // an f64 of GPS seconds resolves about 0.1 us
            let off = cloud_time(origin, point.time_s).as_ns() - ns;
            assert!(off.abs() < 1_000, "{off} ns");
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
