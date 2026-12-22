//! Central numeric tolerances and thresholds of `ins` (AGENTS.md §6). Changing a value needs owner
//! approval (AGENTS.md §14).

/// IMU sample spacing above which a gap is counted (nanoseconds). IMU_SHORT runs at 200 Hz (5 ms);
/// 50 ms equals the trajectory gap limit of `geo` (`MAX_GAP_NS`). The filter still integrates over a
/// gap (the last sample is held); it only counts it. Asumsi, same value as geo.
pub const IMU_GAP_NS: i64 = 50_000_000;

/// Largest angle below which `exp_so3` uses the Taylor series instead of `sin(x)/x`, radians. At
/// 1e-8 the series truncation error (x^4/24 relative) is far below f64 rounding.
pub const SMALL_ANGLE_RAD: f64 = 1e-8;

/// Largest allowed angle between the mean specific force of a quiet window and the direction
/// predicted from the EKF attitude, degrees. It checks that the IMU frame is the SBG body frame
/// (a wrong axis map gives tens of degrees). Asumsi; measured values in `docs/frames.md`.
pub const IMU_FRAME_DEG: f64 = 2.0;

/// Mean gyro norm below which a 5 s window counts as quiet in the IMU-frame check, rad/s (about 1 deg/s).
pub const QUIET_GYRO_RADPS: f64 = 0.0175;

/// Shortest quiet window for the IMU-frame check, seconds.
pub const QUIET_WINDOW_S: f64 = 5.0;

/// Largest position drift of a static IMU over 60 s in the unit test, metres. Rounding only: the
/// mechanization is exact for a constant attitude.
pub const STATIC_DRIFT_M: f64 = 1e-6;

/// Largest allowed difference of the J2 gravity from the WGS84 normal gravity (Somigliana) at the
/// equator and pole, m/s^2. The J2-only series misses higher harmonics (about 1e-3 m/s^2).
pub const GRAVITY_MPS2: f64 = 2e-3;

/// Consecutive rejected epochs after which the next epoch is applied without the gate. Without it a
/// filter that drifted beyond the gate (long GNSS outage, vibration) rejects every epoch for good.
/// Asumsi: 5 epochs (5 s at 1 Hz).
pub const GATE_RESET_EPOCHS: usize = 5;

/// Data test: largest share of tested `.pos` epochs the gate may reject. Asumsi; measured 0 to 0.9 %.
pub const MAX_REJECT_FRACTION: f64 = 0.01;

/// Data test: allowed range of the mean NIS over all tested epochs (consistent filter: 3). The lower
/// bound catches a Q that makes the filter ignore its own noise model, the upper a model that is far
/// too confident.
pub const MEAN_NIS_RANGE: (f64, f64) = (0.3, 10.0);

/// Data test: largest p95 of the position difference at the end of a 10 s GNSS outage between the
/// run with and without the outage, metres.
pub const OUTAGE_P95_M: f64 = 2.0;

/// Smallest `cos(pitch)` used to map the attitude error to heading in the smoothed sigma (a pitch
/// within 1e-6 of vertical is a gimbal singularity; a UAV survey never gets near it).
pub const GIMBAL_COS_MIN: f64 = 1e-6;

/// Data test: largest p95 of the smoothed position difference (end and middle of a 10 s GNSS outage)
/// between the run with and without the outage, metres. Asumsi, measured values in the session log.
pub const SMOOTH_OUTAGE_P95_M: f64 = 0.30;

/// Interval of the periodic smoother nodes of the forward filter, seconds. Linear interpolation of the
/// smoothed correction runs between nodes, so this bounds its error in GNSS gaps. Asumsi (0.2 s);
/// memory is about 6 KB per node.
pub const RTS_NODE_S: f64 = 0.2;
/// `RTS_NODE_S` in nanoseconds.
pub const RTS_NODE_NS: i64 = 200_000_000;
