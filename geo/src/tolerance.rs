//! Central numeric tolerances of the `geo` tests (AGENTS.md §6). Changing a value needs owner approval (AGENTS.md §14).

/// Largest allowed ECEF distance after a geodetic <-> ECEF roundtrip, metres.
pub const ROUNDTRIP_M: f64 = 1e-6;

/// Largest allowed latitude/longitude difference after a roundtrip, radians (about 6e-6 m on the ground).
pub const ROUNDTRIP_ANGLE_RAD: f64 = 1e-12;

/// Largest allowed longitude difference after a roundtrip, radians: tan2(y, x) loses relative
/// precision when x and y are both small (near the poles), so ten times the latitude bound.
pub const ROUNDTRIP_LON_RAD: f64 = 1e-11;

/// Largest allowed entry difference when comparing rotation matrices or unit vectors (dimensionless).
pub const ROTATION: f64 = 1e-12;

/// Largest allowed difference of a computed coordinate from a documented example, metres.
/// About ten ulp at Earth-radius magnitudes (one ulp of 6.4e6 m is about 9e-10 m).
pub const EXAMPLE_M: f64 = 1e-8;
