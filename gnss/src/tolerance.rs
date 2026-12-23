//! Central numeric tolerances (AGENTS.md §6). Changing a value needs owner approval (AGENTS.md §14).

/// How far a `.pos` epoch may lie outside the rover observation span, nanoseconds (100 ms).
/// `rnx2rtkp` (RTKLIB-EX 2.5.1) rounds epoch times to 0.1 s: RINEX epochs at x.393 s appear in
/// `.pos` as x.400 s (seen on sample6). Rounding moves an epoch by at most 50 ms, so 100 ms is safe.
/// Owner-approved 2026-12-22.
pub const POS_SPAN_NS: i64 = 100_000_000;

/// The normal matrix of `dop` counts as singular when its smallest eigenvalue is below this share
/// of the largest (a DOP of roughly 10^4 and more).
pub const DOP_MIN_EIGEN_RATIO: f64 = 1e-9;
