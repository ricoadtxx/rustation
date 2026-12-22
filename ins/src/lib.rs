//! Filter INS (forward error-state EKF), smoother RTS, dan penulis SBET. See `SPEC.md`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod error;
mod filter;
mod imu;
mod mech;
pub mod tolerance;

pub use error::InsError;
pub use filter::{Forward, InsConfig, Stats, UpdateRecord, forward};
pub use imu::{ImuSample, read_imu};
pub use mech::{NavSample, OMEGA_IE, gravity};
