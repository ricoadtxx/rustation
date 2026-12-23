use std::collections::BTreeMap;
use std::fmt;
use std::io::BufRead;

use rustation_time::GpsTime;

use crate::error::GnssError;

/// Solution quality, the `Q` column of `.pos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quality {
    /// Q=1, ambiguities fixed.
    Fix,
    /// Q=2.
    Float,
    /// Q=3.
    Sbas,
    /// Q=4.
    Dgps,
    /// Q=5.
    Single,
    /// Q=6.
    Ppp,
}

impl Quality {
    fn from_q(q: u8) -> Option<Self> {
        Some(match q {
            1 => Self::Fix,
            2 => Self::Float,
            3 => Self::Sbas,
            4 => Self::Dgps,
            5 => Self::Single,
            6 => Self::Ppp,
            _ => return None,
        })
    }
}

/// One solution epoch of the rover. The position is sensitive: `Debug` does not show it.
#[derive(Clone, Copy, PartialEq)]
pub struct PosEpoch {
    /// Epoch, GPST.
    pub t: GpsTime,
    /// Latitude, radians (WGS84).
    pub lat_rad: f64,
    /// Longitude, radians.
    pub lon_rad: f64,
    /// Ellipsoidal height, metres.
    pub h_m: f64,
    /// Quality.
    pub q: Quality,
    /// Satellites used.
    pub ns: u8,
    /// Standard deviation north, east, up, metres.
    pub sd_m: [f64; 3],
    /// Signed covariance terms `sdne`, `sdeu`, `sdun` (RTKLIB: sign(cov) * sqrt(|cov|)), metres;
    /// zeros when the line has fewer than 13 columns.
    pub sd_cross_m: [f64; 3],
}

impl fmt::Debug for PosEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PosEpoch")
            .field("t", &self.t)
            .field("q", &self.q)
            .field("ns", &self.ns)
            .field("position", &"<redacted>")
            .finish()
    }
}

/// Counts over a solution.
#[derive(Debug, Clone, PartialEq)]
pub struct PosSummary {
    /// Number of epochs.
    pub epochs: usize,
    /// Epochs per quality.
    pub by_quality: BTreeMap<Quality, usize>,
    /// Share of fixed epochs, percent (0 when empty).
    pub fix_pct: f64,
    /// First epoch.
    pub t0: Option<GpsTime>,
    /// Last epoch.
    pub t1: Option<GpsTime>,
    /// Set by `rnx2rtkp` only: `false` when the previous status file could not be removed, so
    /// the one at `stat_path` may be stale and must not be read.
    pub status_fresh: bool,
}

/// Fields of a data line: week, tow, lat, lon, h, Q, ns, sdn, sde, sdu (sdne, sdeu, sdun follow and
/// are read when present; age and ratio are ignored).
const MIN_FIELDS: usize = 10;

/// Parse a `.pos` written with `out-solformat=llh`, `out-timesys=gpst`, `out-timeform=tow`.
/// Lines starting with `%` and blank lines are skipped. Errors name the line number only.
pub fn read_pos<R: BufRead>(r: R) -> Result<Vec<PosEpoch>, GnssError> {
    let mut out = Vec::new();
    // bytes, not `lines()`: RTKLIB writes the input paths into the header in the ANSI code page
    for (i, line) in r.split(b'\n').enumerate() {
        let n = i + 1;
        let bad = |reason| GnssError::Pos { line: n, reason };
        let line = line.map_err(|_| bad("unreadable line"))?;
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() || line.starts_with('%') {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < MIN_FIELDS {
            return Err(bad("too few fields"));
        }
        let num = |k: usize| f.get(k).and_then(|s| s.parse::<f64>().ok());
        let int = |k: usize| f.get(k).and_then(|s| s.parse::<i64>().ok());
        let (Some(week), Some(tow), Some(lat), Some(lon), Some(h)) =
            (int(0), num(1), num(2), num(3), num(4))
        else {
            return Err(bad("number not readable"));
        };
        let tow_ms = (tow * 1e3).round();
        if !(0.0..604_800_000.0).contains(&tow_ms) || !(0..10_000).contains(&week) {
            return Err(bad("time out of range"));
        }
        let q = int(5)
            .and_then(|q| u8::try_from(q).ok())
            .and_then(Quality::from_q)
            .ok_or_else(|| bad("unknown quality"))?;
        let ns = int(6)
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| bad("bad satellite count"))?;
        let (Some(sdn), Some(sde), Some(sdu)) = (num(7), num(8), num(9)) else {
            return Err(bad("number not readable"));
        };
        if !(lat.abs() <= 90.0 && lon.abs() <= 180.0 && h.is_finite()) {
            return Err(bad("position out of range"));
        }
        if ![sdn, sde, sdu].iter().all(|v| v.is_finite()) {
            return Err(bad("standard deviation not finite"));
        }
        let cross = |k: usize| num(k).filter(|v| v.is_finite()).unwrap_or(0.0);
        out.push(PosEpoch {
            t: GpsTime::from_week_tow_ms(week, tow_ms as u32),
            lat_rad: lat.to_radians(),
            lon_rad: lon.to_radians(),
            h_m: h,
            q,
            ns,
            sd_m: [sdn, sde, sdu],
            sd_cross_m: [cross(10), cross(11), cross(12)],
        });
    }
    Ok(out)
}

/// Count epochs per quality.
pub fn summarize(epochs: &[PosEpoch]) -> PosSummary {
    let mut by_quality = BTreeMap::new();
    for e in epochs {
        *by_quality.entry(e.q).or_insert(0) += 1;
    }
    let fixed = by_quality.get(&Quality::Fix).copied().unwrap_or(0);
    PosSummary {
        epochs: epochs.len(),
        fix_pct: if epochs.is_empty() {
            0.0
        } else {
            100.0 * fixed as f64 / epochs.len() as f64
        },
        by_quality,
        t0: epochs.iter().map(|e| e.t).min_by_key(|t| t.as_ns()),
        t1: epochs.iter().map(|e| e.t).max_by_key(|t| t.as_ns()),
        status_fresh: false,
    }
}

/// Count epochs with `t0 <= t <= t1` (inclusive) per quality.
pub fn summarize_window(epochs: &[PosEpoch], t0: GpsTime, t1: GpsTime) -> PosSummary {
    let inside: Vec<PosEpoch> = epochs
        .iter()
        .filter(|e| e.t >= t0 && e.t <= t1)
        .copied()
        .collect();
    summarize(&inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    // synthetic positions, not a real flight
    const POS: &str = "% program   : RTKLIB ver.EX 2.5.1\n%  GPST   latitude(deg) ...\n\
2449 527846.400  -1.000000000   2.000000000    10.0000   1   12   0.0050   0.0060   0.0100   0.0001   0.0001   0.0001   0.40   99.9\n\
2449 527846.800  -1.000000010   2.000000010    10.1000   2   12   0.5000   0.6000   1.0000   0.0001   0.0001   0.0001   0.40    2.1\n\
\n\
2449 527847.200  -1.000000020   2.000000020    10.2000   5    5   5.0000   6.0000  10.0000   0.0001   0.0001   0.0001   0.40    0.0\n";

    #[test]
    fn reads_and_summarizes() {
        let e = read_pos(POS.as_bytes()).unwrap();
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].q, Quality::Fix);
        assert_eq!(e[2].q, Quality::Single);
        assert_eq!(e[1].ns, 12);
        assert_eq!(e[1].t.as_ns() - e[0].t.as_ns(), 400_000_000);
        assert_eq!(e[0].t.week_sow().0, 2449);
        assert!((e[0].lat_rad - (-1.0_f64).to_radians()).abs() < 1e-15);
        assert!((e[0].sd_m[2] - 0.01).abs() < 1e-12);
        assert!((e[0].sd_cross_m[1] - 0.0001).abs() < 1e-12);
        let s = summarize(&e);
        assert_eq!(s.epochs, 3);
        assert_eq!(s.by_quality[&Quality::Float], 1);
        assert!((s.fix_pct - 100.0 / 3.0).abs() < 1e-9);
        assert_eq!(s.t0, Some(e[0].t));
        assert_eq!(s.t1, Some(e[2].t));
    }

    #[test]
    fn header_paths_need_not_be_utf8() {
        let mut bytes = b"% inp file  : C:\\uji \xe9\\rover.obs\r\n".to_vec();
        bytes.extend(POS.as_bytes());
        assert_eq!(read_pos(&bytes[..]).unwrap().len(), 3);
        bytes.extend(b"2449 1.0\xe9 -1 2 10 1 12 1 1 1\n");
        assert!(matches!(
            read_pos(&bytes[..]),
            Err(GnssError::Pos { line: 8, .. })
        ));
    }

    #[test]
    fn window_is_inclusive() {
        let e = read_pos(POS.as_bytes()).unwrap();
        let s = summarize_window(&e, e[0].t, e[1].t);
        assert_eq!((s.epochs, s.t0, s.t1), (2, Some(e[0].t), Some(e[1].t)));
        assert!((s.fix_pct - 50.0).abs() < 1e-9);
        assert_eq!(summarize_window(&e, e[1].t, e[1].t).epochs, 1);
        assert_eq!(summarize_window(&e, e[2].t, e[0].t).epochs, 0);
    }

    #[test]
    fn malformed_line_reports_number_only() {
        let text = format!("{POS}2449 notanumber -1 2 10 1 12 1 1 1\n");
        match read_pos(text.as_bytes()) {
            Err(GnssError::Pos { line, .. }) => assert_eq!(line, 7),
            other => panic!("unexpected {other:?}"),
        }
        let unknown_q = "2449 1.000 -1 2 10 9 12 1 1 1\n";
        assert!(matches!(
            read_pos(unknown_q.as_bytes()),
            Err(GnssError::Pos { line: 1, .. })
        ));
        assert!(read_pos("2449 1.0 -1 2\n".as_bytes()).is_err());
    }

    #[test]
    fn empty_summary_and_redacted_debug() {
        let s = summarize(&[]);
        assert_eq!((s.epochs, s.t0, s.t1), (0, None, None));
        assert!(s.fix_pct.abs() < f64::EPSILON);
        let e = read_pos(POS.as_bytes()).unwrap();
        let d = format!("{:?}", e[0]);
        assert!(!d.contains("10.0000") && !d.contains("-1.000"));
    }
}
