//! The per satellite quality pages of the `sbet` report: satellite counts, rover and base
//! observations, elevation, azimuth and DOP. Nothing here is positional, and a file that cannot be
//! read only leaves its part out: the report must never cost the SBET.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use rustation_gnss::{
    Observations, PosEpoch, Quality, SatStatus, dop, read_obs, read_status, stat_path,
};
use rustation_time::GpsTime;

use crate::pdf::{Chart, Curve, DASHED, DOTTED, Dash, Pdf, Rgb, SOLID};
use crate::sbet_report::{BLUE, CHART_H, DARK, GREEN, Graphs, ORANGE, PURPLE, RED, nearest, trace};

/// Constellations of the graphs, in their order (others, such as SBAS, are left out).
const SYSTEMS: [(u8, &str); 5] = [
    (b'G', "GPS"),
    (b'R', "GLONASS"),
    (b'E', "Galileo"),
    (b'C', "BeiDou"),
    (b'J', "QZSS"),
];
/// Satellite colours; further satellites repeat them with the next of [`DASHES`].
const PALETTE: [Rgb; 12] = [
    [0.05, 0.27, 0.55],
    [0.93, 0.56, 0.08],
    [0.18, 0.64, 0.38],
    [0.76, 0.16, 0.16],
    [0.45, 0.25, 0.60],
    [0.55, 0.34, 0.20],
    [0.90, 0.35, 0.65],
    [0.45, 0.47, 0.49],
    [0.60, 0.60, 0.05],
    [0.05, 0.65, 0.75],
    [0.12, 0.12, 0.12],
    [0.40, 0.55, 0.95],
];
const DASHES: [Dash; 3] = [SOLID, DASHED, DOTTED];

/// Colour and dash of the `k`th satellite of a graph, distinct for 36.
fn style(k: usize) -> (Rgb, Dash) {
    let dash = DASHES[(k / PALETTE.len()) % DASHES.len()];
    (PALETTE[k % PALETTE.len()], dash)
}

/// Height of a satellite graph with its legend: three fit a page.
const SAT_H: f64 = 215.0;
/// Buckets of a satellite line: fewer than the other graphs, they are many. The signal strength
/// is noisy and gets more.
const SMOOTH_BUCKETS: f64 = 80.0;
const NOISY_BUCKETS: f64 = 150.0;
/// `.pos` rounds its epochs to 0.1 s.
const POS_MATCH_NS: i64 = 100_000_000;
const NS_PER_S: f64 = 1e9;

/// What the run's files tell about the satellites, inside the trajectory span.
#[derive(Default)]
pub struct SatData {
    pub status: Option<Vec<SatStatus>>,
    pub rover: Option<Observations>,
    pub base: Option<Observations>,
}

impl SatData {
    /// `pos` is the solution RTKLIB wrote (its status file lies beside it, read only if
    /// `status_fresh`: not left over from an earlier run), `obs` the rover and base observation
    /// files. A part that cannot be read or is empty is `None`.
    pub fn read(
        pos: &Path,
        status_fresh: bool,
        obs: &[impl AsRef<Path>; 2],
        span: Option<(GpsTime, GpsTime)>,
    ) -> Self {
        let Some((from, to)) = span else {
            return Self::default();
        };
        let status = status_fresh
            .then(|| File::open(stat_path(pos)).ok())
            .flatten()
            .and_then(|f| read_status(BufReader::new(f)).ok())
            .map(|mut s| {
                s.retain(|s| (from..=to).contains(&s.t));
                s
            })
            .filter(|s| !s.is_empty());
        let [rover, base] = obs.each_ref().map(|p| {
            read_obs(p.as_ref(), from, to)
                .ok()
                .filter(|o| o.epochs().next().is_some())
        });
        Self {
            status,
            rover,
            base,
        }
    }
}

fn system_index(letter: u8) -> Option<usize> {
    SYSTEMS.iter().position(|s| s.0 == letter)
}

/// Satellites with at least one signal, per constellation and epoch.
fn tracked(obs: &Observations) -> Vec<(GpsTime, [usize; 5])> {
    obs.epochs()
        .map(|(t, signals)| {
            let mut n = [0; 5];
            // grouped by satellite, as in the file
            for s in signals.chunk_by(|a, b| a.sat == b.sat) {
                if let Some(i) = s.first().and_then(|s| system_index(s.sat.system)) {
                    n[i] += 1;
                }
            }
            (t, n)
        })
        .collect()
}

/// Satellites used and fixed, per constellation and status epoch. A pass of a combined solution
/// can be fix where the result is not, so fixed counts only where the `.pos` quality is fix.
fn counts(status: &[SatStatus], epochs: &[PosEpoch]) -> Vec<(GpsTime, [[usize; 2]; 5])> {
    status
        .chunk_by(|a, b| a.t == b.t)
        .filter_map(|epoch| {
            let t = epoch.first()?.t;
            let fix = nearest(epochs, |e| e.t, t).is_some_and(|e| {
                e.q == Quality::Fix && (e.t.as_ns() - t.as_ns()).abs() <= POS_MATCH_NS
            });
            let mut n = [[0; 2]; 5];
            for sat in epoch.chunk_by(|a, b| a.sat == b.sat) {
                let Some(i) = sat.first().and_then(|s| system_index(s.sat.system)) else {
                    continue;
                };
                n[i][0] += usize::from(sat.iter().any(|s| s.used));
                n[i][1] += usize::from(fix && sat.iter().any(|s| s.used && s.fixed));
            }
            Some((t, n))
        })
        .collect()
}

/// The satellite count graphs; `false` when there is no status file (the caller then draws the
/// count of the `.pos` file).
pub fn satellite_counts(g: &mut Graphs<'_>, data: &SatData, epochs: &[PosEpoch]) -> bool {
    let Some(status) = data.status.as_deref() else {
        g.pdf.paragraph(
            "Satellite status file not read: the counts per constellation, elevation, azimuth and DOP are left out.",
        );
        return false;
    };
    let tracked = data.rover.as_ref().map(tracked).unwrap_or_default();
    let used = counts(status, epochs);
    g.pdf.ensure(CHART_H + 70.0);
    g.pdf.paragraph(
        "Tracked: satellites with a signal in the rover observations. Used: valid in the PPK solution on any frequency. Fixed: used with a fixed ambiguity in a pass that solved the epoch as fix, counted only at PPK fix epochs. RTKLIB records a satellite only if it passes the L1 check of the single point solution: one used on L2 only (weak L1 under the SNR mask) is missing, so used and fixed can be low. GPS, GLONASS, Galileo, BeiDou and QZSS only; a constellation that PPK does not process is tracked but never used.",
    );
    if data.rover.is_none() {
        g.pdf
            .paragraph("Rover observation file not read: no tracked counts.");
    }
    let all = std::iter::once((None, "Number of satellites".to_string()));
    let each = SYSTEMS
        .iter()
        .enumerate()
        .filter(|&(i, _)| {
            tracked.iter().any(|e| e.1[i] > 0)
                || status.iter().any(|s| s.sat.system == SYSTEMS[i].0)
        })
        .map(|(i, s)| (Some(i), format!("Number of satellites, {}", s.1)));
    for (system, title) in all.chain(each) {
        let pick = |n: &dyn Fn(usize) -> usize| -> f64 {
            system.map_or_else(|| (0..SYSTEMS.len()).map(n).sum(), n) as f64
        };
        let series = |k: usize| used.iter().map(|(t, n)| (*t, pick(&|i| n[i][k]))).collect();
        g.over_time(
            &title,
            "satellites",
            vec![
                (
                    "tracked",
                    BLUE,
                    tracked.iter().map(|(t, n)| (*t, pick(&|i| n[i]))).collect(),
                ),
                ("used", GREEN, series(0)),
                ("fixed", ORANGE, series(1)),
            ],
            None,
            false,
        );
    }
    true
}

/// Points of each satellite (number within one constellation) of one graph.
type Series = BTreeMap<u8, Vec<(f64, f64)>>;

fn seconds(t: GpsTime, start: GpsTime) -> f64 {
    (t.as_ns() - start.as_ns()) as f64 / NS_PER_S
}

fn satellite_chart(
    pdf: &mut Pdf,
    title: &str,
    y_label: &str,
    letter: u8,
    series: &Series,
    jump: Option<f64>,
    buckets: f64,
) {
    let names: Vec<String> = series
        .keys()
        .map(|prn| format!("{}{prn:02}", char::from(letter)))
        .collect();
    let curves = series
        .values()
        .zip(&names)
        .enumerate()
        .map(|(k, (points, name))| Curve {
            name,
            color: style(k).0,
            dash: style(k).1,
            segments: trace(points, jump, buckets),
        })
        .collect();
    pdf.chart(&Chart {
        title,
        y_label,
        curves,
        height: SAT_H,
        legend_below: true,
    });
}

/// Sub title, axis label, scale of the axis and buckets of the four observation kinds.
const KINDS: [(&str, &str, f64, f64); 4] = [
    (
        "Pseudorange (m)",
        "pseudorange (10^6 m)",
        1e-6,
        SMOOTH_BUCKETS,
    ),
    (
        "Carrier phase (cycles)",
        "phase (10^6 cycles)",
        1e-6,
        SMOOTH_BUCKETS,
    ),
    (
        "Carrier to noise (dB-Hz)",
        "C/N0 (dB-Hz)",
        1.0,
        NOISY_BUCKETS,
    ),
    ("Doppler (Hz)", "Doppler (Hz)", 1.0, SMOOTH_BUCKETS),
];

/// One graph per observation kind, constellation and signal code.
fn observations(pdf: &mut Pdf, obs: &Observations, start: GpsTime) {
    let mut graphs: BTreeMap<(usize, &str), [Series; 4]> = BTreeMap::new();
    for (t, signals) in obs.epochs() {
        let x = seconds(t, start);
        for s in signals {
            let Some(system) = system_index(s.sat.system) else {
                continue;
            };
            let graph = graphs.entry((system, s.code())).or_default();
            for (series, v) in graph
                .iter_mut()
                .zip([s.c_m(), s.l_cycles(), s.s_dbhz(), s.d_hz()])
            {
                if let Some(v) = v {
                    series.entry(s.sat.prn).or_default().push((x, v));
                }
            }
        }
    }
    for (k, &(title, y_label, scale, buckets)) in KINDS.iter().enumerate() {
        pdf.subtitle(title, SAT_H, false);
        let mut any = false;
        for (&(system, code), graph) in &mut graphs {
            let series = &mut graph[k];
            if series.is_empty() {
                continue;
            }
            any = true;
            for p in series.values_mut().flatten() {
                p.1 *= scale;
            }
            let (letter, name) = SYSTEMS[system];
            let title = format!("{name} {code}");
            satellite_chart(pdf, &title, y_label, letter, series, None, buckets);
        }
        if !any {
            pdf.paragraph("No data.");
        }
    }
}

/// Elevation or azimuth (degrees) from the status file, one graph per constellation.
fn angles(
    pdf: &mut Pdf,
    title: &str,
    y_label: &str,
    status: &[SatStatus],
    start: GpsTime,
    jump: Option<f64>,
    angle: impl Fn(&SatStatus) -> f64,
) {
    let mut graphs: [Series; 5] = Default::default();
    // one entry per satellite and epoch: the frequencies share the direction
    for sat in status.chunk_by(|a, b| a.t == b.t && a.sat == b.sat) {
        let Some(s) = sat.first() else { continue };
        if let Some(i) = system_index(s.sat.system) {
            let point = (seconds(s.t, start), angle(s));
            graphs[i].entry(s.sat.prn).or_default().push(point);
        }
    }
    pdf.subtitle(title, SAT_H, false);
    for ((letter, name), series) in SYSTEMS.iter().zip(&graphs) {
        if !series.is_empty() {
            satellite_chart(pdf, name, y_label, *letter, series, jump, SMOOTH_BUCKETS);
        }
    }
}

/// GDOP, PDOP, HDOP, VDOP, TDOP of each status epoch from the used satellites; NaN without a
/// solution.
fn dop_series(status: &[SatStatus]) -> Vec<(GpsTime, [f64; 5])> {
    status
        .chunk_by(|a, b| a.t == b.t)
        .filter_map(|epoch| {
            let azel: Vec<(f64, f64)> = epoch
                .chunk_by(|a, b| a.sat == b.sat)
                .filter(|sat| sat.iter().any(|s| s.used))
                .filter_map(|sat| sat.first().map(|s| (s.az_rad, s.el_rad)))
                .collect();
            let v = dop(&azel).map_or([f64::NAN; 5], |d| [d.gdop, d.pdop, d.hdop, d.vdop, d.tdop]);
            Some((epoch.first()?.t, v))
        })
        .collect()
}

/// The sections "Rover GNSS quality" and "Base GNSS quality".
pub fn gnss_quality(g: &mut Graphs<'_>, data: &SatData) {
    let start = g.start;
    g.pdf.section(
        "Rover GNSS quality",
        "Observations of the rover per satellite, and the satellite geometry of the PPK solution.",
        true,
        SAT_H + 22.0,
    );
    match &data.rover {
        Some(obs) => observations(g.pdf, obs, start),
        None => g
            .pdf
            .paragraph("No data: the rover observation file was not read."),
    }
    if let Some(status) = data.status.as_deref() {
        angles(
            g.pdf,
            "Elevation (°)",
            "elevation (°)",
            status,
            start,
            None,
            |s| s.el_rad.to_degrees(),
        );
        angles(
            g.pdf,
            "Azimuth (°)",
            "azimuth (°)",
            status,
            start,
            Some(180.0),
            |s| s.az_rad.to_degrees().rem_euclid(360.0),
        );
        g.pdf
            .subtitle("Dilution of precision", CHART_H + 50.0, false);
        g.pdf.paragraph(
            "From the satellites used on any frequency, assuming one receiver clock for all constellations. Satellites without a status record (those failing the L1 check) are left out, so DOP can be high, and the elevation and azimuth graphs can have gaps.",
        );
        let dops = dop_series(status);
        let curves = [
            ("GDOP", DARK),
            ("PDOP", BLUE),
            ("HDOP", GREEN),
            ("VDOP", RED),
            ("TDOP", PURPLE),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (name, color))| (name, color, dops.iter().map(|(t, v)| (*t, v[i])).collect()))
        .collect();
        g.over_time("DOP per epoch", "DOP", curves, None, false);
    } else {
        g.pdf
            .paragraph("Elevation, azimuth and DOP are left out: no satellite status file.");
    }

    g.pdf.section(
        "Base GNSS quality",
        "Observations of the base station per satellite, inside the time of the trajectory.",
        true,
        SAT_H + 22.0,
    );
    match &data.base {
        Some(obs) => observations(g.pdf, obs, start),
        None => g
            .pdf
            .paragraph("No data: the base observation file was not read (RINEX 3 is needed)."),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use rustation_gnss::SatId;

    use super::*;

    fn sat(t: GpsTime, system: u8, prn: u8, freq: u8, used: bool, fixed: bool) -> SatStatus {
        SatStatus {
            t,
            sat: SatId { system, prn },
            freq,
            az_rad: 0.0,
            el_rad: 0.5,
            used,
            fixed,
        }
    }

    fn pos(t: GpsTime, q: Quality) -> PosEpoch {
        PosEpoch {
            t,
            lat_rad: 0.0,
            lon_rad: 0.0,
            h_m: 0.0,
            q,
            ns: 0,
            sd_m: [0.0; 3],
            sd_cross_m: [0.0; 3],
        }
    }

    const MS: i64 = 1_000_000;

    #[test]
    fn used_and_fixed_count_satellites_and_fixed_only_at_fix_epochs() {
        let t = |ms: i64| GpsTime::from_ns(1_000_000 * MS + ms * MS);
        let mut status = Vec::new();
        for ms in [0, 1000, 2000] {
            status.extend([
                // two frequencies of one satellite count once
                sat(t(ms), b'E', 3, 1, true, false),
                sat(t(ms), b'G', 1, 1, true, true),
                sat(t(ms), b'G', 1, 2, true, true),
                // fixed flag on a frequency that is not used does not count
                sat(t(ms), b'G', 2, 1, true, false),
                sat(t(ms), b'G', 2, 2, false, true),
                sat(t(ms), b'G', 5, 1, false, false),
                sat(t(ms), b'S', 20, 1, true, true),
            ]);
        }
        let epochs = [pos(t(40), Quality::Fix), pos(t(1000), Quality::Float)];
        let got = counts(&status, &epochs);
        let gps: Vec<[usize; 2]> = got.iter().map(|e| e.1[0]).collect();
        // 2000 ms has no .pos epoch within 0.1 s
        assert_eq!(gps, [[2, 1], [2, 0], [2, 0]]);
        assert!(got.iter().all(|e| e.1[2] == [1, 0] && e.1[1] == [0, 0]));
    }

    #[test]
    fn dop_series_uses_each_used_satellite_once() {
        let t = GpsTime::from_ns(5 * MS);
        let at = |prn, freq, used, az: f64, el: f64| SatStatus {
            az_rad: az.to_radians(),
            el_rad: el.to_radians(),
            ..sat(t, b'G', prn, freq, used, false)
        };
        let sky = [(0.0, 90.0), (0.0, 20.0), (120.0, 20.0), (240.0, 20.0)];
        let mut status: Vec<SatStatus> = Vec::new();
        for (prn, &(az, el)) in (1..).zip(&sky) {
            status.extend([at(prn, 1, false, az, el), at(prn, 2, true, az, el)]);
        }
        status.push(at(9, 1, false, 60.0, 45.0));
        let want = dop(&sky.map(|(a, e)| (a.to_radians(), e.to_radians()))).expect("dop");
        let got = dop_series(&status);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].1,
            [want.gdop, want.pdop, want.hdop, want.vdop, want.tdop]
        );
        // three used satellites: no value
        assert!(dop_series(&status[2..])[0].1.iter().all(|v| v.is_nan()));
    }

    /// Made-up satellites over `t0 .. t0 + 1800 s`: 8 GPS, 6 GLONASS and 7 Galileo with two
    /// signals each, some rising or setting, with one gap. The observations go through a RINEX
    /// file, as in a run.
    pub(crate) fn synthetic(t0: GpsTime) -> SatData {
        use std::fmt::Write as _;
        const SATS: [(u8, u8, [&str; 2]); 3] = [
            (b'G', 8, ["1C", "2X"]),
            (b'R', 6, ["1C", "2C"]),
            (b'E', 7, ["1X", "7X"]),
        ];
        let header = |body: &str, label: &str| format!("{body:<60}{label}\n");
        let mut text = header(
            "     3.04           OBSERVATION DATA    M",
            "RINEX VERSION / TYPE",
        );
        for (system, _, codes) in SATS {
            let types: Vec<String> = codes
                .iter()
                .flat_map(|c| ["C", "L", "D", "S"].map(|k| format!("{k}{c}")))
                .collect();
            let line = format!("{}    8 {}", char::from(system), types.join(" "));
            text += &header(&line, "SYS / # / OBS TYPES");
        }
        text += &header("", "END OF HEADER");
        let mut status = Vec::new();
        for second in 0..1800u32 {
            if (700..730).contains(&second) {
                continue;
            }
            let s = f64::from(second);
            // t0 is 2026-03-01 00:00:00 UTC, the file holds GPST (18 s ahead)
            let at = second + 18;
            let _ = writeln!(
                text,
                "> 2026 03 01 00 {:02} {:10.7}  0 21",
                at / 60,
                f64::from(at % 60)
            );
            let t = GpsTime::from_ns(t0.as_ns() + i64::from(second) * 1_000 * MS);
            for (system, n, _) in SATS {
                for prn in 1..=n {
                    let p = f64::from(prn) + f64::from(system % 7);
                    // the first sets, the second rises
                    let visible = match prn {
                        1 => second < 1200,
                        2 => second > 500,
                        _ => true,
                    };
                    if !visible {
                        continue;
                    }
                    let phase = s / 1800.0 + p;
                    let el = (45.0 + 35.0 * (phase * 1.3).sin()).clamp(8.0, 88.0);
                    let az = (p * 47.0 + s / 20.0).rem_euclid(360.0);
                    let range = 2.0e7 + 2.0e6 * (p + s / 1500.0).sin();
                    let doppler = -2000.0 * (p + s / 1500.0).cos();
                    let noise = f64::from((second * 7919 + u32::from(prn) * 131) % 100) / 50.0;
                    let _ = write!(text, "{}{prn:02}", char::from(system));
                    for f in 0..2u8 {
                        let cn0 = 30.0 + el / 5.0 - 3.0 * f64::from(f) + noise;
                        for v in [
                            range + 5.0 * f64::from(f),
                            range / 0.19 + p * 1e6,
                            doppler * (1.0 - 0.2 * f64::from(f)),
                            cn0,
                        ] {
                            let _ = write!(text, "{v:14.3}  ");
                        }
                        status.push(SatStatus {
                            t,
                            sat: SatId { system, prn },
                            freq: f + 1,
                            az_rad: az.to_radians(),
                            el_rad: el.to_radians(),
                            used: el > 15.0,
                            fixed: el > 30.0,
                        });
                    }
                    text.push('\n');
                }
            }
        }
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rustation-satellites-{}-{n}.obs",
            std::process::id()
        ));
        std::fs::write(&path, text).expect("write RINEX");
        let obs = read_obs(&path, t0, GpsTime::from_ns(t0.as_ns() + 1_800_000 * MS)).expect("obs");
        std::fs::remove_file(&path).expect("remove RINEX");
        assert!(obs.epochs().count() == 1770);
        status.sort_by_key(|s| (s.t.as_ns(), s.sat, s.freq));
        SatData {
            status: Some(status),
            rover: Some(obs.clone()),
            base: Some(obs),
        }
    }

    #[test]
    fn a_stale_status_file_is_not_read() {
        let pos = std::env::temp_dir().join(format!("rustation-stale-{}.pos", std::process::id()));
        let stat = stat_path(&pos);
        let line = "$SAT,2449,1.000,G05,1,1.0,45.0,0.1,0.001,1,40,1\n";
        std::fs::write(&stat, line).expect("write status");
        let t = GpsTime::from_week_tow_ms(2449, 1000);
        let nowhere = [pos.with_extension("rover"), pos.with_extension("base")];
        let read = |fresh| SatData::read(&pos, fresh, &nowhere, Some((t, t))).status;
        assert!(read(true).is_some() && read(false).is_none());
        std::fs::remove_file(&stat).expect("remove status");
    }

    #[test]
    fn thirty_six_satellites_look_different() {
        let styles: Vec<(Rgb, Dash)> = (0..36).map(style).collect();
        for (k, s) in styles.iter().enumerate() {
            assert!(!styles[..k].contains(s), "satellite {k}");
        }
        let mut pdf = Pdf::new("t");
        let series: Series = (1..=36)
            .map(|prn| (prn, vec![(0.0, 1.0), (1.0, 2.0)]))
            .collect();
        satellite_chart(&mut pdf, "c", "y", b'G', &series, None, SMOOTH_BUCKETS);
        let text = String::from_utf8_lossy(&pdf.finish()).into_owned();
        // twelve legend swatches and twelve lines
        assert_eq!(text.matches(DOTTED).count(), 24);
    }

    #[test]
    fn unreadable_files_leave_the_data_empty() {
        let nowhere = std::env::temp_dir().join("rustation-no-such-folder");
        let span = Some((GpsTime::from_ns(0), GpsTime::from_ns(1)));
        let d = SatData::read(
            &nowhere.join("solution.pos"),
            true,
            &[nowhere.join("rover.obs"), nowhere.join("base.obs")],
            span,
        );
        assert!(d.status.is_none() && d.rover.is_none() && d.base.is_none());
    }
}
