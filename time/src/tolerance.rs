//! Central numeric tolerances (AGENTS.md §6). Changing a value needs owner approval (AGENTS.md §14).

/// Largest allowed |residual| of a tie point against the fitted offset, nanoseconds (0.1 ms).
/// Clean data gives 0; the one stray point seen in sample data is 1 ms off.
pub const CLOCK_TIE_RESIDUAL_NS: i64 = 100_000;

/// Largest share of tie points that may be outliers, in percent (1%).
/// The fit fails when `outliers * 100 > tie_points * CLOCK_MAX_OUTLIER_PERCENT`.
pub const CLOCK_MAX_OUTLIER_PERCENT: usize = 1;

/// How far `GPS TOW - UTC` may be from a whole number of seconds, nanoseconds (1 ms).
/// UTC_TIME carries TOW with 1 ms resolution.
pub const LEAP_INTEGER_TOLERANCE_NS: i64 = 1_000_000;
