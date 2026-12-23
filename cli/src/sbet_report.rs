//! `<stem>_sbet_report.pdf` of `sbet`: overview, imported data, settings, datum, base station, IMU
//! status, solution, graphs, track pictures and exported files. The per satellite pages are in
//! `satellite_report`.
//!
//! Sensitive data: the base station section holds the base station coordinates (owner decision; the report says
//! so). Nothing else is absolute: track and height are relative to the start. No lever arm,
//! calibration values, serial numbers, input file names or folders, and no clock time of writing
//! (the bytes are deterministic). [`Base`] has no `Debug`.

use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_geo::{Ecef, Ned, Rot, Vec3};
use rustation_gnss::{PosEpoch, Quality};
use rustation_ins::tolerance::IMU_GAP_NS;
use rustation_ins::{ImuSample, InsConfig, NavSample, Sigma};
use rustation_time::GpsTime;

use crate::pdf::{
    Chart, Curve, DASHED, GOOD, GREY, MARGIN, PAGE_W, PILL_GOOD, PILL_WARN, Pdf, Rgb, SOLID, TEAL,
    TEXT_W, Table, Track, WARN, legend_width, width,
};
use crate::satellite_report::{SatData, gnss_quality, satellite_counts};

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
pub(crate) const CHART_H: f64 = 215.0;

/// Curve colours in order; their grey levels differ too.
pub(crate) const BLUE: Rgb = [0.05, 0.27, 0.55];
pub(crate) const ORANGE: Rgb = [0.93, 0.56, 0.08];
pub(crate) const GREEN: Rgb = [0.18, 0.64, 0.38];
pub(crate) const DARK: Rgb = [0.12, 0.12, 0.12];
pub(crate) const RED: Rgb = [0.76, 0.16, 0.16];
pub(crate) const PURPLE: Rgb = [0.45, 0.25, 0.6];
/// The track outside survey lines.
const FAINT: Rgb = [0.6, 0.63, 0.66];
/// Colour ramp of the sigma picture, small to large.
const RAMP: [Rgb; 3] = [[0.10, 0.25, 0.60], [0.15, 0.65, 0.40], [0.85, 0.20, 0.10]];
/// Steps of the ramp: one line per run of points of the same step.
const RAMP_STEPS: usize = 16;

/// One epoch of the smoothed trajectory at IMU rate, with its difference from the forward one.
/// Positions are relative to the first epoch. Degrees, metres, m/s, mg, deg/h.
pub struct NavRow {
    pub t: GpsTime,
    /// Roll, pitch, heading (0..360).
    pub att_deg: [f64; 3],
    pub vel_ned: [f64; 3],
    /// IMU body axes x, y, z (down): `C_eb^T v_e`. x can point backwards (docs/frames.md).
    pub vel_body: [f64; 3],
    /// East, north of the start (local level of the start), ellipsoidal height minus the start's.
    pub rel_m: [f64; 3],
    pub ba_mg: [f64; 3],
    pub bg_dph: [f64; 3],
    /// Smoothed minus forward: north, east, down.
    pub sep_pos: [f64; 3],
    pub sep_vel: [f64; 3],
    /// Roll, pitch, heading (wrapped), degrees.
    pub sep_att: [f64; 3],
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
            let body = s.c_eb.transpose() * s.v_e;
            NavRow {
                t: s.t,
                att_deg: [
                    a[0].to_degrees(),
                    a[1].to_degrees(),
                    a[2].to_degrees().rem_euclid(360.0),
                ],
                vel_ned: [v.x, v.y, v.z],
                vel_body: [body.x, body.y, body.z],
                rel_m: [rel.y, rel.x, g.h_m - start.h_m],
                ba_mg: [s.ba.x, s.ba.y, s.ba.z].map(|b| b / G0 * 1000.0),
                bg_dph: [s.bg.x, s.bg.y, s.bg.z].map(|b| b.to_degrees() * 3600.0),
                sep_pos: [dp.x, dp.y, dp.z],
                sep_vel: [dv.x, dv.y, dv.z],
                sep_att: d,
            }
        })
        .collect()
}

/// Estimated standard deviations of one smoother epoch: position (m) and velocity (m/s) north,
/// east, down; roll, pitch, heading (deg).
pub fn sigma_row(s: &Sigma) -> [f64; 9] {
    let [rn, re, rd] = s.pos_ned_m;
    let [vn, ve, vd] = s.vel_ned_mps;
    let [roll, pitch, heading] = s.att_rph_rad.map(f64::to_degrees);
    [rn, re, rd, vn, ve, vd, roll, pitch, heading]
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
    pub imu: &'a [ImuSample],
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
    pub sigma: &'a [(GpsTime, [f64; 9])],
    /// GNSS position innovations of the applied updates, east, north, up, metres.
    pub innovation: &'a [(GpsTime, [f64; 3])],
    /// Used, rejected, forced.
    pub updates: [usize; 3],
    pub mean_nis: f64,
    pub files: &'a [Exported],
    pub sats: &'a SatData,
}

fn num(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return "-".to_string();
    }
    let s = format!("{v:.decimals$}");
    // a small negative value rounds to "-0.0000"
    match s.strip_prefix('-') {
        Some(zero) if zero.chars().all(|c| matches!(c, '0' | '.')) => zero.to_string(),
        _ => s,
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
pub(crate) fn trace(
    points: &[(f64, f64)],
    jump: Option<f64>,
    buckets: f64,
) -> Vec<Vec<(f64, f64)>> {
    let p: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    let (Some(first), Some(last)) = (p.first(), p.last()) else {
        return Vec::new();
    };
    let width = ((last.0 - first.0) / buckets).max(f64::MIN_POSITIVE);
    let gap = (GAP_STEPS * step_s(p.iter().map(|p| p.0))).max(MIN_GAP_S);
    let bucket = |x: f64| ((x - first.0) / width).floor().min(buckets - 1.0);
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

/// Name, colour and values of one curve over time.
type Named = (&'static str, Rgb, Vec<(GpsTime, f64)>);

pub(crate) struct Graphs<'a> {
    pub(crate) pdf: &'a mut Pdf,
    pub(crate) start: GpsTime,
}

impl Graphs<'_> {
    /// `dash` draws the second curve dashed: for smooth curves, readable without colour.
    pub(crate) fn over_time(
        &mut self,
        title: &str,
        y_label: &str,
        curves: Vec<Named>,
        jump: Option<f64>,
        dash: bool,
    ) {
        let start = self.start.as_ns();
        let curves = curves
            .into_iter()
            .enumerate()
            .map(|(k, (name, color, values))| {
                let points: Vec<(f64, f64)> = values
                    .iter()
                    .map(|&(t, v)| ((t.as_ns() - start) as f64 / NS_PER_S, v))
                    .collect();
                Curve {
                    name,
                    color,
                    dash: if dash && k == 1 { DASHED } else { SOLID },
                    segments: trace(&points, jump, BUCKETS),
                }
            })
            .collect();
        self.pdf.chart(&Chart {
            title,
            y_label,
            curves,
            height: CHART_H,
            legend_below: false,
        });
    }
}

/// Course over ground, 0..360 degrees; NaN (not drawn) at 1 m/s or slower.
fn course_deg(v_ned: [f64; 3]) -> f64 {
    if v_ned[0].hypot(v_ned[1]) > 1.0 {
        v_ned[1].atan2(v_ned[0]).to_degrees().rem_euclid(360.0)
    } else {
        f64::NAN
    }
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// Three components over time, named and coloured in order.
fn three(names: [&'static str; 3], values: impl Fn(usize) -> Vec<(GpsTime, f64)>) -> Vec<Named> {
    let colors = [BLUE, ORANGE, GREEN];
    (0..3).map(|i| (names[i], colors[i], values(i))).collect()
}

fn attitude_velocity_position(g: &mut Graphs<'_>, r: &SbetReport<'_>) {
    let nav = |f: &dyn Fn(&NavRow) -> f64| -> Vec<(GpsTime, f64)> {
        r.nav.iter().map(|n| (n.t, f(n))).collect()
    };
    let sigma =
        |i: usize| -> Vec<(GpsTime, f64)> { r.sigma.iter().map(|(t, s)| (*t, s[i])).collect() };
    g.pdf.section(
        "Attitude",
        "Heading is that of the IMU x axis: 180° from the course when x points backwards. Each short interval keeps its extremes.",
        true,
        CHART_H,
    );
    g.over_time(
        "Roll and pitch",
        "angle (°)",
        vec![
            ("roll", BLUE, nav(&|n| n.att_deg[0])),
            ("pitch", ORANGE, nav(&|n| n.att_deg[1])),
        ],
        None,
        false,
    );
    g.over_time(
        "Heading and course over ground (course above 1 m/s only)",
        "angle (°)",
        vec![
            ("heading", BLUE, nav(&|n| n.att_deg[2])),
            ("course", ORANGE, nav(&|n| course_deg(n.vel_ned))),
        ],
        Some(180.0),
        false,
    );
    g.over_time(
        "Attitude standard deviation",
        "sigma (°)",
        three(["roll", "pitch", "heading"], |i| sigma(6 + i)),
        None,
        true,
    );

    g.pdf.section(
        "Velocity",
        "Along the IMU axes (x can point backwards on the aircraft, then VX is negative in flight; z is down) and north, east, down.",
        true,
        CHART_H,
    );
    let mut body = three(["VX", "VY", "VZ"], |i| nav(&|n| n.vel_body[i]));
    body.push(("norm", DARK, nav(&|n| norm(n.vel_body))));
    g.over_time("Velocity in IMU axes", "velocity (m/s)", body, None, false);
    let mut ned = three(["north", "east", "down"], |i| nav(&|n| n.vel_ned[i]));
    ned.push(("norm", DARK, nav(&|n| norm(n.vel_ned))));
    g.over_time(
        "Velocity north, east, down",
        "velocity (m/s)",
        ned,
        None,
        false,
    );
    g.over_time(
        "Velocity standard deviation",
        "sigma (m/s)",
        three(["north", "east", "down"], |i| sigma(3 + i)),
        None,
        true,
    );

    g.pdf.section(
        "Position",
        "Height change since the start and the estimated position accuracy.",
        true,
        CHART_H,
    );
    g.over_time(
        "Height relative to the start",
        "height (m)",
        vec![("height", BLUE, nav(&|n| n.rel_m[2]))],
        None,
        false,
    );
    g.over_time(
        "Position standard deviation",
        "sigma (m)",
        three(["north", "east", "down"], sigma),
        None,
        true,
    );
}

fn ins_quality(g: &mut Graphs<'_>, r: &SbetReport<'_>) {
    g.pdf.section(
        "INS quality",
        "Raw IMU signals, the filter's corrections and the differences between its two passes.",
        true,
        CHART_H,
    );
    let imu = |f: &dyn Fn(&ImuSample) -> f64| -> Vec<(GpsTime, f64)> {
        // the same time span as the other graphs: the IMU also records before and after it
        let (from, to) = r
            .nav
            .first()
            .zip(r.nav.last())
            .map_or((GpsTime::from_ns(0), GpsTime::from_ns(0)), |(a, b)| {
                (a.t, b.t)
            });
        r.imu
            .iter()
            .filter(|s| (from..=to).contains(&s.t))
            .map(|s| (s.t, f(s)))
            .collect()
    };
    g.over_time(
        "Angular rate, raw IMU samples",
        "rate (°/s)",
        three(["GX", "GY", "GZ"], |i| imu(&|s| s.gyro[i].to_degrees())),
        None,
        false,
    );
    g.over_time(
        "Specific force, raw IMU samples",
        "specific force (m/s^2)",
        three(["AX", "AY", "AZ"], |i| imu(&|s| s.accel[i])),
        None,
        false,
    );
    let nav = |f: &dyn Fn(&NavRow) -> f64| -> Vec<(GpsTime, f64)> {
        r.nav.iter().map(|n| (n.t, f(n))).collect()
    };
    g.over_time(
        "Gyro bias (estimate)",
        "bias (°/h)",
        three(["X", "Y", "Z"], |i| nav(&|n| n.bg_dph[i])),
        None,
        true,
    );
    g.over_time(
        "Accelerometer bias (estimate)",
        "bias (mg)",
        three(["X", "Y", "Z"], |i| nav(&|n| n.ba_mg[i])),
        None,
        true,
    );
    g.over_time(
        "GNSS position innovation",
        "innovation (m)",
        three(["east", "north", "up"], |i| {
            r.innovation.iter().map(|(t, v)| (*t, v[i])).collect()
        }),
        None,
        false,
    );
    g.over_time(
        "Attitude separation, smoothed minus forward",
        "difference (°)",
        three(["roll", "pitch", "heading"], |i| nav(&|n| n.sep_att[i])),
        None,
        false,
    );
    let mut velocity = three(["north", "east", "down"], |i| nav(&|n| n.sep_vel[i]));
    // the norm first: drawn below the components
    velocity.insert(0, ("norm", DARK, nav(&|n| norm(n.sep_vel))));
    g.over_time(
        "Velocity separation, smoothed minus forward",
        "difference (m/s)",
        velocity,
        None,
        false,
    );
    g.over_time(
        "Position separation, smoothed minus forward",
        "difference (m)",
        three(["north", "east", "down"], |i| nav(&|n| n.sep_pos[i])),
        None,
        false,
    );
}

/// The trajectory thinned for the pictures, broken at time gaps.
fn track_runs(nav: &[NavRow]) -> Vec<Vec<&NavRow>> {
    let stride = nav.len().div_ceil(TRACK_POINTS).max(1);
    let kept: Vec<&NavRow> = nav.iter().step_by(stride).collect();
    let gap_ns = (MIN_GAP_S * NS_PER_S) as i64
        + stride as i64 * (step_s(nav.iter().take(100).map(|n| n.t.as_ns() as f64))) as i64;
    kept.chunk_by(|a, b| b.t.as_ns() - a.t.as_ns() <= gap_ns)
        .map(<[_]>::to_vec)
        .collect()
}

/// The runs as lines, a new one wherever `color` changes (the lines stay joined).
fn colored(runs: &[Vec<&NavRow>], width: f64, color: impl Fn(&NavRow) -> Rgb) -> Vec<Track> {
    let mut out: Vec<Track> = Vec::new();
    for run in runs {
        let mut joined = false;
        for n in run {
            let (c, p) = (color(n), (n.rel_m[0], n.rel_m[1]));
            match out.last_mut() {
                Some(t) if joined && t.color == c => t.points.push(p),
                last => {
                    let from = last
                        .filter(|_| joined)
                        .and_then(|t| t.points.last().copied());
                    out.push(Track {
                        points: from.into_iter().chain([p]).collect(),
                        color: c,
                        width,
                    });
                }
            }
            joined = true;
        }
    }
    out
}

fn ramp(share: f64) -> Rgb {
    let x = share.clamp(0.0, 1.0) * 2.0;
    let (a, b, f) = if x < 1.0 {
        (RAMP[0], RAMP[1], x)
    } else {
        (RAMP[1], RAMP[2], x - 1.0)
    };
    [0, 1, 2].map(|i| a[i] + f * (b[i] - a[i]))
}

/// Index of the entry of increasing times nearest to `t`.
pub(crate) fn nearest<T>(items: &[T], time: impl Fn(&T) -> GpsTime, t: GpsTime) -> Option<&T> {
    let k = items.partition_point(|i| time(i) < t);
    items[k.saturating_sub(1)..(k + 1).min(items.len())]
        .iter()
        .min_by_key(|i| (time(i).as_ns() - t.as_ns()).abs())
}

/// Name and colour of a PPK solution type.
const KINDS: [(Quality, &str, Rgb); 6] = [
    (Quality::Fix, "PPK fix", GOOD),
    (Quality::Float, "PPK float", WARN),
    (Quality::Single, "Single", RED),
    (Quality::Dgps, "DGPS", BLUE),
    (Quality::Sbas, "SBAS", PURPLE),
    (Quality::Ppp, "PPP", TEAL),
];

fn trajectory(pdf: &mut Pdf, r: &SbetReport<'_>) {
    const H: f64 = 290.0;
    pdf.section(
        "Trajectory",
        "Horizontal track, relative to its start. The same scale east and north.",
        true,
        H + 30.0,
    );
    let runs = track_runs(r.nav);

    let horizontal =
        |n: &NavRow| nearest(r.sigma, |s| s.0, n.t).map_or(f64::NAN, |s| s.1[0].hypot(s.1[1]));
    let range = stats(runs.iter().flatten().map(|n| horizontal(n)));
    let (lo, hi) = range.map_or((0.0, 0.0), |s| (s[3], s[4]));
    pdf.subtitle("Estimated horizontal position sigma", H + 24.0, false);
    let y = pdf.top();
    pdf.track(
        MARGIN,
        y,
        TEXT_W,
        H,
        &colored(&runs, 1.4, |n| {
            let v = horizontal(n);
            if !v.is_finite() {
                return GREY;
            }
            let share = if hi > lo { (v - lo) / (hi - lo) } else { 0.0 };
            let step = (share * (RAMP_STEPS - 1) as f64).round();
            ramp(step / (RAMP_STEPS - 1) as f64)
        }),
    );
    if range.is_some() {
        let (left, w) = (MARGIN + TEXT_W / 2.0 - 100.0, 200.0);
        for i in 0..RAMP_STEPS {
            let x = left + i as f64 * w / RAMP_STEPS as f64;
            let color = ramp(i as f64 / (RAMP_STEPS - 1) as f64);
            pdf.rect(x, y + H + 6.0, w / RAMP_STEPS as f64, 8.0, color);
        }
        let low = format!("min {lo:.4} m");
        let x = left - width(&low, 8.0, false) - 6.0;
        pdf.text(x, y + H + 13.0, 8.0, false, DARK, &low);
        let high = format!("max {hi:.4} m");
        pdf.text(left + w + 6.0, y + H + 13.0, 8.0, false, DARK, &high);
    }
    pdf.space(H + 22.0);

    let quality = |n: &NavRow| {
        nearest(r.epochs, |e| e.t, n.t)
            .filter(|e| (e.t.as_ns() - n.t.as_ns()).abs() <= (MIN_GAP_S * NS_PER_S) as i64)
            .map(|e| e.q)
    };
    let color = |q: Option<Quality>| {
        q.and_then(|q| KINDS.iter().find(|k| k.0 == q))
            .map_or(GREY, |k| k.2)
    };
    let present: Vec<Option<Quality>> = runs.iter().flatten().map(|n| quality(n)).collect();
    let mut legend: Vec<(Rgb, &str)> = KINDS
        .iter()
        .filter(|k| present.contains(&Some(k.0)))
        .map(|k| (k.2, k.1))
        .collect();
    if present.contains(&None) {
        legend.push((GREY, "no PPK epoch"));
    }
    pdf.subtitle("PPK solution type", H + 24.0, false);
    let y = pdf.top();
    pdf.track(
        MARGIN,
        y,
        TEXT_W,
        H,
        &colored(&runs, 1.4, |n| color(quality(n))),
    );
    let x = (PAGE_W - legend_width(&legend)) / 2.0;
    pdf.legend(x, y + H + 13.0, &legend);
    pdf.space(H + 22.0);
}

const STAT_HEAD: [&str; 6] = ["", "Average", "Std.", "RMS", "Min", "Max"];

fn stat_row(name: &str, values: impl Iterator<Item = f64>, decimals: usize) -> Vec<String> {
    let s = stats(values).unwrap_or([f64::NAN; 5]);
    std::iter::once(name.to_string())
        .chain(s.map(|v| num(v, decimals)))
        .collect()
}

fn stat_table(caption: &'static str, rows: Vec<Vec<String>>) -> Table {
    Table {
        caption,
        head: STAT_HEAD.to_vec(),
        rows,
        widths: vec![1.8, 1.0, 1.0, 1.0, 1.0, 1.0],
    }
}

fn solution_types(pdf: &mut Pdf, epochs: &[PosEpoch]) {
    const RADIUS: f64 = 110.0;
    pdf.subtitle("Solution types", 2.0 * RADIUS + 28.0, true);
    let parts: Vec<(usize, Rgb, String)> = KINDS
        .iter()
        .filter_map(|&(q, name, color)| {
            let n = epochs.iter().filter(|e| e.q == q).count();
            let share = 100.0 * n as f64 / epochs.len() as f64;
            (n > 0).then(|| (n, color, format!("{name} ({share:.2}%)")))
        })
        .collect();
    if parts.is_empty() {
        pdf.paragraph("No PPK epochs.");
        return;
    }
    let y = pdf.top();
    let legend: Vec<(Rgb, &str)> = parts.iter().map(|p| (p.1, p.2.as_str())).collect();
    pdf.legend((PAGE_W - legend_width(&legend)) / 2.0, y + 8.0, &legend);
    let slices: Vec<(usize, Rgb)> = parts.iter().map(|p| (p.0, p.1)).collect();
    pdf.pie(PAGE_W / 2.0, y + 18.0 + RADIUS, RADIUS, &slices);
    pdf.space(2.0 * RADIUS + 32.0);
}

/// A status cell: `good` with the given word, `Check`, or `-` when the rule cannot be evaluated.
fn status(ok: Option<bool>, good: &str) -> String {
    match ok {
        Some(true) => format!("{PILL_GOOD}{good}"),
        Some(false) => format!("{PILL_WARN}Check"),
        None => "-".to_string(),
    }
}

/// IMU rule: no gap over `IMU_GAP_NS`. `None` with fewer than two samples.
fn imu_ok(imu: &[ImuSample]) -> Option<bool> {
    (imu.len() > 1).then(|| {
        imu.windows(2)
            .all(|w| w[1].t.as_ns() - w[0].t.as_ns() <= IMU_GAP_NS)
    })
}

/// GNSS rule: the observation file was read and covers the trajectory, to within one of its mean
/// intervals at each end. `None` without a trajectory or when its span cannot be read (RINEX 2, which
/// RTKLIB itself can use).
fn gnss_ok(obs: Option<&Obs>, span: Option<(GpsTime, GpsTime)>) -> Option<bool> {
    let ((a, b), o) = span.zip(obs)?;
    Some({
        let step = o.mean_interval_s();
        let slack = if step.is_finite() {
            (step * NS_PER_S) as i64
        } else {
            0
        };
        o.first.as_ns() - a.as_ns() <= slack && b.as_ns() - o.last.as_ns() <= slack
    })
}

/// `Check` if any rule fails, else `-` if any cannot be evaluated, else valid.
fn overall(rules: &[Option<bool>]) -> Option<bool> {
    if rules.contains(&Some(false)) {
        Some(false)
    } else {
        rules.iter().all(Option::is_some).then_some(true)
    }
}

fn gnss_table(
    caption: &'static str,
    obs: Option<&Obs>,
    span: Option<(GpsTime, GpsTime)>,
    leap_s: i64,
) -> Table {
    let dash = || "-".to_string();
    let covered = obs.zip(span).map_or(f64::NAN, |(o, (a, b))| {
        let both = o.last.as_ns().min(b.as_ns()) - o.first.as_ns().max(a.as_ns());
        100.0 * both.max(0) as f64 / (b.as_ns() - a.as_ns()) as f64
    });
    Table::pairs(
        caption,
        vec![
            ("Begin", obs.map_or_else(dash, |o| utc(o.first, leap_s))),
            ("End", obs.map_or_else(dash, |o| utc(o.last, leap_s))),
            ("Epochs", obs.map_or_else(dash, |o| o.epochs.to_string())),
            (
                "Mean interval (s)",
                obs.map_or_else(dash, |o| num(o.mean_interval_s(), 3)),
            ),
            ("Trajectory covered (%)", num(covered, 2)),
            ("Status", status(gnss_ok(obs, span), "Good")),
        ],
    )
}

/// The first page: header band, general and system information, a small track picture.
fn overview(pdf: &mut Pdf, r: &SbetReport<'_>, ok: Option<bool>) {
    let pill = match ok {
        Some(true) => (GOOD, "Valid"),
        Some(false) => (WARN, "Check"),
        None => (GREY, "-"),
    };
    pdf.header("SBET report", r.name, Some(pill));
    pdf.subtitle("General information", 220.0, false);
    let top = pdf.top();
    let span = r.nav.first().zip(r.nav.last()).map(|(a, b)| (a.t, b.t));
    let dash = || "-".to_string();
    let fix = r.epochs.iter().filter(|e| e.q == Quality::Fix).count();
    let half = TEXT_W / 2.0 - 8.0;
    pdf.table_at(
        &Table::pairs(
            "",
            vec![
                ("Project", r.name.to_string()),
                (
                    "Trajectory start",
                    span.map_or_else(dash, |s| utc(s.0, r.leap_s)),
                ),
                (
                    "Trajectory end",
                    span.map_or_else(dash, |s| utc(s.1, r.leap_s)),
                ),
                (
                    "Duration (h:mm:ss)",
                    span.map_or_else(dash, |s| duration(s.0, s.1)),
                ),
                ("Survey lines detected", r.lines.len().to_string()),
                (
                    "PPK fix epochs (%)",
                    num(100.0 * fix as f64 / r.epochs.len() as f64, 2),
                ),
            ],
        ),
        MARGIN,
        half,
    );
    let below = pdf.top();
    let runs = track_runs(r.nav);
    let in_line = |n: &NavRow| {
        r.lines
            .iter()
            .any(|l| (l.t0.as_ns()..=l.t1.as_ns()).contains(&n.t.as_ns()))
    };
    let mut tracks = colored(&runs, 0.7, |n| if in_line(n) { ORANGE } else { FAINT });
    for t in &mut tracks {
        if t.color == ORANGE {
            t.width = 1.4;
        }
    }
    let x = MARGIN + TEXT_W - half;
    pdf.track(x, top, half, 210.0, &tracks);
    pdf.legend(x, top + 222.0, &[(ORANGE, "survey line"), (FAINT, "other")]);
    pdf.space((top + 240.0 - below).max(0.0));

    pdf.subtitle("System information", 60.0, false);
    pdf.table_at(
        &Table::pairs(
            "",
            vec![
                (
                    "Software",
                    format!("rustation {}", env!("CARGO_PKG_VERSION")),
                ),
                (
                    "Operating system",
                    format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
                ),
            ],
        ),
        MARGIN,
        half,
    );
}

pub fn write_report(r: &SbetReport<'_>) -> Vec<u8> {
    const OWN: &str =
        "Accuracies and separations are the filter's own estimates, not measured accuracy.";
    let mut pdf = Pdf::new("RUSTATION SBET report");
    let span = r.nav.first().zip(r.nav.last()).map(|(a, b)| (a.t, b.t));
    let time = |t: GpsTime| utc(t, r.leap_s);
    let text = |s: &str| s.to_string();
    let dash = || "-".to_string();
    let b = &r.base;
    let imu = imu_ok(r.imu);
    let rover = gnss_ok(r.rover.as_ref(), span);
    let base = gnss_ok(b.obs.as_ref(), span);
    overview(&mut pdf, r, overall(&[imu, rover, base]));

    pdf.section(
        "Imported data",
        "The sensor data this run read.",
        true,
        110.0,
    );
    let ends = r.imu.first().zip(r.imu.last()).map(|(a, b)| (a.t, b.t));
    let step = step_s(r.imu.iter().map(|s| s.t.as_ns() as f64)) / NS_PER_S;
    let present = ends.map_or(f64::NAN, |(a, b)| {
        let expected = ((b.as_ns() - a.as_ns()) as f64 / NS_PER_S / step).round() + 1.0;
        100.0 * r.imu.len() as f64 / expected
    });
    pdf.columns(
        &[Table::pairs(
            "INERTIAL MEASUREMENT UNIT (IMU)",
            vec![
                ("Begin", ends.map_or_else(dash, |e| time(e.0))),
                ("End", ends.map_or_else(dash, |e| time(e.1))),
                ("Epochs", r.imu.len().to_string()),
                (
                    "Interval (s)",
                    if r.imu.len() > 1 {
                        num(step, 4)
                    } else {
                        dash()
                    },
                ),
                ("Samples present (%)", num(present, 2)),
                ("Status", status(imu, "Good")),
            ],
        )],
        &[gnss_table("ROVER GNSS", r.rover.as_ref(), span, r.leap_s)],
    );
    pdf.columns(
        &[gnss_table("BASE GNSS", b.obs.as_ref(), span, r.leap_s)],
        &[],
    );

    pdf.section(
        "Processing settings",
        "How the trajectory was computed.",
        false,
        250.0,
    );
    pdf.table(&Table {
        widths: vec![1.0, 3.0],
        ..Table::pairs(
            "",
            vec![
                ("Processing mode", text("Loosely coupled PPK (single base)")),
                (
                    "Passes",
                    text("PPK combined (forward and backward), INS forward filter, RTS smoother"),
                ),
                ("Ephemeris", text("Broadcast")),
            ],
        )
    });
    let c = r.ins;
    pdf.columns(
        &[Table {
            widths: vec![1.25, 1.0],
            ..Table::pairs("PPK OPTIONS", r.ppk.to_vec())
        }],
        &[Table {
            widths: vec![2.2, 1.0],
            ..Table::pairs(
                "INS FILTER SETTINGS",
                vec![
                    ("Accel VRW (m/s/sqrt(s))", c.accel_vrw.to_string()),
                    ("Gyro ARW (rad/sqrt(s))", c.gyro_arw.to_string()),
                    ("Accel bias RW (m/s^2/sqrt(s))", c.accel_bias_rw.to_string()),
                    ("Gyro bias RW (rad/s/sqrt(s))", c.gyro_bias_rw.to_string()),
                    ("Smallest sigma, fix (m)", c.fix_sd_floor_m.to_string()),
                    ("Smallest sigma, float (m)", c.float_sd_floor_m.to_string()),
                    ("Gate (chi-square, 3 dof)", c.gate_chi2.to_string()),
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
                        "Initial accel bias sigma (m/s^2)",
                        c.init_accel_bias_sd.to_string(),
                    ),
                    (
                        "Initial gyro bias sigma (rad/s)",
                        c.init_gyro_bias_sd.to_string(),
                    ),
                ],
            )
        }],
    );

    pdf.section("Geodesy", "Reference of the coordinates.", false, 80.0);
    let (height_type, geoid) = match b.orthometric {
        Some((_, _, source)) => ("orthometric", source),
        None => ("ellipsoid", "not used"),
    };
    pdf.table(&Table {
        widths: vec![1.0, 3.0],
        ..Table::pairs(
            "DATUM",
            vec![
                (
                    "Horizontal reference",
                    text("datum of the typed base coordinates; latitude and longitude on the WGS84 ellipsoid"),
                ),
                ("Vertical reference", text("ellipsoidal height")),
                ("Base height type as typed", text(height_type)),
                ("Geoid undulation source", text(geoid)),
            ],
        )
    });

    pdf.section(
        "Base stations and GNSS data",
        "The single base station of this run and its observations.",
        true,
        170.0,
    );
    if let Some(name) = b.name {
        // a long name is only in the table below, where it wraps
        let title = format!("Base station {name}");
        let fits = width(&title, 11.0, true) <= TEXT_W;
        pdf.subtitle(if fits { &title } else { "Base station" }, 130.0, false);
    }
    let degrees = |v: f64, plus: char, minus: char| {
        format!("{:.9}° {}", v.abs(), if v < 0.0 { minus } else { plus })
    };
    let mut position = Vec::new();
    if let Some(name) = b.name {
        position.push(("Benchmark name", text(name)));
    }
    position.extend([
        ("Reference point", text("ground mark")),
        ("Latitude", degrees(b.lat_deg, 'N', 'S')),
        ("Longitude", degrees(b.lon_deg, 'E', 'W')),
        (
            "Ellipsoidal height used by PPK (m)",
            format!("{:.4}", b.h_ellipsoid_m),
        ),
    ]);
    if let Some((h, n, source)) = b.orthometric {
        position.extend([
            ("Typed orthometric height H (m)", format!("{h:.4}")),
            (
                "Geoid undulation N (m)",
                format!("{n:.4} (source: {source})"),
            ),
        ]);
    }
    let [east, north, up] = b.antenna_enu_m;
    let mut antenna = vec![
        (
            "Antenna height above the reference point (m)",
            format!("{up:.4}"),
        ),
        ("Antenna height source", text(b.antenna_source)),
    ];
    if east.abs().max(north.abs()) > 0.0 {
        antenna.push((
            "Antenna offset east, north (m)",
            format!("{east:.4}, {north:.4}"),
        ));
    }
    let baseline = stats(r.baseline_m.iter().copied()).unwrap_or([f64::NAN; 5]);
    antenna.extend([
        (
            "Observation epochs",
            b.obs.as_ref().map_or_else(dash, |o| o.epochs.to_string()),
        ),
        (
            "Mean interval (s)",
            b.obs
                .as_ref()
                .map_or_else(dash, |o| num(o.mean_interval_s(), 3)),
        ),
        ("Mean baseline (m)", num(baseline[0], 1)),
    ]);
    pdf.columns(
        &[Table::pairs("POSITION USED", position)],
        &[Table::pairs("ANTENNA AND OBSERVATION", antenna)],
    );
    pdf.paragraph("This report contains the base station coordinates. With them, the graphs can reveal where the flight took place.");

    pdf.section(
        "IMU",
        "Health of the inertial data and the bias the filter estimated.",
        false,
        250.0,
    );
    let gaps: Vec<f64> = r
        .imu
        .windows(2)
        .map(|w| w[1].t.as_ns() - w[0].t.as_ns())
        .filter(|d| *d > IMU_GAP_NS)
        .map(|d| d as f64 / NS_PER_S)
        .collect();
    let force = stats(r.imu.iter().map(|s| norm(s.accel))).map_or(f64::NAN, |s| s[0]);
    pdf.table(&Table::pairs(
        "IMU STATUS SUMMARY",
        vec![
            ("Status", status(imu, "Good")),
            (
                "Missing data: gaps longer than 50 ms",
                gaps.len().to_string(),
            ),
            (
                "Total time in gaps (s)",
                num(gaps.iter().fold(0.0, |s, g| s + g), 3),
            ),
            ("Mean specific force magnitude (m/s^2)", num(force, 4)),
        ],
    ));
    for (caption, gyro) in [("ACCELEROMETER", false), ("GYROSCOPE", true)] {
        let s = [0, 1, 2].map(|i| {
            stats(
                r.nav
                    .iter()
                    .map(|n| if gyro { n.bg_dph[i] } else { n.ba_mg[i] }),
            )
            .unwrap_or([f64::NAN; 5])
        });
        let unit = if gyro { "°/h" } else { "mg" };
        let row = |name: &str, k: usize| {
            std::iter::once(format!("{name} ({unit})"))
                .chain(s.map(|v| num(v[k], 3)))
                .collect()
        };
        pdf.table(&Table {
            caption,
            head: vec!["", "X", "Y", "Z"],
            rows: vec![
                row("Estimated bias, mean", 0),
                row("Estimated bias, std.", 1),
            ],
            widths: vec![2.0, 1.0, 1.0, 1.0],
        });
    }

    pdf.section(
        "Processed solution",
        "Result of PPK, the inertial filter and the smoother.",
        true,
        350.0,
    );
    let [used, rejected, forced] = r.updates.map(|v| v.to_string());
    pdf.columns(
        &[Table::pairs(
            "",
            vec![
                ("Processing mode", text("Loosely coupled")),
                ("Smoothing pass", text("yes (RTS)")),
                ("First epoch", span.map_or_else(dash, |s| time(s.0))),
                ("Last epoch", span.map_or_else(dash, |s| time(s.1))),
                ("Ephemeris", text("Broadcast")),
            ],
        )],
        &[Table::pairs(
            "",
            vec![
                ("PPK epochs", r.epochs.len().to_string()),
                ("Updates used", used),
                ("Updates rejected", rejected),
                ("Updates forced (included in used)", forced),
                ("Mean NIS", num(r.mean_nis, 2)),
            ],
        )],
    );
    solution_types(&mut pdf, r.epochs);

    let sigma = |name: &str, i: usize| stat_row(name, r.sigma.iter().map(|s| s.1[i]), 4);
    pdf.subtitle("Accuracies", 90.0, false);
    pdf.paragraph(OWN);
    for (caption, names, first) in [
        (
            "ESTIMATED POSITION ACCURACY (m)",
            ["North", "East", "Down"],
            0,
        ),
        (
            "ESTIMATED VELOCITY ACCURACY (m/s)",
            ["North", "East", "Down"],
            3,
        ),
        (
            "ESTIMATED ATTITUDE ACCURACY (°)",
            ["Roll", "Pitch", "Heading"],
            6,
        ),
    ] {
        let rows = (0..3).map(|i| sigma(names[i], first + i)).collect();
        pdf.table(&stat_table(caption, rows));
    }
    let sep = |name: &str, f: &dyn Fn(&NavRow) -> f64| stat_row(name, r.nav.iter().map(f), 4);
    pdf.subtitle("Separations (smoothed minus forward)", 100.0, false);
    pdf.table(&stat_table(
        "POSITION SEPARATION (m)",
        vec![
            sep("North", &|n| n.sep_pos[0]),
            sep("East", &|n| n.sep_pos[1]),
            sep("Down", &|n| n.sep_pos[2]),
            sep("Horizontal", &|n| n.sep_pos[0].hypot(n.sep_pos[1])),
        ],
    ));
    pdf.table(&stat_table(
        "VELOCITY SEPARATION (m/s)",
        vec![
            sep("North", &|n| n.sep_vel[0]),
            sep("East", &|n| n.sep_vel[1]),
            sep("Down", &|n| n.sep_vel[2]),
            sep("Norm", &|n| norm(n.sep_vel)),
        ],
    ));
    pdf.table(&stat_table(
        "ATTITUDE SEPARATION (°)",
        vec![
            sep("Roll", &|n| n.sep_att[0]),
            sep("Pitch", &|n| n.sep_att[1]),
            sep("Heading", &|n| n.sep_att[2]),
            sep("Roll and pitch", &|n| {
                n.sep_att[0].hypot(n.sep_att[1]) / std::f64::consts::SQRT_2
            }),
        ],
    ));

    if let Some((start, _)) = span {
        let mut g = Graphs {
            pdf: &mut pdf,
            start,
        };
        g.pdf.subtitle("Baseline and satellites", CHART_H, false);
        let baseline: Vec<(GpsTime, f64)> = r
            .epochs
            .iter()
            .zip(r.baseline_m)
            .map(|(e, &d)| (e.t, d))
            .collect();
        g.over_time(
            "Distance from the base",
            "distance (m)",
            vec![("baseline", BLUE, baseline)],
            None,
            false,
        );
        if !satellite_counts(&mut g, r.sats, r.epochs) {
            let satellites = r.epochs.iter().map(|e| (e.t, f64::from(e.ns))).collect();
            g.over_time(
                "Number of satellites",
                "satellites",
                vec![("used", BLUE, satellites)],
                None,
                false,
            );
        }
        if !r.lines.is_empty() {
            let rows = r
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
            g.pdf.table(&Table {
                caption: "SURVEY LINES",
                head: vec!["Line", "Start (s)", "Duration (s)", "PPK epochs", "Fix (%)"],
                rows,
                widths: vec![1.0; 5],
            });
        }
        attitude_velocity_position(&mut g, r);
        trajectory(g.pdf, r);
        ins_quality(&mut g, r);
        gnss_quality(&mut g, r.sats);
    }

    pdf.section(
        "Exported files",
        "Files written beside this report.",
        false,
        100.0,
    );
    for f in r.files {
        pdf.table(&Table {
            widths: vec![1.0, 3.0],
            ..Table::pairs(
                "",
                vec![
                    ("File name", f.name.clone()),
                    ("Format", text(f.format)),
                    ("Records", f.records.to_string()),
                    ("Size (bytes)", f.bytes.to_string()),
                    ("Status", format!("{PILL_GOOD}Written")),
                ],
            )
        });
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
    fn numbers_have_no_negative_zero() {
        assert_eq!(num(-0.00004, 4), "0.0000");
        assert_eq!(num(-0.00006, 4), "-0.0001");
        assert_eq!(num(-10.0, 0), "-10");
        assert_eq!(num(f64::NAN, 2), "-");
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
        // course: 0..360 east of north, none when slow
        assert!((course_deg([0.0, -2.0, 0.0]) - 270.0).abs() < 1e-9);
        assert!((course_deg([2.0, -0.001, 0.0]) - 359.97).abs() < 0.01);
        assert!(course_deg([0.6, 0.6, 9.0]).is_nan());
        // a gap breaks the line, and so does heading through north
        let points = [
            (0.0, 359.0),
            (0.1, 359.5),
            (0.2, 0.5),
            (0.3, 1.0),
            (9.0, 2.0),
        ];
        assert_eq!(trace(&points, Some(180.0), BUCKETS).len(), 3);
        assert_eq!(trace(&points, None, BUCKETS).len(), 2);
        assert!(trace(&[(0.0, f64::NAN)], None, BUCKETS).is_empty());
        // at most two points per bucket, and the peak stays
        let many: Vec<(f64, f64)> = (0..100_000)
            .map(|i| (f64::from(i) * 0.005, if i == 4321 { 9.0 } else { 0.0 }))
            .collect();
        let out = trace(&many, None, BUCKETS);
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
        assert!(near(n.att_deg[2], 1.0) && near(n.sep_att[2], 2.0) && near(n.sep_att[0], 0.0));
        // heading 90 degrees flying east (ECEF y here): all of it forward
        let mut east = sample(90.0, 0.0);
        (east.v_e.y, east.v_e.z) = (3.0, 0.0);
        let row = &nav_rows(std::slice::from_ref(&east), std::slice::from_ref(&east))[0];
        assert!(near(row.vel_body[0], 3.0) && near(row.vel_body[1], 0.0));
        assert!(near(row.vel_body[2], 0.0) && near(row.vel_ned[1], 3.0));
        assert!(near(n.vel_ned[0], 2.0) && near(n.rel_m[2], 3.0));
        // forward 3 m below smoothed: down difference -3
        assert!(near(n.sep_pos[2], -3.0) && near(n.sep_pos[0].hypot(n.sep_pos[1]), 0.0));
        assert!(near(n.ba_mg[0], 1.0) && near(n.bg_dph[1], 1.0));
        let row = sigma_row(&Sigma {
            pos_ned_m: [3.0, 4.0, 1.0],
            vel_ned_mps: [0.3, 0.4, 0.1],
            att_rph_rad: [0.02, 0.02, 0.1],
        });
        assert!(near(row[0], 3.0) && near(row[1], 4.0) && near(row[4], 0.4));
        assert!(near(row[6], 0.02f64.to_degrees()) && near(row[8], 0.1f64.to_degrees()));
    }

    /// A made-up flight of 30 minutes (take-off, eight survey lines with turns, return): nothing
    /// of it is a real place.
    fn synthetic(orthometric: bool, empty: bool) -> Vec<u8> {
        synthetic_with(orthometric, empty, |_| {})
    }

    fn synthetic_with(orthometric: bool, empty: bool, edit: fn(&mut SatData)) -> Vec<u8> {
        const END: f64 = 1800.0;
        let n: u32 = if empty { 0 } else { 18_001 };
        // repeatable noise in -1..1
        let noise = |i: u32, k: u32| {
            let h = (i.wrapping_mul(2_654_435_761) ^ k.wrapping_mul(40_503))
                .wrapping_mul(2_246_822_519);
            f64::from(h >> 16) / 32_768.0 - 1.0
        };
        // eight lines of 160 s from 120 s, 20 s turns between them
        let line_start = |k: u32| 120.0 + f64::from(k) * 180.0;
        let mut pos = [0.0_f64; 2];
        let nav: Vec<NavRow> = (0..n)
            .map(|i| {
                let s = f64::from(i) * 0.1;
                let k = ((s - 120.0) / 180.0).floor().clamp(0.0, 7.0);
                let turn = ((s - 120.0 - k * 180.0 - 160.0) / 20.0).clamp(0.0, 1.0);
                let heading: f64 = if s < 120.0 {
                    0.0
                } else if s > 1560.0 {
                    250.0
                } else {
                    let from = if (k as u32).is_multiple_of(2) {
                        90.0
                    } else {
                        270.0
                    };
                    let to = if (k as u32).is_multiple_of(2) {
                        270.0
                    } else {
                        90.0
                    };
                    from + (to - from) * turn
                };
                let speed = match s {
                    s if s < 40.0 => 0.0,
                    s if s > 1760.0 => 0.0,
                    s if s < 120.0 => 3.0,
                    _ => 7.0,
                };
                // turns advance north by one line spacing
                let north = if (120.0..=1560.0).contains(&s) && turn > 0.0 && turn < 1.0 {
                    2.0
                } else {
                    0.0
                };
                let h = heading.to_radians();
                let v = [speed * h.cos() + north, speed * h.sin(), 0.05 * noise(i, 1)];
                pos = [pos[0] + v[1] * 0.1, pos[1] + v[0] * 0.1];
                NavRow {
                    t: t(s),
                    att_deg: [
                        1.5 * noise(i, 2) + 8.0 * (std::f64::consts::PI * turn).sin(),
                        -3.0 * (speed / 7.0) + noise(i, 3),
                        (heading + noise(i, 4)).rem_euclid(360.0),
                    ],
                    vel_ned: v,
                    vel_body: [
                        v[0] * h.cos() + v[1] * h.sin(),
                        v[1] * h.cos() - v[0] * h.sin(),
                        v[2],
                    ],
                    rel_m: [
                        pos[0],
                        pos[1],
                        60.0 * (s / 40.0).min(1.0).min((END - s) / 40.0),
                    ],
                    ba_mg: [1.0 + 0.3 * (s * 0.004).sin(), -0.5, 0.2 + s * 1e-4],
                    bg_dph: [20.0 + (s * 0.003).cos(), -10.0, 5.0 + (s * 0.01).sin()],
                    sep_pos: [
                        0.006 * (s * 0.1).sin(),
                        0.008 * (s * 0.13).cos(),
                        0.012 * (s * 0.07).sin(),
                    ],
                    sep_vel: [
                        0.002 * noise(i, 5),
                        0.002 * noise(i, 6),
                        0.001 * noise(i, 7),
                    ],
                    sep_att: [
                        0.01 * noise(i, 8),
                        0.01 * noise(i, 9),
                        0.05 * (s * 0.03).sin(),
                    ],
                }
            })
            .collect();
        let epochs: Vec<PosEpoch> = (0..n / 10)
            .map(|i| PosEpoch {
                t: t(f64::from(i)),
                lat_rad: 0.0,
                lon_rad: 0.0,
                h_m: 0.0,
                q: match i {
                    0..30 => Quality::Single,
                    30..90 | 700..760 => Quality::Float,
                    _ => Quality::Fix,
                },
                ns: (16.0 + 3.0 * (f64::from(i) * 0.01).sin()).round() as u8,
                sd_m: [0.01; 3],
                sd_cross_m: [0.0; 3],
            })
            .collect();
        let sigma: Vec<(GpsTime, [f64; 9])> = (0..n / 2)
            .map(|i| {
                let s = f64::from(i) * 0.2;
                let w = 1.0 + 0.2 * (s * 0.02).sin() + 3.0 * (-((s - 730.0) / 60.0).powi(2)).exp();
                let base = [0.008, 0.007, 0.018, 0.004, 0.005, 0.006, 0.015, 0.017, 0.09];
                (t(s), base.map(|b| b * w))
            })
            .collect();
        let innovation: Vec<(GpsTime, [f64; 3])> = (0..n / 10)
            .map(|i| {
                (
                    t(f64::from(i)),
                    [
                        0.02 * noise(i, 10),
                        0.02 * noise(i, 11),
                        0.04 * noise(i, 12),
                    ],
                )
            })
            .collect();
        let imu: Vec<ImuSample> = (0..n.saturating_sub(1) * 5 + u32::from(n > 0))
            .map(|i| ImuSample {
                t: t(f64::from(i) * 0.02),
                accel: [
                    0.8 * noise(i, 13),
                    0.8 * noise(i, 14),
                    -9.81 + 1.2 * noise(i, 15),
                ],
                gyro: [
                    0.06 * noise(i, 16),
                    0.035 * noise(i, 17),
                    0.015 * noise(i, 18),
                ],
            })
            .collect();
        let lines: Vec<Line> = (0..if empty { 0 } else { 8 })
            .map(|k| Line {
                t0: t(line_start(k)),
                t1: t(line_start(k) + 160.0),
                epochs: 160,
                fix_pct: if k == 3 { 68.75 } else { 100.0 },
            })
            .collect();
        let obs = || Obs {
            epochs: 1801,
            first: t(0.0),
            last: t(END),
        };
        let mut sats = if empty {
            SatData::default()
        } else {
            crate::satellite_report::tests::synthetic(t(0.0))
        };
        edit(&mut sats);
        write_report(&SbetReport {
            name: "synthetic (test)",
            leap_s: 18,
            imu: &imu,
            rover: (!empty).then(obs),
            base: Base {
                name: Some("BM_TEST"),
                lat_deg: -1.234_567_891,
                lon_deg: 2.345_678_912,
                h_ellipsoid_m: 45.678_9,
                orthometric: orthometric.then_some((33.3333, 12.3456, "manual")),
                antenna_enu_m: [0.0, 0.0, 1.5],
                antenna_source: "manual",
                obs: (!empty).then(obs),
            },
            ppk: &[
                ("Frequencies", "L1+L2".to_string()),
                ("Solution", "combined".to_string()),
                ("Elevation mask (°)", "15".to_string()),
                (
                    "Constellations",
                    "GPS, GLONASS, Galileo, BeiDou".to_string(),
                ),
                ("Ambiguity resolution", "continuous".to_string()),
                ("GLONASS ambiguity resolution", "off".to_string()),
                ("L1 SNR mask", "35.0 dB-Hz".to_string()),
                ("Base observation interpolation", "on".to_string()),
                ("Ionosphere / troposphere model", "brdc / saas".to_string()),
            ],
            ins: &InsConfig::default(),
            epochs: &epochs,
            baseline_m: &nav
                .iter()
                .step_by(10)
                .take(epochs.len())
                .map(|n| (n.rel_m[0] - 300.0).hypot(n.rel_m[1] + 200.0))
                .collect::<Vec<_>>(),
            lines: &lines,
            nav: &nav,
            sigma: &sigma,
            innovation: &innovation,
            updates: [1700, 1, 0],
            mean_nis: f64::NAN,
            files: &[
                Exported {
                    name: "synthetic.sbet".to_string(),
                    records: 360_000,
                    bytes: 48_960_000,
                    format: "SBET, 17 little-endian 64-bit floats per IMU epoch.",
                },
                Exported {
                    name: "synthetic_smrmsg.out".to_string(),
                    records: 9000,
                    bytes: 720_000,
                    format: "smrmsg, 10 little-endian 64-bit floats per smoother epoch.",
                },
            ],
            sats: &sats,
        })
    }

    #[test]
    fn status_rules() {
        let at = |s: f64| ImuSample {
            t: t(s),
            accel: [0.0; 3],
            gyro: [0.0; 3],
        };
        assert_eq!(imu_ok(&[at(0.0)]), None);
        assert_eq!(imu_ok(&[at(0.0), at(0.05)]), Some(true));
        assert_eq!(imu_ok(&[at(0.0), at(0.06)]), Some(false));
        let obs = Obs {
            epochs: 11,
            first: t(1.0),
            last: t(11.0),
        };
        let span = |a, b| Some((t(a), t(b)));
        assert_eq!(gnss_ok(Some(&obs), span(0.0, 12.0)), Some(true));
        assert_eq!(gnss_ok(Some(&obs), span(0.0, 12.5)), Some(false));
        assert_eq!(gnss_ok(Some(&obs), span(-0.5, 11.0)), Some(false));
        assert_eq!(gnss_ok(None, span(1.0, 2.0)), None);
        assert_eq!(gnss_ok(Some(&obs), None), None);
        assert_eq!(overall(&[Some(true), Some(true)]), Some(true));
        assert_eq!(overall(&[Some(true), None]), None);
        assert_eq!(overall(&[None, Some(false)]), Some(false));
        assert_eq!(status(None, "Good"), "-");
    }

    #[test]
    fn a_synthetic_run_has_every_section_in_order() {
        let bytes = synthetic(true, false);
        assert!(bytes == synthetic(true, false));
        assert!(bytes.len() < 8_000_000, "{} bytes", bytes.len());
        if let Some(path) = std::env::var_os("RUSTATION_SAMPLE_PDF") {
            std::fs::write(path, &bytes).expect("write sample");
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut at = 0;
        for title in [
            "RUSTATION",
            "General information",
            "System information",
            "Imported data",
            "Processing settings",
            "Geodesy",
            "Base stations and GNSS data",
            "IMU",
            "Processed solution",
            "Solution types",
            "Accuracies",
            "Separations \\(smoothed minus forward\\)",
            "Distance from the base",
            "Number of satellites",
            "Number of satellites, GPS",
            "Number of satellites, GLONASS",
            "Number of satellites, Galileo",
            "Attitude",
            "Roll and pitch",
            "Heading and course over ground \\(course above 1 m/s only\\)",
            "Attitude standard deviation",
            "Velocity",
            "Velocity in IMU axes",
            "Velocity north, east, down",
            "Velocity standard deviation",
            "Position",
            "Height relative to the start",
            "Position standard deviation",
            "Trajectory",
            "Estimated horizontal position sigma",
            "PPK solution type",
            "INS quality",
            "Angular rate, raw IMU samples",
            "Specific force, raw IMU samples",
            "Gyro bias \\(estimate\\)",
            "Accelerometer bias \\(estimate\\)",
            "GNSS position innovation",
            "Attitude separation, smoothed minus forward",
            "Velocity separation, smoothed minus forward",
            "Position separation, smoothed minus forward",
            "Rover GNSS quality",
            "Pseudorange \\(m\\)",
            "GPS 1C",
            "GLONASS 2C",
            "Galileo 7X",
            "Carrier phase \\(cycles\\)",
            "Carrier to noise \\(dB-Hz\\)",
            "Doppler \\(Hz\\)",
            "Elevation \\(\\260\\)",
            "Azimuth \\(\\260\\)",
            "Dilution of precision",
            "Base GNSS quality",
            "Pseudorange \\(m\\)",
            "Doppler \\(Hz\\)",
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
            "(This report contains the base station coordinates. With them, the graphs can reveal where the flight took place.) Tj",
            "(2026-03-01 00:00:00 UTC) Tj",
        ] {
            assert!(text.contains(want), "missing {want}");
        }
        // three solution types in the pie legend, status pills of a healthy run
        for want in [
            "(Valid) Tj",
            "(Good) Tj",
            "(Written) Tj",
            "(PPK float \\(",
            "(Single \\(",
        ] {
            assert!(text.contains(want), "missing {want}");
        }
        assert!(!text.contains("(Check) Tj"));
        // the coordinates appear once, in the base station section only
        assert!(text.matches("1.234567891").count() == 1);
        assert!(text.matches("2.345678912").count() == 1);
        let section = |s: &str| text.find(s).unwrap_or(0);
        let lat = section("1.234567891");
        assert!(section("(Base stations and GNSS data)") < lat && lat < section("(IMU) Tj"));
        assert!(!text.contains("NaN") && !text.contains("(inf)"));
    }

    #[test]
    fn a_missing_status_file_leaves_its_pages_out() {
        let bytes = synthetic_with(true, false, |s| s.status = None);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("(Number of satellites) Tj") && text.contains("(GPS 1C) Tj"));
        assert!(text.contains("(Satellite status file not read:"));
        for gone in [
            "Number of satellites, GPS",
            "Dilution of precision",
            "(tracked)",
        ] {
            assert!(!text.contains(gone), "{gone}");
        }
        let bytes = synthetic_with(true, false, |s| *s = SatData::default());
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("(No data: the rover observation file was not read.) Tj"));
        assert!(text.contains(
            "(No data: the base observation file was not read \\(RINEX 3 is needed\\).) Tj"
        ));
        assert!(!text.contains("(GPS 1C) Tj") && !text.contains("NaN"));
    }

    #[test]
    fn an_empty_run_shows_dashes_and_no_orthometric_rows() {
        let text = String::from_utf8_lossy(&synthetic(false, true)).into_owned();
        assert!(text.contains("(-) Tj") && text.contains("(Exported files) Tj"));
        assert!(!text.contains("orthometric height") && !text.contains("Geoid undulation N"));
        assert!(!text.contains("NaN") && !text.contains("(Attitude) Tj"));
        assert!(!text.contains("(Valid) Tj") && text.contains("(No PPK epochs.) Tj"));
    }
}
