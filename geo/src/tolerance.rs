//! Central numeric tolerances of `geo` (AGENTS.md §6). Changing a value needs owner approval (AGENTS.md §14).

/// Largest gap between two trajectory samples that is still interpolated, nanoseconds. The EKF
/// runs at 50 Hz (20 ms steps); 50 ms bridges one or two lost samples, and a longer gap means the
/// pose is a guess, so `Trajectory::pose` returns `None`. Owner-approved 2026-12-21.
pub const MAX_GAP_NS: i64 = 50_000_000;

/// Largest allowed angle difference between two attitudes in tests, radians (`angle_to` uses
/// `atan2`, so it stays accurate near 0; slerp and quaternion normalisation give about 1e-16).
pub const ATTITUDE_RAD: f64 = 1e-9;

/// Largest allowed ECEF distance after a geodetic <-> ECEF roundtrip, metres.
pub const ROUNDTRIP_M: f64 = 1e-6;

/// Largest allowed latitude/longitude difference after a roundtrip, radians (about 6e-6 m on the ground).
pub const ROUNDTRIP_ANGLE_RAD: f64 = 1e-12;

/// Largest allowed longitude difference after a roundtrip, radians: `atan2(y, x)` loses relative
/// precision when x and y are both small (near the poles), so ten times the latitude bound.
pub const ROUNDTRIP_LON_RAD: f64 = 1e-11;

/// Largest allowed entry difference when comparing rotation matrices or unit vectors (dimensionless).
pub const ROTATION: f64 = 1e-12;

/// Largest allowed difference of a computed coordinate from a documented example, metres.
/// About ten ulp at Earth-radius magnitudes (one ulp of 6.4e6 m is about 9e-10 m).
pub const EXAMPLE_M: f64 = 1e-8;

/// Side of the square N-E cells of the QC spread metric (`qc::spread_metric`), metres. One metre
/// is small enough that terrain slope adds little to the vertical spread and large enough to hold
/// returns of two overlapping strips.
pub const QC_CELL_M: f64 = 1.0;

/// Fewest points a cell needs to enter the QC spread metric; with fewer, the p10 and p90 of the
/// down component are not stable.
pub const QC_MIN_CELL_POINTS: usize = 10;
