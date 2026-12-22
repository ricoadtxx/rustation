//! Measures the camera conventions (axis map, principal point, boresight use, photo latency) by
//! consistency between sensors and between photos. Prints metric tables only.
//!
//! Usage: `latency_search <flight_dir> <calib_camera_dir> <calib_lidar_dir> <sbet> [pairs]`
//!
//! Scores, over single lidar returns thinned to one per ground cell, around photo pairs taken on
//! adjacent survey lines flown in opposite directions:
//! - `A0`: rank correlation of lidar reflectivity and photo luminance.
//! - `A`: the same correlation after removing the mean of each 3 m ground block from both.
//! - `B`: block-wise correlation of the luminance of the same points in the two photos of a pair.
//!
//! Never prints positions, calibration values, or file names. The fitted distance to 'none' is about
//! the size of the calibration boresight: do not publish it.
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use rustation_camera::{
    Boresight, Camera, CameraModel, CameraMount, Image, PrincipalPoint, photo_times,
};
use rustation_geo::wgs84::Geodetic;
use rustation_geo::{
    AxisMap, Body, Ecef, Georeferencer, LocalNed, Ned, QUBE640_AXIS_MAP, Rot, Sample, Trajectory,
    Vec3, survey_lines,
};
use rustation_ins::read_sbet;
use rustation_parse::calib::{CameraCalibration, LidarCalibration};
use rustation_parse::hesai::{DEFAULT_MIN_RANGE_M, HesaiReader};
use rustation_parse::summary::{SbgSummary, sbg_event_times};
use rustation_time::GpsTime;

type Res<T> = Result<T, Box<dyn Error>>;

/// Two search levels, coarse and fine: photo downsampling (pixels per side of one averaged pixel)
/// and the side of the ground block whose mean is removed (high pass), metres. The coarse level has
/// a correlation peak wide enough to be found on a 0.05 s latency grid.
const DOWN: [usize; 2] = [16, 4];
const BLOCK_M: [f64; 2] = [12.0, 3.0];
const COARSE: usize = 0;
const FINE: usize = 1;
/// Ground radius of a patch around the middle of a photo pair, metres.
const PATCH_RADIUS_M: f64 = 45.0;
/// One lidar return per cell of this side, metres.
const THIN_M: f64 = 0.35;
/// Smallest number of points for a score.
const MIN_POINTS: usize = 2000;
/// Lidar time window around a photo, seconds.
const WINDOW_S: f64 = 6.0;
const DEFAULT_PAIRS: usize = 6;

fn find_one(dir: &Path, ext: &str) -> Res<PathBuf> {
    let mut hits = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext));
    match (hits.next(), hits.next()) {
        (Some(p), None) => Ok(p),
        _ => Err(format!("expected exactly one *.{ext} file in the folder").into()),
    }
}

fn read_text(path: &Path) -> Res<String> {
    let mut s = String::new();
    File::open(path)?.take(2 << 20).read_to_string(&mut s)?;
    Ok(s)
}

fn secs(t: GpsTime, s: f64) -> GpsTime {
    GpsTime::from_ns(t.as_ns() + (s * 1e9) as i64)
}

fn sbet_trajectory(path: &Path, near: GpsTime) -> Res<Trajectory> {
    let recs = read_sbet(BufReader::new(File::open(path)?))?;
    let week = near.week_sow().0;
    let samples = recs
        .iter()
        .map(|r| Sample {
            t: GpsTime::from_ns(week * 604_800 * 1_000_000_000 + (r.sow_s * 1e9).round() as i64),
            position: Geodetic {
                lat_rad: r.lat_rad,
                lon_rad: r.lon_rad,
                h_m: r.h_m,
            }
            .to_ecef(),
            attitude: Rot::<Body, Ned>::from_rpy(r.roll_rad, r.pitch_rad, r.heading_rad),
        })
        .collect();
    Ok(Trajectory::from_samples(samples)?)
}

/// Downsampled luminance.
struct Gray {
    down: usize,
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Gray {
    fn new(img: &Image, down: usize) -> Self {
        let (fw, w, h) = (
            img.width() as usize,
            img.width() as usize / down,
            img.height() as usize / down,
        );
        let rgb = img.rgb();
        let mut v = vec![0f32; w * h];
        for y in 0..h * down {
            for x in 0..w * down {
                let i = (y * fw + x) * 3;
                v[(y / down) * w + x / down] += 0.299 * f32::from(rgb[i])
                    + 0.587 * f32::from(rgb[i + 1])
                    + 0.114 * f32::from(rgb[i + 2]);
            }
        }
        let n = (down * down) as f32;
        v.iter_mut().for_each(|p| *p /= n);
        Self { down, w, h, v }
    }

    /// Bilinear value at a full-resolution pixel position.
    fn at(&self, u: f64, v: f64) -> f64 {
        let x = (u / self.down as f64 - 0.5).clamp(0.0, (self.w - 1) as f64);
        let y = (v / self.down as f64 - 0.5).clamp(0.0, (self.h - 1) as f64);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let p = |x: usize, y: usize| f64::from(self.v[y * self.w + x]);
        (p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx) * (1.0 - fy)
            + (p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx) * fy
    }
}

struct Photo {
    event: GpsTime,
    gray: [Gray; 2],
    speed: f64,
}

struct Patch {
    photos: [Photo; 2],
    points: Vec<Vec3<Ecef>>,
    refl: Vec<f64>,
    block: [Vec<usize>; 2],
    blocks: [usize; 2],
}

fn pearson(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        xy += (a - mx) * (b - my);
        xx += (a - mx) * (a - mx);
        yy += (b - my) * (b - my);
    }
    xy / (xx * yy).sqrt()
}

fn ranks(x: &[f64]) -> Vec<f64> {
    let mut idx: Vec<usize> = (0..x.len()).collect();
    idx.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut r = vec![0.0; x.len()];
    let mut i = 0;
    while i < idx.len() {
        let mut j = i + 1;
        while j < idx.len() && x[idx[j]].total_cmp(&x[idx[i]]).is_eq() {
            j += 1;
        }
        for &k in &idx[i..j] {
            r[k] = (i + j - 1) as f64 / 2.0;
        }
        i = j;
    }
    r
}

/// Subtract each block's mean (blocks with fewer than 5 points become zero).
fn high_pass(x: &mut [f64], block: &[usize], blocks: usize) {
    let (mut sum, mut n) = (vec![0.0; blocks], vec![0u32; blocks]);
    for (v, &b) in x.iter().zip(block) {
        sum[b] += v;
        n[b] += 1;
    }
    for (v, &b) in x.iter_mut().zip(block) {
        *v = if n[b] >= 5 {
            *v - sum[b] / f64::from(n[b])
        } else {
            0.0
        };
    }
}

#[derive(Clone, Copy)]
struct Hyp {
    model: CameraModel,
    mount: CameraMount,
}

/// Luminance of every point of a patch in one photo; `NaN` where not seen.
fn look(
    traj: &Trajectory,
    h: &Hyp,
    patch: &Patch,
    photo: usize,
    latency: f64,
    level: usize,
) -> Vec<f64> {
    let ph = &patch.photos[photo];
    let Some(pose) = traj.pose(secs(ph.event, latency)) else {
        return vec![f64::NAN; patch.points.len()];
    };
    patch
        .points
        .iter()
        .map(|&p| {
            h.model
                .project(h.mount.to_camera(p, &pose))
                .map_or(f64::NAN, |[u, v]| ph.gray[level].at(u, v))
        })
        .collect()
}

/// `(A0, A)` of one photo from its luminances.
fn score_a(patch: &Patch, lum: &[f64], with_a0: bool, level: usize) -> Option<(f64, f64)> {
    let seen: Vec<usize> = (0..lum.len()).filter(|&i| lum[i].is_finite()).collect();
    if seen.len() < MIN_POINTS {
        return None;
    }
    let mut l: Vec<f64> = seen.iter().map(|&i| lum[i]).collect();
    let mut r: Vec<f64> = seen.iter().map(|&i| patch.refl[i]).collect();
    let block: Vec<usize> = seen.iter().map(|&i| patch.block[level][i]).collect();
    let a0 = if with_a0 {
        pearson(&ranks(&l), &ranks(&r))
    } else {
        0.0
    };
    high_pass(&mut l, &block, patch.blocks[level]);
    high_pass(&mut r, &block, patch.blocks[level]);
    Some((a0, pearson(&l, &r)))
}

fn score_b(patch: &Patch, a: &[f64], b: &[f64], level: usize) -> Option<f64> {
    let seen: Vec<usize> = (0..a.len())
        .filter(|&i| a[i].is_finite() && b[i].is_finite())
        .collect();
    if seen.len() < MIN_POINTS {
        return None;
    }
    let mut x: Vec<f64> = seen.iter().map(|&i| a[i]).collect();
    let mut y: Vec<f64> = seen.iter().map(|&i| b[i]).collect();
    let block: Vec<usize> = seen.iter().map(|&i| patch.block[level][i]).collect();
    high_pass(&mut x, &block, patch.blocks[level]);
    high_pass(&mut y, &block, patch.blocks[level]);
    Some(pearson(&x, &y))
}

#[derive(Clone, Copy)]
struct Score {
    a0: f64,
    a: f64,
    b: f64,
}

/// Means over all photos and pairs. `NaN` when fewer than half of them have enough points, so a
/// hypothesis cannot win on a few lucky photos.
fn score(
    traj: &Trajectory,
    h: &Hyp,
    patches: &[&Patch],
    latency: f64,
    with_a0: bool,
    level: usize,
) -> Score {
    let (mut a0, mut a, mut na, mut b, mut nb) = (0.0, 0.0, 0usize, 0.0, 0usize);
    for p in patches {
        let lum = [
            look(traj, h, p, 0, latency, level),
            look(traj, h, p, 1, latency, level),
        ];
        for l in &lum {
            if let Some((x, y)) = score_a(p, l, with_a0, level) {
                a0 += x;
                a += y;
                na += 1;
            }
        }
        if let Some(x) = score_b(p, &lum[0], &lum[1], level) {
            b += x;
            nb += 1;
        }
    }
    let mean = |s: f64, n: usize, of: usize| if 2 * n >= of { s / n as f64 } else { f64::NAN };
    Score {
        a0: mean(a0, na, 2 * patches.len()),
        a: mean(a, na, 2 * patches.len()),
        b: mean(b, nb, patches.len()),
    }
}

fn score_set(traj: &Trajectory, h: &Hyp, set: &[&Patch], latency: f64) -> Score {
    score(traj, h, set, latency, false, FINE)
}

fn range(from: f64, to: f64, step: f64) -> Vec<f64> {
    let n = ((to - from) / step).round() as usize;
    (0..=n).map(|i| from + i as f64 * step).collect()
}

/// `(x, value)` of the largest finite value.
fn peak(v: &[(f64, f64)]) -> (f64, f64) {
    v.iter()
        .copied()
        .filter(|p| p.1.is_finite())
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((f64::NAN, f64::NAN))
}

/// Range of x whose value is at least 90 % of the peak.
fn width90(v: &[(f64, f64)]) -> (f64, f64) {
    let (_, top) = peak(v);
    let inside: Vec<f64> = v.iter().filter(|p| p.1 >= 0.9 * top).map(|p| p.0).collect();
    (
        inside.first().copied().unwrap_or(f64::NAN),
        inside.last().copied().unwrap_or(f64::NAN),
    )
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
}

fn photo_list(dir: &Path) -> Res<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir.join("EmbeddedCameraPhotos"))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")))
        .collect();
    v.sort();
    Ok(v)
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().collect();
    let [_, flight, cam_dir, lidar_dir, sbet, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: latency_search <flight_dir> <calib_camera_dir> <calib_lidar_dir> <sbet> [pairs]"
                .into(),
        );
    };
    let want_pairs: usize = rest.first().map_or(Ok(DEFAULT_PAIRS), |s| s.parse())?;
    let flight = Path::new(flight);
    let sbg = find_one(flight, "sbg")?;
    let events = sbg_event_times(BufReader::new(File::open(&sbg)?))?;
    let leap = SbgSummary::scan(BufReader::new(File::open(&sbg)?))?
        .clock?
        .leap_seconds;
    let photos = photo_list(flight)?;
    println!(
        "photos {} events {} overflows {}",
        photos.len(),
        events.times.len(),
        events.overflows
    );
    let event = photo_times(&events.times, photos.len(), 0.0)?;
    let traj = sbet_trajectory(Path::new(sbet), events.times[0])?;
    let cal = CameraCalibration::from_yaml(&read_text(&find_one(Path::new(cam_dir), "camera")?)?)?;
    let cal = cal.first().ok_or("no camera in the calibration")?;
    let lidar =
        LidarCalibration::from_yaml(&read_text(&find_one(Path::new(lidar_dir), "profile")?)?)?;

    // only classes of the intrinsics, no values
    let i = cal.intrinsics;
    println!(
        "intrinsics class: f plausible in pixels {}; px,py look like offsets {}; a near 0 {}; a near 1 {}; s near 0 {}",
        i.f > f64::from(cal.width) / 3.0,
        i.px.abs() < f64::from(cal.width) / 4.0 && i.py.abs() < f64::from(cal.height) / 4.0,
        i.a.abs() < 0.01,
        (i.a - 1.0).abs() < 0.01,
        i.s.abs() < 1.0
    );

    // photo pairs on adjacent, opposite survey lines
    let lines = survey_lines(&traj);
    let velocity = |t: GpsTime| -> Option<Vec3<Ned>> {
        let (a, b) = (traj.pose(secs(t, -0.5))?, traj.pose(secs(t, 0.5))?);
        Some(a.r_ne.inverse() * (b.position - a.position))
    };
    let in_line: Vec<Vec<usize>> = lines
        .iter()
        .map(|l| {
            (0..event.len())
                .filter(|&k| event[k] >= secs(l.t0, 2.0) && event[k] <= secs(l.t1, -2.0))
                .collect()
        })
        .collect();
    // for each line, its middle photo and the nearest photo of any opposite line
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut nearest = Vec::new();
    for (li, l) in in_line.iter().enumerate() {
        let Some(&a) = l.get(l.len() / 2) else {
            continue;
        };
        let (Some(pa), Some(va)) = (traj.pose(event[a]), velocity(event[a])) else {
            continue;
        };
        let local = LocalNed::new(&pa);
        let near = in_line
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != li)
            .flat_map(|(_, other)| other.iter())
            .filter_map(|&b| {
                let vb = velocity(event[b])?;
                if va.x() * vb.x() + va.y() * vb.y() >= 0.0 {
                    return None;
                }
                let d = local.to_ned(traj.pose(event[b])?.position);
                Some((b, d.x().hypot(d.y())))
            })
            .min_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((b, d)) = near {
            nearest.push(d.round());
            if d < 80.0 && !pairs.contains(&(b, a)) {
                pairs.push((a, b));
            }
        }
    }
    println!(
        "photos per line {:?}; distance to the nearest opposite photo, m {nearest:?}",
        in_line.iter().map(Vec::len).collect::<Vec<_>>()
    );
    println!(
        "survey lines {}; opposite adjacent photo pairs {}",
        lines.len(),
        pairs.len()
    );
    let n = want_pairs.min(pairs.len());
    let pairs: Vec<(usize, usize)> = (0..n)
        .map(|i| pairs[(2 * i + 1) * pairs.len() / (2 * n)])
        .collect();

    let mut patches = Vec::new();
    let mut centres = Vec::new();
    for &(a, b) in &pairs {
        let (pa, pb) = (
            traj.pose(event[a]).ok_or("no pose")?,
            traj.pose(event[b]).ok_or("no pose")?,
        );
        let local = LocalNed::new(&pa);
        let mid = local.to_ned(pb.position);
        centres.push((local, [mid.x() / 2.0, mid.y() / 2.0]));
        let load = |k: usize| -> Res<Photo> {
            let v = velocity(event[k]).ok_or("no velocity")?;
            let img = Image::from_jpeg(&fs::read(&photos[k])?)?;
            Ok(Photo {
                event: event[k],
                gray: DOWN.map(|d| Gray::new(&img, d)),
                speed: v.x().hypot(v.y()),
            })
        };
        patches.push(Patch {
            photos: [load(a)?, load(b)?],
            points: Vec::new(),
            refl: Vec::new(),
            block: [Vec::new(), Vec::new()],
            blocks: [0; 2],
        });
    }

    // lidar returns: one pass over the file
    let georef =
        Georeferencer::new(&traj, &lidar, QUBE640_AXIS_MAP).ok_or("calibration lacks a channel")?;
    let windows: Vec<(usize, GpsTime, GpsTime)> = patches
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            p.photos
                .iter()
                .map(move |ph| (i, secs(ph.event, -WINDOW_S), secs(ph.event, WINDOW_S)))
        })
        .collect();
    let last = windows.iter().map(|w| w.2).max().ok_or("no photo pair")?;
    let mut seen: Vec<HashSet<(i64, i64)>> = vec![HashSet::new(); patches.len()];
    let mut blocks: Vec<[HashMap<(i64, i64), usize>; 2]> = vec![Default::default(); patches.len()];
    let mut reader = HesaiReader::new(BufReader::with_capacity(
        1 << 20,
        File::open(find_one(flight, "hesai")?)?,
    ))?;
    let angles = reader.angles().clone();
    let mut inside = false;
    while let Some(p) = reader.next_packet()? {
        let Ok(t) = GpsTime::from_utc(&p.utc, leap) else {
            continue;
        };
        if t > last && inside {
            break;
        }
        let hit: Vec<usize> = windows
            .iter()
            .filter(|w| t >= w.1 && t <= w.2)
            .map(|w| w.0)
            .collect();
        if hit.is_empty() {
            continue;
        }
        inside = true;
        let Ok(returns) = p.returns(&angles, leap, DEFAULT_MIN_RANGE_M) else {
            continue;
        };
        for r in returns
            .iter()
            .filter(|r| r.number_of_returns == 1 && r.range_m > 10.0)
        {
            let Some(e) = georef.point(r) else { continue };
            for &i in &hit {
                let (local, c) = &centres[i];
                let q = local.to_ned(e);
                let (x, y) = (q.x() - c[0], q.y() - c[1]);
                if x.hypot(y) > PATCH_RADIUS_M
                    || !seen[i].insert(((x / THIN_M).floor() as i64, (y / THIN_M).floor() as i64))
                {
                    continue;
                }
                for (level, side) in BLOCK_M.iter().enumerate() {
                    let n = blocks[i][level].len();
                    let b = *blocks[i][level]
                        .entry(((x / side).floor() as i64, (y / side).floor() as i64))
                        .or_insert(n);
                    patches[i].block[level].push(b);
                }
                patches[i].points.push(e);
                patches[i].refl.push(f64::from(r.reflectivity));
            }
        }
    }
    for (i, p) in patches.iter_mut().enumerate() {
        p.blocks = [blocks[i][0].len(), blocks[i][1].len()];
        println!(
            "pair {i}: points {}; ground speeds {:.1} and {:.1} m/s",
            p.points.len(),
            p.photos[0].speed,
            p.photos[1].speed
        );
    }

    let refs: Vec<&Patch> = patches.iter().collect();

    // stage 1: every axis map that looks down, with intrinsics and boresight hypotheses
    println!(
        "\nstage 1 (coarse, latency -0.6..1.4 step 0.05): axis principal boresight | A | B at the best A+B latency"
    );
    let coarse = range(-0.6, 1.4, 0.05);
    let key = |v: f64| if v.is_finite() { v } else { -1.0 };
    let mut table = Vec::new();
    for (axis, map) in AxisMap::ALL.iter().enumerate() {
        for bore in [
            Boresight::Ignored,
            Boresight::Small,
            Boresight::SmallNegated,
            Boresight::Full,
        ] {
            let mount = CameraMount::new(&cal.mounting, *map, bore);
            let z = mount.r_bc * Vec3::new(0.0, 0.0, 1.0);
            if z.z() < 0.7 {
                continue;
            }
            for principal in [PrincipalPoint::Absolute, PrincipalPoint::FromCentre] {
                let h = Hyp {
                    model: CameraModel::from_calibration(cal, principal)?,
                    mount,
                };
                let best = coarse
                    .iter()
                    .map(|&l| (l, score(&traj, &h, &refs, l, false, COARSE)))
                    .max_by(|x, y| (key(x.1.a) + key(x.1.b)).total_cmp(&(key(y.1.a) + key(y.1.b))))
                    .ok_or("empty latency range")?;
                table.push((axis, principal, bore, best));
            }
        }
    }
    table.sort_by(|x, y| (key(y.3.1.a) + key(y.3.1.b)).total_cmp(&(key(x.3.1.a) + key(x.3.1.b))));
    for (axis, principal, bore, (l, sc)) in table.iter().take(12) {
        println!(
            "  {axis:>2} {principal:?} {bore:?} | {:.4} | {:.4} @ {l:.2}",
            sc.a, sc.b
        );
    }
    let &(axis, principal, win_bore, _) = table.first().ok_or("no candidate looks down")?;
    println!("  hypotheses tried: {}", table.len());

    // stage 2: fine latency for the winning axis and principal point, boresight variants
    let map = AxisMap::ALL[axis];
    let model = CameraModel::from_calibration(cal, principal)?;
    let base = CameraMount::new(&cal.mounting, map, Boresight::Ignored);
    let small = cal
        .mounting
        .boresight_rad
        .map(|a| a - (a / std::f64::consts::FRAC_PI_2).round() * std::f64::consts::FRAC_PI_2);
    // the same small angles read as camera-frame roll, pitch, heading (first order)
    let cam = map.to_rot_from::<Body>() * Vec3::<Body>::new(small[0], small[1], small[2]);
    let with = |d: [f64; 3]| CameraMount {
        r_bc: Rot::<Body, Body>::from_delta_rpy(d[0], d[1], d[2]) * base.r_bc,
        lever_b: base.lever_b,
    };
    let mut variants = vec![
        ("none", base),
        (
            "small body +",
            CameraMount::new(&cal.mounting, map, Boresight::Small),
        ),
        (
            "small body -",
            CameraMount::new(&cal.mounting, map, Boresight::SmallNegated),
        ),
        ("small camera +", with([cam.x(), cam.y(), cam.z()])),
        ("small camera -", with([-cam.x(), -cam.y(), -cam.z()])),
    ];
    let full = CameraMount::new(&cal.mounting, map, Boresight::Full);
    if (full.r_bc * Vec3::new(0.0, 0.0, 1.0)).z() > 0.7 {
        variants.push(("full angles on this axis", full));
    }
    // one window for every variant, wide enough for the coarse peak of each of them
    let fine = range(0.0, 0.8, 0.01);
    println!(
        "\nstage 2: axis {axis}, principal {principal:?} (stage 1 boresight {win_bore:?}); variant | A peak@lat (90% width) | B peak@lat (90% width)"
    );
    let mut best: Option<(f64, &str, CameraMount, f64, f64)> = None;
    let mut none_latency = 0.0;
    for (name, mount) in &variants {
        let h = Hyp {
            model,
            mount: *mount,
        };
        let s: Vec<(f64, Score)> = fine
            .iter()
            .map(|&l| (l, score(&traj, &h, &refs, l, false, FINE)))
            .collect();
        let a: Vec<(f64, f64)> = s.iter().map(|(l, s)| (*l, s.a)).collect();
        let b: Vec<(f64, f64)> = s.iter().map(|(l, s)| (*l, s.b)).collect();
        let (pa, pb, wa, wb) = (peak(&a), peak(&b), width90(&a), width90(&b));
        println!(
            "  {name:<24} | {:.4}@{:.2} ({:.2}..{:.2}) | {:.4}@{:.2} ({:.2}..{:.2})",
            pa.1, pa.0, wa.0, wa.1, pb.1, pb.0, wb.0, wb.1
        );
        if *name == "none" {
            none_latency = (pa.0 + pb.0) / 2.0;
        }
        let total = key(pa.1) + key(pb.1);
        if best.is_none_or(|b| total > b.0) {
            best = Some((total, name, *mount, pa.0, pb.0));
        }
    }
    let (_, name, mount, lat_a, lat_b) = best.ok_or("no variant")?;
    let lat = (lat_a + lat_b) / 2.0;
    let h = Hyp { model, mount };
    println!("\nbest variant: {name}; curve: latency | A0 | A | B");
    for l in range(-0.2, 0.8, 0.05) {
        let s = score(&traj, &h, &refs, l, true, FINE);
        println!("  {l:>5.2} | {:.4} | {:.4} | {:.4}", s.a0, s.a, s.b);
    }
    println!("around the peak: latency | A0 | A | B");
    for l in range(lat - 0.05, lat + 0.05, 0.01) {
        let s = score(&traj, &h, &refs, l, true, FINE);
        println!("  {l:>5.2} | {:.4} | {:.4} | {:.4}", s.a0, s.a, s.b);
    }

    // intrinsics hypotheses at the best latency
    println!("\nintrinsics at latency {lat:.3}: hypothesis | A | B");
    let size = [cal.width, cal.height];
    let c = match principal {
        PrincipalPoint::Absolute => [i.px, i.py],
        PrincipalPoint::FromCentre => [
            f64::from(cal.width) / 2.0 + i.px,
            f64::from(cal.height) / 2.0 + i.py,
        ],
    };
    let aspect = if i.a.abs() < 0.5 { 1.0 + i.a } else { i.a };
    let (focal, k, t) = ([i.f, i.f * aspect], [i.k1, i.k2, i.k3], [i.t1, i.t2]);
    let centre = [f64::from(cal.width) / 2.0, f64::from(cal.height) / 2.0];
    let models = [
        ("as used", model),
        (
            "no distortion",
            CameraModel::new(size, focal, c, i.s, [0.0; 3], [0.0; 2])?,
        ),
        (
            "radial only",
            CameraModel::new(size, focal, c, i.s, k, [0.0; 2])?,
        ),
        (
            "t1 t2 in OpenCV order",
            CameraModel::new(size, focal, c, i.s, k, [t[1], t[0]])?,
        ),
        (
            "distortion negated",
            CameraModel::new(size, focal, c, i.s, k.map(|v| -v), t.map(|v| -v))?,
        ),
        (
            "square pixels, no skew",
            CameraModel::new(size, [i.f, i.f], c, 0.0, k, t)?,
        ),
        (
            "principal at centre",
            CameraModel::new(size, focal, centre, i.s, k, t)?,
        ),
    ];
    for (name, model) in models {
        let s = score(&traj, &Hyp { model, mount }, &refs, lat, false, FINE);
        println!("  {name:<22} | {:.4} | {:.4}", s.a, s.b);
    }

    // per photo and per pair peaks: spread and direction dependence
    println!("\nper pair: speeds | A latency photo 1, photo 2 | B latency");
    let (mut all_a, mut all_b) = (Vec::new(), Vec::new());
    let mut by_speed: Vec<(f64, f64)> = Vec::new();
    for (i, p) in patches.iter().enumerate() {
        let mut a = [Vec::new(), Vec::new()];
        let mut b = Vec::new();
        for &l in &fine {
            let lum = [
                look(&traj, &h, p, 0, l, FINE),
                look(&traj, &h, p, 1, l, FINE),
            ];
            for k in 0..2 {
                a[k].push((
                    l,
                    score_a(p, &lum[k], false, FINE).map_or(f64::NAN, |s| s.1),
                ));
            }
            b.push((l, score_b(p, &lum[0], &lum[1], FINE).unwrap_or(f64::NAN)));
        }
        let (a0, a1, b) = (peak(&a[0]), peak(&a[1]), peak(&b));
        println!(
            "  {i}: {:.1} {:.1} | {:.2} ({:.3}) {:.2} ({:.3}) | {:.2} ({:.3})",
            p.photos[0].speed, p.photos[1].speed, a0.0, a0.1, a1.0, a1.1, b.0, b.1
        );
        for (k, v) in [a0, a1].into_iter().enumerate() {
            if v.0.is_finite() {
                all_a.push(v.0);
                by_speed.push((p.photos[k].speed, v.0));
            }
        }
        if b.0.is_finite() {
            all_b.push(b.0);
        }
    }
    let dev = |v: &[f64]| {
        let m = median(v.to_vec());
        median(v.iter().map(|x| (x - m).abs()).collect())
    };
    println!(
        "A per photo: median {:.3} s, MAD {:.3} s; B per pair: median {:.3} s, MAD {:.3} s",
        median(all_a.clone()),
        dev(&all_a),
        median(all_b.clone()),
        dev(&all_b)
    );
    by_speed.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (slow, fast) = by_speed.split_at(by_speed.len() / 2);
    for (name, g) in [("slower half", slow), ("faster half", fast)] {
        println!(
            "  {name}: median speed {:.1} m/s, median A latency {:.3} s",
            median(g.iter().map(|v| v.0).collect()),
            median(g.iter().map(|v| v.1).collect())
        );
    }

    // image motion per 10 ms of latency
    let mut shift = Vec::new();
    for p in &patches {
        for ph in &p.photos {
            let (Some(q0), Some(q1)) = (
                traj.pose(secs(ph.event, lat)),
                traj.pose(secs(ph.event, lat + 0.01)),
            ) else {
                continue;
            };
            for &e in p.points.iter().step_by(50) {
                if let (Some(a), Some(b)) = (
                    h.model.project(h.mount.to_camera(e, &q0)),
                    h.model.project(h.mount.to_camera(e, &q1)),
                ) {
                    shift.push((a[0] - b[0]).hypot(a[1] - b[1]));
                }
            }
        }
    }
    println!(
        "image motion for 0.01 s of latency: median {:.1} px",
        median(shift)
    );

    // joint fit: a free rotation in the body frame on top of the axis map, and the latency
    println!(
        "\nfit of 3 body angles and latency (A+B), then distance of the fitted R_bc to each reading of the .camera boresight"
    );
    // start angles and latency of the two searches: the best variant, and the axis map alone
    let delta = mount.r_bc.matrix() * base.r_bc.matrix().transpose();
    let from_best = ([delta[(2, 1)], delta[(0, 2)], delta[(1, 0)]], lat);
    let from_none = ([0.0; 3], none_latency);
    let fit = |set: &[&Patch], start: ([f64; 3], f64)| {
        let eval = |d: [f64; 3], l: f64| {
            let h = Hyp {
                model,
                mount: with(d),
            };
            let s = score_set(&traj, &h, set, l);
            (s.a + s.b, s)
        };
        let (mut d, mut l) = start;
        let mut top = eval(d, l);
        for (angle, time) in [
            (0.4f64, 0.02),
            (0.2, 0.01),
            (0.1, 0.005),
            (0.05, 0.0025),
            (0.025, 0.0025),
        ] {
            loop {
                let mut moved = false;
                for k in 0..4 {
                    for sign in [1.0, -1.0] {
                        let (mut d2, mut l2) = (d, l);
                        if k < 3 {
                            d2[k] += sign * angle.to_radians();
                        } else {
                            l2 += sign * time;
                        }
                        let e = eval(d2, l2);
                        if e.0 > top.0 + 1e-6 {
                            (d, l, top, moved) = (d2, l2, e, true);
                        }
                    }
                }
                if !moved {
                    break;
                }
            }
        }
        (with(d), l, top.1)
    };
    let angle_deg = |a: &Rot<Camera, Body>, b: &Rot<Camera, Body>| {
        let m = a.matrix().transpose() * b.matrix();
        ((m.trace() - 1.0) / 2.0)
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees()
    };
    let full_rot = Rot::<Body, Body>::from_delta_rpy(
        cal.mounting.boresight_rad[0],
        cal.mounting.boresight_rad[1],
        cal.mounting.boresight_rad[2],
    );
    let all: Vec<&Patch> = patches.iter().collect();
    let even: Vec<&Patch> = patches.iter().step_by(2).collect();
    let odd: Vec<&Patch> = patches.iter().skip(1).step_by(2).collect();
    let mut fits = Vec::new();
    for (name, set, start) in [
        ("all pairs", &all, from_best),
        ("even pairs", &even, from_best),
        ("odd pairs", &odd, from_best),
        ("all pairs, started from 'none'", &all, from_none),
    ] {
        let (m, l, sc) = fit(set, start);
        println!("{name}: latency {l:.4} s, A {:.4}, B {:.4}", sc.a, sc.b);
        for (vname, v) in &variants {
            println!(
                "    distance to '{vname}': {:.2} deg",
                angle_deg(&m.r_bc, &v.r_bc)
            );
        }
        // the angles as a body-to-camera rotation (transposed), with any axis map on either side
        let transposed = AxisMap::ALL
            .iter()
            .flat_map(|p| {
                let t = full_rot.inverse();
                [
                    t * p.to_rot_from::<Camera>(),
                    p.to_rot_from::<Body>() * t * map.to_rot_from::<Camera>(),
                    p.to_rot_from::<Body>() * full_rot * map.to_rot_from::<Camera>(),
                    full_rot * p.to_rot_from::<Camera>(),
                ]
                .into_iter()
                .enumerate()
                .collect::<Vec<_>>()
            })
            .map(|(form, r)| (angle_deg(&m.r_bc, &r), form))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((d, form)) = transposed {
            println!("    closest full-angle composition: form {form}, {d:.2} deg");
        }
        fits.push(m);
    }
    println!(
        "even vs odd fit: {:.2} deg apart",
        angle_deg(&fits[1].r_bc, &fits[2].r_bc)
    );

    Ok(())
}
