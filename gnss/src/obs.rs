//! Per-satellite observations of a RINEX 3 file in a time window.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use rustation_time::GpsTime;

use crate::error::GnssError;
use crate::rinex::{io_err, parse_epoch};
use crate::sat::SatId;

/// One signal (band and attribute) of one satellite at one epoch. A blank or zero field is
/// absent, as RINEX writes a missing observation either way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignalObs {
    /// Satellite.
    pub sat: SatId,
    code: [u8; 2],
    s: f32,
    // 0.0 = absent; keeps a record at 32 bytes
    c: f64,
    l: f64,
    d: f64,
}

fn present(v: f64) -> Option<f64> {
    (v != 0.0).then_some(v)
}

impl SignalObs {
    /// Band and attribute, e.g. `1C`.
    pub fn code(&self) -> &str {
        std::str::from_utf8(&self.code).unwrap_or_default()
    }
    /// Pseudorange, metres.
    pub fn c_m(&self) -> Option<f64> {
        present(self.c)
    }
    /// Carrier phase, cycles.
    pub fn l_cycles(&self) -> Option<f64> {
        present(self.l)
    }
    /// Doppler, hertz.
    pub fn d_hz(&self) -> Option<f64> {
        present(self.d)
    }
    /// Signal strength, dB-Hz.
    pub fn s_dbhz(&self) -> Option<f64> {
        present(self.s.into())
    }
}

/// Observations of a window, epoch by epoch in file order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Observations {
    /// Time and end of the epoch's records in `signals`.
    epochs: Vec<(GpsTime, usize)>,
    signals: Vec<SignalObs>,
}

impl Observations {
    /// Epoch time (GPST) and its signals, grouped by satellite as in the file.
    pub fn epochs(&self) -> impl Iterator<Item = (GpsTime, &[SignalObs])> {
        let mut start = 0;
        self.epochs.iter().map(move |&(t, end)| {
            let s = self.signals.get(start..end).unwrap_or_default();
            start = end;
            (t, s)
        })
    }
}

/// Observation types of one system, in column order.
struct System {
    letter: u8,
    types: Vec<[u8; 3]>,
}

/// Value of the 16-character field `i` (F14.3, LLI, strength); 0.0 when blank or cut off.
fn field(line: &[u8], i: usize) -> Option<f64> {
    let rest = line.get(3 + 16 * i..).unwrap_or_default();
    let text = std::str::from_utf8(rest.get(..14).unwrap_or(rest)).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return Some(0.0);
    }
    text.parse().ok().filter(|v: &f64| v.is_finite())
}

/// Appends the signals of one satellite line.
fn push_signals(line: &[u8], sat: SatId, sys: &System, out: &mut Vec<SignalObs>) -> Option<()> {
    let first = out.len();
    for (i, &[kind, band, attr]) in sys.types.iter().enumerate() {
        if !matches!(kind, b'C' | b'L' | b'D' | b'S') {
            continue;
        }
        let v = field(line, i)?;
        if v == 0.0 {
            continue;
        }
        let code = [band, attr];
        let at = out
            .iter()
            .skip(first)
            .position(|s| s.code == code)
            .map_or(out.len(), |p| first + p);
        if at == out.len() {
            out.push(SignalObs {
                sat,
                code,
                s: 0.0,
                c: 0.0,
                l: 0.0,
                d: 0.0,
            });
        }
        let s = out.get_mut(at)?;
        match kind {
            b'C' => s.c = v,
            b'L' => s.l = v,
            b'D' => s.d = v,
            _ => s.s = v as f32,
        }
    }
    Some(())
}

fn read_from<R: BufRead>(
    mut r: R,
    t0: GpsTime,
    t1: GpsTime,
) -> Result<Result<Observations, &'static str>, std::io::Error> {
    let mut out = Observations::default();
    let mut systems: Vec<System> = Vec::new();
    let mut line = Vec::new();
    let (mut in_header, mut version3, mut take) = (true, false, false);
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        if in_header {
            let label = line.get(60..).unwrap_or_default();
            if label.starts_with(b"RINEX VERSION / TYPE") {
                let v = String::from_utf8_lossy(line.get(..9).unwrap_or_default());
                version3 = v
                    .trim()
                    .parse::<f64>()
                    .is_ok_and(|v| (3.0..5.0).contains(&v));
                if !version3 {
                    return Ok(Err("version 3 is needed"));
                }
            } else if label.starts_with(b"TIME OF FIRST OBS") {
                // GLO is UTC and BDT lags GPST by 14 s; the others agree with GPST here
                if matches!(line.get(48..51), Some(b"GLO" | b"BDT")) {
                    return Ok(Err("time system is not GPS"));
                }
            } else if label.starts_with(b"SYS / # / OBS TYPES") {
                // a blank system continues the one of the line before
                if let Some(&letter) = line.first().filter(|&&s| s != b' ') {
                    systems.push(System {
                        letter,
                        types: Vec::new(),
                    });
                }
                if let Some(sys) = systems.last_mut() {
                    let types = line.get(6..60).unwrap_or_default();
                    sys.types.extend(
                        types
                            .split(u8::is_ascii_whitespace)
                            .filter(|t| !t.is_empty())
                            // anything else still takes its column
                            .map(|t| match *t {
                                [a, b, c] if t.is_ascii() => [a, b, c],
                                _ => [b'?'; 3],
                            }),
                    );
                }
            } else if label.starts_with(b"END OF HEADER") {
                if !version3 {
                    return Ok(Err("version 3 is needed"));
                }
                in_header = false;
            }
        } else if line.first() == Some(&b'>') {
            // flag 0 or 1: observations; above: event or cycle slip records, skipped
            take = false;
            if matches!(line.get(31), Some(b'2'..=b'9')) {
                continue;
            }
            let Some(t) = parse_epoch(&line) else {
                return Ok(Err("epoch line not readable"));
            };
            take = t >= t0 && t <= t1;
            if take {
                out.epochs.push((t, out.signals.len()));
            }
        } else if take {
            let Some(sys) = systems.iter().find(|s| line.first() == Some(&s.letter)) else {
                continue;
            };
            let ok = SatId::parse(line.get(..3).unwrap_or_default())
                .and_then(|sat| push_signals(&line, sat, sys, &mut out.signals));
            if ok.is_none() {
                return Ok(Err("observation line not readable"));
            }
            if let Some(e) = out.epochs.last_mut() {
                e.1 = out.signals.len();
            }
        }
    }
    if in_header {
        return Ok(Err("no END OF HEADER"));
    }
    Ok(Ok(out))
}

/// Observations with `t0 <= t <= t1` of a RINEX 3 file, in one streaming pass. Times are read as
/// GPST (GLONASS and BeiDou time files are refused); receiver clock offsets are not removed.
/// Satellites of a system without a `SYS / # / OBS TYPES` line are skipped.
pub fn read_obs(path: &Path, t0: GpsTime, t1: GpsTime) -> Result<Observations, GnssError> {
    let file = File::open(path).map_err(io_err(path))?;
    read_from(BufReader::new(file), t0, t1)
        .map_err(io_err(path))?
        .map_err(|reason| GnssError::Rinex {
            path: path.to_path_buf(),
            reason,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn h(body: &str, label: &str) -> String {
        format!("{body:<60}{label}\n")
    }

    fn head() -> String {
        h("     3.04           OBSERVATION DATA    M", "RINEX VERSION / TYPE")
            // 14 types, the last on a continuation line
            + &h(
                "G   14 C1C L1C D1C S1C C2W L2W D2W S2W C5Q L5Q D5Q X1C C2X",
                "SYS / # / OBS TYPES",
            )
            + &h("       S5Q", "SYS / # / OBS TYPES")
            + &h("E    2 C1X S1X", "SYS / # / OBS TYPES")
            + &h("", "END OF HEADER")
    }

    fn sat(id: &str, values: &[&str]) -> String {
        let fields: String = values.iter().map(|v| format!("{v:>14} 7")).collect();
        format!("{id}{fields}\r\n")
    }

    fn epoch(sec: u32, flag: u8) -> String {
        format!("> 2026 12 19 02 37 {sec:02}.0000000  {flag}  1\n")
    }

    fn read(text: &[u8]) -> Result<Observations, &'static str> {
        let all = (GpsTime::from_ns(i64::MIN), GpsTime::from_ns(i64::MAX));
        read_from(text, all.0, all.1).unwrap()
    }

    #[test]
    fn fields_window_and_events() {
        let mut g = vec!["20000000.125", "105.250", "-1000.500", "45.000"];
        g.extend(["", "0.000", "", "", "", "", "", "9.000", "", "33.000"]);
        let text = head()
            + &epoch(1, 0)
            + &sat("G01", &g)
            + &epoch(2, 1)
            + &sat("G 7", &g[..2])
            + "R01  1.000\n"
            + &sat("E11", &["", "38.500"])
            + &format!("> {}4  1\n", " ".repeat(29))
            + "G99 not an observation\n"
            + &epoch(3, 6)
            + &sat("G01", &g)
            + &epoch(4, 0)
            + &sat("G01", &g);
        let o = read(text.as_bytes()).unwrap();
        let e: Vec<_> = o.epochs().collect();
        assert_eq!(e.len(), 3);
        let first = e[0].1;
        assert_eq!(first.len(), 2);
        assert_eq!(
            (first[0].code(), first[0].sat.to_string()),
            ("1C", "G01".into())
        );
        assert_eq!(first[0].c_m(), Some(20_000_000.125));
        assert_eq!(first[0].l_cycles(), Some(105.25));
        assert_eq!(first[0].d_hz(), Some(-1000.5));
        assert_eq!(first[0].s_dbhz(), Some(45.0));
        // type 14, on the continuation line; blank and zero L2W make no record
        assert_eq!((first[1].code(), first[1].s_dbhz()), ("5Q", Some(33.0)));
        assert_eq!(first[1].c_m(), None);
        let second: Vec<_> = e[1]
            .1
            .iter()
            .map(|s| (s.sat.to_string(), s.d_hz(), s.s_dbhz()))
            .collect();
        assert_eq!(
            second,
            [
                ("G07".to_owned(), None, None),
                ("E11".to_owned(), None, Some(38.5))
            ]
        );
        assert_eq!(e[2].0.as_ns() - e[0].0.as_ns(), 3_000_000_000);

        let w = read_from(text.as_bytes(), e[1].0, e[1].0).unwrap().unwrap();
        assert_eq!(
            w.epochs().map(|x| (x.0, x.1.len())).collect::<Vec<_>>(),
            [(e[1].0, 2)]
        );
    }

    #[test]
    fn refusals() {
        let v2 = h(
            "     2.11           OBSERVATION DATA    M (MIXED)",
            "RINEX VERSION / TYPE",
        );
        assert_eq!(read(v2.as_bytes()), Err("version 3 is needed"));
        assert_eq!(
            read(h("", "END OF HEADER").as_bytes()),
            Err("version 3 is needed")
        );
        assert_eq!(read(b""), Err("no END OF HEADER"));
        let bdt = head().replace(
            &h("", "END OF HEADER"),
            &(h(&format!("{:48}BDT", ""), "TIME OF FIRST OBS") + &h("", "END OF HEADER")),
        );
        assert_eq!(read(bdt.as_bytes()), Err("time system is not GPS"));
        let bad = head() + &epoch(1, 0) + &sat("G01", &["secret"]);
        assert_eq!(read(bad.as_bytes()), Err("observation line not readable"));
    }

    proptest! {
        #[test]
        fn arbitrary_bytes_never_panic(
            prefix in 0..3usize,
            tail in prop::collection::vec(any::<u8>(), 0..300),
        ) {
            let start = [String::new(), head(), head() + &epoch(1, 0) + "G01"];
            let text = [start[prefix].as_bytes(), &tail].concat();
            let _ = read(&text);
        }
    }
}
