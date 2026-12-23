//! Minimal RINEX 3 observation reader: epoch span, SNR presence and L1 SNR below a mask.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use rustation_time::{GpsTime, UtcDateTime};

use crate::error::GnssError;

/// First and last epoch (GPST) of an observation file, and the epoch count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObsSpan {
    /// First epoch.
    pub first: GpsTime,
    /// Last epoch.
    pub last: GpsTime,
    /// Number of epoch lines (`>`).
    pub epochs: usize,
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// `> 2026 12 19 02 37 26.3930000  0 47` read as GPST (convbin writes the GPS time system).
pub(crate) fn parse_epoch(line: &[u8]) -> Option<GpsTime> {
    let text = std::str::from_utf8(line.get(1..)?).ok()?;
    let mut it = text.split_whitespace();
    let year = it.next()?.parse().ok()?;
    let month = it.next()?.parse().ok()?;
    let day = it.next()?.parse().ok()?;
    let hour = it.next()?.parse().ok()?;
    let minute = it.next()?.parse().ok()?;
    let sec: f64 = it.next()?.parse().ok()?;
    if !(0.0..61.0).contains(&sec) {
        return None;
    }
    let total_ns = (sec * 1e9).round() as i64;
    let utc = UtcDateTime {
        year,
        month,
        day,
        hour,
        minute,
        second: u8::try_from(total_ns / 1_000_000_000).ok()?,
        nanosecond: u32::try_from(total_ns % 1_000_000_000).ok()?,
    };
    GpsTime::from_utc(&utc, 0).ok()
}

/// `2026/12/19 02:38:51` as GPST, as `rnx2rtkp` prints it while it solves.
pub(crate) fn parse_stamp(text: &[u8]) -> Option<GpsTime> {
    let text = std::str::from_utf8(text).ok()?;
    parse_epoch(format!(">{}", text.replace(['/', ':'], " ")).as_bytes())
}

pub(crate) fn io_err(path: &Path) -> impl Fn(std::io::Error) -> GnssError + '_ {
    move |source| GnssError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Epoch span of a RINEX 3 observation file (single streaming pass).
pub fn obs_span(path: &Path) -> Result<ObsSpan, GnssError> {
    let bad = |reason| GnssError::Rinex {
        path: path.to_path_buf(),
        reason,
    };
    let mut r = BufReader::new(File::open(path).map_err(io_err(path))?);
    let mut line = Vec::new();
    let mut in_header = true;
    let mut first = None;
    let mut last = None;
    let mut epochs = 0usize;
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line).map_err(io_err(path))? == 0 {
            break;
        }
        if in_header {
            in_header = !contains(&line, b"END OF HEADER");
        } else if line.first() == Some(&b'>') {
            // Epoch flag (column 32): 2-5 are event/header records, not observations, and may
            // carry no date; their special records follow and do not start with '>'.
            if matches!(line.get(31), Some(b'2'..=b'5')) {
                continue;
            }
            let t = parse_epoch(&line).ok_or_else(|| bad("epoch line not readable"))?;
            first.get_or_insert(t);
            last = Some(t);
            epochs += 1;
        }
    }
    if in_header {
        return Err(bad("no END OF HEADER"));
    }
    match (first, last) {
        (Some(first), Some(last)) => Ok(ObsSpan {
            first,
            last,
            epochs,
        }),
        _ => Err(bad("no epochs")),
    }
}

/// Whether the header lists an SNR observation type (`S1C`, `S2X`, or RINEX 2 `S1`).
pub fn has_snr(path: &Path) -> Result<bool, GnssError> {
    let mut r = BufReader::new(File::open(path).map_err(io_err(path))?);
    let mut line = Vec::new();
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line).map_err(io_err(path))? == 0 {
            return Err(GnssError::Rinex {
                path: path.to_path_buf(),
                reason: "no END OF HEADER",
            });
        }
        if contains(&line, b"END OF HEADER") {
            return Ok(false);
        }
        if contains(&line, b"OBS TYPES") || contains(&line, b"TYPES OF OBSERV") {
            let body = String::from_utf8_lossy(line.get(..60).unwrap_or(&line));
            let snr = body.split_whitespace().any(|t| {
                let b = t.as_bytes();
                matches!(b.len(), 2 | 3)
                    && b.first() == Some(&b'S')
                    && b.get(1).is_some_and(u8::is_ascii_digit)
            });
            if snr {
                return Ok(true);
            }
        }
    }
}

/// Satellite observations of a RINEX 3 file with an L1 SNR, one per satellite and epoch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SnrCount {
    /// Those with an SNR below the mask.
    pub below: usize,
    /// All of them.
    pub total: usize,
}

/// Counts the GPS, GLONASS and Galileo observations (the systems of `PpkConfig`) whose L1 SNR is
/// below `mask_dbhz`: the first `S1x` type of each system. A blank or zero SNR is not counted.
pub fn l1_snr_below(path: &Path, mask_dbhz: f64) -> Result<SnrCount, GnssError> {
    let mut r = BufReader::new(File::open(path).map_err(io_err(path))?);
    let mut line = Vec::new();
    let mut in_header = true;
    // (system, types seen, index of its S1x)
    let mut systems: Vec<(u8, usize, Option<usize>)> = Vec::new();
    let mut n = SnrCount::default();
    // epoch flag 2-6: event, header or cycle slip records follow, not observations
    let mut event = false;
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line).map_err(io_err(path))? == 0 {
            break;
        }
        if in_header {
            in_header = !contains(&line, b"END OF HEADER");
            if contains(&line, b"SYS / # / OBS TYPES") {
                // a blank system continues the one of the line before
                if let Some(&s) = line.first().filter(|&&s| s != b' ') {
                    systems.push((s, 0, None));
                }
                let types = String::from_utf8_lossy(line.get(6..60).unwrap_or_default());
                if let Some((_, seen, s1)) = systems.last_mut() {
                    for t in types.split_whitespace() {
                        if s1.is_none() && t.starts_with("S1") {
                            *s1 = Some(*seen);
                        }
                        *seen += 1;
                    }
                }
            }
            continue;
        }
        if line.first() == Some(&b'>') {
            event = matches!(line.get(31), Some(b'2'..=b'6'));
        }
        let Some(&s) = line.first().filter(|s| !event && b"GRE".contains(s)) else {
            continue;
        };
        let snr = systems
            .iter()
            .find(|(system, ..)| *system == s)
            .and_then(|&(_, _, s1)| s1)
            // satellite A3, then F14.3 and two flags per observation; the line may end early
            .and_then(|i| line.get(3 + 16 * i..))
            .and_then(|f| std::str::from_utf8(f.get(..14).unwrap_or(f)).ok())
            .and_then(|f| f.trim().parse::<f64>().ok())
            .filter(|&v| v > 0.0);
        if let Some(v) = snr {
            n.total += 1;
            n.below += usize::from(v < mask_dbhz);
        }
    }
    if in_header {
        return Err(GnssError::Rinex {
            path: path.to_path_buf(),
            reason: "no END OF HEADER",
        });
    }
    Ok(n)
}

/// `ANTENNA: DELTA H/E/N` of the header as `[east, north, height]` metres (the ENU order of
/// `PpkConfig::base_antenna_enu_m`); `None` when the line is absent. The file lists H, E, N.
pub fn antenna_delta(path: &Path) -> Result<Option<[f64; 3]>, GnssError> {
    let bad = |reason| GnssError::Rinex {
        path: path.to_path_buf(),
        reason,
    };
    let mut r = BufReader::new(File::open(path).map_err(io_err(path))?);
    let mut line = Vec::new();
    let mut found = None;
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line).map_err(io_err(path))? == 0 {
            return Err(bad("no END OF HEADER"));
        }
        if contains(&line, b"END OF HEADER") {
            return Ok(found);
        }
        if contains(&line, b"ANTENNA: DELTA H/E/N") {
            // three F14.4 fields at columns 0-14, 14-28, 28-42
            let field = |a: usize, b: usize| {
                line.get(a..b)
                    .and_then(|f| std::str::from_utf8(f).ok())
                    .and_then(|f| f.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| bad("ANTENNA: DELTA H/E/N not readable"))
            };
            found = Some([field(14, 28)?, field(28, 42)?, field(0, 14)?]);
        }
    }
}

/// The RINEX observation files directly in `dir`: extension `.yyo` (two-digit year, e.g. `.26o`)
/// or `.obs`, in any case. The pipeline takes the base file from here only when there is exactly
/// one.
pub fn find_base_obs(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let b = ext.as_bytes();
        let rinex = ext == "obs"
            || (b.len() == 3
                && b.iter().take(2).all(u8::is_ascii_digit)
                && b.get(2) == Some(&b'o'));
        if rinex && path.is_file() {
            found.push(path);
        }
    }
    Ok(found)
}

/// What the header says about the station. No `Debug`: it holds a position.
#[derive(Clone, PartialEq)]
pub struct ObsHeader {
    /// [`antenna_delta`].
    pub antenna_enu_m: Option<[f64; 3]>,
    /// `MARKER NAME`, when present and not blank.
    pub marker: Option<String>,
    /// `APPROX POSITION XYZ`, ECEF metres; `None` when absent, unreadable or zero.
    pub approx_ecef_m: Option<[f64; 3]>,
}

/// Reads the header lines up to `END OF HEADER` (RINEX 2 and 3).
pub fn obs_header(path: &Path) -> Result<ObsHeader, GnssError> {
    let mut header = ObsHeader {
        antenna_enu_m: antenna_delta(path)?,
        marker: None,
        approx_ecef_m: None,
    };
    let mut r = BufReader::new(File::open(path).map_err(io_err(path))?);
    let mut line = Vec::new();
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line).map_err(io_err(path))? == 0
            || contains(&line, b"END OF HEADER")
        {
            return Ok(header);
        }
        let label = line.get(60..).unwrap_or_default();
        if label.starts_with(b"MARKER NAME") {
            let name = String::from_utf8_lossy(line.get(..60).unwrap_or_default());
            header.marker = Some(name.trim().to_owned()).filter(|n| !n.is_empty());
        } else if label.starts_with(b"APPROX POSITION XYZ") {
            // three F14.4 fields
            let field = |a: usize| {
                line.get(a..a + 14)
                    .and_then(|f| std::str::from_utf8(f).ok())
                    .and_then(|f| f.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
            };
            header.approx_ecef_m = match (field(0), field(14), field(28)) {
                (Some(x), Some(y), Some(z)) if x != 0.0 || y != 0.0 || z != 0.0 => Some([x, y, z]),
                _ => None,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(name: &str, text: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("rustation-gnss-{name}-{}", std::process::id()));
        File::create(&p)
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        p
    }

    const HEAD: &str = "     3.04           OBSERVATION DATA    M                   RINEX VERSION / TYPE\nG    8 C1C L1C D1C S1C C2X L2X D2X S2X                      SYS / # / OBS TYPES\n                                                            END OF HEADER\n";

    #[test]
    fn span_and_snr() {
        let t = format!(
            "{HEAD}> 2026 12 19 02 37 26.3930000  0  1\nG01 1\n> 2026 12 19 02 37 27.3930000  0  1\nG01 1\n"
        );
        let p = write("span", &t);
        let s = obs_span(&p).unwrap();
        assert_eq!(s.epochs, 2);
        assert_eq!(s.last.as_ns() - s.first.as_ns(), 1_000_000_000);
        assert_eq!(s.first.week_sow().0, 2449);
        assert_eq!(s.first.as_ns().rem_euclid(1_000_000_000), 393_000_000);
        assert!(has_snr(&p).unwrap());
    }

    #[test]
    fn event_records_are_not_epochs() {
        // flag 5 (external event) with a blank date, followed by one special record
        let ev = format!("> {}5  1\nEVENT COMMENT\n", " ".repeat(29));
        let t = format!(
            "{HEAD}> 2026 12 19 02 37 26.3930000  0  1\nG01 1\n{ev}> 2026 12 19 02 37 27.3930000  0  1\nG01 1\n"
        );
        let s = obs_span(&write("event", &t)).unwrap();
        assert_eq!(s.epochs, 2);
    }

    #[test]
    fn header_only_and_no_snr() {
        let p = write("headonly", HEAD);
        assert!(obs_span(&p).is_err());
        let q = write(
            "nosnr",
            &HEAD.replace(" S1C", "    ").replace(" S2X", "    "),
        );
        assert!(!has_snr(&q).unwrap());
        assert!(obs_span(&write("empty", "")).is_err());
    }

    #[test]
    fn l1_snr_below_a_mask() {
        let types = |s: char, n: usize, t: &str| {
            let n = if n == 0 { String::new() } else { n.to_string() };
            format!("{:<60}SYS / # / OBS TYPES\n", format!("{s}  {n:>3} {t}"))
        };
        // 14 GPS types with S1C on the continuation line, Galileo with S1X second, BeiDou unused
        let head = types(
            'G',
            14,
            "C1C L1C D1C C2X L2X D2X S2X C5Q L5Q D5Q S5Q C1W L1W",
        ) + &types(' ', 0, "S1C")
            + &types('E', 2, "C1X S1X")
            + &types('C', 2, "C2I S1P")
            + &format!("{:<60}END OF HEADER\n", "");
        let sat = |s: &str, at: usize, snr: &str| {
            let blank = " ".repeat(16);
            format!("{s}{}{snr:>14}\n", blank.repeat(at))
        };
        let body = [
            "> 2026 12 19 02 37 26.3930000  0  5\n".to_owned(),
            sat("G01", 13, "34.999"),
            sat("G02", 13, "35.000"),
            sat("G03", 13, ""),
            "G04  20000000.000\n".to_owned(),
            sat("E05", 1, "20.000"),
            sat("C06", 1, "20.000"),
            "> 2026 12 19 02 37 27.3930000  6  1\n".to_owned(),
            sat("G01", 13, "20.000"),
        ]
        .concat();
        let p = write("snrmask", &(head + &body));
        let n = l1_snr_below(&p, 35.0).unwrap();
        assert_eq!((n.below, n.total), (2, 3));
        assert!(l1_snr_below(&write("snrmask-empty", ""), 35.0).is_err());
    }

    #[test]
    fn antenna_delta_cases() {
        let line = |h: &str| format!("{h:<60}ANTENNA: DELTA H/E/N\n");
        let v = |a: f64, b: f64, c: f64| format!("{a:14.4}{b:14.4}{c:14.4}");
        let end = "                                                            END OF HEADER\n";
        // RINEX 3 and RINEX 2 headers differ only in the other lines
        for ver in [
            "     3.04           OBSERVATION DATA    M                   RINEX VERSION / TYPE\n",
            "     2.11           OBSERVATION DATA    M (MIXED)           RINEX VERSION / TYPE\n",
        ] {
            let t = format!("{ver}{}{end}", line(&v(2.0, 0.1, -0.25)));
            let p = write("ant", &t);
            assert_eq!(antenna_delta(&p).unwrap(), Some([0.1, -0.25, 2.0]));
            assert_eq!(
                antenna_delta(&write("antno", &format!("{ver}{end}"))).unwrap(),
                None
            );
        }
        for bad in [
            v(2.0, 0.0, 0.0).replace("2.0000", "abc"),
            v(f64::NAN, 0.0, 0.0),
            String::new(),
        ] {
            let e = antenna_delta(&write("antbad", &format!("{}{end}", line(&bad)))).unwrap_err();
            assert!(!e.to_string().contains("abc"));
            assert!(matches!(e, GnssError::Rinex { .. }));
        }
        assert!(antenna_delta(&write("antnoend", &line(&v(1.0, 0.0, 0.0)))).is_err());
    }

    fn header_line(body: &str, label: &str) -> String {
        format!("{body:<60}{label}\n")
    }

    #[test]
    fn station_header() {
        let xyz = |x: f64| format!("{x:14.4}{x:14.4}{x:14.4}");
        let text = |xyz: &str, marker: &str| {
            header_line(marker, "MARKER NAME")
                + &header_line(xyz, "APPROX POSITION XYZ")
                + &header_line("", "END OF HEADER")
        };
        let p = write("header", &text(&xyz(1000.5), "PILLAR 1"));
        let h = obs_header(&p).unwrap();
        assert_eq!(h.marker.as_deref(), Some("PILLAR 1"));
        assert!(h.approx_ecef_m == Some([1000.5; 3]) && h.antenna_enu_m.is_none());
        for (xyz, marker) in [(xyz(0.0), ""), ("junk".to_owned(), "  ")] {
            let p = write("header", &text(&xyz, marker));
            let h = obs_header(&p).unwrap();
            assert!(h.approx_ecef_m.is_none() && h.marker.is_none());
        }
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn base_files_by_extension() {
        let dir = std::env::temp_dir().join(format!("rustation-gnss-base-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub.obs")).unwrap();
        for name in ["a.26O", "b.OBS", "c.2xo", "d.rnx", "e.o", "f.26n"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let mut found = find_base_obs(&dir).unwrap();
        found.sort();
        assert_eq!(found, [dir.join("a.26O"), dir.join("b.OBS")]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
