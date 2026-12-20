//! Reader for `.sbg` files: sbgECom frames (`FF 5A MSG CLASS LEN PAYLOAD CRC 33`) and the
//! typed messages the pipeline needs. Timestamps stay in device microseconds
//! ([`DeviceTimeUs`]); conversion to GPST is done by `rustation-time`.

mod frame;
mod message;

pub use frame::{Frame, FrameReader, MAX_PAYLOAD, ReadStats, SbgError, crc16};
pub use message::{
    DecodeError, DeviceTimeUs, EkfEuler, EkfNav, EventC, ImuShort, MSG_EKF_EULER, MSG_EKF_NAV,
    MSG_EVENT_C, MSG_GPS1_RAW, MSG_IMU_SHORT, MSG_UTC_TIME, Message, UtcTime, decode,
};
