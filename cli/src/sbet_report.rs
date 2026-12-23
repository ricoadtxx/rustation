//! `<stem>_sbet_report.pdf` of `sbet`: imported data, settings, datum, base station, IMU status,
//! solution statistics, graphs and exported files.
//!
//! Sensitive data: section 5 holds the base station coordinates (owner decision; the report says
//! so). Nothing else is absolute: track and height are relative to the start. No lever arm,
//! calibration values, serial numbers, input file names or folders, and no clock time of writing
//! (the bytes are deterministic). [`Base`] has no `Debug`.

use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_geo::{Ecef, Ned, Rot, Vec3};
use rustation_gnss::{PosEpoch, Quality};
use rustation_ins::tolerance::IMU_GAP_NS;
use rustation_ins::{InsConfig, NavSample, Sigma};
use rustation_time::GpsTime;

use crate::pdf::{BLACK, Chart, Curve, GREY, MARGIN, Pdf, Rgb, TEXT_W};

const NS_PER_S: f64 = 1e9;
/// Standard gravity, m/s^2: the unit of the accelerometer bias (1 mg = g / 1000).
const G0: f64 = 9.806_65;
/// Most buckets of a plotted line; each keeps its smallest and largest value.
const BUCKETS: f64 = 1000.0;
/// Most points of the horizontal track.
const TRACK_POINTS: usize = 4000;
/// A step between samples longer than this many typical steps (and [`MIN_GAP_S`]) breaks a line.
const GAP_STEPS: f64 = 5.0;
const MIN_GAP_S: f64 = 1.0;
const CHART_H: f64 = 210.0;

const BLUE: Rgb = [0.0, 0.34, 0.72];
const ORANGE: Rgb = [0.83, 0.37, 0.0];
const GREEN: Rgb = [0.0, 0.52, 0.29];
const RED: Rgb = [0.75, 0.1, 0.1];

/// One epoch of the smoothed trajectory at IMU rate, with its difference from the forward one.
/// Positions are relative to the first epoch. Degrees, metres, m/s, mg, deg/h.
pub struct NavRow {
    pub t: GpsTime,
    /// Roll, pitch, heading (0..360).
    pub att_deg: [f64; 3],
    pub vel_ned: [f64; 3],
    /// East, north of the start (local level of the start), ellipsoidal height minus the start's.
    pub rel_m: [f64; 3],
    pub ba_mg: [f64; 3],
    pub bg_dph: [f64; 3],
    /// Smoothed minus forward: horizontal (magnitude), vertical (down).
    pub sep_pos: [f64; 2],
    pub sep_vel: [f64; 2],
    /// Roll/pitch (RMS of the two), heading (wrapped), degrees.
    pub sep_att: [f64; 2],
}

/// Wraps an angle difference to -pi..pi.
fn wrap_rad(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}

/// The frames of `rustation-ins`: attitude is ZYX of `C_nb = C_en^T C_eb`.
pub fn nav_rows(forward: &[NavSample], smoothed: &[NavSample]) -> Vec<NavRow> {
    let geodetic = |s: &NavSample| ecef_to_geodetic(&Vec3::<Ecef>::new(s.r_e.x, s.r_e.y, s.r_e.z));
    let r_ne = |lat, lon| Rot::<Ned, Ecef>::at(lat, lon).matrix();
    let Some(first) = smoothed.first() else {
        return Vec::new();
    };
    let start = geodetic(first);
    let (start_r, start_ecef) = (r_ne(start.lat_rad, start.lon_rad), first.r_e);
    forward
        .iter()
        .zip(smoothed)
        .map(|(f, s)| {
            let g = geodetic(s);
            let r = r_ne(g.lat_rad, g.lon_rad).transpose();
            let rpy = |x: &NavSample| {
                let m = r * x.c_eb;
                [
                    m[(2, 1)].atan2(m[(2, 2)]),
                    -m[(2, 0)].clamp(-1.0, 1.0).asin(),
                    m[(1, 0)].atan2(m[(0, 0)]),
                ]
            };
            let (a, af) = (rpy(s), rpy(f));
            let d = [0, 1, 2].map(|i| wrap_rad(a[i] - af[i]).to_degrees());
            let v = r * s.v_e;
            let (dp, dv) = (r * (s.r_e - f.r_e), r * (s.v_e - f.v_e));
            let rel = start_r.transpose() * (s.r_e - start_ecef);
            NavRow {
                t: s.t,
                att_deg: [
                    a[0].to_degrees(),
                    a[1].to_degrees(),
                    a[2].to_degrees().rem_euclid(360.0),
                ],
                vel_ned: [v.x, v.y, v.z],
                rel_m: [rel.y, rel.x, g.h_m - start.h_m],
                ba_mg: [s.ba.x, s.ba.y, s.ba.z].map(|b| b / G0 * 1000.0),
                bg_dph: [s.bg.x, s.bg.y, s.bg.z].map(|b| b.to_degrees() * 3600.0),
                sep_pos: [dp.x.hypot(dp.y), dp.z],
                sep_vel: [dv.x.hypot(dv.y), dv.z],
                sep_att: [((d[0] * d[0] + d[1] * d[1]) / 2.0).sqrt(), d[2]],
            }
        })
        .collect()
}

/// Estimated standard deviations of one smoother epoch: horizontal and vertical position (m),
/// horizontal and vertical velocity (m/s), roll/pitch and heading (deg).
pub fn sigma_row(s: &Sigma) -> [f64; 6] {
    let [rn, re, rd] = s.pos_ned_m;
    let [vn, ve, vd] = s.vel_ned_mps;
    let [roll, pitch, heading] = s.att_rph_rad;
    [
        rn.hypot(re),
        rd,
        vn.hypot(ve),
        vd,
        ((roll * roll + pitch * pitch) / 2.0).sqrt().to_degrees(),
        heading.to_degrees(),
    ]
}

/// Count and time span of a RINEX observation file.
pub struct Obs {
    pub epochs: usize,
    pub first: GpsTime,
    pub last: GpsTime,
}

impl Obs {
    fn mean_interval_s(&self) -> f64 {
        (self.last.as_ns() - self.first.as_ns()) as f64
            / NS_PER_S
            / self.epochs.saturating_sub(1) as f64
    }
}

/// The base station as handed to RTKLIB. No `Debug`: it holds the coordinates.
pub struct Base<'a> {
    pub name: Option<&'a str>,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub h_ellipsoid_m: f64,
    /// Typed orthometric height H, geoid undulation N and where N came from.
    pub orthometric: Option<(f64, f64, &'a str)>,
    pub antenna_enu_m: [f64; 3],
    pub antenna_source: &'a str,
    pub obs: Option<Obs>,
}

pub struct Line {
    pub t0: GpsTime,
    pub t1: GpsTime,
    pub epochs: usize,
    pub fix_pct: f64,
}

pub struct Exported {
    pub name: String,
    pub records: usize,
    pub bytes: u64,
    pub format: &'static str,
}

/// Everything the report shows.
pub struct SbetReport<'a> {
    pub name: &'a str,
    /// GPST - UTC, seconds, of the flight's own clock ties.
    pub leap_s: i64,
    pub imu: &'a [GpsTime],
    pub rover: Option<Obs>,
    pub base: Base<'a>,
    /// PPK settings as label and value.
    pub ppk: &'a [(&'a str, String)],
    pub ins: &'a InsConfig,
    pub epochs: &'a [PosEpoch],
    /// Baseline of each PPK epoch, metres.
    pub baseline_m: &'a [f64],
    pub lines: &'a [Line],
    pub nav: &'a [NavRow],
    pub sigma: &'a [(GpsTime, [f64; 6])],
    /// GNSS position innovations of the applied updates, east, north, up, metres.
    pub innovation: &'a [(GpsTime, [f64; 3])],
    /// Used, rejected, forced.
    pub updates: [usize; 3],
    pub mean_nis: f64,
    pub files: &'a [Exported],
}

fn num(v: f64, decimals: usize) -> String {
    if v.is_finite() {
        format!("{v:.decimals$}")
    } else {
        "-".to_string()
    }
}

/// Mean, standard deviation, RMS, smallest and largest of the finite values; `None` without any.
fn stats(values: impl Iterator<Item = f64>) -> Option<[f64; 5]> {
    let v: Vec<f64> = values.filter(|v| v.is_finite()).collect();
    let n = v.len() as f64;
    if v.is_empty() {
        return None;
    }
    let mean = v.iter().sum::<f64>() / n;
    let square = v.iter().map(|x| x * x).sum::<f64>() / n;
    let var = v.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / n;
    let (min, max) = v
        .iter()
        .fold((v[0], v[0]), |(a, b), &x| (a.min(x), b.max(x)));
    Some([mean, var.sqrt(), square.sqrt(), min, max])
}

/// UTC date and time of a GPST instant, to the second.
fn utc(t: GpsTime, leap_s: i64) -> String {
    // 3657 days from 1970-01-01 to the GPS epoch; the date from a day count (H. Hinnant)
    let s = t.as_ns().div_euclid(1_000_000_000) - leap_s + 3657 * 86_400;
    let (z, s) = (s.div_euclid(86_400) + 719_468, s.rem_euclid(86_400));
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

fn duration(a: GpsTime, b: GpsTime) -> String {
    let s = (b.as_ns() - a.as_ns()) / 1_000_000_000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The typical step of increasing times, seconds (median); 0 with fewer than two.
fn step_s(t: impl Iterator<Item = f64>) -> f64 {
    let t: Vec<f64> = t.collect();
    let mut d: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    d.sort_by(f64::total_cmp);
    d.get(d.len() / 2).copied().unwrap_or(0.0)
}

/// `points` (x increasing) as the segments of one line: broken at time gaps and, with `jump`, where
/// y steps by more than it (heading through north). Each bucket of the x range keeps its smallest
/// and largest value, so peaks stay.
fn trace(points: &[(f64, f64)], jump: Option<f64>) -> Vec<Vec<(f64, f64)>> {
    let p: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    let (Some(first), Some(last)) = (p.first(), p.last()) else {
        return Vec::new();
    };
    let width = ((last.0 - first.0) / BUCKETS).max(f64::MIN_POSITIVE);
    let gap = (GAP_STEPS * step_s(p.iter().map(|p| p.0))).max(MIN_GAP_S);
    let bucket = |x: f64| ((x - first.0) / width).floor().min(BUCKETS - 1.0);
    let breaks = |a: &(f64, f64), b: &(f64, f64)| {
        b.0 - a.0 > gap || jump.is_some_and(|j| (b.1 - a.1).abs() > j)
    };
    p.chunk_by(|a, b| !breaks(a, b))
        .map(|segment| {
            let mut out = Vec::new();
            for group in
                segment.chunk_by(|a, b| bucket(a.0) <= bucket(b.0) && bucket(b.0) <= bucket(a.0))
            {
                let by_y =
                    |a: &(usize, &(f64, f64)), b: &(usize, &(f64, f64))| a.1.1.total_cmp(&b.1.1);
                let lo = group.iter().enumerate().min_by(by_y).map_or(0, |x| x.0);
                let hi = group.iter().enumerate().max_by(by_y).map_or(0, |x| x.0);
                out.push(group[lo.min(hi)]);
                if lo != hi {
                    out.push(group[lo.max(hi)]);
                }
            }
            out
        })
        .collect()
}

struct Graphs<'a> {
    pdf: &'a mut Pdf,
    start: GpsTime,
    bands: Vec<(f64, f64)>,
}

/// Name, colour and values of one curve over time.
type Named = (&'static str, Rgb, Vec<(GpsTime, f64)>);

impl Graphs<'_> {
    fn seconds(&self, t: GpsTime) -> f64 {
        (t.as_ns() - self.start.as_ns()) as f64 / NS_PER_S
    }

    fn over_time(&mut self, title: &str, y_label: &str, curves: Vec<Named>, jump: Option<f64>) {
        let curves = curves
            .into_iter()
            .enumerate()
            .map(|(k, (name, color, values))| {
                let points: Vec<(f64, f64)> =
                    values.iter().map(|&(t, v)| (self.seconds(t), v)).collect();
                Curve {
                    name,
                    color,
                    // the second curve dashed: readable without colour
                    dashed: k == 1,
                    segments: trace(&points, jump),
                }
            })
            .collect();
        self.pdf.chart(&Chart {
            title,
            x_label: "time since start (s)",
            y_label,
            curves,
            bands: &self.bands,
            equal: false,
            height: CHART_H,
        });
    }
}

fn graphs(pdf: &mut Pdf, r: &SbetReport<'_>, start: GpsTime) {
    let mut g = Graphs {
        pdf,
        start,
        bands: Vec::new(),
    };
    g.bands = r
        .lines
        .iter()
        .map(|l| (g.seconds(l.t0), g.seconds(l.t1)))
        .collect();
    let nav = |f: &dyn Fn(&NavRow) -> f64| -> Vec<(GpsTime, f64)> {
        r.nav.iter().map(|n| (n.t, f(n))).collect()
    };
    g.over_time(
        "Roll and pitch",
        "angle (°)",
        vec![
            ("roll", BLUE, nav(&|n| n.att_deg[0])),
            ("pitch", ORANGE, nav(&|n| n.att_deg[1])),
        ],
        None,
    );
    g.over_time(
        "Heading",
        "heading (°)",
        vec![("heading", BLUE, nav(&|n| n.att_deg[2]))],
        Some(180.0),
    );
    g.over_time(
        "Velocity",
        "velocity (m/s)",
        vec![
            ("north", BLUE, nav(&|n| n.vel_ned[0])),
            ("east", ORANGE, nav(&|n| n.vel_ned[1])),
            ("down", GREEN, nav(&|n| n.vel_ned[2])),
            (
                "norm",
                BLACK,
                nav(&|n| n.vel_ned.iter().map(|v| v * v).sum::<f64>().sqrt()),
            ),
        ],
        None,
    );
    g.over_time(
        "Height relative to the start",
        "height (m)",
        vec![("height", BLUE, nav(&|n| n.rel_m[2]))],
        None,
    );
    track(g.pdf, r);
    g.over_time(
        "Solution type",
        "1 fix, 2 float, 5 single",
        vec![(
            "type",
            BLUE,
            r.epochs.iter().map(|e| (e.t, quality_code(e.q))).collect(),
        )],
        None,
    );
    g.over_time(
        "Number of satellites",
        "satellites",
        vec![(
            "used",
            BLUE,
            r.epochs.iter().map(|e| (e.t, f64::from(e.ns))).collect(),
        )],
        None,
    );
    let sigma =
        |i: usize| -> Vec<(GpsTime, f64)> { r.sigma.iter().map(|(t, s)| (*t, s[i])).collect() };
    g.over_time(
        "Estimated position accuracy",
        "sigma (m)",
        vec![
            ("horizontal", BLUE, sigma(0)),
            ("vertical", ORANGE, sigma(1)),
        ],
        None,
    );
    g.over_time(
        "Estimated velocity accuracy",
        "sigma (m/s)",
        vec![
            ("horizontal", BLUE, sigma(2)),
            ("vertical", ORANGE, sigma(3)),
        ],
        None,
    );
    g.over_time(
        "Estimated attitude accuracy",
        "sigma (°)",
        vec![
            ("roll/pitch", BLUE, sigma(4)),
            ("heading", ORANGE, sigma(5)),
        ],
        None,
    );
    g.over_time(
        "Position separation",
        "smoothed minus forward (m)",
        vec![
            ("horizontal", BLUE, nav(&|n| n.sep_pos[0])),
            ("vertical (down)", ORANGE, nav(&|n| n.sep_pos[1])),
        ],
        None,
    );
    g.over_time(
        "Velocity separation",
        "smoothed minus forward (m/s)",
        vec![
            ("horizontal", BLUE, nav(&|n| n.sep_vel[0])),
            ("vertical (down)", ORANGE, nav(&|n| n.sep_vel[1])),
        ],
        None,
    );
    g.over_time(
        "Attitude separation",
        "smoothed minus forward (°)",
        vec![
            ("roll/pitch", BLUE, nav(&|n| n.sep_att[0])),
            ("heading", ORANGE, nav(&|n| n.sep_att[1])),
        ],
        None,
    );
    let innovation = |i: usize| -> Vec<(GpsTime, f64)> {
        r.innovation.iter().map(|(t, v)| (*t, v[i])).collect()
    };
    g.over_time(
        "GNSS position innovation",
        "innovation (m)",
        vec![
            ("east", BLUE, innovation(0)),
            ("north", ORANGE, innovation(1)),
            ("up", GREEN, innovation(2)),
        ],
        None,
    );
    g.over_time(
        "Accelerometer bias",
        "bias (mg)",
        vec![
            ("X", BLUE, nav(&|n| n.ba_mg[0])),
            ("Y", ORANGE, nav(&|n| n.ba_mg[1])),
            ("Z", GREEN, nav(&|n| n.ba_mg[2])),
        ],
        None,
    );
    g.over_time(
        "Gyro bias",
        "bias (°/h)",
        vec![
            ("X", BLUE, nav(&|n| n.bg_dph[0])),
            ("Y", ORANGE, nav(&|n| n.bg_dph[1])),
            ("Z", GREEN, nav(&|n| n.bg_dph[2])),
        ],
        None,
    );
}

fn track(pdf: &mut Pdf, r: &SbetReport<'_>) {
    let stride = r.nav.len().div_ceil(TRACK_POINTS).max(1);
    let kept: Vec<&NavRow> = r.nav.iter().step_by(stride).collect();
    let gap_ns = (MIN_GAP_S * NS_PER_S) as i64
        + stride as i64 * (step_s(r.nav.iter().take(100).map(|n| n.t.as_ns() as f64))) as i64;
    let segments = |from: i64, to: i64| -> Vec<Vec<(f64, f64)>> {
        kept.chunk_by(|a, b| b.t.as_ns() - a.t.as_ns() <= gap_ns)
            .map(|s| {
                s.iter()
                    .filter(|n| (from..=to).contains(&n.t.as_ns()))
                    .map(|n| (n.rel_m[0], n.rel_m[1]))
                    .collect()
            })
            .filter(|s: &Vec<(f64, f64)>| !s.is_empty())
            .collect()
    };
    let lines = r
        .lines
        .iter()
        .flat_map(|l| segments(l.t0.as_ns(), l.t1.as_ns()))
        .collect();
    pdf.chart(&Chart {
        title: "Horizontal track relative to the start",
        x_label: "east (m)",
        y_label: "north (m)",
        curves: vec![
            Curve {
                name: "track",
                color: GREY,
                dashed: false,
                segments: segments(i64::MIN, i64::MAX),
            },
            Curve {
                name: "survey lines",
                color: RED,
                dashed: false,
                segments: lines,
            },
        ],
        bands: &[],
        equal: true,
        height: 340.0,
    });
}

/// RTKLIB's `Q` code.
fn quality_code(q: Quality) -> f64 {
    match q {
        Quality::Fix => 1.0,
        Quality::Float => 2.0,
        Quality::Sbas => 3.0,
        Quality::Dgps => 4.0,
        Quality::Single => 5.0,
        Quality::Ppp => 6.0,
    }
}

const STAT_HEAD: [&str; 6] = ["", "Mean", "Std", "RMS", "Min", "Max"];
const STAT_WIDTHS: [f64; 6] = [2.6, 1.0, 1.0, 1.0, 1.0, 1.0];

fn stat_row(name: &str, values: impl Iterator<Item = f64>, decimals: usize) -> Vec<String> {
    let s = stats(values).unwrap_or([f64::NAN; 5]);
    std::iter::once(name.to_string())
        .chain(s.map(|v| num(v, decimals)))
        .collect()
}

fn solution_types(pdf: &mut Pdf, epochs: &[PosEpoch]) {
    let total = epochs.len();
    let count = |q: &dyn Fn(Quality) -> bool| epochs.iter().filter(|e| q(e.q)).count();
    let kinds: [(&str, Rgb, usize); 4] = [
        ("fix", GREEN, count(&|q| q == Quality::Fix)),
        ("float", ORANGE, count(&|q| q == Quality::Float)),
        ("single", RED, count(&|q| q == Quality::Single)),
        (
            "other",
            GREY,
            count(&|q| !matches!(q, Quality::Fix | Quality::Float | Quality::Single)),
        ),
    ];
    let share = |n: usize| n as f64 / total as f64;
    let rows: Vec<Vec<String>> = kinds
        .iter()
        .filter(|k| k.0 != "other" || k.2 > 0)
        .map(|k| vec![k.0.to_string(), k.2.to_string(), num(100.0 * share(k.2), 2)])
        .collect();
    pdf.heading("Solution types", 2, 110.0);
    pdf.table(&["type", "epochs", "percent"], &rows, &[2.0, 1.0, 1.0]);
    if total == 0 {
        return;
    }
    pdf.ensure(34.0);
    let y = pdf.top();
    let (mut x, mut lx) = (MARGIN, MARGIN);
    for (name, color, n) in kinds.into_iter().filter(|k| k.2 > 0) {
        let w = share(n) * TEXT_W;
        pdf.rect(x, y, w, 14.0, color);
        x += w;
        pdf.rect(lx, y + 20.0, 8.0, 8.0, color);
        pdf.text(lx + 11.0, y + 27.0, 8.0, false, BLACK, name);
        lx += 60.0;
    }
    pdf.space(38.0);
}

pub fn write_report(r: &SbetReport<'_>) -> Vec<u8> {
    const OWN: &str = "These are the filter's own estimates, not measured accuracy.";
    let mut pdf = Pdf::new("RUSTATION SBET report");
    let span = r.nav.first().zip(r.nav.last()).map(|(a, b)| (a.t, b.t));
    let time = |t: GpsTime| utc(t, r.leap_s);
    let text = |s: &str| s.to_string();

    pdf.space(120.0);
    pdf.title("RUSTATION SBET report", 24.0);
    let dash = || "-".to_string();
    pdf.pairs(&[
        ("Project", text(r.name)),
        ("Trajectory start", span.map_or_else(dash, |s| time(s.0))),
        ("Trajectory end", span.map_or_else(dash, |s| time(s.1))),
        (
            "Duration (h:mm:ss)",
            span.map_or_else(dash, |s| duration(s.0, s.1)),
        ),
        (
            "Software",
            format!("rustation {}", env!("CARGO_PKG_VERSION")),
        ),
    ]);
    pdf.new_page();

    pdf.heading("Imported data", 1, 120.0);
    if let (Some(&a), Some(&b)) = (r.imu.first(), r.imu.last()) {
        let step = step_s(r.imu.iter().map(|t| t.as_ns() as f64)) / NS_PER_S;
        let expected = ((b.as_ns() - a.as_ns()) as f64 / NS_PER_S / step).round() + 1.0;
        let gaps = r
            .imu
            .windows(2)
            .filter(|w| w[1].as_ns() - w[0].as_ns() > IMU_GAP_NS)
            .count();
        pdf.heading("IMU", 2, 80.0);
        pdf.pairs(&[
            ("Rate (Hz)", num(1.0 / step, 1)),
            ("Epochs", r.imu.len().to_string()),
            ("Begin", time(a)),
            ("End", time(b)),
            (
                "Coverage (epochs present / expected, %)",
                num(100.0 * r.imu.len() as f64 / expected, 2),
            ),
            ("Gaps longer than 50 ms", gaps.to_string()),
        ]);
    }
    if let Some(o) = &r.rover {
        pdf.heading("Rover GNSS", 2, 60.0);
        pdf.pairs(&[
            ("Epochs", o.epochs.to_string()),
            ("Mean interval (s)", num(o.mean_interval_s(), 3)),
            ("Begin", time(o.first)),
            ("End", time(o.last)),
        ]);
    }
    pdf.heading("Survey lines", 2, 30.0);
    pdf.pairs(&[("Survey lines detected", r.lines.len().to_string())]);

    pdf.heading("Processing settings", 1, 100.0);
    pdf.paragraph(
        "Loosely coupled: PPK with a single base station, then an inertial filter. Passes: PPK combined (forward and backward), INS forward filter, RTS smoother. Broadcast ephemeris.",
    );
    pdf.heading("PPK options", 2, 40.0);
    pdf.pairs(r.ppk);
    pdf.heading("INS filter settings", 2, 40.0);
    let c = r.ins;
    pdf.pairs(&[
        (
            "Accelerometer velocity random walk (m/s/sqrt(s))",
            c.accel_vrw.to_string(),
        ),
        (
            "Gyro angle random walk (rad/sqrt(s))",
            c.gyro_arw.to_string(),
        ),
        (
            "Accelerometer bias random walk (m/s^2/sqrt(s))",
            c.accel_bias_rw.to_string(),
        ),
        (
            "Gyro bias random walk (rad/s/sqrt(s))",
            c.gyro_bias_rw.to_string(),
        ),
        (
            "Smallest position sigma, fix (m)",
            c.fix_sd_floor_m.to_string(),
        ),
        (
            "Smallest position sigma, float (m)",
            c.float_sd_floor_m.to_string(),
        ),
        (
            "Update gate (chi-square, 3 degrees of freedom)",
            c.gate_chi2.to_string(),
        ),
        ("Initial position sigma (m)", c.init_pos_sd_m.to_string()),
        (
            "Initial velocity sigma (m/s)",
            c.init_vel_sd_mps.to_string(),
        ),
        (
            "Initial attitude sigma (rad)",
            c.init_att_sd_rad.to_string(),
        ),
        (
            "Initial accelerometer bias sigma (m/s^2)",
            c.init_accel_bias_sd.to_string(),
        ),
        (
            "Initial gyro bias sigma (rad/s)",
            c.init_gyro_bias_sd.to_string(),
        ),
    ]);

    let b = &r.base;
    pdf.heading("Project datum", 1, 80.0);
    let (height_type, geoid) = match b.orthometric {
        Some((_, _, source)) => ("orthometric", source),
        None => ("ellipsoid", "not used"),
    };
    pdf.pairs(&[
        (
            "Horizontal reference",
            text("datum of the typed base coordinates; latitude and longitude on the WGS84 ellipsoid"),
        ),
        ("Vertical reference", text("ellipsoidal height")),
        ("Base height type as typed", text(height_type)),
        ("Geoid undulation source", text(geoid)),
    ]);

    pdf.heading("Base station and GNSS data", 1, 200.0);
    let mut rows = Vec::new();
    if let Some(name) = b.name {
        rows.push(("Benchmark name", text(name)));
    }
    let degrees = |v: f64, plus: char, minus: char| {
        format!("{:.9}° {}", v.abs(), if v < 0.0 { minus } else { plus })
    };
    rows.extend([
        ("Reference point", text("ground mark")),
        ("Latitude", degrees(b.lat_deg, 'N', 'S')),
        ("Longitude", degrees(b.lon_deg, 'E', 'W')),
        (
            "Ellipsoidal height used by PPK (m)",
            format!("{:.4}", b.h_ellipsoid_m),
        ),
    ]);
    if let Some((h, n, source)) = b.orthometric {
        rows.extend([
            ("Typed orthometric height H (m)", format!("{h:.4}")),
            (
                "Geoid undulation N (m)",
                format!("{n:.4} (source: {source})"),
            ),
        ]);
    }
    let [east, north, up] = b.antenna_enu_m;
    rows.extend([
        (
            "Antenna height above the reference point (m)",
            format!("{up:.4}"),
        ),
        ("Antenna height source", text(b.antenna_source)),
    ]);
    if east.abs().max(north.abs()) > 0.0 {
        rows.push((
            "Antenna offset east, north (m)",
            format!("{east:.4}, {north:.4}"),
        ));
    }
    if let Some(o) = &b.obs {
        rows.extend([
            ("Base observation epochs", o.epochs.to_string()),
            ("Base mean interval (s)", num(o.mean_interval_s(), 3)),
        ]);
    }
    pdf.pairs(&rows);
    let baseline = stats(r.baseline_m.iter().copied()).unwrap_or([f64::NAN; 5]);
    pdf.table(
        &["", "Mean", "Min", "Max"],
        &[vec![
            "Baseline from the reference point (m)".to_string(),
            num(baseline[0], 1),
            num(baseline[3], 1),
            num(baseline[4], 1),
        ]],
        &[2.6, 1.0, 1.0, 1.0],
    );
    pdf.paragraph("This report contains the base station coordinates.");

    pdf.heading("IMU status", 1, 140.0);
    let missing: (usize, f64) = r
        .imu
        .windows(2)
        .map(|w| w[1].as_ns() - w[0].as_ns())
        .filter(|d| *d > IMU_GAP_NS)
        .fold((0, 0.0), |(n, s), d| (n + 1, s + d as f64 / NS_PER_S));
    pdf.pairs(&[
        ("Gaps in the IMU data", missing.0.to_string()),
        ("Total time in gaps (s)", num(missing.1, 3)),
    ]);
    pdf.heading("Estimated bias over the flight", 2, 120.0);
    let axes = ["X", "Y", "Z"];
    let rows: Vec<Vec<String>> = (0..6)
        .map(|k| {
            let i = k % 3;
            let (kind, unit) = if k < 3 {
                ("Accelerometer", "mg")
            } else {
                ("Gyro", "°/h")
            };
            let s = stats(
                r.nav
                    .iter()
                    .map(|n| if k < 3 { n.ba_mg[i] } else { n.bg_dph[i] }),
            )
            .unwrap_or([f64::NAN; 5]);
            vec![
                format!("{kind} {} ({unit})", axes[i]),
                num(s[0], 3),
                num(s[1], 3),
            ]
        })
        .collect();
    pdf.table(&["", "Mean", "Std"], &rows, &[2.6, 1.0, 1.0]);
    pdf.paragraph(OWN);

    pdf.heading("Processed solution", 1, 150.0);
    solution_types(&mut pdf, r.epochs);
    pdf.heading("Estimated accuracy (standard deviation)", 2, 100.0);
    let names = [
        "Position horizontal (m)",
        "Position vertical (m)",
        "Velocity horizontal (m/s)",
        "Velocity vertical (m/s)",
        "Attitude roll/pitch (°)",
        "Heading (°)",
    ];
    let rows: Vec<Vec<String>> = names
        .iter()
        .enumerate()
        .map(|(i, n)| stat_row(n, r.sigma.iter().map(|s| s.1[i]), 4))
        .collect();
    pdf.table(&STAT_HEAD, &rows, &STAT_WIDTHS);
    pdf.heading("Forward/smoothed separation", 2, 100.0);
    let sep = |name: &str, f: &dyn Fn(&NavRow) -> f64| stat_row(name, r.nav.iter().map(f), 4);
    pdf.table(
        &STAT_HEAD,
        &[
            sep("Position horizontal (m)", &|n| n.sep_pos[0]),
            sep("Position vertical, down (m)", &|n| n.sep_pos[1]),
            sep("Velocity horizontal (m/s)", &|n| n.sep_vel[0]),
            sep("Velocity vertical, down (m/s)", &|n| n.sep_vel[1]),
            sep("Attitude roll/pitch (°)", &|n| n.sep_att[0]),
            sep("Heading (°)", &|n| n.sep_att[1]),
        ],
        &STAT_WIDTHS,
    );
    pdf.heading("Baseline", 2, 40.0);
    pdf.table(
        &STAT_HEAD,
        &[stat_row(
            "From the reference point (m)",
            r.baseline_m.iter().copied(),
            1,
        )],
        &STAT_WIDTHS,
    );
    pdf.heading("Filter statistics", 2, 80.0);
    let [used, rejected, forced] = r.updates.map(|v| v.to_string());
    pdf.pairs(&[
        ("Updates used", used),
        ("Updates rejected", rejected),
        ("Updates forced (included in used)", forced),
        ("Mean NIS", num(r.mean_nis, 2)),
    ]);
    if let Some((start, _)) = span {
        if !r.lines.is_empty() {
            pdf.heading("Survey lines", 2, 40.0);
            let rows: Vec<Vec<String>> = r
                .lines
                .iter()
                .enumerate()
                .map(|(k, l)| {
                    vec![
                        (k + 1).to_string(),
                        num((l.t0.as_ns() - start.as_ns()) as f64 / NS_PER_S, 1),
                        num((l.t1.as_ns() - l.t0.as_ns()) as f64 / NS_PER_S, 1),
                        l.epochs.to_string(),
                        num(l.fix_pct, 2),
                    ]
                })
                .collect();
            pdf.table(
                &["line", "start (s)", "duration (s)", "epochs", "fix (%)"],
                &rows,
                &[1.0; 5],
            );
        }
        pdf.paragraph(OWN);

        pdf.heading("Graphs", 1, CHART_H + 30.0);
        pdf.paragraph(
            "Shaded: survey lines. Each line keeps the smallest and largest value of short intervals. Accuracy, separation and bias are the filter's own estimates.",
        );
        graphs(&mut pdf, r, start);
    }

    pdf.heading("Exported files", 1, 100.0);
    let rows: Vec<Vec<String>> = r
        .files
        .iter()
        .map(|f| vec![f.name.clone(), f.records.to_string(), f.bytes.to_string()])
        .collect();
    pdf.table(&["file", "records", "bytes"], &rows, &[3.0, 1.0, 1.0]);
    for f in r.files {
        pdf.paragraph(&format!("{}: {}", f.name, f.format));
    }
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000_000_000;

    fn t(s: f64) -> GpsTime {
        // 2026-03-01 00:00:00 UTC with 18 s leap
        GpsTime::from_ns(1_456_358_418 * S + (s * 1e9) as i64)
    }

    #[test]
    fn utc_matches_the_time_crate() {
        use rustation_time::UtcDateTime;
        for (year, month, day, hour, minute, second) in [
            (2026, 3, 1, 0, 0, 0),
            (2028, 2, 29, 23, 59, 59),
            (2026, 12, 31, 12, 30, 5),
        ] {
            let u = UtcDateTime {
                year,
                month,
                day,
                hour,
                minute,
                second,
                nanosecond: 0,
            };
            let got = utc(GpsTime::from_utc(&u, 18).expect("date"), 18);
            assert_eq!(
                got,
                format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
            );
        }
        assert_eq!(duration(t(0.0), t(3725.4)), "1:02:05");
    }

    #[test]
    fn statistics_gaps_and_heading_wrap() {
        let s = stats([1.0, 3.0, f64::NAN, f64::INFINITY].into_iter()).expect("values");
        assert_eq!(s, [2.0, 1.0, 5f64.sqrt(), 1.0, 3.0]);
        assert!(stats([f64::NAN].into_iter()).is_none());
        assert_eq!(
            stat_row("x", std::iter::empty(), 2)[1..],
            ["-"; 5].map(String::from)
        );
        // a gap breaks the line, and so does heading through north
        let points = [
            (0.0, 359.0),
            (0.1, 359.5),
            (0.2, 0.5),
            (0.3, 1.0),
            (9.0, 2.0),
        ];
        assert_eq!(trace(&points, Some(180.0)).len(), 3);
        assert_eq!(trace(&points, None).len(), 2);
        assert!(trace(&[(0.0, f64::NAN)], None).is_empty());
        // at most two points per bucket, and the peak stays
        let many: Vec<(f64, f64)> = (0..100_000)
            .map(|i| (f64::from(i) * 0.005, if i == 4321 { 9.0 } else { 0.0 }))
            .collect();
        let out = trace(&many, None);
        assert_eq!(out.len(), 1);
        assert!(out[0].len() <= 2000 && out[0].iter().any(|p| p.1 == 9.0));
        assert!(out[0].windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn frames_units_and_wrapped_differences() {
        let (lat, lon) = (0.0_f64, 0.0_f64);
        let r_ne = Rot::<Ned, Ecef>::at(lat, lon).matrix();
        let ground = rustation_geo::wgs84::Geodetic {
            lat_rad: lat,
            lon_rad: lon,
            h_m: 10.0,
        }
        .to_ecef();
        let sample = |heading_deg: f64, up: f64| {
            let (s, c) = heading_deg.to_radians().sin_cos();
            let mut yaw = r_ne * 0.0;
            (
                yaw[(0, 0)],
                yaw[(0, 1)],
                yaw[(1, 0)],
                yaw[(1, 1)],
                yaw[(2, 2)],
            ) = (c, -s, s, c, 1.0);
            let mut x = NavSample {
                t: t(0.0),
                r_e: Default::default(),
                v_e: Default::default(),
                c_eb: r_ne * yaw,
                ba: Default::default(),
                bg: Default::default(),
            };
            // at (0, 0): ECEF x is up, y east, z north
            (x.r_e.x, x.r_e.y, x.r_e.z) = (ground.x() + up, ground.y(), ground.z());
            x.v_e.z = 2.0;
            x.ba.x = G0 / 1000.0;
            x.bg.y = 1f64.to_radians() / 3600.0;
            x
        };
        let fw = [sample(359.0, 0.0), sample(359.0, 0.0)];
        let sm = [sample(1.0, 0.0), sample(1.0, 3.0)];
        let rows = nav_rows(&fw, &sm);
        let n = &rows[1];
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(near(n.att_deg[2], 1.0) && near(n.sep_att[1], 2.0) && near(n.sep_att[0], 0.0));
        assert!(near(n.vel_ned[0], 2.0) && near(n.rel_m[2], 3.0));
        // forward 3 m below smoothed: down difference -3
        assert!(near(n.sep_pos[1], -3.0) && near(n.sep_pos[0], 0.0));
        assert!(near(n.ba_mg[0], 1.0) && near(n.bg_dph[1], 1.0));
        let row = sigma_row(&Sigma {
            pos_ned_m: [3.0, 4.0, 1.0],
            vel_ned_mps: [0.3, 0.4, 0.1],
            att_rph_rad: [0.02, 0.02, 0.1],
        });
        assert!(near(row[0], 5.0) && near(row[2], 0.5));
        assert!(near(row[4], 0.02f64.to_degrees()) && near(row[5], 0.1f64.to_degrees()));
    }

    /// A made-up flight: nothing of it is a real place.
    fn synthetic(orthometric: bool, empty: bool) -> Vec<u8> {
        let n = if empty { 0 } else { 12_000 };
        let nav: Vec<NavRow> = (0..n)
            .map(|i| {
                let s = f64::from(i) * 0.05;
                NavRow {
                    t: t(s),
                    att_deg: [
                        2.0 * (s * 0.3).sin(),
                        1.5 * (s * 0.2).cos(),
                        (s * 1.7).rem_euclid(360.0),
                    ],
                    vel_ned: [8.0 * (s * 0.05).cos(), 8.0 * (s * 0.05).sin(), 0.1],
                    rel_m: [
                        160.0 * (1.0 - (s * 0.05).cos()),
                        160.0 * (s * 0.05).sin(),
                        s / 20.0,
                    ],
                    ba_mg: [1.0, -0.5, f64::NAN],
                    bg_dph: [20.0, -10.0, 5.0 + (s * 0.01).sin()],
                    sep_pos: [
                        0.01 + 0.005 * (s * 0.1).sin().abs(),
                        0.004 * (s * 0.07).sin(),
                    ],
                    sep_vel: [0.002, -0.001],
                    sep_att: [0.01, 0.05 * (s * 0.03).sin()],
                }
            })
            .collect();
        let epochs: Vec<PosEpoch> = (0..n / 100)
            .map(|i| PosEpoch {
                t: t(f64::from(i) * 5.0),
                lat_rad: 0.0,
                lon_rad: 0.0,
                h_m: 0.0,
                q: if i % 9 == 0 {
                    Quality::Float
                } else {
                    Quality::Fix
                },
                ns: 14 + (i % 3) as u8,
                sd_m: [0.01; 3],
                sd_cross_m: [0.0; 3],
            })
            .collect();
        let sigma: Vec<(GpsTime, [f64; 6])> = (0..n / 4)
            .map(|i| {
                let s = f64::from(i) * 0.2;
                let w = 1.0 + 0.2 * (s * 0.1).sin();
                (
                    t(s),
                    [0.01 * w, 0.02 * w, 0.005 * w, 0.006 * w, 0.02 * w, 0.1 * w],
                )
            })
            .collect();
        let innovation: Vec<(GpsTime, [f64; 3])> = (0..n / 20)
            .map(|i| {
                let s = f64::from(i);
                (
                    t(s),
                    [0.02 * s.sin(), 0.02 * s.cos(), 0.03 * (s * 0.5).sin()],
                )
            })
            .collect();
        let imu: Vec<GpsTime> = nav.iter().map(|n| n.t).collect();
        let lines: Vec<Line> = (0..if empty { 0 } else { 3 })
            .map(|k| Line {
                t0: t(f64::from(k) * 150.0 + 60.0),
                t1: t(f64::from(k) * 150.0 + 160.0),
                epochs: 20,
                fix_pct: 95.0,
            })
            .collect();
        let obs = |e| Obs {
            epochs: e,
            first: t(0.0),
            last: t(600.0),
        };
        write_report(&SbetReport {
            name: "synthetic (test)",
            leap_s: 18,
            imu: &imu,
            rover: (!empty).then(|| obs(601)),
            base: Base {
                name: Some("BM_TEST"),
                lat_deg: -1.234_567_891,
                lon_deg: 2.345_678_912,
                h_ellipsoid_m: 45.678_9,
                orthometric: orthometric.then_some((33.3333, 12.3456, "manual")),
                antenna_enu_m: [0.0, 0.0, 1.5],
                antenna_source: "manual",
                obs: (!empty).then(|| obs(601)),
            },
            ppk: &[
                ("Frequencies", "L1+L2".to_string()),
                ("Elevation mask (°)", "15".to_string()),
            ],
            ins: &InsConfig::default(),
            epochs: &epochs,
            baseline_m: &vec![1234.5; epochs.len()],
            lines: &lines,
            nav: &nav,
            sigma: &sigma,
            innovation: &innovation,
            updates: [100, 1, 0],
            mean_nis: f64::NAN,
            files: &[Exported {
                name: "synthetic.sbet".to_string(),
                records: 12_000,
                bytes: 1_632_000,
                format: "17 f64 per record",
            }],
        })
    }

    #[test]
    fn a_synthetic_run_has_every_section_in_order() {
        let bytes = synthetic(true, false);
        assert!(bytes == synthetic(true, false));
        assert!(bytes.len() < 5_000_000);
        if let Some(path) = std::env::var_os("RUSTATION_SAMPLE_PDF") {
            std::fs::write(path, &bytes).expect("write sample");
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut at = 0;
        for title in [
            "RUSTATION SBET report",
            "Imported data",
            "Processing settings",
            "Project datum",
            "Base station and GNSS data",
            "IMU status",
            "Processed solution",
            "Graphs",
            "Roll and pitch",
            "Heading",
            "Velocity",
            "Height relative to the start",
            "Horizontal track relative to the start",
            "Solution type",
            "Number of satellites",
            "Estimated position accuracy",
            "Estimated velocity accuracy",
            "Estimated attitude accuracy",
            "Position separation",
            "Velocity separation",
            "Attitude separation",
            "GNSS position innovation",
            "Accelerometer bias",
            "Gyro bias",
            "Exported files",
        ] {
            // headings and chart titles are bold text
            let found = text[at..]
                .match_indices(&format!("({title}) Tj"))
                .find(|(i, _)| {
                    text[..at + i]
                        .rsplit("BT ")
                        .next()
                        .is_some_and(|l| l.starts_with("/F2"))
                });
            assert!(found.is_some(), "section missing or out of order: {title}");
            at += found.map_or(0, |f| f.0);
        }
        for want in [
            "(1.234567891\\260 S) Tj",
            "(2.345678912\\260 E) Tj",
            "(45.6789) Tj",
            "(33.3333) Tj",
            "(12.3456 \\(source: manual\\)) Tj",
            "(BM_TEST) Tj",
            "(This report contains the base station coordinates.) Tj",
            "(2026-03-01 00:00:00 UTC) Tj",
        ] {
            assert!(text.contains(want), "missing {want}");
        }
        // the coordinates appear once, in section 5 only
        assert!(text.matches("1.234567891").count() == 1);
        assert!(text.matches("2.345678912").count() == 1);
        let section = |s: &str| text.find(s).unwrap_or(0);
        let lat = section("1.234567891");
        assert!(section("(Base station and GNSS data)") < lat && lat < section("(IMU status)"));
        assert!(!text.contains("NaN") && !text.contains("(inf)"));
    }

    #[test]
    fn an_empty_run_shows_dashes_and_no_orthometric_rows() {
        let text = String::from_utf8_lossy(&synthetic(false, true)).into_owned();
        assert!(text.contains("(-) Tj") && text.contains("(Exported files) Tj"));
        assert!(!text.contains("orthometric height") && !text.contains("Geoid undulation N"));
        assert!(!text.contains("NaN") && !text.contains("(Graphs) Tj"));
    }
}
