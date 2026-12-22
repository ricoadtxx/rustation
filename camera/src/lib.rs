//! Pewarnaan titik dari foto udara: photo times, camera mounting, projection and JPEG decoding.
//! See `SPEC.md`, `docs/frames.md` and `docs/research/kamera.md`.
//!
//! Sensitive data: camera calibration and positions. `Debug` is redacted and errors hold no value.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod image;
mod model;
mod time;
pub mod tolerance;

pub use image::Image;
pub use model::{
    Boresight, Camera, CameraModel, CameraMount, PrincipalPoint, QUBE640_BORESIGHT,
    QUBE640_CAMERA_AXIS_MAP,
};
pub use time::{DEFAULT_PHOTO_LATENCY_S, photo_times};

/// Error of the `camera` crate. Never holds a calibration value, position or path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraError {
    /// The pairing rule needs one event more than there are photos.
    CountMismatch { photos: usize, events: usize },
    /// Latency is not finite.
    BadLatency,
    /// Event `index` is not later than the event before it.
    NonIncreasingEvents { index: usize },
    /// Intrinsics that cannot form a camera (non-finite, or focal length not positive).
    BadIntrinsics,
    /// The JPEG data could not be decoded to 8-bit RGB.
    Jpeg,
}

impl std::fmt::Display for CameraError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CountMismatch { photos, events } => write!(
                f,
                "{events} camera events for {photos} photos; expected one event more than photos"
            ),
            Self::BadLatency => f.write_str("photo latency is not finite"),
            Self::NonIncreasingEvents { index } => {
                write!(
                    f,
                    "camera event {index} is not later than the one before it"
                )
            }
            Self::BadIntrinsics => f.write_str("camera intrinsics are not usable"),
            Self::Jpeg => f.write_str("cannot decode the photo as an RGB JPEG"),
        }
    }
}

impl std::error::Error for CameraError {}
