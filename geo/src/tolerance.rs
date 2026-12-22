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

/// Largest allowed transverse Mercator forward/inverse error against Karney's TMcoords reference and
/// in roundtrips, metres. The 6th-order series is accurate to about 5 nm within 3900 km of the
/// central meridian (Karney 2011). Owner-approved 2026-12-22.
pub const TM_M: f64 = 1e-6;

/// Largest allowed relative difference of the TM point scale from k0 on the central meridian in
/// tests (finite-difference step 1e-6 deg; the true difference there is 0).
pub const TM_SCALE_REL: f64 = 1e-6;

/// Largest allowed relative difference of the fixed-step Newton solution of the TM inverse from an
/// 8-step solution (a few ulp; the tests show 0 after two steps).
pub const NEWTON_REL: f64 = 1e-14;

/// Largest allowed difference from a published value quoted to millimetres, metres.
pub const PUBLISHED_MM: f64 = 1e-3;

/// Slowest horizontal speed that counts as flying a survey line, m/s. Slower motion (hover, take-off,
/// landing, turn apex) is not a line. Owner-approved 2026-12-22.
pub const LINE_MIN_SPEED_MPS: f64 = 3.0;

/// Largest angle between the current heading and the running mean heading of a line before the line
/// ends, radians (10 degrees). Owner-approved 2026-12-22.
pub const LINE_HEADING_RAD: f64 = 10.0 * std::f64::consts::PI / 180.0;

/// Shortest duration of a segment that is kept as a survey line, seconds. Owner-approved 2026-12-22.
pub const LINE_MIN_DURATION_S: f64 = 20.0;

/// Largest axial angle between a survey line and the flight's main axis. Owner-approved 2026-12-22
/// (sample1: 14 survey lines within 0.3 degrees of each other, transit legs 7 degrees and more off).
pub const LINE_PARALLEL_RAD: f64 = 5.0 * std::f64::consts::PI / 180.0;

/// Horizontal radius around a GCP within which written points count as on the GCP, metres. Assumption (`asumsi`): small enough to stay on a
/// flat target, large enough to hold a few returns at survey density; to be set from the first measurement.
pub const GCP_RADIUS_M: f64 = 0.5;

/// Fewest points within `GCP_RADIUS_M` that make a GCP (or a line at a GCP) report a median dz.
/// Assumption (`asumsi`): with fewer, the median is not stable.
pub const GCP_MIN_POINTS: usize = 5;

/// Side of the square N-E cells of the strip-to-strip check (`strips::StripTally`), metres.
/// Assumption (`asumsi`): small enough that slope adds little, large enough to hold several returns of a strip.
pub const STRIP_CELL_M: f64 = 1.0;

/// Fewest points a (cell, line) needs to enter the strip check. Assumption (`asumsi`): with fewer,
/// the cell mean height is not stable.
pub const STRIP_MIN_POINTS: usize = 5;
// The sample std of a cell divides by n - 1.
const _: () = assert!(STRIP_MIN_POINTS >= 2);

/// Largest sample standard deviation of heights in a (cell, line) that still enters the strip check,
/// metres. Assumption (`asumsi`): rejects vegetation, edges and steep cells, keeps flat hard surfaces.
pub const STRIP_MAX_CELL_STD_M: f64 = 0.10;
