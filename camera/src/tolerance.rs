//! Numeric tolerances of this crate.

/// Points closer than this in front of the camera plane are not projected, metres.
pub const MIN_DEPTH_M: f64 = 1e-6;
/// An orthomosaic transformation is singular when |det| is not above this share of the size of
/// its two products.
pub const SINGULAR_REL: f64 = 1e-12;
/// Projection examples, pixels (tests).
pub const PIXEL: f64 = 1e-6;
/// Rotation matrix entries (tests).
pub const ROTATION: f64 = 1e-12;
/// Numeric frame examples, metres (tests).
pub const EXAMPLE_M: f64 = 1e-6;
/// Margins of the photo search bound: discretisation of the pixel bound, camera height over the
/// point, and tilt (the down axis turns by distance / Earth radius over the flight). Larger values only cost time.
pub const BOUND_MARGIN_PX: f64 = 8.0;
pub const BOUND_MARGIN_ALT_M: f64 = 2.0;
pub const BOUND_MARGIN_RAD: f64 = 0.01;
