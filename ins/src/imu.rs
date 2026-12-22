//! IMU_SHORT stream of a `.sbg` file mapped to GPST.
use std::io::Read;

use rustation_parse::sbg::{FrameReader, Message, decode};
use rustation_time::{ClockModel, DeviceClock, GpsTime};

use crate::error::InsError;

/// One IMU_SHORT sample in the SBG body frame (assumed, checked in the data test).
#[derive(Clone, Copy, PartialEq)]
pub struct ImuSample {
    pub t: GpsTime,
    /// Specific force, m/s^2.
    pub accel: [f64; 3],
    /// Angular rate, rad/s.
    pub gyro: [f64; 3],
}

impl std::fmt::Debug for ImuSample {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ImuSample(t={} ns)", self.t.as_ns())
    }
}

/// Read every IMU_SHORT sample of a `.sbg` stream, in GPST.
///
/// Same clock path as `geo::trajectory_from_sbg`: every timed message goes through one
/// `DeviceClock`, UTC_TIME messages give the ties, then `ClockModel::fit` maps device time to GPST.
// shortcut: the pass is replicated from geo (about 30 lines) instead of shared; share it when a
// third reader of the same stream appears.
pub fn read_imu<R: Read>(r: R) -> Result<Vec<ImuSample>, InsError> {
    let mut reader = FrameReader::new(r);
    let mut clock = DeviceClock::new();
    let mut ties = Vec::new();
    let mut raw = Vec::new();
    while let Some(frame) = reader.next_frame().map_err(InsError::Sbg)? {
        match decode(&frame) {
            Err(_) => {}
            Ok(Message::UtcTime(m)) => {
                let us = clock.unwrap(m.time);
                if m.is_time_reference() {
                    ties.push(m.tie_point(us));
                }
            }
            Ok(Message::ImuShort(m)) => {
                raw.push((clock.unwrap(m.time), m.accel_mps2, m.gyro_radps))
            }
            Ok(Message::EventC(m)) => {
                clock.unwrap(m.time);
            }
            Ok(Message::EkfNav(m)) => {
                clock.unwrap(m.time);
            }
            Ok(Message::EkfEuler(m)) => {
                clock.unwrap(m.time);
            }
            Ok(_) => {}
        }
    }
    let model = ClockModel::fit(&ties).map_err(InsError::Clock)?;
    // stable sort: samples slightly out of order in the file are placed by time
    raw.sort_by_key(|s| s.0);
    let out: Vec<ImuSample> = raw
        .into_iter()
        .map(|(us, accel, gyro)| ImuSample {
            t: model.gps(us),
            accel,
            gyro,
        })
        .collect();
    if out.is_empty() {
        return Err(InsError::NoImu);
    }
    if let Some(i) = out.windows(2).position(|w| match w {
        [a, b] => b.t <= a.t,
        _ => false,
    }) {
        return Err(InsError::ImuTime { index: i + 1 });
    }
    Ok(out)
}
