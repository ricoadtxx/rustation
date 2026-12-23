//! What the trajectory settings are checked against: the flight's `.sbg`, the base RINEX file, an
//! SBET file, the RTKLIB tools and the results on disk. [`look`] reads, on the probe thread;
//! [`station`] only computes, so it may run while drawing.
//!
//! Sensitive data: positions. Nothing here implements `Debug`, and only distances and signs leave
//! this module.

use crate::options::{self, Field, Problem, Values, parse_coordinate};
use crate::project::path_key;
use crate::tolerance::ANTENNA_SAME_M;
use crate::track::Wanted;
use rustation_geo::wgs84::{Geodetic, ecef_to_geodetic};
use rustation_geo::{Ecef, Vec3, trajectory_from_sbg};
use rustation_gnss::{Rtklib, find_base_obs, obs_header, obs_span};
use rustation_ins::{read_sbet, sbet_trajectory};
use rustation_time::GpsTime;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU8;
use std::time::SystemTime;

/// An SBET file that covers less of the flight than this gets a warning. It may be right: ground
/// time counts as flight here.
pub const LOW_COVERAGE: f64 = 0.5;
/// Farther than this from the header position is worth a warning, metres. Also the distance
/// below which an opposite sign is no typing mistake (a base beside the equator).
const HEADER_FAR_M: f64 = 1000.0;
/// PPK baselines longer than this get a warning, metres.
pub const LONG_BASELINE_M: f64 = 30_000.0;
/// A typed position that matches the header to this many decimals is the header's.
const SHOWN_DECIMALS: usize = 7;

type Span = (GpsTime, GpsTime);
/// Size and time of a file: what tells that it need not be read again.
type Stamp = (u64, Option<SystemTime>);
/// The stamps of an SBET file and of the flight's `.sbg`, and the span they give.
type SbetRead = ((Stamp, Stamp), Option<Span>);

fn stamp(path: &Path) -> Stamp {
    std::fs::metadata(path).map_or((0, None), |m| (m.len(), m.modified().ok()))
}

/// Time and place of a flight, from its `.sbg` EKF trajectory.
#[derive(Clone, Copy)]
pub struct Area {
    span: Span,
    /// Mean position, ECEF.
    centre: [f64; 3],
}

/// What a base observation file says.
#[derive(Clone)]
pub struct BaseFile {
    pub antenna_height_m: Option<f64>,
    /// The header also has the antenna beside the mark. Only a height can be typed.
    pub antenna_beside: bool,
    pub marker: Option<String>,
    /// Approximate position of the header: latitude, longitude, radians.
    position: Option<(f64, f64)>,
    /// `None` when the epochs are not read (RINEX 2).
    span: Option<Span>,
}

/// The base file taken when none is chosen.
#[derive(Clone, PartialEq, Eq)]
pub enum AutoBase {
    One(String),
    None,
    Many,
    /// The folder has none; exactly one file of another flight fits this one.
    Shared(String),
    /// The folder has none; several files of the other flights fit.
    ManyShared,
}

/// The result of a flight on disk.
#[derive(Clone, Default)]
pub struct Output {
    /// The result file and its size.
    pub cloud: Option<(PathBuf, u64)>,
    /// The trajectory report beside it.
    pub report: Option<PathBuf>,
}

/// Everything read for the current settings.
#[derive(Clone, Default)]
pub struct Looks {
    areas: BTreeMap<PathBuf, (Stamp, Option<Area>)>,
    auto: BTreeMap<PathBuf, AutoBase>,
    bases: BTreeMap<String, (Stamp, Option<BaseFile>)>,
    /// Time span of an SBET file as a flight reads it; `None`: it cannot be used.
    sbets: BTreeMap<(String, PathBuf), SbetRead>,
    /// `None` until looked.
    pub rtklib: Option<bool>,
    /// By result file path, so that a changed flight list never pairs a flight with another's.
    pub outputs: BTreeMap<PathBuf, Output>,
    /// The SBET files in use that have a report beside them.
    pub sbet_reports: BTreeSet<PathBuf>,
}

impl Looks {
    /// Drops what could not be read, so that the next [`look`] tries again.
    pub fn forget_failures(&mut self) {
        self.areas.retain(|_, (_, read)| read.is_some());
        self.bases.retain(|_, (_, read)| read.is_some());
        self.sbets.retain(|_, (_, read)| read.is_some());
    }
}

/// The one `.sbg` of the flight folder.
fn sbg_of(folder: &Path) -> Option<PathBuf> {
    let mut found = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sbg")));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// `percent` shows the reading of this file, number `at` of `of`.
fn read_area(sbg: &Path, percent: &Arc<AtomicU8>, at: usize, of: usize) -> Option<Area> {
    let file = File::open(sbg).ok()?;
    let size = file.metadata().map_or(0, |m| m.len());
    let file = Wanted::new(file, Arc::downgrade(percent), size, at, of);
    let (trajectory, _) = trajectory_from_sbg(BufReader::new(file)).ok()?;
    let samples = trajectory.samples();
    let mut sum = [0.0; 3];
    for s in samples {
        let p = s.position;
        for (total, v) in sum.iter_mut().zip([p.x(), p.y(), p.z()]) {
            *total += v;
        }
    }
    Some(Area {
        span: trajectory.span(),
        centre: sum.map(|v| v / samples.len().max(1) as f64),
    })
}

fn geodetic(ecef: [f64; 3]) -> Geodetic {
    let [x, y, z] = ecef;
    ecef_to_geodetic(&Vec3::<Ecef>::new(x, y, z))
}

fn read_base(path: &Path) -> Option<BaseFile> {
    let header = obs_header(path).ok()?;
    Some(BaseFile {
        antenna_height_m: header.antenna_enu_m.map(|enu| enu[2]),
        antenna_beside: header
            .antenna_enu_m
            .is_some_and(|[e, n, _]| e.hypot(n) > ANTENNA_SAME_M),
        marker: header.marker,
        position: header.approx_ecef_m.map(|p| {
            let g = geodetic(p);
            (g.lat_rad, g.lon_rad)
        }),
        span: obs_span(path).ok().map(|s| (s.first, s.last)),
    })
}

fn read_base_cached<'a>(
    bases: &'a mut BTreeMap<String, (Stamp, Option<BaseFile>)>,
    old: &Looks,
    path: String,
) -> Option<&'a BaseFile> {
    let entry = bases.entry(path).or_insert_with_key(|path| {
        let now = stamp(Path::new(path));
        cached(old.bases.get(path), now, || read_base(Path::new(path)))
    });
    entry.1.as_ref()
}

fn covers(file: Span, flight: Span) -> bool {
    file.0 <= flight.0 && file.1 >= flight.1
}

/// The base file of the `others` folders that observed the whole flight from within
/// [`LONG_BASELINE_M`], when there is exactly one.
fn shared_base(
    area: Area,
    others: &[PathBuf],
    bases: &mut BTreeMap<String, (Stamp, Option<BaseFile>)>,
    old: &Looks,
) -> AutoBase {
    let centre = geodetic(area.centre);
    let centre = (centre.lat_rad, centre.lon_rad);
    let mut usable: Vec<String> = Vec::new();
    for path in others
        .iter()
        .flat_map(|folder| find_base_obs(folder).unwrap_or_default())
    {
        let Ok(path) = path.into_os_string().into_string() else {
            continue;
        };
        let fits = read_base_cached(bases, old, path.clone()).is_some_and(|b| {
            b.span.is_some_and(|span| covers(span, area.span))
                && b.position
                    .is_some_and(|p| distance_m(p, centre) <= LONG_BASELINE_M)
        });
        let new = |u: &String| !same_file(Path::new(u), Path::new(&path));
        if fits && usable.iter().all(new) {
            usable.push(path);
        }
    }
    match usable.pop() {
        Some(one) if usable.is_empty() => AutoBase::Shared(one),
        Some(_) => AutoBase::ManyShared,
        None => AutoBase::None,
    }
}

/// The span the pipeline would give the file (`process --trajectory`).
fn read_sbet_span(path: &Path, near: GpsTime) -> Option<Span> {
    let records = read_sbet(BufReader::new(File::open(path).ok()?)).ok()?;
    Some(sbet_trajectory(&records, near).ok()?.span())
}

fn cached<T: Clone, S: PartialEq>(
    old: Option<&(S, T)>,
    now: S,
    read: impl FnOnce() -> T,
) -> (S, T) {
    let value = match old {
        Some((then, value)) if *then == now => value.clone(),
        _ => read(),
    };
    (now, value)
}

/// The PDF report, or the HTML of an earlier version when only that one is there.
pub fn pdf_or_html(pdf: PathBuf, html: PathBuf) -> PathBuf {
    if !pdf.is_file() && html.is_file() {
        html
    } else {
        pdf
    }
}

/// The report `sbet` writes beside its file.
pub fn report_of(sbet: &Path) -> PathBuf {
    let beside = |end: &str| {
        let mut name = sbet.file_stem().unwrap_or_default().to_os_string();
        name.push(end);
        sbet.with_file_name(name)
    };
    pdf_or_html(beside("_sbet_report.pdf"), beside("_sbet_report.html"))
}

/// How much of the flight its SBET file in use covers, when that is below [`LOW_COVERAGE`].
pub fn low_coverage(v: &Values, folder: &Path, looks: &Looks) -> Option<f64> {
    if options::get(v, Field::Source) != "file" {
        return None;
    }
    let coverage = station(v, folder, looks)?.coverage;
    coverage.filter(|share| *share < LOW_COVERAGE)
}

/// Reads what the settings of each flight (folder and effective options) need. It can block and
/// take seconds: not for the UI thread.
pub fn look(
    flights: &[(PathBuf, Values)],
    results: &[Option<PathBuf>],
    rtklib: &str,
    old: &Looks,
) -> Looks {
    look_counted(flights, results, rtklib, old, &Arc::default(), &[])
}

/// [`look`] that stores in `percent` how much of the flights' `.sbg` files, the long part, is
/// behind it. A flight whose folder has no base file may take one from the `others` folders; give
/// them only when the found path is passed on to the pipeline.
pub fn look_counted(
    flights: &[(PathBuf, Values)],
    results: &[Option<PathBuf>],
    rtklib: &str,
    old: &Looks,
    percent: &Arc<AtomicU8>,
    others: &[PathBuf],
) -> Looks {
    let mut looks = Looks {
        // the rule of the pipeline, which gets the typed folder as `RUSTATION_RTKLIB`
        rtklib: Some(if rtklib.is_empty() {
            Rtklib::locate().is_ok()
        } else {
            Rtklib::at(Path::new(rtklib)).is_ok()
        }),
        ..Looks::default()
    };
    for cloud in results.iter().flatten() {
        let output = {
            let report = report_of(cloud);
            Output {
                cloud: std::fs::metadata(cloud)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| (cloud.clone(), m.len())),
                report: Some(report).filter(|r| r.is_file()),
            }
        };
        looks.outputs.insert(cloud.clone(), output);
    }
    for (at, (folder, v)) in flights.iter().enumerate() {
        let source = options::get(v, Field::Source);
        if source != "own" && source != "file" {
            continue;
        }
        if source == "file" {
            let sbet = PathBuf::from(options::get(v, Field::SbetFile));
            if report_of(&sbet).is_file() {
                looks.sbet_reports.insert(sbet);
            }
        }
        let sbg = sbg_of(folder);
        let sbg_stamp = sbg.as_deref().map(stamp).unwrap_or_default();
        let (_, area) = *looks.areas.entry(folder.clone()).or_insert_with(|| {
            cached(old.areas.get(folder), sbg_stamp, || {
                sbg.as_deref()
                    .and_then(|sbg| read_area(sbg, percent, at, flights.len()))
            })
        });
        if source == "file" {
            let path = options::get(v, Field::SbetFile).to_owned();
            if let Some(area) = area
                && !path.is_empty()
            {
                let key = (path.clone(), folder.clone());
                let now = (stamp(Path::new(&path)), sbg_stamp);
                let entry = cached(old.sbets.get(&key), now, || {
                    read_sbet_span(Path::new(&path), area.span.0)
                });
                looks.sbets.insert(key, entry);
            }
            continue;
        }
        let typed = options::get(v, Field::BaseObs);
        let path = if typed.is_empty() {
            let mut found = find_base_obs(folder).unwrap_or_default().into_iter();
            let auto = match (found.next(), found.next()) {
                (Some(one), None) => one
                    .into_os_string()
                    .into_string()
                    .map_or(AutoBase::None, AutoBase::One),
                (Some(_), Some(_)) => AutoBase::Many,
                _ => area.map_or(AutoBase::None, |area| {
                    shared_base(area, others, &mut looks.bases, old)
                }),
            };
            looks.auto.insert(folder.clone(), auto.clone());
            match auto {
                AutoBase::One(path) | AutoBase::Shared(path) => path,
                _ => continue,
            }
        } else {
            typed.to_owned()
        };
        read_base_cached(&mut looks.bases, old, path);
    }
    looks
}

/// What the header position says about the typed one. No numbers but distances.
#[derive(Clone, Copy, Default)]
pub struct Position {
    /// `false`: the header has no position, or latitude and longitude are not typed yet.
    pub checked: bool,
    /// Distance when above [`HEADER_FAR_M`], metres.
    pub far_m: Option<f64>,
    /// The typed position is the header's to the last digit shown.
    pub same: bool,
    /// A sign the header contradicts but the flight area does not confirm; `true` when the header
    /// says south or west.
    pub lat_doubt: Option<bool>,
    pub lon_doubt: Option<bool>,
}

/// The base station of one flight, as far as it can be told.
pub struct BaseReport {
    /// Set when no base file is chosen.
    pub auto: Option<AutoBase>,
    /// The file in effect, when it could be read.
    pub file: Option<BaseFile>,
    /// Whether its observations span the whole flight.
    pub covers: Option<bool>,
    pub position: Position,
    /// Typed base to the flight area, metres.
    pub baseline_m: Option<f64>,
}

#[derive(Default)]
pub struct Station {
    pub base: Option<BaseReport>,
    /// Share of the flight the SBET file covers.
    pub coverage: Option<f64>,
    /// What stops processing.
    pub problems: Vec<(Field, Problem)>,
}

fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let ecef = |(lat_rad, lon_rad)| {
        Geodetic {
            lat_rad,
            lon_rad,
            h_m: 0.0,
        }
        .to_ecef()
    };
    (ecef(a) - ecef(b)).norm()
}

/// The typed latitude and longitude, degrees.
fn typed_position(v: &Values) -> (Option<f64>, Option<f64>) {
    use options::Axis;
    let read = |f, axis| parse_coordinate(options::get(v, f), axis).ok();
    (
        read(Field::Lat, Axis::Latitude),
        read(Field::Lon, Axis::Longitude),
    )
}

/// Compares the typed position (degrees) with the header's (radians). The header is only
/// approximate, so a contradicting sign blocks only when the flight area (radians) agrees: the
/// base gets closer to it with that sign changed.
fn compare(
    typed: (f64, f64),
    header: (f64, f64),
    area: Option<(f64, f64)>,
) -> (Position, Vec<(Field, Problem)>) {
    let header_deg = (header.0.to_degrees(), header.1.to_degrees());
    let radians = |p: (f64, f64)| (p.0.to_radians(), p.1.to_radians());
    let far = distance_m(radians(typed), header);
    let shown = |v: f64| format!("{v:.SHOWN_DECIMALS$}");
    let mut position = Position {
        checked: true,
        far_m: Some(far).filter(|&m| m > HEADER_FAR_M),
        same: shown(typed.0) == shown(header_deg.0) && shown(typed.1) == shown(header_deg.1),
        ..Position::default()
    };
    let mut problems = Vec::new();
    if far <= HEADER_FAR_M {
        return (position, problems);
    }
    let opposite = (typed.0 * header_deg.0 < 0.0, typed.1 * header_deg.1 < 0.0);
    let flip = |v: f64, yes: bool| if yes { -v } else { v };
    // every contradicted sign changed
    let fixed = (flip(typed.0, opposite.0), flip(typed.1, opposite.1));
    let nearer = |without: (f64, f64)| {
        area.is_some_and(|a| distance_m(radians(fixed), a) < distance_m(radians(without), a))
    };
    if opposite.0 {
        let south = header_deg.0 < 0.0;
        if nearer((typed.0, fixed.1)) {
            problems.push((Field::Lat, Problem::LatSign(south)));
        } else {
            position.lat_doubt = Some(south);
        }
    }
    if opposite.1 {
        let west = header_deg.1 < 0.0;
        if nearer((fixed.0, typed.1)) {
            problems.push((Field::Lon, Problem::LonSign(west)));
        } else {
            position.lon_doubt = Some(west);
        }
    }
    (position, problems)
}

fn share(flight: Span, other: Span) -> f64 {
    let (a, b) = (flight.0.as_ns(), flight.1.as_ns());
    if b <= a {
        return 0.0;
    }
    let overlap = b.min(other.1.as_ns()) - a.max(other.0.as_ns());
    overlap.max(0) as f64 / (b - a) as f64
}

/// The findings for the options `v` of the flight in `folder`; `None` while something they need
/// has not been looked at.
pub fn station(v: &Values, folder: &Path, looks: &Looks) -> Option<Station> {
    let mut found = Station::default();
    let source = options::get(v, Field::Source);
    if source != "own" && source != "file" {
        return Some(found);
    }
    let area = looks.areas.get(folder)?.1;
    if source == "file" {
        let path = options::get(v, Field::SbetFile);
        // without the flight's own trajectory the pipeline fails on the `.sbg` first
        let Some(area) = area.filter(|_| !path.is_empty()) else {
            return Some(found);
        };
        let key = (path.to_owned(), folder.to_owned());
        match looks.sbets.get(&key)?.1 {
            None => found
                .problems
                .push((Field::SbetFile, Problem::SbetUnreadable)),
            Some(span) => {
                let covered = share(area.span, span);
                found.coverage = Some(covered);
                if covered <= 0.0 {
                    found
                        .problems
                        .push((Field::SbetFile, Problem::SbetNoCoverage));
                }
            }
        }
        return Some(found);
    }
    let typed = options::get(v, Field::BaseObs);
    let auto = if typed.is_empty() {
        Some(looks.auto.get(folder)?.clone())
    } else {
        None
    };
    let path = match &auto {
        None => Some(typed.to_owned()),
        Some(AutoBase::One(path) | AutoBase::Shared(path)) => Some(path.clone()),
        Some(AutoBase::None) => {
            found.problems.push((Field::BaseObs, Problem::NoBaseObs));
            None
        }
        Some(AutoBase::Many) => {
            found.problems.push((Field::BaseObs, Problem::ManyBaseObs));
            None
        }
        Some(AutoBase::ManyShared) => {
            found
                .problems
                .push((Field::BaseObs, Problem::ManySharedBaseObs));
            None
        }
    };
    let file = match path {
        Some(path) => looks.bases.get(&path)?.1.clone(),
        None => None,
    };
    let (lat, lon) = typed_position(v);
    let typed = lat.zip(lon);
    let centre = area.map(|area| {
        let g = geodetic(area.centre);
        (g.lat_rad, g.lon_rad)
    });
    let mut position = Position::default();
    if let (Some(typed), Some(header)) = (typed, file.as_ref().and_then(|f| f.position)) {
        let (compared, problems) = compare(typed, header, centre);
        position = compared;
        found.problems.extend(problems);
    }
    let covers = file
        .as_ref()
        .and_then(|f| f.span)
        .zip(area)
        .map(|(span, area)| covers(span, area.span));
    let baseline_m = typed
        .zip(centre)
        .map(|(typed, centre)| distance_m((typed.0.to_radians(), typed.1.to_radians()), centre));
    found.base = Some(BaseReport {
        auto,
        file,
        covers,
        position,
        baseline_m,
    });
    Some(found)
}

/// Why a chosen SBET file is not used.
#[derive(Debug, PartialEq)]
pub enum SbetRefusal {
    Unreadable,
    /// The flight's `.sbg` cannot be read, so there is nothing to compare with.
    NoFlight,
    /// The share of the flight it covers, below [`LOW_COVERAGE`].
    Coverage(f64),
}

/// Checks the SBET file a user wants the flight in `folder` to use. It reads both: not for the UI
/// thread.
pub fn check_sbet_file(folder: &Path, sbet: &str) -> Result<(), SbetRefusal> {
    let v = Values::from([
        (Field::Source, "file".to_owned()),
        (Field::SbetFile, sbet.to_owned()),
    ]);
    let flights = [(folder.to_owned(), v.clone())];
    let looks = look(&flights, &[], "", &Looks::default());
    let found = station(&v, folder, &looks).unwrap_or_default();
    match found.coverage {
        Some(share) if share >= LOW_COVERAGE => Ok(()),
        Some(share) => Err(SbetRefusal::Coverage(share)),
        None if !found.problems.is_empty() => Err(SbetRefusal::Unreadable),
        None => Err(SbetRefusal::NoFlight),
    }
}

/// Whether two paths name the same file, also through links.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
        || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::project::tests::temp;
    use crate::testfiles::{rinex, sbg};

    fn sbet(from_sow: f64, seconds: u32) -> Vec<u8> {
        (0..=seconds)
            .flat_map(|s| {
                let mut x = [0.0f64; 17];
                x[0] = from_sow + f64::from(s);
                x.into_iter().flat_map(f64::to_le_bytes).collect::<Vec<_>>()
            })
            .collect()
    }

    fn values(list: &[(Field, &str)]) -> Values {
        list.iter().map(|&(f, s)| (f, s.to_owned())).collect()
    }

    /// Monday 2026-01-05 00:00:00 UTC in GPS seconds of week.
    const SOW: f64 = 86_400.0 + 18.0;

    #[test]
    fn an_sbet_file_must_cover_some_of_the_flight() {
        let root = temp("station-sbet");
        std::fs::write(root.join("a.sbg"), sbg()).unwrap();
        let file = root.join("t.sbet");
        let path = file.to_str().unwrap();
        let v = values(&[(Field::Source, "file"), (Field::SbetFile, path)]);
        assert!(station(&v, &root, &Looks::default()).is_none());
        let mut looks = Looks::default();
        for (from, seconds, want) in [
            (SOW - 10.0, 30, None),
            (SOW + 2.0, 30, None),
            (SOW + 3.0, 30, None),
            (SOW + 3600.0, 30, Some(Problem::SbetNoCoverage)),
        ] {
            std::fs::write(&file, sbet(from, seconds)).unwrap();
            // a file of the same size and time would be taken from the last look
            looks = look(&[(root.clone(), v.clone())], &[], "", &Looks::default());
            let got = station(&v, &root, &looks).unwrap();
            assert_eq!(got.problems.first().map(|p| p.1), want, "{from}");
        }
        // unchanged files are not read again
        let again = look(&[(root.clone(), v.clone())], &[], "", &looks);
        assert!(station(&v, &root, &again).unwrap().coverage.is_some());
        std::fs::write(&file, [1, 2, 3]).unwrap();
        let looks = look(&[(root.clone(), v.clone())], &[], "", &again);
        let got = station(&v, &root, &looks).unwrap();
        assert!(got.problems == [(Field::SbetFile, Problem::SbetUnreadable)]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loading_refuses_a_file_that_covers_little_of_the_flight() {
        let root = temp("station-load");
        std::fs::write(root.join("a.sbg"), sbg()).unwrap();
        let file = root.join("t.sbet");
        let path = file.to_str().unwrap();
        // the flight is four seconds long
        std::fs::write(&file, sbet(SOW - 10.0, 30)).unwrap();
        assert_eq!(check_sbet_file(&root, path), Ok(()));
        // the same file in use: no warning and, without a report beside it, none to open
        let v = values(&[(Field::Source, "file"), (Field::SbetFile, path)]);
        let looked = || look(&[(root.clone(), v.clone())], &[], "", &Looks::default());
        let looks = looked();
        assert_eq!(low_coverage(&v, &root, &looks), None);
        assert!(looks.sbet_reports.is_empty());
        std::fs::write(report_of(&file), "r").unwrap();
        assert!(looked().sbet_reports.contains(&file));
        std::fs::write(&file, sbet(SOW + 3.0, 30)).unwrap();
        assert!(low_coverage(&v, &root, &looked()).is_some());
        assert!(matches!(
            check_sbet_file(&root, path),
            Err(SbetRefusal::Coverage(s)) if s < LOW_COVERAGE
        ));
        std::fs::write(&file, [1, 2, 3]).unwrap();
        assert_eq!(check_sbet_file(&root, path), Err(SbetRefusal::Unreadable));
        std::fs::remove_file(root.join("a.sbg")).unwrap();
        assert_eq!(check_sbet_file(&root, path), Err(SbetRefusal::NoFlight));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_base_station_is_checked_against_header_and_flight() {
        let root = temp("station-base");
        std::fs::write(root.join("a.sbg"), sbg()).unwrap();
        let header = Geodetic {
            lat_rad: 10f64.to_radians(),
            lon_rad: 20f64.to_radians(),
            h_m: 0.0,
        }
        .to_ecef();
        let text = rinex([header.x(), header.y(), header.z()]);
        let own = |lat: &str, lon: &str| {
            values(&[(Field::Source, "own"), (Field::Lat, lat), (Field::Lon, lon)])
        };
        let looked = |v: &Values| {
            let looks = look(&[(root.clone(), v.clone())], &[], "", &Looks::default());
            station(v, &root, &looks).unwrap()
        };
        let v = own("10.0", "20.0");
        assert!(looked(&v).problems == [(Field::BaseObs, Problem::NoBaseObs)]);
        std::fs::write(root.join("b.26o"), &text).unwrap();
        let got = looked(&v);
        assert!(got.problems.is_empty());
        let base = got.base.unwrap();
        assert!(matches!(base.auto, Some(AutoBase::One(_))));
        let file = base.file.unwrap();
        assert_eq!(file.antenna_height_m, Some(1.5));
        assert!(!file.antenna_beside);
        assert_eq!(file.marker.as_deref(), Some("STATION 1"));
        assert_eq!(base.covers, Some(true));
        assert!(base.position.checked && base.position.same && base.position.far_m.is_none());
        assert!(base.baseline_m.unwrap() < 1.0);

        let base = looked(&own("10.001", "20.0")).base.unwrap();
        assert!(!base.position.same && base.position.far_m.is_none());
        let base = looked(&own("10.0", "20.5")).base.unwrap();
        assert!(base.position.far_m.unwrap() > 30_000.0);
        assert!(base.baseline_m.unwrap() > LONG_BASELINE_M);
        let got = looked(&own("-10.0", "20.0"));
        assert!(got.problems == [(Field::Lat, Problem::LatSign(false))]);
        let got = looked(&own("10.0", "20 W"));
        assert!(got.problems == [(Field::Lon, Problem::LonSign(false))]);

        std::fs::write(root.join("c.obs"), &text).unwrap();
        assert!(looked(&v).problems == [(Field::BaseObs, Problem::ManyBaseObs)]);
        // a chosen file settles it; a header without a position is not compared
        let chosen = root.join("c.obs");
        std::fs::write(&chosen, rinex([0.0; 3])).unwrap();
        let mut v = own("-10.0", "20.0");
        v.insert(Field::BaseObs, chosen.to_str().unwrap().into());
        let got = looked(&v);
        assert!(got.problems.is_empty() && !got.base.unwrap().position.checked);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn rad(lat: f64, lon: f64) -> (f64, f64) {
        (lat.to_radians(), lon.to_radians())
    }

    #[test]
    fn a_flight_without_a_base_file_takes_the_one_that_fits_of_another() {
        let root = temp("station-shared");
        let [own, a, b] = ["own", "a", "b"].map(|n| root.join(n));
        for folder in [&own, &a, &b] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(own.join("f.sbg"), sbg()).unwrap();
        let at = |lat: f64| {
            let p = Geodetic {
                lat_rad: lat.to_radians(),
                lon_rad: 20f64.to_radians(),
                h_m: 0.0,
            }
            .to_ecef();
            rinex([p.x(), p.y(), p.z()])
        };
        let v = values(&[(Field::Source, "own")]);
        let others = [own.clone(), a.clone(), b.clone()];
        let looked = |others: &[PathBuf]| {
            let flights = [(own.clone(), v.clone())];
            let old = Looks::default();
            let looks = look_counted(&flights, &[], "", &old, &Arc::default(), others);
            station(&v, &own, &looks).unwrap()
        };
        let auto = |got: &Station| got.base.as_ref().unwrap().auto.clone();
        let refused = |text: &str| {
            std::fs::write(a.join("x.26o"), text).unwrap();
            let got = looked(&others);
            assert!(got.problems == [(Field::BaseObs, Problem::NoBaseObs)]);
        };
        refused("");
        // observations that end before the flight does
        refused(&at(10.0).replace("> 2026 01 06", "> 2026 01 05"));
        // about 111 km away
        refused(&at(11.0));
        refused(&rinex([0.0; 3]));

        std::fs::write(a.join("x.26o"), at(10.0)).unwrap();
        let file = a.join("x.26o").to_str().unwrap().to_owned();
        // the same folder twice is still one file
        let got = looked(&[a.clone(), a.clone()]);
        assert!(got.problems.is_empty() && auto(&got) == Some(AutoBase::Shared(file)));
        assert_eq!(got.base.unwrap().covers, Some(true));
        // without the other folders, as for Process, it blocks
        assert!(looked(&[]).problems == [(Field::BaseObs, Problem::NoBaseObs)]);

        std::fs::write(b.join("y.26o"), at(10.0)).unwrap();
        let got = looked(&others);
        assert!(got.problems == [(Field::BaseObs, Problem::ManySharedBaseObs)]);

        std::fs::write(own.join("z.obs"), at(10.0)).unwrap();
        assert!(matches!(auto(&looked(&others)), Some(AutoBase::One(_))));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_sign_blocks_only_when_the_flight_area_agrees() {
        // beside the equator: no mistake at all
        let (position, problems) = compare((0.001, 20.0), rad(-0.001, 20.0), None);
        assert!(problems.is_empty() && position.far_m.is_none());
        let south = Some(rad(-1.0, 20.0));
        let (position, problems) = compare((1.0, 20.0), rad(-1.0, 20.0), south);
        assert!(problems == [(Field::Lat, Problem::LatSign(true))]);
        assert!(position.lat_doubt.is_none());
        // no area, or one that agrees with what was typed: the header may be wrong
        for area in [None, Some(rad(1.0, 20.0))] {
            let (position, problems) = compare((1.0, 20.0), rad(-1.0, 20.0), area);
            assert!(problems.is_empty() && position.lat_doubt == Some(true));
        }
        // both signs wrong
        let (_, problems) = compare((7.0, -110.0), rad(-7.0, 110.0), Some(rad(-7.0, 110.0)));
        assert!(
            problems
                == [
                    (Field::Lat, Problem::LatSign(true)),
                    (Field::Lon, Problem::LonSign(false))
                ]
        );
    }

    #[test]
    fn one_sbet_file_may_serve_the_flights_it_covers() {
        let root = temp("station-mission");
        std::fs::write(root.join("a.sbg"), sbg()).unwrap();
        let file = root.join("t.sbet");
        std::fs::write(&file, sbet(SOW - 100.0, 200)).unwrap();
        let v = values(&[
            (Field::Source, "file"),
            (Field::SbetFile, file.to_str().unwrap()),
        ]);
        let second = root.join("second");
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(second.join("b.sbg"), sbg()).unwrap();
        let flights = [(root.clone(), v.clone()), (second.clone(), v.clone())];
        let looks = look(&flights, &[], "", &Looks::default());
        for folder in [&root, &second] {
            assert!(station(&v, folder, &looks).unwrap().problems.is_empty());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failed_read_is_tried_again_for_process() {
        let root = temp("station-failed");
        std::fs::write(root.join("a.sbg"), sbg()).unwrap();
        let file = root.join("t.sbet");
        std::fs::write(&file, [1, 2, 3]).unwrap();
        let v = values(&[
            (Field::Source, "file"),
            (Field::SbetFile, file.to_str().unwrap()),
        ]);
        let flights = [(root.clone(), v)];
        let mut looks = look(&flights, &[], "", &Looks::default());
        assert_eq!((looks.areas.len(), looks.sbets.len()), (1, 1));
        looks.forget_failures();
        assert_eq!((looks.areas.len(), looks.sbets.len()), (1, 0));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn results_and_reports_on_disk() {
        let root = temp("station-outputs");
        let cloud = root.join("f.laz");
        std::fs::write(&cloud, "abc").unwrap();
        let results = [Some(cloud.clone()), None, Some(root.join("none.laz"))];
        let looks = look(&[], &results, "", &Looks::default());
        let first = &looks.outputs[&cloud];
        assert!(first.cloud == Some((cloud.clone(), 3)) && first.report.is_none());
        assert_eq!(looks.outputs.len(), 2);
        assert!(looks.outputs[&root.join("none.laz")].cloud.is_none());
        // an older HTML report is still offered; the PDF goes before it
        for name in ["f_sbet_report.html", "f_sbet_report.pdf"] {
            std::fs::write(root.join(name), "").unwrap();
            let looks = look(&[], &results, "", &looks);
            assert_eq!(looks.outputs[&cloud].report, Some(root.join(name)));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
