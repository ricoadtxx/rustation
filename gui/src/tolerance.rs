//! Numerical tolerances of the desktop application (AGENTS.md section 6).

/// A typed antenna height this close to the one in the base RINEX header is the same height,
/// metres: the header holds four decimals. An offset beside the mark below this is none.
pub const ANTENNA_SAME_M: f64 = 0.0005;
