//! One-pass summaries of `.sbg` and `.hesai` streams for `rustation info`.
//!
//! Sensitive data: no EKF position, angle table, or header text is kept, so `Debug` of these
//! types is safe to print.

use std::collections::BTreeMap;
use std::io::Read;

use rustation_time::{ClockModel, DeviceClock, FitReport, GpsTime, TimeError, UtcDateTime};

use crate::hesai::{HesaiError, HesaiReader, ReadStats as HesaiStats};
use crate::sbg::{self, FrameReader, Message, SbgError, decode};

/// Summary of an sbgECom stream (a `.sbg` file or the body of a `.ys` file).
#[derive(Debug, Clone, PartialEq)]
pub struct SbgSummary {
    /// Frame reader counters.
    pub stats: sbg::ReadStats,
    /// Valid frames per `(class, msg)`.
    pub frames_by_id: BTreeMap<(u8, u8), u64>,
    /// Frames whose payload length did not match a known message layout (counted, not fatal).
    pub decode_errors: u64,
    /// Device clock fit from the time-reference UTC_TIME messages.
    pub clock: Result<FitReport, TimeError>,
    /// GPST of the first and last IMU_SHORT in file order; `None` without a clock fit or IMU data.
    pub imu_span: Option<(GpsTime, GpsTime)>,
    /// Number of event offsets in all EVENT_C messages, i.e. `EventC::event_offsets_us` entries
    /// (one per event, including the one at the message time).
    pub events: u64,
}

impl SbgSummary {
    /// Read `r` to the end. Only an I/O failure is an error.
    pub fn scan<R: Read>(r: R) -> Result<SbgSummary, SbgError> {
        let mut reader = FrameReader::new(r);
        let mut clock = DeviceClock::new();
        let mut ties = Vec::new();
        let mut imu: Option<(u64, u64)> = None;
        let mut frames_by_id = BTreeMap::new();
        let (mut decode_errors, mut events) = (0u64, 0u64);
        while let Some(frame) = reader.next_frame()? {
            *frames_by_id.entry((frame.class, frame.msg)).or_insert(0u64) += 1;
            match decode(&frame) {
                Err(_) => decode_errors += 1,
                Ok(Message::UtcTime(m)) => {
                    let us = clock.unwrap(m.time);
                    if m.is_time_reference() {
                        ties.push(m.tie_point(us));
                    }
                }
                Ok(Message::ImuShort(m)) => {
                    let us = clock.unwrap(m.time);
                    imu = Some((imu.map_or(us, |(first, _)| first), us));
                }
                Ok(Message::EkfNav(m)) => {
                    clock.unwrap(m.time);
                }
                Ok(Message::EkfEuler(m)) => {
                    clock.unwrap(m.time);
                }
                Ok(Message::EventC(m)) => {
                    clock.unwrap(m.time);
                    events += m.event_offsets_us().count() as u64;
                }
                Ok(_) => {}
            }
        }
        let model = ClockModel::fit(&ties);
        let imu_span = match (&model, imu) {
            (Ok(m), Some((first, last))) => Some((m.gps(first), m.gps(last))),
            _ => None,
        };
        Ok(SbgSummary {
            stats: reader.stats().clone(),
            frames_by_id,
            decode_errors,
            clock: model.map(|m| m.report().clone()),
            imu_span,
            events,
        })
    }
}

/// EKF solution mode bits of `solution_status` and the full-navigation mode (sbgECom; same rule as
/// `geo::trajectory_from_sbg`).
const EKF_MODE_MASK: u32 = 0xF;
const EKF_MODE_FULL_NAV: u32 = 4;

/// Median EKF_NAV `undulation_m` (SBG's own geoid model at the rover) over an sbgECom stream, from
/// messages in full-navigation mode with a finite value; `None` without any. Needs no clock. Frames
/// of the wrong length are skipped.
pub fn sbg_undulation_m<R: Read>(r: R) -> Result<Option<f64>, SbgError> {
    let mut reader = FrameReader::new(r);
    let mut n = Vec::new();
    while let Some(frame) = reader.next_frame()? {
        if let Ok(Message::EkfNav(m)) = decode(&frame)
            && m.solution_status & EKF_MODE_MASK == EKF_MODE_FULL_NAV
            && m.undulation_m.is_finite()
        {
            n.push(m.undulation_m);
        }
    }
    n.sort_by(f64::total_cmp);
    Ok(match n.len() {
        0 => None,
        l if l % 2 == 1 => Some(n[l / 2]),
        l => Some((n[l / 2 - 1] + n[l / 2]) / 2.0),
    })
}

/// GPST of every EVENT_C event of an sbgECom stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbgEvents {
    /// One entry per event, in file order.
    pub times: Vec<GpsTime>,
    /// EVENT_C messages with the overflow bit: events were lost there, so `times` is incomplete.
    pub overflows: u64,
}

/// Failure of [`sbg_event_times`].
#[derive(Debug)]
pub enum SbgEventError {
    /// Reading the stream failed.
    Io(SbgError),
    /// The device clock could not be fitted to GPST.
    Clock(TimeError),
}

impl std::fmt::Display for SbgEventError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot read the sbg stream: {e}"),
            Self::Clock(e) => write!(f, "cannot fit the device clock: {e}"),
        }
    }
}

impl std::error::Error for SbgEventError {}

/// Overflow bit of `EventC::status`.
const EVENT_OVERFLOW: u16 = 1;

/// Read `r` to the end and map every EVENT_C event to GPST. The device clock is unwrapped over the
/// same messages as [`SbgSummary::scan`].
pub fn sbg_event_times<R: Read>(r: R) -> Result<SbgEvents, SbgEventError> {
    let mut reader = FrameReader::new(r);
    let mut clock = DeviceClock::new();
    let (mut ties, mut us, mut overflows) = (Vec::new(), Vec::new(), 0u64);
    while let Some(frame) = reader.next_frame().map_err(SbgEventError::Io)? {
        match decode(&frame) {
            Ok(Message::UtcTime(m)) => {
                let t = clock.unwrap(m.time);
                if m.is_time_reference() {
                    ties.push(m.tie_point(t));
                }
            }
            Ok(Message::ImuShort(m)) => {
                clock.unwrap(m.time);
            }
            Ok(Message::EkfNav(m)) => {
                clock.unwrap(m.time);
            }
            Ok(Message::EkfEuler(m)) => {
                clock.unwrap(m.time);
            }
            Ok(Message::EventC(m)) => {
                let t = clock.unwrap(m.time);
                overflows += u64::from(m.status & EVENT_OVERFLOW != 0);
                us.extend(m.event_offsets_us().map(|o| t + u64::from(o)));
            }
            Ok(_) | Err(_) => {}
        }
    }
    let model = ClockModel::fit(&ties).map_err(SbgEventError::Clock)?;
    Ok(SbgEvents {
        times: us.into_iter().map(|t| model.gps(t)).collect(),
        overflows,
    })
}

/// Summary of a `.hesai` file. The header angle table is not exposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HesaiSummary {
    /// Reader counters.
    pub stats: HesaiStats,
    /// Valid packets per return-mode byte (`ReturnMode::code`).
    pub packets_by_mode: BTreeMap<u8, u64>,
    /// Smallest and largest motor speed, rpm; `None` without valid packets.
    pub rpm: Option<(u16, u16)>,
    /// Packet time of the first valid packet, as written (UTC per the manual).
    pub utc_first: Option<UtcDateTime>,
    /// Packet time of the last valid packet.
    pub utc_last: Option<UtcDateTime>,
}

impl HesaiSummary {
    /// Read `r` to the end. Fails on a short header or an I/O failure.
    pub fn scan<R: Read>(r: R) -> Result<HesaiSummary, HesaiError> {
        let mut reader = HesaiReader::new(r)?;
        let mut packets_by_mode = BTreeMap::new();
        let mut rpm: Option<(u16, u16)> = None;
        let (mut utc_first, mut utc_last) = (None, None);
        while let Some(p) = reader.next_packet()? {
            *packets_by_mode.entry(p.return_mode.code()).or_insert(0u64) += 1;
            rpm = Some(rpm.map_or((p.motor_rpm, p.motor_rpm), |(lo, hi)| {
                (lo.min(p.motor_rpm), hi.max(p.motor_rpm))
            }));
            utc_first.get_or_insert(p.utc);
            utc_last = Some(p.utc);
        }
        Ok(HesaiSummary {
            stats: reader.stats().clone(),
            packets_by_mode,
            rpm,
            utc_first,
            utc_last,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hesai::packet::testutil::{base_utc, blank, encode};
    use crate::hesai::{HEADER_LEN, ReturnMode};
    use proptest::prelude::*;

    fn frame(msg: u8, class: u8, payload: &[u8]) -> Vec<u8> {
        let mut f = vec![0xFF, 0x5A, msg, class];
        f.extend((payload.len() as u16).to_le_bytes());
        f.extend(payload);
        let crc = sbg::crc16(&f[2..]);
        f.extend(crc.to_le_bytes());
        f.push(0x33);
        f
    }

    /// Status 0x00a7: clock valid, UTC accurate, UTC status 2 (see `is_time_reference`).
    fn utc_frame(device_us: u32, gps_tow_ms: u32, second: u8) -> Vec<u8> {
        let mut p = device_us.to_le_bytes().to_vec();
        p.extend(0x00a7u16.to_le_bytes());
        p.extend(2026u16.to_le_bytes());
        // 2026-12-19 is a Saturday; with 18 s leap, GPST tow 18 s past UTC midnight-of-week
        p.extend([12, 19, 0, 0, second]);
        p.extend(0u32.to_le_bytes());
        p.extend(gps_tow_ms.to_le_bytes());
        p.extend([0u8; 12]);
        frame(2, 0, &p)
    }

    fn imu_frame(device_us: u32) -> Vec<u8> {
        let mut p = device_us.to_le_bytes().to_vec();
        p.extend([0u8; 28]);
        frame(44, 0, &p)
    }

    fn event_frame(device_us: u32, status: u16) -> Vec<u8> {
        let mut p = device_us.to_le_bytes().to_vec();
        p.extend(status.to_le_bytes());
        p.extend([0u8; 8]);
        frame(26, 0, &p)
    }

    /// Ties 1 s apart for 5 s; GPST = UTC + 18 s, week tow chosen to match.
    fn stream() -> Vec<u8> {
        let mut d = vec![1, 2, 3]; // garbage before the first frame
        // 2026-12-19 00:00:0x UTC is Saturday: tow = 6 d * 86400 + 18 + x s
        let tow0 = (6 * 86_400 + 18) * 1000;
        for i in 0..5u32 {
            d.extend(imu_frame(1_000_000 * i + 500_000));
            d.extend(utc_frame(1_000_000 * i, tow0 + 1000 * i, i as u8));
        }
        d.extend(event_frame(4_100_000, 0b0110)); // offsets 0, [0], [1]: 3 events
        d.extend(frame(2, 0, &[0; 5])); // UTC_TIME with a bad length
        d.extend(frame(99, 0, &[1])); // unknown id
        d.extend([0xFF, 0x5A, 9]); // truncated frame at EOF
        d
    }

    #[test]
    fn sbg_counts_clock_and_imu_span() {
        let s = SbgSummary::scan(&stream()[..]).unwrap();
        assert_eq!(s.stats.valid_frames, 13);
        assert_eq!(s.frames_by_id[&(0, 2)], 6);
        assert_eq!(s.frames_by_id[&(0, 44)], 5);
        assert_eq!(s.frames_by_id[&(0, 26)], 1);
        assert_eq!(s.frames_by_id[&(0, 99)], 1);
        assert_eq!(s.decode_errors, 1);
        assert_eq!(s.events, 3);
        assert!(s.stats.skipped_bytes >= 6);
        let r = s.clock.unwrap();
        assert_eq!((r.tie_points, r.outliers, r.leap_seconds), (5, 0, 18));
        let (a, b) = s.imu_span.unwrap();
        assert_eq!(b.as_ns() - a.as_ns(), 4_000_000_000);
        let (week, sow) = a.week_sow();
        assert_eq!(week, 2449); // 2026-12-19 is GPS week 2449, day 6
        assert!((sow - (6.0 * 86_400.0 + 18.5)).abs() < 1e-6);
    }

    #[test]
    fn sbg_without_utc_has_no_clock_or_span() {
        let mut d = imu_frame(10);
        d.extend(imu_frame(20));
        let s = SbgSummary::scan(&d[..]).unwrap();
        assert_eq!(s.clock, Err(TimeError::NoTiePoints));
        assert_eq!(s.imu_span, None);
        assert_eq!(s.stats.valid_frames, 2);
    }

    #[test]
    fn sbg_empty_input() {
        let s = SbgSummary::scan(&[][..]).unwrap();
        assert_eq!(s.stats.valid_frames, 0);
        assert!(s.clock.is_err() && s.imu_span.is_none());
    }

    #[test]
    fn event_times_are_gpst_with_offsets_and_overflows() {
        let mut d = stream();
        d.extend(event_frame(5_000_000, 0b0001)); // overflow, no extra offsets
        let e = sbg_event_times(&d[..]).unwrap();
        assert_eq!(e.overflows, 1);
        assert_eq!(e.times.len(), 4); // 3 from the stream's message, 1 from this one
        assert_eq!(e.times[3].as_ns() - e.times[0].as_ns(), 900_000_000);
        assert!(matches!(
            sbg_event_times(&imu_frame(1)[..]),
            Err(SbgEventError::Clock(TimeError::NoTiePoints))
        ));
    }

    fn nav_frame(undulation: f32, mode: u32) -> Vec<u8> {
        let mut p = vec![0u8; 52];
        p.extend(undulation.to_le_bytes());
        p.extend([0u8; 12]);
        p.extend(mode.to_le_bytes());
        frame(sbg::MSG_EKF_NAV, 0, &p)
    }

    #[test]
    fn undulation_is_the_median() {
        assert_eq!(sbg_undulation_m(&[][..]).unwrap(), None);
        assert_eq!(sbg_undulation_m(&imu_frame(1)[..]).unwrap(), None);
        let mut d = Vec::new();
        for u in [30.0, 26.0, 28.0] {
            d.extend(nav_frame(u, EKF_MODE_FULL_NAV));
        }
        // not full navigation, or not finite: ignored
        d.extend(nav_frame(0.0, 2));
        d.extend(nav_frame(f32::NAN, EKF_MODE_FULL_NAV));
        assert!(
            sbg_undulation_m(&d[..])
                .unwrap()
                .is_some_and(|n| (n - 28.0).abs() < 1e-9)
        );
        d.extend(nav_frame(40.0, EKF_MODE_FULL_NAV));
        assert!(
            sbg_undulation_m(&d[..])
                .unwrap()
                .is_some_and(|n| (n - 29.0).abs() < 1e-9)
        );
    }

    fn hesai_file() -> Vec<u8> {
        let mut f = vec![0u8; HEADER_LEN];
        for (i, (mode, rpm, second)) in [
            (ReturnMode::TripleFirstLastStrongest, 600, 1),
            (ReturnMode::TripleFirstLastStrongest, 590, 2),
            (ReturnMode::SingleFirst, 610, 3),
        ]
        .into_iter()
        .enumerate()
        {
            let mut p = blank(mode);
            p.udp_seq = i as u32;
            p.motor_rpm = rpm;
            p.utc.second = second;
            f.extend(encode(&p));
        }
        f.extend([0u8; 820]); // a bad chunk
        f.extend([0u8; 5]); // truncated tail
        f
    }

    #[test]
    fn hesai_counts_modes_rpm_and_utc() {
        let s = HesaiSummary::scan(&hesai_file()[..]).unwrap();
        assert_eq!(s.stats.packets, 3);
        assert_eq!(s.stats.bad_packets, 1);
        assert_eq!(s.stats.truncated_bytes, 5);
        assert_eq!(
            s.packets_by_mode[&ReturnMode::TripleFirstLastStrongest.code()],
            2
        );
        assert_eq!(s.packets_by_mode[&ReturnMode::SingleFirst.code()], 1);
        assert_eq!(s.rpm, Some((590, 610)));
        assert_eq!(s.utc_first, Some(base_utc_at(1)));
        assert_eq!(s.utc_last, Some(base_utc_at(3)));
    }

    fn base_utc_at(second: u8) -> UtcDateTime {
        UtcDateTime {
            second,
            ..base_utc()
        }
    }

    #[test]
    fn hesai_no_packets_and_short_header() {
        let s = HesaiSummary::scan(&vec![0u8; HEADER_LEN][..]).unwrap();
        assert_eq!((s.stats.packets, s.rpm, s.utc_first), (0, None, None));
        assert!(matches!(
            HesaiSummary::scan(&[0u8; 10][..]),
            Err(HesaiError::ShortHeader { len: 10 })
        ));
    }

    proptest! {
        #[test]
        fn random_bytes_never_panic(data in prop::collection::vec(any::<u8>(), 0..5000)) {
            let _ = SbgSummary::scan(&data[..]);
            let _ = HesaiSummary::scan(&data[..]);
        }

        #[test]
        fn random_body_after_header_never_panics(
            body in prop::collection::vec(any::<u8>(), 0..3000),
        ) {
            let mut f = vec![0u8; HEADER_LEN];
            f.extend(body);
            let _ = HesaiSummary::scan(&f[..]);
        }
    }
}
