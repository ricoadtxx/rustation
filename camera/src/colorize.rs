//! Colour of lidar points from the photos: each point takes the pixel of the photo where it lands
//! closest to the image centre. No occlusion, blending or colour correction.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::fmt;
use std::path::{Path, PathBuf};

use rustation_geo::{Ecef, LocalNed, Ned, Pose, Vec3};

use crate::tolerance::{BOUND_MARGIN_ALT_M, BOUND_MARGIN_PX, BOUND_MARGIN_RAD};
use crate::{Camera, CameraError, CameraModel, CameraMount, Image};

/// Decoded photos kept. A 3280 x 2464 RGB photo is 24 MB, so about 1.6 GB. The lidar reaches several
/// lines to each side, so one scan uses dozens of photos: on sample1, 32 entries missed 60 times more
/// often than 64 (`docs/research/kamera.md`).
pub const CACHE_IMAGES: usize = 64;
/// Most photos decoded at once (each in flight adds 24 MB).
const DECODE_THREADS: usize = 8;
/// Width of a class of camera tilt off nadir; each class has its own index, so that a few banked
/// photos do not widen the search of all the level ones.
const TILT_CLASS_RAD: f64 = 0.1;
/// Side of a cell of the index over photo positions, metres.
const CELL_M: f64 = 20.0;
/// Largest number of cells of the index (photos kilometres apart would otherwise fill memory).
const MAX_CELLS: usize = 1 << 20;
/// Sampling of normalised radius and azimuth for the pixel-distance lower bound.
const RADIUS_STEP: f64 = 0.002;
const RADIUS_MAX: f64 = 10.0;
const AZIMUTHS: usize = 360;

/// Sort photo files by the numbers in their names (`2.jpg` before `10.jpg`), then by name.
pub fn sort_photos(photos: &mut [PathBuf]) {
    photos.sort_by_cached_key(|p: &PathBuf| numeric_key(p));
}

fn numeric_key(p: &Path) -> (Vec<u128>, String) {
    let name = p
        .file_name()
        .map_or_else(Default::default, |n| n.to_string_lossy().into_owned());
    let numbers = name
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(u128::MAX))
        .collect();
    (numbers, name)
}

struct Shot {
    /// Photo index in the sorted list.
    photo: usize,
    /// ECEF to camera: `p_c = rows * (p_e - position) - offset`.
    position: Vec3<Ecef>,
    rows: [[f64; 3]; 3],
    offset: [f64; 3],
}

impl Shot {
    fn new(photo: usize, pose: &Pose, mount: &CameraMount) -> Self {
        let back = |v: Vec3<Ecef>| {
            mount.r_bc.inverse() * (pose.r_nb.inverse() * (pose.r_ne.inverse() * v))
        };
        let c = [
            back(Vec3::new(1.0, 0.0, 0.0)),
            back(Vec3::new(0.0, 1.0, 0.0)),
            back(Vec3::new(0.0, 0.0, 1.0)),
        ];
        let l = mount.r_bc.inverse() * mount.lever_b;
        Self {
            photo,
            position: pose.position,
            rows: [c.map(|v| v.x()), c.map(|v| v.y()), c.map(|v| v.z())],
            offset: [l.x(), l.y(), l.z()],
        }
    }

    /// Same as [`CameraMount::to_camera`], without rebuilding the rotations for every point.
    fn to_camera(&self, p: Vec3<Ecef>) -> Vec3<Camera> {
        let d = p - self.position;
        let [x, y, z] = [0, 1, 2].map(|i| {
            let r = self.rows[i];
            r[0] * d.x() + r[1] * d.y() + r[2] * d.z() - self.offset[i]
        });
        Vec3::new(x, y, z)
    }
}

/// Index of the shots of one tilt class over their horizontal positions.
struct Grid {
    /// North and east of cell (0, 0), cell side, cells per axis, shot numbers per cell.
    origin: [f64; 2],
    cell_m: f64,
    size: [i64; 2],
    cells: Vec<Vec<usize>>,
    /// Smallest down coordinate of a camera (the highest camera) and largest tilt off nadir.
    top_d: f64,
    max_tilt: f64,
}

/// One camera of the index: shot number, north, east, down, tilt off nadir.
struct Entry {
    shot: usize,
    at: [f64; 2],
    down: f64,
    tilt: f64,
}

impl Grid {
    fn new(entries: &[Entry]) -> Self {
        let fold = |k: usize, f: fn(f64, f64) -> f64, start: f64| {
            entries.iter().map(|a| a.at[k]).fold(start, f)
        };
        let origin = [0, 1].map(|k| fold(k, f64::min, f64::INFINITY));
        let high = [0, 1].map(|k| fold(k, f64::max, f64::NEG_INFINITY));
        let mut cell_m = CELL_M;
        let size = loop {
            let size = [0, 1].map(|k| ((high[k] - origin[k]) / cell_m) as i64 + 1);
            if size[0].saturating_mul(size[1]) <= MAX_CELLS as i64 {
                break size;
            }
            cell_m *= 2.0;
        };
        let mut cells = vec![Vec::new(); (size[0] * size[1]) as usize];
        for a in entries {
            let [n, e] = [0, 1].map(|k| ((a.at[k] - origin[k]) / cell_m) as i64);
            if let Some(c) = cells.get_mut((n * size[1] + e) as usize) {
                c.push(a.shot);
            }
        }
        Self {
            origin,
            cell_m,
            size,
            cells,
            top_d: entries.iter().map(|a| a.down).fold(f64::INFINITY, f64::min),
            max_tilt: entries.iter().map(|a| a.tilt).fold(0.0, f64::max),
        }
    }
}

/// The photo geometry: everything needed to choose the photo of a point.
struct Index {
    model: CameraModel,
    shots: Vec<Shot>,
    /// Local frame of the grids; `None` without any pose.
    frame: Option<LocalNed>,
    grids: Vec<Grid>,
    bound: Bound,
    centre: [f64; 2],
}

/// Best so far: squared pixel distance to the centre, shot number, pixel.
type Best = Option<(f64, usize, [f64; 2])>;

impl Index {
    fn new(model: CameraModel, mount: CameraMount, poses: &[Option<Pose>]) -> Self {
        let posed: Vec<(usize, &Pose)> = poses
            .iter()
            .enumerate()
            .filter_map(|(photo, p)| p.as_ref().map(|pose| (photo, pose)))
            .collect();
        let frame = posed.first().map(|s| LocalNed::new(s.1));
        let mut classes: BTreeMap<u32, Vec<Entry>> = BTreeMap::new();
        if let Some(frame) = &frame {
            for (shot, (_, p)) in posed.iter().enumerate() {
                let c = frame.to_ned(p.position + p.r_ne * (p.r_nb * mount.lever_b));
                let axis: Vec3<Ned> = p.r_nb * (mount.r_bc * Vec3::<Camera>::new(0.0, 0.0, 1.0));
                let tilt = axis.z().clamp(-1.0, 1.0).acos();
                classes
                    .entry((tilt / TILT_CLASS_RAD) as u32)
                    .or_default()
                    .push(Entry {
                        shot,
                        at: [c.x(), c.y()],
                        down: c.z(),
                        tilt,
                    });
            }
        }
        let centre = [model.width() / 2.0, model.height() / 2.0];
        Self {
            shots: posed
                .iter()
                .map(|&(photo, pose)| Shot::new(photo, pose, &mount))
                .collect(),
            grids: classes.values().map(|e| Grid::new(e)).collect(),
            bound: Bound::new(&model, centre),
            model,
            frame,
            centre,
        }
    }

    /// `(shot number, pixel)` of the most central projection; ties go to the lower photo index.
    fn best(&self, p: Vec3<Ecef>) -> Option<(usize, [f64; 2])> {
        let at = self.frame.as_ref()?.to_ned(p);
        if !(at.x().is_finite() && at.y().is_finite() && at.z().is_finite()) {
            return None;
        }
        let mut best = None;
        for g in &self.grids {
            self.search(g, p, at, &mut best);
        }
        best.map(|(_, i, px)| (i, px))
    }

    /// Rings of index cells are visited outwards until no farther photo can do better: a camera at
    /// horizontal distance `d` and at most `dh` above the point sees it at least `atan2(d, dh)` off
    /// nadir, so at least `atan2(d, dh) - max_tilt` off its optical axis.
    fn search(&self, g: &Grid, p: Vec3<Ecef>, at: Vec3<Ned>, best: &mut Best) {
        // At or above the camera height the angle of ring `k` no longer bounds the farther rings;
        // the horizon does.
        let dh = (at.z() - g.top_d + BOUND_MARGIN_ALT_M).max(0.0);
        let [n, e] =
            [at.x() - g.origin[0], at.y() - g.origin[1]].map(|x| (x / g.cell_m).floor() as i64);
        let [rows, cols] = g.size;
        // Rings that touch the grid.
        let outside = |x: i64, len: i64| (-x).max(x - (len - 1)).max(0);
        let first = outside(n, rows).max(outside(e, cols));
        let last = n
            .abs()
            .max((rows - 1 - n).abs())
            .max(e.abs().max((cols - 1 - e).abs()));
        for k in first..=last {
            let d = (k - 1).max(0) as f64 * g.cell_m;
            let bound = self
                .bound
                .at_angle(d.atan2(dh) - g.max_tilt - BOUND_MARGIN_RAD);
            let limit = best.map_or(f64::INFINITY, |b| b.0.sqrt());
            if bound > limit || bound == f64::INFINITY {
                break;
            }
            for row in (n - k).max(0)..=(n + k).min(rows - 1) {
                // the two outer rows are full, the others have only their two ends
                let step = if (row - n).abs() == k {
                    1
                } else {
                    (2 * k).max(1)
                };
                let mut col = e - k;
                while col <= e + k {
                    if (0..cols).contains(&col) {
                        for &i in g
                            .cells
                            .get((row * cols + col) as usize)
                            .into_iter()
                            .flatten()
                        {
                            self.consider(i, p, best);
                        }
                    }
                    col += step;
                }
            }
        }
    }

    fn consider(&self, i: usize, p: Vec3<Ecef>, best: &mut Best) {
        if let Some(px) = self.project(i, p) {
            let d2 = self.centre_distance2(px);
            // shot numbers rise with the photo index
            if best.is_none_or(|b| d2 < b.0 || (d2 <= b.0 && i < b.1)) {
                *best = Some((d2, i, px));
            }
        }
    }

    fn project(&self, shot: usize, p: Vec3<Ecef>) -> Option<[f64; 2]> {
        self.model.project(self.shots.get(shot)?.to_camera(p))
    }

    fn centre_distance2(&self, [u, v]: [f64; 2]) -> f64 {
        let (x, y) = (u - self.centre[0], v - self.centre[1]);
        x * x + y * y
    }
}

/// Lower bound of the distance to the image centre, pixels, of any direction at least `r` off the
/// optical axis (normalised radius). Infinite past the last direction that hits the image.
struct Bound(Vec<f64>);

impl Bound {
    fn new(model: &CameraModel, centre: [f64; 2]) -> Self {
        let dirs: Vec<(f64, f64)> = (0..AZIMUTHS)
            .map(|i| (i as f64 * TAU / AZIMUTHS as f64).sin_cos())
            .collect();
        let mut v: Vec<f64> = (0..=(RADIUS_MAX / RADIUS_STEP) as usize)
            .map(|i| {
                let r = i as f64 * RADIUS_STEP;
                dirs.iter()
                    .filter_map(|&(s, c)| model.project(Vec3::<Camera>::new(r * c, r * s, 1.0)))
                    .map(|[u, v]| (u - centre[0]).hypot(v - centre[1]))
                    .fold(f64::INFINITY, f64::min)
            })
            .collect();
        for i in (1..v.len()).rev() {
            let next = v.get(i).copied().unwrap_or(f64::INFINITY);
            if let Some(p) = v.get_mut(i - 1) {
                *p = p.min(next);
            }
        }
        Self(v)
    }

    /// Bound for directions at least `angle` radians off the axis.
    fn at_angle(&self, angle: f64) -> f64 {
        if angle >= FRAC_PI_2 {
            return f64::INFINITY;
        }
        // one sample back covers the radius between two samples
        let i = (angle.max(0.0).tan() / RADIUS_STEP) as usize;
        self.0
            .get(i.saturating_sub(1))
            .map_or(f64::INFINITY, |d| d - BOUND_MARGIN_PX)
    }
}

/// Counts of a [`Colorizer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorCounts {
    pub photos: usize,
    pub photos_without_pose: usize,
    /// Photos that coloured at least one point.
    pub photos_used: usize,
    pub points_colored: u64,
    pub points_uncolored: u64,
}

/// Picks the most central photo of each point and samples it. Photos are read through `load`
/// (photo index to JPEG bytes) and decoded when first needed.
pub struct Colorizer<L> {
    index: Index,
    load: L,
    /// `(last use, shot number, image)`.
    cache: Vec<(u64, usize, Image)>,
    tick: u64,
    used: Vec<bool>,
    threads: usize,
    counts: ColorCounts,
}

impl<L> fmt::Debug for Colorizer<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Colorizer { .. }")
    }
}

impl<L: Fn(usize) -> std::io::Result<Vec<u8>> + Sync> Colorizer<L> {
    /// `poses[i]` is the pose at the time of photo `i`, `None` when the trajectory has none.
    pub fn new(model: CameraModel, mount: CameraMount, poses: &[Option<Pose>], load: L) -> Self {
        let index = Index::new(model, mount, poses);
        Self {
            used: vec![false; index.shots.len()],
            counts: ColorCounts {
                photos: poses.len(),
                photos_without_pose: poses.len() - index.shots.len(),
                photos_used: 0,
                points_colored: 0,
                points_uncolored: 0,
            },
            index,
            load,
            cache: Vec::new(),
            tick: 0,
            threads: std::thread::available_parallelism().map_or(1, usize::from),
        }
    }

    pub fn counts(&self) -> ColorCounts {
        self.counts
    }

    /// Colour of each ECEF point, `None` where no photo covers it. Photos are chosen and decoded
    /// on several threads; the result depends on neither the thread count nor the batch size.
    pub fn colors(&mut self, points: &[Vec3<Ecef>]) -> Result<Vec<Option<[u8; 3]>>, CameraError> {
        let index = &self.index;
        let mut chosen = vec![None; points.len()];
        let part = points.len().div_ceil(self.threads).max(1);
        std::thread::scope(|s| {
            for (p, c) in points.chunks(part).zip(chosen.chunks_mut(part)) {
                s.spawn(move || {
                    for (p, c) in p.iter().zip(c) {
                        *c = index.best(*p);
                    }
                });
            }
        });
        let mut slot = vec![None; self.index.shots.len()];
        for (k, c) in self.cache.iter().enumerate() {
            if let Some(s) = slot.get_mut(c.1) {
                *s = Some(k);
            }
        }
        let mut out = Vec::with_capacity(points.len());
        for (i, c) in chosen.iter().enumerate() {
            let rgb = match *c {
                Some((shot, [u, v])) => {
                    if slot.get(shot).copied().flatten().is_none() {
                        self.fill(&chosen[i..], &mut slot)?;
                    }
                    self.tick += 1;
                    let k = slot.get(shot).copied().flatten().ok_or(CameraError::Jpeg)?;
                    let entry = self.cache.get_mut(k).ok_or(CameraError::Jpeg)?;
                    entry.0 = self.tick;
                    let rgb = entry.2.sample(u, v);
                    if let Some(used) = self.used.get_mut(shot).filter(|u| !**u && rgb.is_some()) {
                        *used = true;
                        self.counts.photos_used += 1;
                    }
                    rgb
                }
                None => None,
            };
            match rgb {
                Some(_) => self.counts.points_colored += 1,
                None => self.counts.points_uncolored += 1,
            }
            out.push(rgb);
        }
        Ok(out)
    }

    /// Decode the next photos the points ahead need (the first of them is missing now) and put them
    /// in the cache, dropping the least recently used ones. `slot[shot]` is its place in the cache.
    fn fill(
        &mut self,
        ahead: &[Option<(usize, [f64; 2])>],
        slot: &mut [Option<usize>],
    ) -> Result<(), CameraError> {
        let want = self.threads.min(DECODE_THREADS);
        let mut shots = Vec::with_capacity(want);
        for &(shot, _) in ahead.iter().flatten() {
            if slot.get(shot).is_some_and(Option::is_none) && !shots.contains(&shot) {
                shots.push(shot);
                if shots.len() == want {
                    break;
                }
            }
        }
        let (load, index) = (&self.load, &self.index);
        let decode = |shot: usize| {
            let index_of = index.shots.get(shot).map_or(0, |s| s.photo);
            let data = load(index_of).map_err(|_| CameraError::PhotoRead { index: index_of })?;
            let img = Image::from_jpeg(&data)
                .map_err(|_| CameraError::PhotoDecode { index: index_of })?;
            if f64::from(img.width()) != index.model.width()
                || f64::from(img.height()) != index.model.height()
            {
                return Err(CameraError::PhotoSize { index: index_of });
            }
            Ok(img)
        };
        let images: Vec<Result<Image, CameraError>> = std::thread::scope(|s| {
            let handles: Vec<_> = shots
                .iter()
                .map(|&shot| s.spawn(move || decode(shot)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or(Err(CameraError::Jpeg)))
                .collect()
        });
        for (n, (&shot, img)) in shots.iter().zip(images).enumerate() {
            // Only the first is needed now; a bad later one fails when its point is reached.
            let img = match img {
                Ok(img) => img,
                Err(e) if n == 0 => return Err(e),
                Err(_) => continue,
            };
            // newer than everything used so far, so this round does not evict its own photos
            self.tick += 1;
            let entry = (self.tick, shot, img);
            let oldest = (self.cache.len() >= CACHE_IMAGES)
                .then(|| (0..self.cache.len()).min_by_key(|&i| self.cache[i].0))
                .flatten();
            let k = match oldest.and_then(|k| self.cache.get_mut(k).map(|e| (k, e))) {
                Some((k, place)) => {
                    if let Some(s) = slot.get_mut(place.1) {
                        *s = None;
                    }
                    *place = entry;
                    k
                }
                None => {
                    self.cache.push(entry);
                    self.cache.len() - 1
                }
            };
            if let Some(s) = slot.get_mut(shot) {
                *s = Some(k);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rustation_geo::wgs84::Geodetic;
    use rustation_geo::{Rot, Sample, Trajectory};
    use rustation_parse::calib::Mounting;
    use rustation_time::GpsTime;

    use crate::tolerance::EXAMPLE_M;
    use crate::{Boresight, QUBE640_CAMERA_AXIS_MAP};

    /// 64 x 48 JPEG of one colour, about (200, 100, 50).
    const JPEG: &[u8] = &[
        255, 216, 255, 224, 0, 16, 74, 70, 73, 70, 0, 1, 1, 1, 0, 96, 0, 96, 0, 0, 255, 219, 0, 67,
        0, 8, 6, 6, 7, 6, 5, 8, 7, 7, 7, 9, 9, 8, 10, 12, 20, 13, 12, 11, 11, 12, 25, 18, 19, 15,
        20, 29, 26, 31, 30, 29, 26, 28, 28, 32, 36, 46, 39, 32, 34, 44, 35, 28, 28, 40, 55, 41, 44,
        48, 49, 52, 52, 52, 31, 39, 57, 61, 56, 50, 60, 46, 51, 52, 50, 255, 219, 0, 67, 1, 9, 9,
        9, 12, 11, 12, 24, 13, 13, 24, 50, 33, 28, 33, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50,
        50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50,
        50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 255, 192, 0, 17, 8, 0, 48,
        0, 64, 3, 1, 34, 0, 2, 17, 1, 3, 17, 1, 255, 196, 0, 31, 0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0,
        0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0, 181, 16, 0, 2, 1, 3,
        3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125, 1, 2, 3, 0, 4, 17, 5, 18, 33, 49, 65, 6, 19, 81, 97,
        7, 34, 113, 20, 50, 129, 145, 161, 8, 35, 66, 177, 193, 21, 82, 209, 240, 36, 51, 98, 114,
        130, 9, 10, 22, 23, 24, 25, 26, 37, 38, 39, 40, 41, 42, 52, 53, 54, 55, 56, 57, 58, 67, 68,
        69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105,
        106, 115, 116, 117, 118, 119, 120, 121, 122, 131, 132, 133, 134, 135, 136, 137, 138, 146,
        147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178,
        179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202, 210,
        211, 212, 213, 214, 215, 216, 217, 218, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234,
        241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 255, 196, 0, 31, 1, 0, 3, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0, 181, 17, 0,
        2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119, 0, 1, 2, 3, 17, 4, 5, 33, 49, 6, 18, 65, 81,
        7, 97, 113, 19, 34, 50, 129, 8, 20, 66, 145, 161, 177, 193, 9, 35, 51, 82, 240, 21, 98,
        114, 209, 10, 22, 36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40, 41, 42, 53, 54, 55, 56,
        57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102,
        103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 130, 131, 132, 133, 134, 135,
        136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167,
        168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199,
        200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 226, 227, 228, 229, 230, 231,
        232, 233, 234, 242, 243, 244, 245, 246, 247, 248, 249, 250, 255, 218, 0, 12, 3, 1, 0, 2,
        17, 3, 17, 0, 63, 0, 142, 138, 40, 175, 154, 62, 192, 40, 162, 138, 0, 40, 162, 138, 0, 40,
        162, 138, 0, 40, 162, 138, 0, 40, 162, 138, 0, 40, 162, 138, 0, 40, 162, 138, 0, 40, 162,
        138, 0, 40, 162, 138, 0, 40, 162, 138, 0, 40, 162, 138, 0, 255, 217,
    ];

    fn model() -> CameraModel {
        CameraModel::new(
            [64, 48],
            [40.0, 40.0],
            [34.0, 22.0],
            0.0,
            [-0.08, 0.01, 0.0],
            [0.001, -0.002],
        )
        .unwrap()
    }

    fn mount() -> CameraMount {
        let m = Mounting {
            boresight_rad: [0.0; 3],
            lever_arm_m: [0.1, -0.05, 0.2],
        };
        CameraMount::new(&m, QUBE640_CAMERA_AXIS_MAP, Boresight::Ignored)
    }

    fn geo(n: f64, e: f64, h: f64) -> Vec3<Ecef> {
        Geodetic {
            lat_rad: (n / 6_378_137.0) + 0.1,
            lon_rad: (e / 6_378_137.0) + 0.2,
            h_m: h,
        }
        .to_ecef()
    }

    fn pose(n: f64, e: f64, h: f64, roll: f64, pitch: f64, yaw: f64) -> Pose {
        let t = GpsTime::from_ns(0);
        let sample = Sample {
            t,
            position: geo(n, e, h),
            attitude: Rot::from_rpy(roll, pitch, yaw),
        };
        Trajectory::from_samples(vec![sample])
            .unwrap()
            .pose(t)
            .unwrap()
    }

    type Load = fn(usize) -> std::io::Result<Vec<u8>>;

    fn colorizer(poses: &[Option<Pose>]) -> Colorizer<Load> {
        Colorizer::<Load>::new(model(), mount(), poses, |_| Ok(JPEG.to_vec()))
    }

    fn brute(c: &Index, p: Vec3<Ecef>) -> Option<(usize, [f64; 2])> {
        (0..c.shots.len())
            .filter_map(|i| c.project(i, p).map(|px| (c.centre_distance2(px), i, px)))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, i, px)| (i, px))
    }

    fn one<L: Fn(usize) -> std::io::Result<Vec<u8>> + Sync>(
        c: &mut Colorizer<L>,
        p: Vec3<Ecef>,
    ) -> Result<Option<[u8; 3]>, CameraError> {
        c.colors(&[p]).map(|v| v[0])
    }

    #[test]
    fn shot_transform_equals_the_mount() {
        let q = pose(10.0, 20.0, 100.0, 0.3, -0.2, 2.0);
        let p = geo(40.0, -15.0, 5.0);
        let (a, b) = (
            Shot::new(0, &q, &mount()).to_camera(p),
            mount().to_camera(p, &q),
        );
        let d = [a.x() - b.x(), a.y() - b.y(), a.z() - b.z()];
        assert!(d.iter().all(|v| v.abs() < EXAMPLE_M), "{d:?}");
    }

    #[test]
    fn photos_sort_by_number() {
        let mut v: Vec<PathBuf> = [
            "a_10.jpg",
            "a_9.JPG",
            "a_100.jpg",
            "a_2_3.jpg",
            "a_2_20.jpg",
        ]
        .map(PathBuf::from)
        .into();
        sort_photos(&mut v);
        let want = [
            "a_2_3.jpg",
            "a_2_20.jpg",
            "a_9.JPG",
            "a_10.jpg",
            "a_100.jpg",
        ];
        assert_eq!(v, want.map(PathBuf::from));
    }

    #[test]
    fn covered_uncovered_and_missing_pose() {
        let mut c = colorizer(&[None, Some(pose(0.0, 0.0, 100.0, 0.0, 0.0, 0.0))]);
        let rgb = one(&mut c, geo(0.0, 0.0, 0.0)).unwrap().unwrap();
        for (got, want) in rgb.iter().zip([200u8, 100, 50]) {
            assert!(got.abs_diff(want) <= 4, "{rgb:?}");
        }
        assert_eq!(one(&mut c, geo(500.0, 0.0, 0.0)).unwrap(), None);
        assert_eq!(one(&mut c, geo(0.0, 0.0, 200.0)).unwrap(), None);
        let n = c.counts();
        assert_eq!((n.photos, n.photos_without_pose, n.photos_used), (2, 1, 1));
        assert_eq!((n.points_colored, n.points_uncolored), (1, 2));

        let mut none = colorizer(&[None]);
        assert_eq!(one(&mut none, geo(0.0, 0.0, 0.0)).unwrap(), None);
    }

    #[test]
    fn equal_distance_takes_the_lower_index() {
        let p = pose(0.0, 0.0, 100.0, 0.0, 0.0, 0.0);
        let c = colorizer(&[Some(p), Some(p)]);
        assert_eq!(c.index.best(geo(0.0, 0.0, 0.0)).map(|b| b.0), Some(0));
    }

    #[test]
    fn cache_is_bounded_and_least_recently_used_leaves() {
        let poses: Vec<_> = (0..CACHE_IMAGES + 1)
            .map(|i| Some(pose(i as f64 * 200.0, 0.0, 100.0, 0.0, 0.0, 0.0)))
            .collect();
        let loads = std::sync::Mutex::new(Vec::new());
        let mut c = Colorizer::new(model(), mount(), &poses, |i| {
            loads.lock().unwrap().push(i);
            Ok(JPEG.to_vec())
        });
        let below = |i: usize| geo(i as f64 * 200.0, 0.0, 0.0);
        for i in 0..CACHE_IMAGES {
            assert!(one(&mut c, below(i)).unwrap().is_some());
        }
        // 0 again keeps it; the next new photo then drops 1
        for i in [0, CACHE_IMAGES, 0, 1] {
            assert!(one(&mut c, below(i)).unwrap().is_some());
            assert!(c.cache.len() <= CACHE_IMAGES);
        }
        assert_eq!(loads.lock().unwrap()[CACHE_IMAGES..], [CACHE_IMAGES, 1]);
    }

    /// One batch that needs more photos than the cache holds, decoded ahead on several threads,
    /// gives the colours of one point at a time.
    #[test]
    fn batch_equals_single_points() {
        let n = CACHE_IMAGES + 9;
        let poses: Vec<_> = (0..n)
            .map(|i| Some(pose(i as f64 * 200.0, 0.0, 100.0, 0.0, 0.0, 0.0)))
            .collect();
        let points: Vec<_> = (0..3 * n)
            .map(|i| geo(((i * 7) % n) as f64 * 200.0 + (i % 3) as f64, 1.0, 0.0))
            .collect();
        let batch = colorizer(&poses).colors(&points).unwrap();
        let mut c = colorizer(&poses);
        let single: Vec<_> = points.iter().map(|&p| one(&mut c, p).unwrap()).collect();
        assert_eq!(batch, single);
        assert!(batch.iter().all(Option::is_some));
    }

    #[test]
    fn bad_photos_are_typed_errors_with_the_index() {
        let poses = [None, Some(pose(0.0, 0.0, 100.0, 0.0, 0.0, 0.0))];
        let p = geo(0.0, 0.0, 0.0);
        let mut c = Colorizer::new(model(), mount(), &poses, |_| Ok(vec![0u8; 4]));
        assert_eq!(one(&mut c, p), Err(CameraError::PhotoDecode { index: 1 }));
        let mut c = Colorizer::new(model(), mount(), &poses, |_| {
            Err(std::io::ErrorKind::NotFound.into())
        });
        assert_eq!(one(&mut c, p), Err(CameraError::PhotoRead { index: 1 }));
        let big = CameraModel::new([65, 48], [40.0; 2], [32.0, 24.0], 0.0, [0.0; 3], [0.0; 2]);
        let mut c = Colorizer::new(big.unwrap(), mount(), &poses, |_| Ok(JPEG.to_vec()));
        assert_eq!(one(&mut c, p), Err(CameraError::PhotoSize { index: 1 }));
    }

    /// Photos are decoded ahead in parallel, but the error is that of the first photo needed.
    #[test]
    fn the_first_needed_bad_photo_is_reported_for_any_thread_count() {
        let poses: Vec<_> = (0..6)
            .map(|i| Some(pose(f64::from(i) * 200.0, 0.0, 100.0, 0.0, 0.0, 0.0)))
            .collect();
        let points: Vec<_> = [0, 4, 2, 5]
            .map(|i| geo(f64::from(i) * 200.0, 0.0, 0.0))
            .into();
        for threads in [1, 8] {
            let mut c = Colorizer::new(model(), mount(), &poses, |i| match i {
                2 | 4 => Err(std::io::ErrorKind::NotFound.into()),
                _ => Ok(JPEG.to_vec()),
            });
            c.threads = threads;
            assert_eq!(c.colors(&points), Err(CameraError::PhotoRead { index: 4 }));
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        /// The index search finds the photo brute force finds, with cameras tilted up to the
        /// horizon, uneven ground, points above the cameras and points outside every footprint.
        #[test]
        fn index_matches_brute_force(
            shots in prop::collection::vec(
                (-300.0f64..300.0, -300.0f64..300.0, 40.0f64..120.0,
                 -1.3f64..1.3, -0.5f64..0.5, -3.2f64..3.2), 1..60),
            points in prop::collection::vec(
                (-400.0f64..400.0, -400.0f64..400.0, -30.0f64..150.0), 50),
            steep in 0.0f64..1.0,
        ) {
            let poses: Vec<_> = shots
                .iter()
                .map(|&(n, e, h, r, p, y)| Some(pose(n, e, h, r * steep, p * steep, y)))
                .collect();
            let c = colorizer(&poses);
            let c = &c.index;
            for (n, e, h) in points {
                let p = geo(n, e, h);
                prop_assert_eq!(c.best(p).map(|b| b.0), brute(c, p).map(|b| b.0));
            }
        }
    }
}
