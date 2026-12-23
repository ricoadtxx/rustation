//! `process --lines`: survey lines given by hand, one `<start> <end>` per row, GPS seconds since
//! 1980-01-06. Times are parsed to integer nanoseconds (no `f64`); errors name the row only.

use std::fmt;

use rustation_geo::SurveyLine;
use rustation_time::GpsTime;

const NS_PER_S: i64 = 1_000_000_000;

/// `row` is the 1-based row of the file, blank and comment rows counted.
#[derive(Debug, PartialEq, Eq)]
pub enum LinesError {
    Malformed { row: usize },
    EndNotAfterStart { row: usize },
    NotSorted { row: usize },
    TooMany { row: usize },
    OutsideTrajectory { row: usize },
    Empty,
}

impl fmt::Display for LinesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { row } => {
                write!(f, "row {row}: expected <start> <end> in GPS seconds")
            }
            Self::EndNotAfterStart { row } => write!(f, "row {row}: end is not after start"),
            Self::NotSorted { row } => {
                write!(f, "row {row}: does not start after the previous line ends")
            }
            Self::TooMany { row } => write!(f, "row {row}: more than 65535 survey lines"),
            Self::OutsideTrajectory { row } => {
                write!(f, "row {row}: lies outside the trajectory")
            }
            Self::Empty => f.write_str("no survey line in the file"),
        }
    }
}

/// Decimal seconds with up to 9 fraction digits to nanoseconds.
fn nanoseconds(s: &str) -> Option<i64> {
    let (whole, fraction) = match s.split_once('.') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (s, ""),
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || fraction.len() > 9 || !digits(whole) || !digits(fraction) {
        return None;
    }
    let fraction_ns: i64 = format!("{fraction:0<9}").parse().ok()?;
    whole
        .parse::<i64>()
        .ok()?
        .checked_mul(NS_PER_S)?
        .checked_add(fraction_ns)
}

/// The lines in file order, each with its row. A line's number is its position here plus 1.
pub fn parse(text: &str) -> Result<Vec<(usize, SurveyLine)>, LinesError> {
    let mut lines: Vec<(usize, SurveyLine)> = Vec::new();
    // Notepad may write a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (i, raw) in text.lines().enumerate() {
        let row = i + 1;
        let raw = raw.trim();
        if raw.is_empty() || raw.starts_with('#') {
            continue;
        }
        let mut words = raw.split_whitespace().map(nanoseconds);
        let (Some(Some(start)), Some(Some(end)), None) = (words.next(), words.next(), words.next())
        else {
            return Err(LinesError::Malformed { row });
        };
        if end <= start {
            return Err(LinesError::EndNotAfterStart { row });
        }
        if lines.last().is_some_and(|(_, l)| start <= l.t1.as_ns()) {
            return Err(LinesError::NotSorted { row });
        }
        // line numbers are the u16 point source id, 0 meaning none
        if lines.len() >= usize::from(u16::MAX) {
            return Err(LinesError::TooMany { row });
        }
        let line = SurveyLine {
            t0: GpsTime::from_ns(start),
            t1: GpsTime::from_ns(end),
        };
        lines.push((row, line));
    }
    if lines.is_empty() {
        return Err(LinesError::Empty);
    }
    Ok(lines)
}

/// FNV-1a over all times: tells other lines apart in a saved adjustment. Fixed here because the
/// standard hashers may change between Rust releases.
pub fn digest(lines: &[(usize, SurveyLine)]) -> u64 {
    fnv(lines
        .iter()
        .flat_map(|(_, l)| [l.t0, l.t1])
        .flat_map(|t| t.as_ns().to_le_bytes()))
}

/// FNV-1a 64 of the bytes.
pub fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_exact_nanoseconds() {
        let text = "\u{feff}# hand made\r\n\r\n 1450000000.123456789\t1450000001.5 \r\n1450000002 1450000003.000000001\n";
        let got = parse(text).expect("parse");
        let ns: Vec<(usize, i64, i64)> = got
            .iter()
            .map(|(row, l)| (*row, l.t0.as_ns(), l.t1.as_ns()))
            .collect();
        assert_eq!(
            ns,
            [
                (3, 1_450_000_000_123_456_789, 1_450_000_001_500_000_000),
                (4, 1_450_000_002_000_000_000, 1_450_000_003_000_000_001),
            ]
        );
    }

    #[test]
    fn digest_follows_the_times_and_nothing_else() {
        let of = |text| digest(&parse(text).expect("parse"));
        assert_eq!(of("1 2\n3 4"), of("# note\n1.0 2\n\n3 4.000"));
        assert_ne!(of("1 2\n3 4"), of("1 2\n3 4.000000001"));
        assert_eq!(digest(&[]), 0xcbf2_9ce4_8422_2325);
    }

    #[test]
    fn bad_rows_name_the_row() {
        use LinesError::*;
        for bad in [
            "5",
            "5 6 7",
            "5 x",
            "-5 6",
            "+5 6",
            "5. 6",
            ".5 6",
            "5e3 6e3",
            "5,6",
            "5.1234567891 6",
            "9223372037 9223372038",
            "5 6 # note",
        ] {
            assert_eq!(
                parse(&format!("1 2\n{bad}\n")),
                Err(Malformed { row: 2 }),
                "{bad}"
            );
        }
        assert_eq!(parse("5 5"), Err(EndNotAfterStart { row: 1 }));
        assert_eq!(parse("6 5"), Err(EndNotAfterStart { row: 1 }));
        assert_eq!(parse("1 3\n3 4"), Err(NotSorted { row: 2 }));
        assert_eq!(parse("5 6\n1 2"), Err(NotSorted { row: 2 }));
        assert_eq!(parse("# none\n\n"), Err(Empty));
        let many: String = (0..65536).map(|i| format!("{} {}.5\n", i, i)).collect();
        assert_eq!(parse(&many), Err(TooMany { row: 65536 }));
    }
}
