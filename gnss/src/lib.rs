//! GNSS mentah dan PPK lewat RTKLIB. See `SPEC.md`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod config;
mod convbin;
mod error;
mod pos;
mod ppk;
mod rinex;
mod rtklib;
pub mod tolerance;
mod ubx;

pub use config::{BasePosition, PpkConfig};
pub use convbin::{Rinex, convbin};
pub use error::GnssError;
pub use pos::{PosEpoch, PosSummary, Quality, read_pos, summarize, summarize_window};
pub use ppk::{rnx2rtkp, rnx2rtkp_with_progress};
pub use rinex::{
    ObsHeader, ObsSpan, SnrCount, antenna_delta, find_base_obs, has_snr, l1_snr_below, obs_header,
    obs_span,
};
pub use rtklib::{DIR_ENV, Rtklib, Tool};
pub use ubx::{UbxStats, extract_ubx};
