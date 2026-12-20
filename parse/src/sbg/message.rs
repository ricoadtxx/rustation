//! Typed decoding of the sbgECom messages used by the pipeline. All physical values are
//! `f64` in SI units (radians for angles); layouts are little-endian.

use std::fmt;

pub use rustation_time::DeviceTimeUs;
use rustation_time::{TiePoint, UtcDateTime};

use super::frame::Frame;

/// UTC_TIME message id.
pub const MSG_UTC_TIME: u8 = 2;
/// EKF_EULER message id.
pub const MSG_EKF_EULER: u8 = 6;
/// EKF_NAV message id.
pub const MSG_EKF_NAV: u8 = 8;
/// EVENT_C message id.
pub const MSG_EVENT_C: u8 = 26;
/// GPS1_RAW message id.
pub const MSG_GPS1_RAW: u8 = 31;
/// IMU_SHORT message id.
pub const MSG_IMU_SHORT: u8 = 44;

const ACCEL_SCALE: f64 = 1_048_576.0;
const GYRO_SCALE: f64 = 67_108_864.0;
const GYRO_SCALE_HIGH: f64 = 12_304_174.0;
const TEMP_SCALE: f64 = 256.0;
const STATUS_HIGH_SCALE: u16 = 1 << 10;
/// UTC_TIME status bits 1-4: clock state.
const UTC_CLOCK_STATE_MASK: u16 = 0b1_1110;
const UTC_CLOCK_STATE_SHIFT: u16 = 1;
/// Clock state 3: valid, converged.
const UTC_CLOCK_STATE_VALID: u16 = 3;
/// UTC_TIME status bit 5: UTC is accurate.
const UTC_ACCURATE: u16 = 1 << 5;
/// UTC_TIME status bits 6-9: UTC status.
const UTC_STATUS_MASK: u16 = 0b11_1100_0000;
const UTC_STATUS_SHIFT: u16 = 6;
/// UTC status 2: fully initialised, leap second known.
const UTC_STATUS_FULL: u16 = 2;
/// EVENT_C status bit 1+i: `time_offsets_us[i]` valid.
const EVENT_OFFSET_VALID_SHIFT: usize = 1;

/// Payload length did not match the message layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError {
    /// Message id.
    pub msg: u8,
    /// Stream offset of the frame.
    pub offset: u64,
    /// Accepted length(s), e.g. `"33"` or `"32 or 40"`.
    pub expected: &'static str,
    /// Length found.
    pub got: usize,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "message {} at offset {}: payload length {}, expected {}",
            self.msg, self.offset, self.got, self.expected
        )
    }
}

impl std::error::Error for DecodeError {}

/// UTC_TIME (33 B).
#[derive(Debug, Clone, PartialEq)]
pub struct UtcTime {
    /// Device time.
    pub time: DeviceTimeUs,
    /// Clock status bit field.
    pub status: u16,
    /// UTC year.
    pub year: u16,
    /// UTC month 1..12.
    pub month: u8,
    /// UTC day of month.
    pub day: u8,
    /// UTC hour.
    pub hour: u8,
    /// UTC minute.
    pub minute: u8,
    /// UTC second.
    pub second: u8,
    /// UTC nanosecond.
    pub nanosecond: u32,
    /// GPS time of week, milliseconds.
    pub gps_tow_ms: u32,
    /// Clock bias standard deviation, seconds.
    pub clock_bias_std_s: f64,
    /// Clock scale-factor error standard deviation, percent.
    pub clock_sf_error_std_pct: f64,
    /// Clock residual error, seconds.
    pub clock_residual_s: f64,
}

impl UtcTime {
    /// True when this message may anchor the clock: clock state 3 (valid), UTC accurate, and
    /// UTC status 2 (fully initialised with leap second).
    pub fn is_time_reference(&self) -> bool {
        (self.status & UTC_CLOCK_STATE_MASK) >> UTC_CLOCK_STATE_SHIFT == UTC_CLOCK_STATE_VALID
            && self.status & UTC_ACCURATE != 0
            && (self.status & UTC_STATUS_MASK) >> UTC_STATUS_SHIFT == UTC_STATUS_FULL
    }

    /// Tie point for the clock model; `device_us` is this message's unwrapped device time.
    /// Check [`Self::is_time_reference`] first.
    pub fn tie_point(&self, device_us: u64) -> TiePoint {
        TiePoint {
            device_us,
            utc: UtcDateTime {
                year: self.year,
                month: self.month,
                day: self.day,
                hour: self.hour,
                minute: self.minute,
                second: self.second,
                nanosecond: self.nanosecond,
            },
            gps_tow_ms: self.gps_tow_ms,
        }
    }
}

/// IMU_SHORT (32 B).
#[derive(Debug, Clone, PartialEq)]
pub struct ImuShort {
    /// Device time.
    pub time: DeviceTimeUs,
    /// IMU status bit field.
    pub status: u16,
    /// Delta-velocity-derived acceleration X/Y/Z, m/s^2.
    pub accel_mps2: [f64; 3],
    /// Angular rate X/Y/Z, rad/s.
    pub gyro_radps: [f64; 3],
    /// Temperature, degrees Celsius.
    pub temperature_c: f64,
    /// Status bit 10: gyro uses the high-range scale factor.
    pub high_scale_gyro: bool,
}

/// EKF_NAV (72 B).
#[derive(Debug, Clone, PartialEq)]
pub struct EkfNav {
    /// Device time.
    pub time: DeviceTimeUs,
    /// Velocity north/east/down, m/s.
    pub velocity_ned_mps: [f64; 3],
    /// Velocity standard deviation north/east/down, m/s.
    pub velocity_std_mps: [f64; 3],
    /// Geodetic latitude, radians.
    pub latitude_rad: f64,
    /// Geodetic longitude, radians.
    pub longitude_rad: f64,
    /// Altitude above mean sea level, metres.
    pub altitude_msl_m: f64,
    /// Geoid undulation, metres.
    pub undulation_m: f64,
    /// Position standard deviation latitude/longitude/altitude, metres.
    pub position_std_m: [f64; 3],
    /// Solution status bit field.
    pub solution_status: u32,
}

/// EKF_EULER (32 B as logged by the Qube firmware, 40 B in docs v6.1; extra bytes ignored).
#[derive(Debug, Clone, PartialEq)]
pub struct EkfEuler {
    /// Device time.
    pub time: DeviceTimeUs,
    /// Roll, pitch, yaw, radians.
    pub rpy_rad: [f64; 3],
    /// Roll, pitch, yaw standard deviation, radians.
    pub rpy_std_rad: [f64; 3],
    /// Solution status bit field.
    pub solution_status: u32,
}

/// EVENT_C (14 B).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventC {
    /// Device time.
    pub time: DeviceTimeUs,
    /// Event status bit field.
    pub status: u16,
    /// Time offsets of up to four events relative to `time`, microseconds.
    pub time_offsets_us: [u16; 4],
}

impl EventC {
    /// Event offsets from `time`, microseconds: 0 for the event at `time`, then each offset
    /// whose valid bit is set. Status bit 0 is overflow, not an offset: when it is set, events
    /// arrived faster than the device could log them and this list is incomplete.
    pub fn event_offsets_us(&self) -> impl Iterator<Item = u16> + '_ {
        let extra = self
            .time_offsets_us
            .iter()
            .enumerate()
            .filter(|(i, _)| self.status & (1 << (EVENT_OFFSET_VALID_SHIFT + i)) != 0)
            .map(|(_, o)| *o);
        std::iter::once(0).chain(extra)
    }
}

/// A decoded frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Message<'a> {
    /// UTC_TIME.
    UtcTime(UtcTime),
    /// IMU_SHORT.
    ImuShort(ImuShort),
    /// EKF_NAV.
    EkfNav(EkfNav),
    /// EKF_EULER.
    EkfEuler(EkfEuler),
    /// EVENT_C.
    EventC(EventC),
    /// GPS1_RAW: receiver byte stream, split across frames, as stored.
    Gps1Raw(&'a [u8]),
    /// Any other message, or any extended frame.
    Other {
        /// Message class.
        class: u8,
        /// Message id.
        msg: u8,
    },
}

/// Little-endian field reader over a payload whose length was already checked.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn bytes<const N: usize>(&self, o: usize) -> [u8; N] {
        self.0
            .get(o..o + N)
            .and_then(|s| <[u8; N]>::try_from(s).ok())
            .unwrap_or([0; N]) // unreachable: callers check the length first
    }
    fn u8(&self, o: usize) -> u8 {
        self.0.get(o).copied().unwrap_or(0)
    }
    fn u16(&self, o: usize) -> u16 {
        u16::from_le_bytes(self.bytes(o))
    }
    fn i16(&self, o: usize) -> i16 {
        i16::from_le_bytes(self.bytes(o))
    }
    fn u32(&self, o: usize) -> u32 {
        u32::from_le_bytes(self.bytes(o))
    }
    fn i32(&self, o: usize) -> i32 {
        i32::from_le_bytes(self.bytes(o))
    }
    fn f32(&self, o: usize) -> f64 {
        f64::from(f32::from_le_bytes(self.bytes(o)))
    }
    fn f64(&self, o: usize) -> f64 {
        f64::from_le_bytes(self.bytes(o))
    }
    fn time(&self) -> DeviceTimeUs {
        DeviceTimeUs(self.u32(0))
    }
    fn f32x3(&self, o: usize) -> [f64; 3] {
        [self.f32(o), self.f32(o + 4), self.f32(o + 8)]
    }
}

/// Decode a frame. Only non-extended class 0 frames of known ids become typed messages.
pub fn decode(frame: &Frame) -> Result<Message<'_>, DecodeError> {
    let other = Message::Other {
        class: frame.class,
        msg: frame.msg,
    };
    if frame.class != 0 {
        return Ok(other);
    }
    let p = frame.payload.as_slice();
    let f = Fields(p);
    let check = |ok: bool, expected: &'static str| {
        if ok {
            Ok(())
        } else {
            Err(DecodeError {
                msg: frame.msg,
                offset: frame.offset,
                expected,
                got: p.len(),
            })
        }
    };
    Ok(match frame.msg {
        MSG_UTC_TIME => {
            check(p.len() == 33, "33")?;
            Message::UtcTime(UtcTime {
                time: f.time(),
                status: f.u16(4),
                year: f.u16(6),
                month: f.u8(8),
                day: f.u8(9),
                hour: f.u8(10),
                minute: f.u8(11),
                second: f.u8(12),
                nanosecond: f.u32(13),
                gps_tow_ms: f.u32(17),
                clock_bias_std_s: f.f32(21),
                clock_sf_error_std_pct: f.f32(25),
                clock_residual_s: f.f32(29),
            })
        }
        MSG_IMU_SHORT => {
            check(p.len() == 32, "32")?;
            let status = f.u16(4);
            let high_scale_gyro = status & STATUS_HIGH_SCALE != 0;
            let gscale = if high_scale_gyro {
                GYRO_SCALE_HIGH
            } else {
                GYRO_SCALE
            };
            let acc = |o| f64::from(f.i32(o)) / ACCEL_SCALE;
            let gyr = |o| f64::from(f.i32(o)) / gscale;
            Message::ImuShort(ImuShort {
                time: f.time(),
                status,
                accel_mps2: [acc(6), acc(10), acc(14)],
                gyro_radps: [gyr(18), gyr(22), gyr(26)],
                temperature_c: f64::from(f.i16(30)) / TEMP_SCALE,
                high_scale_gyro,
            })
        }
        MSG_EKF_NAV => {
            check(p.len() == 72, "72")?;
            Message::EkfNav(EkfNav {
                time: f.time(),
                velocity_ned_mps: f.f32x3(4),
                velocity_std_mps: f.f32x3(16),
                latitude_rad: f.f64(28).to_radians(),
                longitude_rad: f.f64(36).to_radians(),
                altitude_msl_m: f.f64(44),
                undulation_m: f.f32(52),
                position_std_m: f.f32x3(56),
                solution_status: f.u32(68),
            })
        }
        MSG_EKF_EULER => {
            check(p.len() == 32 || p.len() == 40, "32 or 40")?;
            Message::EkfEuler(EkfEuler {
                time: f.time(),
                rpy_rad: f.f32x3(4),
                rpy_std_rad: f.f32x3(16),
                solution_status: f.u32(28),
            })
        }
        MSG_EVENT_C => {
            check(p.len() == 14, "14")?;
            Message::EventC(EventC {
                time: f.time(),
                status: f.u16(4),
                time_offsets_us: [f.u16(6), f.u16(8), f.u16(10), f.u16(12)],
            })
        }
        MSG_GPS1_RAW => Message::Gps1Raw(p),
        _ => other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOL: f64 = 1e-9;

    fn frame(msg: u8, class: u8, payload: Vec<u8>) -> Frame {
        Frame {
            offset: 77,
            class,
            msg,
            payload,
        }
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < TOL, "{a} vs {b}");
    }

    fn imu(status: u16, acc: [i32; 3], gyr: [i32; 3], temp: i16) -> Vec<u8> {
        let mut p = 123_456u32.to_le_bytes().to_vec();
        p.extend(status.to_le_bytes());
        for v in acc.into_iter().chain(gyr) {
            p.extend(v.to_le_bytes());
        }
        p.extend(temp.to_le_bytes());
        p
    }

    #[test]
    fn imu_short() {
        let p = imu(
            0,
            [10_280_000, 0, -1_048_576],
            [67_108_864, -33_554_432, 0],
            6400,
        );
        let Message::ImuShort(d) = decode(&frame(MSG_IMU_SHORT, 0, p)).unwrap() else {
            panic!("wrong variant");
        };
        assert_eq!(d.time, DeviceTimeUs(123_456));
        assert!(!d.high_scale_gyro);
        near(d.accel_mps2[0], 10_280_000.0 / 1_048_576.0);
        near(d.accel_mps2[2], -1.0);
        near(d.gyro_radps[0], 1.0);
        near(d.gyro_radps[1], -0.5);
        near(d.temperature_c, 25.0);

        let p = imu(1 << 10, [0; 3], [12_304_174, 0, 0], -256);
        let Message::ImuShort(d) = decode(&frame(MSG_IMU_SHORT, 0, p)).unwrap() else {
            panic!("wrong variant");
        };
        assert!(d.high_scale_gyro);
        near(d.gyro_radps[0], 1.0);
        near(d.temperature_c, -1.0);
    }

    #[test]
    fn utc_time() {
        let mut p = 5u32.to_le_bytes().to_vec();
        p.extend(7u16.to_le_bytes());
        p.extend(2026u16.to_le_bytes());
        p.extend([12, 19, 2, 37, 8]);
        p.extend(500_000_000u32.to_le_bytes());
        p.extend(123_456u32.to_le_bytes());
        p.extend(0.5f32.to_le_bytes());
        p.extend(0.25f32.to_le_bytes());
        p.extend((-2.0f32).to_le_bytes());
        assert_eq!(p.len(), 33);
        let Message::UtcTime(u) = decode(&frame(MSG_UTC_TIME, 0, p)).unwrap() else {
            panic!("wrong variant");
        };
        assert_eq!(u.time, DeviceTimeUs(5));
        assert_eq!((u.status, u.year, u.month, u.day), (7, 2026, 12, 19));
        assert_eq!((u.hour, u.minute, u.second), (2, 37, 8));
        assert_eq!((u.nanosecond, u.gps_tow_ms), (500_000_000, 123_456));
        near(u.clock_bias_std_s, 0.5);
        near(u.clock_sf_error_std_pct, 0.25);
        near(u.clock_residual_s, -2.0);
    }

    #[test]
    fn ekf_nav() {
        let mut p = 9u32.to_le_bytes().to_vec();
        for v in [1.0f32, -2.0, 0.5, 0.1, 0.2, 0.3] {
            p.extend(v.to_le_bytes());
        }
        p.extend((-6.5f64).to_le_bytes());
        p.extend(110.25f64.to_le_bytes());
        p.extend(123.5f64.to_le_bytes());
        p.extend(26.0f32.to_le_bytes());
        for v in [0.01f32, 0.02, 0.03] {
            p.extend(v.to_le_bytes());
        }
        p.extend(0xABCDu32.to_le_bytes());
        assert_eq!(p.len(), 72);
        let Message::EkfNav(n) = decode(&frame(MSG_EKF_NAV, 0, p)).unwrap() else {
            panic!("wrong variant");
        };
        near(n.velocity_ned_mps[1], -2.0);
        near(n.velocity_std_mps[0], f64::from(0.1f32));
        near(n.latitude_rad, (-6.5f64).to_radians());
        near(n.longitude_rad, 110.25f64.to_radians());
        near(n.altitude_msl_m, 123.5);
        near(n.undulation_m, 26.0);
        near(n.position_std_m[2], f64::from(0.03f32));
        assert_eq!(n.solution_status, 0xABCD);
    }

    #[test]
    fn ekf_euler_both_lengths() {
        let mut p = 3u32.to_le_bytes().to_vec();
        for v in [0.1f32, -0.2, 3.0, 0.01, 0.02, 0.03] {
            p.extend(v.to_le_bytes());
        }
        p.extend(42u32.to_le_bytes());
        for len in [32, 40] {
            p.resize(len, 0);
            let Message::EkfEuler(e) = decode(&frame(MSG_EKF_EULER, 0, p.clone())).unwrap() else {
                panic!("wrong variant");
            };
            near(e.rpy_rad[1], f64::from(-0.2f32));
            near(e.rpy_rad[2], 3.0);
            near(e.rpy_std_rad[2], f64::from(0.03f32));
            assert_eq!(e.solution_status, 42);
        }
    }

    #[test]
    fn event_c() {
        let mut p = 8u32.to_le_bytes().to_vec();
        p.extend(1u16.to_le_bytes());
        for v in [10u16, 20, 30, 65_535] {
            p.extend(v.to_le_bytes());
        }
        let Message::EventC(e) = decode(&frame(MSG_EVENT_C, 0, p)).unwrap() else {
            panic!("wrong variant");
        };
        assert_eq!(e.status, 1);
        assert_eq!(e.time_offsets_us, [10, 20, 30, 65_535]);
    }

    fn utc_with_status(status: u16) -> UtcTime {
        UtcTime {
            time: DeviceTimeUs(0),
            status,
            year: 2026,
            month: 12,
            day: 19,
            hour: 2,
            minute: 37,
            second: 8,
            nanosecond: 0,
            gps_tow_ms: 1,
            clock_bias_std_s: 0.0,
            clock_sf_error_std_pct: 0.0,
            clock_residual_s: 0.0,
        }
    }

    #[test]
    fn time_reference_status() {
        assert!(utc_with_status(0x00a7).is_time_reference());
        // clock state 2 (steering), UTC status 1 (no leap second), UTC not accurate
        assert!(!utc_with_status(0x00a7 & !0b1_1110 | (2 << 1)).is_time_reference());
        assert!(!utc_with_status(0x00a7 & !0b11_1100_0000 | (1 << 6)).is_time_reference());
        assert!(!utc_with_status(0x00a7 & !(1 << 5)).is_time_reference());
        let t = utc_with_status(0x00a7).tie_point(42);
        assert_eq!(
            (t.device_us, t.gps_tow_ms, t.utc.year, t.utc.second),
            (42, 1, 2026, 8)
        );
    }

    #[test]
    fn event_offsets() {
        let e = |status| EventC {
            time: DeviceTimeUs(0),
            status,
            time_offsets_us: [10, 20, 30, 40],
        };
        // bits 1 and 3 valid; bit 0 (overflow) is not an offset
        assert_eq!(
            e(0b01010).event_offsets_us().collect::<Vec<_>>(),
            [0, 10, 30]
        );
        assert_eq!(e(0b00001).event_offsets_us().collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn gps_raw_and_other() {
        let f = frame(MSG_GPS1_RAW, 0, vec![1, 2, 3]);
        assert_eq!(decode(&f).unwrap(), Message::Gps1Raw(&[1, 2, 3]));
        assert_eq!(
            decode(&frame(99, 0, vec![])).unwrap(),
            Message::Other { class: 0, msg: 99 }
        );
        // extended frame with a known id is not decoded
        assert_eq!(
            decode(&frame(MSG_IMU_SHORT, 0x80, vec![])).unwrap(),
            Message::Other {
                class: 0x80,
                msg: MSG_IMU_SHORT
            }
        );
    }

    #[test]
    fn wrong_length_is_error() {
        let cases = [
            (MSG_UTC_TIME, 32, "33"),
            (MSG_IMU_SHORT, 31, "32"),
            (MSG_EKF_NAV, 71, "72"),
            (MSG_EKF_EULER, 33, "32 or 40"),
            (MSG_EVENT_C, 0, "14"),
        ];
        for (msg, len, expected) in cases {
            let e = decode(&frame(msg, 0, vec![0; len])).unwrap_err();
            assert_eq!(
                e,
                DecodeError {
                    msg,
                    offset: 77,
                    expected,
                    got: len
                }
            );
            assert!(e.to_string().contains(expected));
        }
    }
}
