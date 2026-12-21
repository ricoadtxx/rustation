//! Georeferensi, strip adjustment, CRS, dan GCP. See `SPEC.md` and `docs/frames.md`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod axis_map;
mod frame;
pub mod sensor;
pub mod tolerance;
pub mod wgs84;

pub use axis_map::{AxisMap, GeoError};
pub use frame::{Body, Ecef, Ned, Rot, Sensor, Vec3};
