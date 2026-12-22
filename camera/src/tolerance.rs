//! Numeric tolerances of this crate.

/// Points closer than this in front of the camera plane are not projected, metres.
pub const MIN_DEPTH_M: f64 = 1e-6;
/// Projection examples, pixels (tests).
pub const PIXEL: f64 = 1e-6;
/// Rotation matrix entries (tests).
pub const ROTATION: f64 = 1e-12;
/// Numeric frame examples, metres (tests).
pub const EXAMPLE_M: f64 = 1e-6;
