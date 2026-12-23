//! The flight trajectory of each flight of the open project, read from its `.sbg` before any
//! processing. No egui. Positions are flight coordinates: nothing here prints them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Weak};

use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_geo::{SegmentKind, Trajectory, Utm, UtmPoint, flight_segments, trajectory_from_sbg};
use rustation_time::GpsTime;

use crate::edits::{self, Edit};
use crate::job::Wake;
use crate::tolerance::FLIGHTS_APART_M;
use crate::viewer::WakeOnDrop;

/// Spacing of the polyline: fine enough that turns stay smooth.
const DECIMATE_NS: i64 = 200_000_000;
/// Reads that run at the same time.
const MAX_READS: usize = 2;

#[derive(Clone, Copy)]
pub struct TrackPoint {
    pub t: GpsTime,
    /// UTM easting, northing, ellipsoidal height; metres.
    pub pos: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackSegment {
    pub kind: SegmentKind,
    /// J01.. for survey lines, T01.. for turns and transits, each in time order.
    pub number: u16,
    pub t0: GpsTime,
    pub t1: GpsTime,
    pub length_m: f64,
    /// Changed by the user (kind or range), see [`crate::edits`].
    pub edited: bool,
    /// A survey line that is not processed.
    pub skip: bool,
    /// The user gave this survey line another range than the automatic one.
    pub ranged: bool,
}

#[derive(Clone)]
pub struct Track {
    pub epsg: u32,
    pub area: Area,
    /// Strictly increasing in time; holds every segment boundary.
    pub points: Arc<Vec<TrackPoint>>,
    /// The segments as detected.
    pub auto: Arc<Vec<TrackSegment>>,
    /// The segments shown: [`Self::auto`] with the user's edits, index for index.
    pub segments: Vec<TrackSegment>,
}

/// The latitudes and longitudes flown over, radians: least and largest. A position, so no `Debug`.
#[derive(Clone, Copy)]
pub struct Area {
    lat: [f64; 2],
    lon: [f64; 2],
}

impl Area {
    /// About how far the nearest edges are apart, metres; 0 when they overlap.
    /// shortcut: wrong across the 180 degree meridian; wrap the longitudes when flown there.
    fn gap_m(&self, o: &Self) -> f64 {
        const EARTH_M: f64 = 6.371e6;
        let gap = |a: [f64; 2], b: [f64; 2]| (b[0] - a[1]).max(a[0] - b[1]).max(0.0);
        let lat = (self.lat[0] + o.lat[0]) / 2.0;
        let (n, e) = (gap(self.lat, o.lat), gap(self.lon, o.lon) * lat.cos());
        EARTH_M * n.hypot(e)
    }
}

/// Why a flight may not belong to the others of its project.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Apart {
    /// Metres to the nearest flight that is not beside it.
    pub far_m: Option<f64>,
    pub other_zone: bool,
}

/// Compares the flights whose track is known. Those beside each other (up to
/// [`FLIGHTS_APART_M`]) form a group, and every flight outside the largest group is far; of equally
/// large groups none is the right one, so all are. The same goes for UTM zones.
pub fn apart(tracks: &[Option<Arc<Track>>]) -> Vec<Apart> {
    let known: Vec<(usize, &Track)> = (tracks.iter().enumerate())
        .filter_map(|(i, t)| Some((i, t.as_deref()?)))
        .collect();
    let gap = |a: usize, b: usize| known[a].1.area.gap_m(&known[b].1.area);
    let mut group: Vec<usize> = (0..known.len()).collect();
    for a in 0..known.len() {
        for b in 0..a {
            if group[a] != group[b] && gap(a, b) <= FLIGHTS_APART_M {
                let (from, to) = (group[a], group[b]);
                group
                    .iter_mut()
                    .filter(|g| **g == from)
                    .for_each(|g| *g = to);
            }
        }
    }
    let zones: Vec<u32> = known.iter().map(|k| k.1.epsg).collect();
    let mut out = vec![Apart::default(); tracks.len()];
    for (k, &(i, _)) in known.iter().enumerate() {
        let others = (0..known.len()).filter(|&o| group[o] != group[k]);
        out[i] = Apart {
            far_m: (!main_group(&group, k))
                .then(|| others.map(|o| gap(k, o)).fold(f64::INFINITY, f64::min)),
            other_zone: !main_group(&zones, k),
        };
    }
    out
}

/// Whether item `k` is in the one largest set of equal items.
fn main_group<T: Ord + Copy>(items: &[T], k: usize) -> bool {
    let mut sizes = BTreeMap::new();
    for item in items {
        *sizes.entry(*item).or_insert(0) += 1;
    }
    let own = sizes.remove(&items[k]);
    sizes.values().all(|&n| Some(n) < own)
}

impl std::fmt::Debug for Track {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Track({} points, <redacted>)", self.points.len())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackError {
    Missing,
    Multiple,
    /// English, like the pipeline errors.
    Read(String),
}

/// The zone of a WGS84 UTM EPSG code.
fn utm_of(epsg: u32) -> Option<Utm> {
    let south = match epsg / 100 {
        326 => false,
        327 => true,
        _ => return None,
    };
    Utm::new(u8::try_from(epsg % 100).ok()?, south).ok()
}

/// Seconds from `a` to `b`.
pub fn seconds(a: GpsTime, b: GpsTime) -> f64 {
    b.as_ns().saturating_sub(a.as_ns()) as f64 / 1e9
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (b[i] - a[i]).powi(2)).sum::<f64>().sqrt()
}

impl Track {
    /// The same segments, UTM zone and coordinates as `rustation process` without `--zone`.
    pub fn from_trajectory(traj: &Trajectory) -> Result<Self, TrackError> {
        let (t0, t1) = traj.span();
        let middle = GpsTime::from_ns(t0.as_ns() + (t1.as_ns() - t0.as_ns()) / 2);
        // in a gap of the solution the pipeline gives up, but the track can still be shown
        let mid = traj.pose(middle).map(|p| p.position).or_else(|| {
            traj.samples()
                .iter()
                .min_by_key(|s| (s.t.as_ns() - middle.as_ns()).abs())
                .map(|s| s.position)
        });
        let mid = mid.ok_or_else(|| TrackError::Read("no trajectory samples".into()))?;
        let utm = Utm::for_geodetic(&ecef_to_geodetic(&mid));
        let segments = flight_segments(traj);
        let mut bounds: Vec<GpsTime> = segments.iter().map(|s| s.t1).collect();
        bounds.sort_unstable();
        let mut points: Vec<TrackPoint> = Vec::new();
        let mut area = Area {
            lat: [f64::INFINITY, f64::NEG_INFINITY],
            lon: [f64::INFINITY, f64::NEG_INFINITY],
        };
        for s in traj.samples() {
            let due = points
                .last()
                .is_none_or(|p| s.t.as_ns() - p.t.as_ns() >= DECIMATE_NS);
            if due || s.t == t1 || bounds.binary_search(&s.t).is_ok() {
                let g = ecef_to_geodetic(&s.position);
                for (range, v) in [(&mut area.lat, g.lat_rad), (&mut area.lon, g.lon_rad)] {
                    *range = [range[0].min(v), range[1].max(v)];
                }
                let p = utm.forward(&g);
                points.push(TrackPoint {
                    t: s.t,
                    pos: [p.easting_m, p.northing_m, p.h_m],
                });
            }
        }
        let mut track = Self {
            epsg: utm.epsg(),
            area,
            points: Arc::new(points),
            auto: Arc::default(),
            segments: Vec::new(),
        };
        let (mut lines, mut others) = (0, 0);
        track.segments = segments
            .into_iter()
            .map(|s| {
                let number: &mut u16 = if s.kind == SegmentKind::Survey {
                    &mut lines
                } else {
                    &mut others
                };
                *number = number.saturating_add(1);
                TrackSegment {
                    kind: s.kind,
                    number: *number,
                    t0: s.t0,
                    t1: s.t1,
                    length_m: track.length_between(s.t0, s.t1),
                    edited: false,
                    skip: false,
                    ranged: false,
                }
            })
            .collect();
        track.auto = Arc::new(track.segments.clone());
        Ok(track)
    }

    /// The same track in the UTM zone of `epsg`; `None` when `epsg` is not a WGS84 UTM zone or
    /// already the track's. Segment lengths stay those of the old zone until edits are applied.
    pub fn in_zone(&self, epsg: u32) -> Option<Self> {
        let utm = utm_of(epsg).filter(|_| epsg != self.epsg)?;
        let from = utm_of(self.epsg)?;
        let points = self.points.iter().map(|p| {
            let geodetic = from.inverse(&UtmPoint {
                easting_m: p.pos[0],
                northing_m: p.pos[1],
                h_m: p.pos[2],
            });
            let q = utm.forward(&geodetic);
            TrackPoint {
                t: p.t,
                pos: [q.easting_m, q.northing_m, q.h_m],
            }
        });
        Some(Self {
            epsg,
            area: self.area,
            points: Arc::new(points.collect()),
            auto: Arc::clone(&self.auto),
            segments: self.segments.clone(),
        })
    }

    /// The line from `t0` to `t1`: the points between, and interpolated ones at both ends.
    pub fn polyline(&self, t0: GpsTime, t1: GpsTime) -> Vec<TrackPoint> {
        let end = |t| self.position(t).map(|pos| TrackPoint { t, pos });
        let inner = self.between(t0, t1);
        let inner = inner.iter().filter(|p| p.t > t0 && p.t < t1).copied();
        end(t0)
            .into_iter()
            .chain(inner)
            .chain(end(t1).filter(|_| t1 > t0))
            .collect()
    }

    /// Stretches of the flight that no segment covers, for example before a shortened first
    /// line.
    pub fn uncovered(&self) -> Vec<(GpsTime, GpsTime)> {
        let mut out = Vec::new();
        let mut at = self.start();
        for s in self.segments.iter().filter(|s| s.t1 > s.t0) {
            if s.t0 > at {
                out.push((at, s.t0));
            }
            at = at.max(s.t1);
        }
        if self.end() > at {
            out.push((at, self.end()));
        }
        out
    }

    pub fn length_between(&self, t0: GpsTime, t1: GpsTime) -> f64 {
        length(&self.polyline(t0, t1))
    }

    pub fn start(&self) -> GpsTime {
        self.points.first().map_or(GpsTime::from_ns(0), |p| p.t)
    }

    pub fn end(&self) -> GpsTime {
        self.points.last().map_or(GpsTime::from_ns(0), |p| p.t)
    }

    pub fn duration_s(&self) -> f64 {
        seconds(self.start(), self.end())
    }

    pub fn length_m(&self) -> f64 {
        length(&self.points)
    }

    /// The points from `t0` to `t1`, both included.
    pub fn between(&self, t0: GpsTime, t1: GpsTime) -> &[TrackPoint] {
        let a = self.points.partition_point(|p| p.t < t0);
        let b = self.points.partition_point(|p| p.t <= t1);
        self.points.get(a..b).unwrap_or(&[])
    }

    /// Linear between the neighbouring points; clamped to the ends. `None` without points.
    pub fn position(&self, t: GpsTime) -> Option<[f64; 3]> {
        let after = self.points.partition_point(|p| p.t <= t);
        let a = self.points.get(after.saturating_sub(1))?;
        let Some(b) = self.points.get(after).filter(|_| after > 0) else {
            return Some(a.pos);
        };
        let f = seconds(a.t, t) / seconds(a.t, b.t);
        Some(std::array::from_fn(|i| {
            a.pos[i] + f * (b.pos[i] - a.pos[i])
        }))
    }

    /// Smallest and largest of each coordinate.
    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let mut all = self.points.iter().map(|p| p.pos);
        let first = all.next().unwrap_or_default();
        all.fold((first, first), |(min, max), p| {
            (
                std::array::from_fn(|i| min[i].min(p[i])),
                std::array::from_fn(|i| max[i].max(p[i])),
            )
        })
    }
}

fn length(points: &[TrackPoint]) -> f64 {
    points
        .windows(2)
        .map(|w| distance(w[0].pos, w[1].pos))
        .sum()
}

/// Reads a large file, tells how far it is, and fails once nobody holds the percentage any more,
/// so an unwanted read stops.
pub(crate) struct Wanted<R> {
    inner: R,
    percent: Weak<AtomicU8>,
    read: u64,
    size: u64,
    /// This file is number `at` (from 0) of `of`, which share the percentage.
    at: usize,
    of: usize,
}

impl<R> Wanted<R> {
    pub(crate) fn new(inner: R, percent: Weak<AtomicU8>, size: u64, at: usize, of: usize) -> Self {
        Self {
            inner,
            percent,
            read: 0,
            size,
            at,
            of,
        }
    }
}

impl<R: Read> Read for Wanted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(percent) = self.percent.upgrade() else {
            return Err(io::Error::other("cancelled"));
        };
        let n = self.inner.read(buf)?;
        self.read = self.read.saturating_add(n as u64);
        // at most 99: what was read still has to be worked through
        let file = (self.read.saturating_mul(100) / self.size.max(1)).min(99);
        let all = (self.at as u64 * 100 + file) / self.of.max(1) as u64;
        percent.store(u8::try_from(all.min(99)).unwrap_or(99), Ordering::Relaxed);
        Ok(n)
    }
}

/// Exactly one `.sbg` in the root of the flight folder, like the pipeline.
fn sbg_file(folder: &Path) -> Result<PathBuf, TrackError> {
    let entries = std::fs::read_dir(folder)
        .map_err(|e| TrackError::Read(format!("cannot list the flight folder: {e}")))?;
    let mut found = entries.flatten().map(|e| e.path()).filter(|p| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("sbg"))
            && p.is_file()
    });
    match (found.next(), found.next()) {
        (Some(p), None) => Ok(p),
        (None, _) => Err(TrackError::Missing),
        _ => Err(TrackError::Multiple),
    }
}

fn read(folder: &Path, percent: Weak<AtomicU8>) -> Result<Track, TrackError> {
    let file = File::open(sbg_file(folder)?)
        .map_err(|e| TrackError::Read(format!("cannot open sbg file: {e}")))?;
    let size = file.metadata().map_or(0, |m| m.len());
    let file = Wanted::new(file, percent, size, 0, 1);
    let (traj, _) = trajectory_from_sbg(BufReader::new(file))
        .map_err(|e| TrackError::Read(format!("sbg: {e}")))?;
    Track::from_trajectory(&traj)
}

/// The track of the flight in `folder`. Blocks: for tests and the reader threads.
pub fn load(folder: &Path) -> Result<Track, TrackError> {
    let token = Arc::default();
    read(folder, Arc::downgrade(&token))
}

pub enum Load {
    Waiting,
    /// The percentage read; dropping it cancels the thread.
    Reading(Receiver<Result<Track, TrackError>>, Arc<AtomicU8>),
    Ready(Arc<Track>),
    Failed(TrackError),
}

/// The tracks of the flights of the open project, by flight folder.
#[derive(Default)]
pub struct Tracks {
    loads: BTreeMap<PathBuf, Load>,
    /// The last edited track of each flight.
    shown: BTreeMap<PathBuf, Shown>,
    /// The flights added since nothing was loading, for [`Tracks::overall`].
    batch: BTreeSet<PathBuf>,
}

/// An edited track and what it was made from.
struct Shown {
    from: Arc<Track>,
    edits: Vec<Edit>,
    epsg: Option<u32>,
    result: Arc<Track>,
}

/// Reads on its own thread. `wake` runs when the thread ends, also by panic.
fn spawn_read(
    read: impl FnOnce() -> Result<Track, TrackError> + Send + 'static,
    wake: Wake,
) -> Receiver<Result<Track, TrackError>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        // Locals drop in reverse order: the sender first, so the wake-up sees the channel closed.
        let _wake = WakeOnDrop(move || wake());
        let send = send;
        let _ = send.send(read());
    });
    receive
}

impl Tracks {
    /// Keeps exactly the flights in `folders`, takes finished reads and starts waiting ones.
    pub fn sync<'a>(&mut self, folders: impl Iterator<Item = &'a Path> + Clone, wake: &Wake) {
        self.loads.retain(|k, _| folders.clone().any(|f| f == k));
        self.shown.retain(|k, _| self.loads.contains_key(k));
        for folder in folders {
            if !self.loads.contains_key(folder) {
                self.loads.insert(folder.to_owned(), Load::Waiting);
                self.batch.insert(folder.to_owned());
            }
        }
        let mut reading = 0;
        for load in self.loads.values_mut() {
            let Load::Reading(receive, _) = load else {
                continue;
            };
            match receive.try_recv() {
                Ok(Ok(track)) => *load = Load::Ready(Arc::new(track)),
                Ok(Err(e)) => *load = Load::Failed(e),
                Err(TryRecvError::Empty) => reading += 1,
                Err(TryRecvError::Disconnected) => {
                    *load = Load::Failed(TrackError::Read("reading stopped unexpectedly".into()));
                }
            }
        }
        for (folder, load) in &mut self.loads {
            if reading >= MAX_READS {
                break;
            }
            if !matches!(load, Load::Waiting) {
                continue;
            }
            let token = Arc::default();
            let (folder, wanted) = (folder.clone(), Arc::downgrade(&token));
            let receive = spawn_read(move || read(&folder, wanted), wake.clone());
            *load = Load::Reading(receive, token);
            reading += 1;
        }
        if !self.loading() {
            self.batch.clear();
        }
    }

    /// How much of the flight's track is read; 100 once it is read or has failed.
    pub fn percent(&self, folder: &Path) -> u8 {
        match self.loads.get(folder) {
            Some(Load::Reading(_, percent)) => percent.load(Ordering::Relaxed),
            Some(Load::Ready(_) | Load::Failed(_)) => 100,
            Some(Load::Waiting) | None => 0,
        }
    }

    /// The mean of [`Self::percent`] over the flights being loaded; each counts the same.
    pub fn overall(&self) -> u8 {
        let flights = self.batch.iter().filter(|f| self.loads.contains_key(*f));
        let (sum, n) = flights.fold((0u64, 0u64), |(sum, n), f| {
            (sum + u64::from(self.percent(f)), n + 1)
        });
        u8::try_from(sum / n.max(1)).unwrap_or(100)
    }

    pub fn get(&self, folder: &Path) -> Option<&Load> {
        self.loads.get(folder)
    }

    /// The automatic track, once read.
    pub fn track(&self, folder: &Path) -> Option<Arc<Track>> {
        match self.loads.get(folder) {
            Some(Load::Ready(t)) => Some(t.clone()),
            _ => None,
        }
    }

    /// The track with `edits` applied, in the zone of `epsg` if that is given and another one
    /// than its own. The same value until one of these changes.
    pub fn edited(
        &mut self,
        folder: &Path,
        edits: &[Edit],
        epsg: Option<u32>,
    ) -> Option<Arc<Track>> {
        let from = self.track(folder)?;
        if let Some(shown) = self.shown.get(folder)
            && Arc::ptr_eq(&shown.from, &from)
            && shown.edits == edits
            && shown.epsg == epsg
        {
            return Some(shown.result.clone());
        }
        let moved = epsg.and_then(|e| from.in_zone(e));
        let result = Arc::new(edits::apply(moved.as_ref().unwrap_or(&from), edits));
        let shown = Shown {
            from,
            edits: edits.to_vec(),
            epsg,
            result: result.clone(),
        };
        self.shown.insert(folder.to_owned(), shown);
        Some(result)
    }

    /// Whether any track is still to come.
    pub fn loading(&self) -> bool {
        self.loads
            .values()
            .any(|l| matches!(l, Load::Waiting | Load::Reading(..)))
    }

    /// Reads a failed flight again at the next `sync`.
    pub fn retry(&mut self, folder: &Path) {
        if matches!(self.loads.get(folder), Some(Load::Failed(_))) {
            self.loads.remove(folder);
        }
    }

    pub fn clear(&mut self) {
        self.loads.clear();
        self.shown.clear();
        self.batch.clear();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rustation_geo::wgs84::Geodetic;
    use rustation_geo::{Body, Ned, Rot, Sample};

    const T0: i64 = 1_400_000_000_000_000_000;

    /// 50 Hz flight from legs (seconds, heading degrees, speed m/s) at a synthetic place.
    pub(crate) fn flight(legs: &[(f64, f64, f64)]) -> Trajectory {
        let (lat0, lon0) = (10.0_f64.to_radians(), 20.0_f64.to_radians());
        let (mut n, mut e, mut ms) = (0.0, 0.0, 0_i64);
        let mut out = Vec::new();
        let mut push = |n: f64, e: f64, ms: i64| {
            let g = Geodetic {
                lat_rad: lat0 + n / 6.371e6,
                lon_rad: lon0 + e / (6.371e6 * lat0.cos()),
                h_m: 100.0,
            };
            out.push(Sample {
                t: GpsTime::from_ns(T0 + ms * 1_000_000),
                position: g.to_ecef(),
                attitude: Rot::<Body, Ned>::from_rpy(0.0, 0.0, 0.0),
            });
        };
        push(n, e, ms);
        for &(secs, head, speed) in legs {
            let (sh, ch) = f64::to_radians(head).sin_cos();
            for _ in 0..(secs * 50.0) as usize {
                n += speed * ch * 0.02;
                e += speed * sh * 0.02;
                ms += 20;
                push(n, e, ms);
            }
        }
        Trajectory::from_samples(out).unwrap()
    }

    fn two_lines() -> Track {
        Track::from_trajectory(&flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)])).unwrap()
    }

    #[test]
    fn segments_points_and_lengths() {
        let traj = flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let track = Track::from_trajectory(&traj).unwrap();
        // synthetic place: 20 degrees east is zone 34, north
        assert_eq!(track.epsg, 32634);
        let names: Vec<_> = track.segments.iter().map(|s| (s.kind, s.number)).collect();
        assert_eq!(names[0], (SegmentKind::Survey, 1));
        assert_eq!(
            track
                .segments
                .iter()
                .filter(|s| s.kind == SegmentKind::Survey)
                .count(),
            2
        );
        assert!((track.duration_s() - 120.0).abs() < 1e-9);
        // 0.2 s spacing plus the boundaries
        assert!(
            (600..620).contains(&track.points.len()),
            "{}",
            track.points.len()
        );
        for s in &track.segments {
            let p = track.between(s.t0, s.t1);
            assert_eq!((p[0].t, p[p.len() - 1].t), (s.t0, s.t1));
        }
        let sum: f64 = track.segments.iter().map(|s| s.length_m).sum();
        assert!((sum - track.length_m()).abs() < 1e-6);
        // 600 m flown on the sphere of the test; ellipsoid and UTM scale differ by under 1 %
        assert!(
            (track.length_m() - 600.0).abs() < 6.0,
            "{}",
            track.length_m()
        );
    }

    #[test]
    fn position_interpolates_and_clamps() {
        let track = two_lines();
        let at = |s: f64| {
            track
                .position(GpsTime::from_ns(T0 + (s * 1e9) as i64))
                .unwrap()
        };
        let (a, b) = (track.points[0].pos, track.points[1].pos);
        let mid = at(0.1);
        assert!((mid[1] - (a[1] + b[1]) / 2.0).abs() < 1e-6);
        assert_eq!(at(-5.0), a);
        assert_eq!(at(500.0), track.points[track.points.len() - 1].pos);
    }

    #[test]
    fn what_no_segment_covers_is_listed() {
        let mut track = two_lines();
        assert!(track.uncovered().is_empty());
        let s = |t: GpsTime, ns| GpsTime::from_ns(t.as_ns() + ns);
        let (start, end) = (track.start(), track.end());
        let last = track.segments.len() - 1;
        track.segments[0].t0 = s(start, 5);
        track.segments[last].t1 = s(end, -5);
        assert_eq!(track.uncovered(), [(start, s(start, 5)), (s(end, -5), end)]);
    }

    #[test]
    fn a_gap_at_mid_span_still_gives_a_track() {
        let whole = flight(&[(60.0, 0.0, 5.0)]);
        let samples: Vec<Sample> = whole
            .samples()
            .iter()
            .enumerate()
            // 20 s of 60 missing around the middle
            .filter(|(i, _)| !(1000..2000).contains(i))
            .map(|(_, s)| *s)
            .collect();
        let traj = Trajectory::from_samples(samples).unwrap();
        assert!(traj.pose(GpsTime::from_ns(T0 + 30_000_000_000)).is_none());
        assert_eq!(Track::from_trajectory(&traj).unwrap().epsg, 32634);
    }

    #[test]
    fn a_track_moves_to_another_zone_and_back() {
        let track = two_lines();
        let other = track.in_zone(32633).unwrap();
        assert_eq!(other.epsg, 32633);
        // one zone further west, the same place has a larger easting
        assert!(other.points[0].pos[0] > track.points[0].pos[0] + 500_000.0);
        let back = other.in_zone(32634).unwrap();
        for (a, b) in track.points.iter().zip(back.points.iter()) {
            assert!(distance(a.pos, b.pos) < 1e-6);
        }
        assert!(track.in_zone(32634).is_none() && track.in_zone(4326).is_none());
    }

    #[test]
    fn flights_away_from_the_others_are_found() {
        // 600 m flown north, moved by `km` to the north
        let at = |km: f64| {
            let mut t = two_lines();
            t.area.lat = t.area.lat.map(|v| v + km * 1000.0 / 6.371e6);
            Some(Arc::new(t))
        };
        let far = |tracks: &[Option<Arc<Track>>]| -> Vec<Option<i32>> {
            let km = |a: &Apart| a.far_m.map(|m| (m / 100.0).round() as i32);
            apart(tracks).iter().map(km).collect()
        };
        assert!(far(&[]).is_empty());
        assert_eq!(far(&[at(0.0)]), [None]);
        // a chain of neighbours is one site; an unread track is not judged
        assert_eq!(far(&[at(0.0), None, at(1.2), at(2.4)]), [None; 4]);
        // 12 km less the 300 m of the flight itself
        assert_eq!(far(&[at(0.0), at(1.0), at(13.0)]), [None, None, Some(117)]);
        assert_eq!(far(&[at(0.0), at(12.0)]), [Some(117), Some(117)]);

        let mut other = two_lines().in_zone(32633).unwrap();
        other.area.lat = two_lines().area.lat;
        let found = apart(&[at(0.0), at(0.0), Some(Arc::new(other))]);
        let zones: Vec<_> = found.iter().map(|a| a.other_zone).collect();
        assert_eq!(zones, [false, false, true]);
        assert!(found.iter().all(|a| a.far_m.is_none()));
    }

    #[test]
    fn a_panicking_reader_wakes_and_closes() {
        let (woken, wait) = channel();
        let woken = std::sync::Mutex::new(woken);
        let wake: Wake = Arc::new(move || {
            let _ = woken.lock().map(|w| w.send(()));
        });
        let receive = spawn_read(|| panic!("reader"), wake);
        wait.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        assert!(matches!(
            receive.try_recv(),
            Err(TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn a_dropped_track_stops_reading() {
        let token = Arc::default();
        let mut reader = Wanted::new(&[1u8; 4][..], Arc::downgrade(&token), 4, 0, 1);
        let mut byte = [0];
        assert!(reader.read(&mut byte).is_ok());
        drop(token);
        assert!(reader.read(&mut byte).is_err());
    }

    #[test]
    fn the_percentage_follows_the_bytes() {
        let percent = Arc::new(AtomicU8::new(0));
        let weak = || Arc::downgrade(&percent);
        let mut reader = Wanted::new(&[1u8; 8][..], weak(), 8, 0, 1);
        let mut two = [0; 2];
        for want in [25, 50, 75, 99, 99] {
            let _ = reader.read(&mut two).unwrap();
            assert_eq!(percent.load(Ordering::Relaxed), want);
        }
        // the second of two files, and one that grew after its size was taken
        let mut reader = Wanted::new(&[1u8; 8][..], weak(), 4, 1, 2);
        for want in [75, 99, 99, 99] {
            let _ = reader.read(&mut two).unwrap();
            assert_eq!(percent.load(Ordering::Relaxed), want);
        }
    }

    #[test]
    fn the_overall_percentage_is_of_the_flights_being_loaded() {
        let mut tracks = Tracks::default();
        let (a, b) = (PathBuf::from("a"), PathBuf::from("b"));
        let failed = Load::Failed(TrackError::Missing);
        tracks.loads.insert(a.clone(), failed);
        let (_send, receive) = channel();
        let reading = Load::Reading(receive, Arc::new(AtomicU8::new(40)));
        tracks.loads.insert(b.clone(), reading);
        tracks.batch.insert(b.clone());
        assert_eq!((tracks.percent(&b), tracks.overall()), (40, 40));
        tracks.batch.insert(a.clone());
        assert_eq!((tracks.percent(&a), tracks.overall()), (100, 70));
    }

    #[test]
    fn flights_come_and_go_with_errors_in_words() {
        let dir = std::env::temp_dir().join(format!("rustation-track-{}", std::process::id()));
        let folders: Vec<PathBuf> = (0..3).map(|i| dir.join(i.to_string())).collect();
        for f in &folders {
            std::fs::create_dir_all(f).unwrap();
        }
        std::fs::write(folders[1].join("a.SBG"), b"junk").unwrap();
        std::fs::write(folders[2].join("a.sbg"), b"").unwrap();
        std::fs::write(folders[2].join("b.sbg"), b"").unwrap();
        let wake: Wake = Arc::new(|| {});
        let mut tracks = Tracks::default();
        let all = || folders.iter().map(PathBuf::as_path);
        for _ in 0..1000 {
            tracks.sync(all(), &wake);
            if !tracks.loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let error = |i: usize| match tracks.get(&folders[i]) {
            Some(Load::Failed(e)) => e.clone(),
            _ => panic!("flight {i} did not fail"),
        };
        assert_eq!(error(0), TrackError::Missing);
        assert!(matches!(error(1), TrackError::Read(_)));
        assert_eq!(error(2), TrackError::Multiple);
        tracks.sync(all().take(1), &wake);
        assert!(tracks.get(&folders[1]).is_none());
        tracks.retry(&folders[0]);
        assert!(tracks.get(&folders[0]).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sample1_has_its_survey_lines() {
        let Some(sbg) = rustation_testdata::data_file_with_ext("sample1", "sbg") else {
            return;
        };
        let start = std::time::Instant::now();
        let track = load(sbg.parent().unwrap()).unwrap();
        println!("sample1 track loaded in {:?}", start.elapsed());
        let lines: Vec<_> = track
            .segments
            .iter()
            .filter(|s| s.kind == SegmentKind::Survey)
            .collect();
        assert_eq!(lines.len(), 14);
        for s in lines {
            let d = seconds(s.t0, s.t1);
            assert!((20.0..600.0).contains(&d), "duration out of range");
            assert!(
                (60.0..10_000.0).contains(&s.length_m),
                "length out of range"
            );
        }
    }
}
