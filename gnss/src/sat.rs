//! Satellite identifier shared by the status and observation readers.

use std::fmt;

/// Satellite as RINEX and RTKLIB name it, e.g. `G05`. Sorts by system letter, then number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SatId {
    /// System letter: `G` GPS, `R` GLONASS, `E` Galileo, `C` BeiDou, `J` QZSS, `S` SBAS, `I` NavIC.
    pub system: u8,
    /// Number within the system.
    pub prn: u8,
}

impl SatId {
    /// Three characters: an ASCII capital and a number (`G05`, `G 5`).
    pub(crate) fn parse(b: &[u8]) -> Option<Self> {
        let (&system, number) = b.split_first()?;
        let prn = std::str::from_utf8(number).ok()?.trim().parse().ok()?;
        (system.is_ascii_uppercase() && number.len() == 2).then_some(Self { system, prn })
    }
}

impl fmt::Display for SatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{:02}", char::from(self.system), self.prn)
    }
}
