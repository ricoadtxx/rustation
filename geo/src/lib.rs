//! Georeferensi, strip adjustment, CRS, dan GCP. See `SPEC.md` and `docs/frames.md`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod adjust;
mod axis_map;
mod frame;
mod gcp;
mod georef;
mod lines;
mod outliers;
pub mod qc;
pub mod sensor;
mod strips;
pub mod tolerance;
mod trajectory;
mod utm;
pub mod wgs84;

pub use adjust::{AdjustError, Adjustment, LineCorrection, TieCollector, TiePoint};
pub use axis_map::{AxisMap, GeoError};
pub use frame::{Body, Ecef, Ned, Rot, Sensor, Vec3};
pub use gcp::{Gcp, GcpError, GcpResidual, GcpTally, read_gcp};
pub use georef::{Georeferencer, LidarMount, LocalNed, QUBE640_AXIS_MAP, georeference};
pub use lines::{FlightSegment, SegmentKind, SurveyLine, flight_segments, survey_lines};
pub use outliers::PointDensity;
pub use strips::{LineDz, StripReport, StripTally, dz_stats};
pub use trajectory::{
    Pose, Sample, Trajectory, TrajectoryError, TrajectoryReport, trajectory_from_sbg,
};
pub use utm::{Utm, UtmPoint};
