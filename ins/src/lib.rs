//! Filter INS (forward error-state EKF), smoother RTS, dan penulis SBET. See `SPEC.md`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod error;
mod filter;
mod imu;
mod mech;
mod sbet;
mod smooth;
pub mod tolerance;

pub use error::InsError;
pub use filter::{Forward, InsConfig, RecordKind, Stats, UpdateRecord, forward};
pub use imu::{ImuSample, read_imu};
pub use mech::{NavSample, OMEGA_IE, gravity};
pub use sbet::{
    SBET_RECORD_BYTES, SMRMSG_RECORD_BYTES, SbetRecord, SbetTrajectoryError, SmrmsgRecord,
    read_sbet, read_smrmsg, sbet_trajectory, write_sbet, write_smrmsg,
};
pub use smooth::{Separation, Sigma, SmoothEpoch, Smoothed, Stat, smooth};
