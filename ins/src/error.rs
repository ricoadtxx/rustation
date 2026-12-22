use std::fmt;

use rustation_parse::sbg::SbgError;
use rustation_time::{GpsTime, TimeError};

/// Error of the INS filter. Messages name times and indices, never positions.
#[derive(Debug)]
pub enum InsError {
    /// Reading the `.sbg` stream failed.
    Sbg(SbgError),
    /// The device clock could not be fitted to GPST.
    Clock(TimeError),
    /// No IMU sample.
    NoImu,
    /// IMU times are not strictly increasing; `index` is the first sample not after its predecessor.
    ImuTime { index: usize },
    /// No `.pos` epoch.
    NoPos,
    /// `.pos` times are not strictly increasing; `index` is the first epoch not after its predecessor.
    PosTime { index: usize },
    /// No `.pos` epoch with fix or float quality inside the trajectory and the IMU span.
    NoInit,
    /// A measurement covariance is not positive definite (a standard deviation is zero, negative or
    /// not finite after flooring).
    BadCovariance { t: GpsTime },
    /// The innovation covariance could not be factorised.
    Cholesky { t: GpsTime },
    /// The trajectory crosses a GPS week boundary: SBET time is seconds of week.
    WeekCrossing,
    /// The IMU samples do not line up with the smoothed samples; `index` is the first smoothed sample
    /// without an IMU sample at the same time.
    ImuMismatch { index: usize },
    /// Writing or reading an SBET or smrmsg stream failed, or it is cut short.
    Io(std::io::Error),
}

impl fmt::Display for InsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = |t: &GpsTime| {
            let (w, s) = t.week_sow();
            format!("GPST week {w} second {s:.3}")
        };
        match self {
            Self::Sbg(e) => write!(f, "cannot read the sbg stream: {e}"),
            Self::Clock(e) => write!(f, "cannot fit the device clock: {e}"),
            Self::NoImu => f.write_str("no IMU samples"),
            Self::ImuTime { index } => {
                write!(
                    f,
                    "IMU sample {index} is not later than the sample before it"
                )
            }
            Self::NoPos => f.write_str("no .pos epochs"),
            Self::PosTime { index } => {
                write!(
                    f,
                    ".pos epoch {index} is not later than the epoch before it"
                )
            }
            Self::NoInit => f.write_str(
                "no fix or float .pos epoch inside the trajectory and IMU span to start the filter",
            ),
            Self::BadCovariance { t } => {
                write!(f, "measurement covariance not positive at {}", at(t))
            }
            Self::Cholesky { t } => write!(f, "innovation covariance not invertible at {}", at(t)),
            Self::WeekCrossing => f.write_str(
                "the trajectory crosses a GPS week boundary; SBET time is seconds of week",
            ),
            Self::ImuMismatch { index } => {
                write!(f, "smoothed sample {index} has no IMU sample at its time")
            }
            Self::Io(e) => write!(f, "sbet i/o: {e}"),
        }
    }
}

impl std::error::Error for InsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sbg(e) => Some(e),
            Self::Clock(e) => Some(e),
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}
