//! Trajectory from the real-time EKF of a `.sbg` file, and its interpolation to any GPST.
//!
//! Sensitive data: positions are flight coordinates, so `Debug` of `Sample`, `Pose` and
//! `Trajectory` prints times and counts only.
use std::fmt;
use std::io::Read;

use rustation_parse::sbg::{FrameReader, Message, SbgError, decode};
use rustation_time::{ClockModel, DeviceClock, FitReport, GpsTime, TimeError};

use crate::frame::{Body, Ecef, Ned, Rot, Vec3};
use crate::tolerance::MAX_GAP_NS;
use crate::wgs84::{Geodetic, ecef_to_geodetic, ellipsoid_height};

/// `solution_status & 0xF` value for full navigation (position, velocity and attitude from the
/// fused solution). Assumption from the SBG documentation, not yet checked against the manual
/// page; only such samples are used.
const EKF_MODE_FULL_NAV: u32 = 4;
const EKF_MODE_MASK: u32 = 0xF;

/// Error building a trajectory.
#[derive(Debug)]
pub enum TrajectoryError {
    /// Reading the `.sbg` stream failed.
    Io(SbgError),
    /// The device clock could not be fitted to GPST.
    Clock(TimeError),
    /// No sample.
    NoSamples,
    /// Sample times are not strictly increasing; `index` is the first sample not after its predecessor.
    NonIncreasingTime { index: usize },
}

impl fmt::Display for TrajectoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot read the sbg stream: {e}"),
            Self::Clock(e) => write!(f, "cannot fit the device clock: {e}"),
            Self::NoSamples => f.write_str("no valid trajectory samples"),
            Self::NonIncreasingTime { index } => {
                write!(f, "sample {index} is not later than the sample before it")
            }
        }
    }
}

impl std::error::Error for TrajectoryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Clock(e) => Some(e),
            _ => None,
        }
    }
}

/// One trajectory sample: antenna/IMU position and body attitude at a GPST.
#[derive(Clone, Copy)]
pub struct Sample {
    pub t: GpsTime,
    pub position: Vec3<Ecef>,
    pub attitude: Rot<Body, Ned>,
}

impl fmt::Debug for Sample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sample(t={} ns, <redacted>)", self.t.as_ns())
    }
}

/// Pose at an arbitrary GPST: everything the georeferencing formula needs
/// (`p_e = r_e + R_ne * R_nb * (...)`, see `docs/frames.md`).
#[derive(Clone, Copy)]
pub struct Pose {
    pub t: GpsTime,
    pub position: Vec3<Ecef>,
    /// `R_ne` at the latitude and longitude of `position`.
    pub r_ne: Rot<Ned, Ecef>,
    pub r_nb: Rot<Body, Ned>,
}

impl fmt::Debug for Pose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pose(t={} ns, <redacted>)", self.t.as_ns())
    }
}

impl Pose {
    fn from_parts(t: GpsTime, position: Vec3<Ecef>, r_nb: Rot<Body, Ned>) -> Self {
        let g = ecef_to_geodetic(&position);
        Pose {
            t,
            position,
            r_ne: Rot::<Ned, Ecef>::at(g.lat_rad, g.lon_rad),
            r_nb,
        }
    }
}

/// Samples with strictly increasing time.
pub struct Trajectory {
    samples: Vec<Sample>,
}

impl fmt::Debug for Trajectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Trajectory({} samples, <redacted>)", self.samples.len())
    }
}

impl Trajectory {
    /// Fails on an empty list or when times do not strictly increase.
    pub fn from_samples(samples: Vec<Sample>) -> Result<Self, TrajectoryError> {
        if samples.is_empty() {
            return Err(TrajectoryError::NoSamples);
        }
        if let Some(i) = samples.windows(2).position(|w| match w {
            [a, b] => b.t <= a.t,
            _ => false,
        }) {
            return Err(TrajectoryError::NonIncreasingTime { index: i + 1 });
        }
        Ok(Self { samples })
    }

    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    /// First and last sample time.
    pub fn span(&self) -> (GpsTime, GpsTime) {
        // never empty: from_samples rejects it; the fallback only satisfies the no-panic rule
        let t = |s: Option<&Sample>| s.map_or(GpsTime::from_ns(0), |s| s.t);
        (t(self.samples.first()), t(self.samples.last()))
    }

    /// Pose at `t`: the sample itself at its exact time, else linear in ECEF and slerp between the
    /// two samples around `t`. `None` outside the span, or when those two samples are more than
    /// `MAX_GAP_NS` apart.
    pub fn pose(&self, t: GpsTime) -> Option<Pose> {
        let after = self.samples.partition_point(|s| s.t <= t);
        let a = self.samples.get(after.checked_sub(1)?)?;
        if a.t == t {
            return Some(Pose::from_parts(a.t, a.position, a.attitude));
        }
        let b = self.samples.get(after)?;
        let span_ns = b.t.as_ns().saturating_sub(a.t.as_ns());
        if span_ns > MAX_GAP_NS {
            return None;
        }
        let f = t.as_ns().saturating_sub(a.t.as_ns()) as f64 / span_ns as f64;
        let d = b.position - a.position;
        let position = a.position + Vec3::new(f * d.x(), f * d.y(), f * d.z());
        Some(Pose::from_parts(
            t,
            position,
            a.attitude.slerp(&b.attitude, f),
        ))
    }
}

/// Counts of one `trajectory_from_sbg` run (no positions).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrajectoryReport {
    /// Valid EKF_NAV messages.
    pub nav: usize,
    /// Valid EKF_EULER messages.
    pub euler: usize,
    /// EKF_NAV and EKF_EULER pairs with the same device time.
    pub paired: usize,
    /// Pairs dropped because a message was not in mode 4.
    pub dropped_mode: usize,
    /// Messages (of either kind) without a partner.
    pub unpaired: usize,
    /// Pairs in the trajectory.
    pub accepted: usize,
    /// Device clock fit.
    pub clock: FitReport,
}

/// Geodetic position (radians, ellipsoid height) and status of one EKF_NAV.
struct Nav {
    us: u64,
    geodetic: Geodetic,
    status: u32,
}

struct Euler {
    us: u64,
    rpy: [f64; 3],
    status: u32,
}

fn full_nav(status: u32) -> bool {
    status & EKF_MODE_MASK == EKF_MODE_FULL_NAV
}

/// Build the trajectory of a `.sbg` stream from EKF_NAV and EKF_EULER pairs in mode 4.
///
/// One pass: every timed message goes through one `DeviceClock`, UTC_TIME messages give the clock
/// ties, and EKF messages are paired by identical unwrapped device time. Then the clock is
/// fitted and the pairs are mapped to GPST.
pub fn trajectory_from_sbg<R: Read>(
    r: R,
) -> Result<(Trajectory, TrajectoryReport), TrajectoryError> {
    let mut reader = FrameReader::new(r);
    let mut clock = DeviceClock::new();
    let mut ties = Vec::new();
    let (mut navs, mut eulers) = (Vec::new(), Vec::new());
    while let Some(frame) = reader.next_frame().map_err(TrajectoryError::Io)? {
        // a payload of the wrong length is skipped like in `SbgSummary`
        match decode(&frame) {
            Err(_) => {}
            Ok(Message::UtcTime(m)) => {
                let us = clock.unwrap(m.time);
                if m.is_time_reference() {
                    ties.push(m.tie_point(us));
                }
            }
            Ok(Message::ImuShort(m)) => {
                clock.unwrap(m.time);
            }
            Ok(Message::EventC(m)) => {
                clock.unwrap(m.time);
            }
            Ok(Message::EkfNav(m)) => navs.push(Nav {
                us: clock.unwrap(m.time),
                geodetic: Geodetic {
                    lat_rad: m.latitude_rad,
                    lon_rad: m.longitude_rad,
                    h_m: ellipsoid_height(m.altitude_msl_m, m.undulation_m),
                },
                status: m.solution_status,
            }),
            Ok(Message::EkfEuler(m)) => eulers.push(Euler {
                us: clock.unwrap(m.time),
                rpy: m.rpy_rad,
                status: m.solution_status,
            }),
            Ok(_) => {}
        }
    }
    let model = ClockModel::fit(&ties).map_err(TrajectoryError::Clock)?;
    // stable sort: messages slightly out of order in the file still pair by time
    navs.sort_by_key(|n| n.us);
    eulers.sort_by_key(|e| e.us);

    let (mut paired, mut dropped_mode, mut unpaired) = (0, 0, 0);
    let mut samples = Vec::new();
    let (mut ni, mut ei) = (navs.iter().peekable(), eulers.iter().peekable());
    while let (Some(n), Some(e)) = (ni.peek(), ei.peek()) {
        match n.us.cmp(&e.us) {
            std::cmp::Ordering::Less => {
                unpaired += 1;
                ni.next();
            }
            std::cmp::Ordering::Greater => {
                unpaired += 1;
                ei.next();
            }
            std::cmp::Ordering::Equal => {
                paired += 1;
                if full_nav(n.status) && full_nav(e.status) {
                    samples.push(Sample {
                        t: model.gps(n.us),
                        position: n.geodetic.to_ecef(),
                        attitude: Rot::<Body, Ned>::from_rpy(e.rpy[0], e.rpy[1], e.rpy[2]),
                    });
                } else {
                    dropped_mode += 1;
                }
                ni.next();
                ei.next();
            }
        }
    }
    unpaired += ni.count() + ei.count();

    let report = TrajectoryReport {
        nav: navs.len(),
        euler: eulers.len(),
        paired,
        dropped_mode,
        unpaired,
        accepted: samples.len(),
        clock: model.report().clone(),
    };
    Ok((Trajectory::from_samples(samples)?, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::{ATTITUDE_RAD, ROUNDTRIP_M};
    use proptest::prelude::*;
    use rustation_parse::sbg::crc16;

    const MS: i64 = 1_000_000;

    fn t(ms: i64) -> GpsTime {
        GpsTime::from_ns(1_000_000_000_000_000_000 + ms * MS)
    }

    fn sample(ms: i64, p: [f64; 3], yaw_deg: f64) -> Sample {
        Sample {
            t: t(ms),
            position: Vec3::new(p[0], p[1], p[2]),
            attitude: Rot::from_rpy(0.0, 0.0, yaw_deg.to_radians()),
        }
    }

    fn dist(a: &Vec3<Ecef>, b: &Vec3<Ecef>) -> f64 {
        (*a - *b).norm()
    }

    fn two(gap_ms: i64) -> Trajectory {
        Trajectory::from_samples(vec![
            sample(0, [6_378_137.0, 0.0, 0.0], 0.0),
            sample(gap_ms, [6_378_137.0, 2.0, 4.0], 90.0),
        ])
        .unwrap()
    }

    #[test]
    fn midpoint_averages_position_and_halves_attitude() {
        let p = two(20).pose(t(10)).unwrap();
        assert!(dist(&p.position, &Vec3::new(6_378_137.0, 1.0, 2.0)) < ROUNDTRIP_M);
        let want = Rot::<Body, Ned>::from_rpy(0.0, 0.0, 45.0_f64.to_radians());
        assert!(p.r_nb.angle_to(&want) < ATTITUDE_RAD);
        // r_ne comes from the interpolated position: at (lat ~ 0, lon ~ 0), N = +Z
        let n = p.r_ne * Vec3::<Ned>::new(1.0, 0.0, 0.0);
        assert!(n.z() > 0.999_999);
    }

    #[test]
    fn yaw_crosses_180_not_0() {
        let tr = Trajectory::from_samples(vec![
            sample(0, [6_378_137.0, 0.0, 0.0], 179.0),
            sample(20, [6_378_137.0, 0.0, 0.0], -179.0),
        ])
        .unwrap();
        let m = tr.pose(t(10)).unwrap().r_nb.matrix();
        // yaw 180: body x points south, (-1, 0, 0) in NED
        assert!((m[(0, 0)] + 1.0).abs() < 1e-9 && m[(1, 0)].abs() < 1e-9);
    }

    #[test]
    fn exact_sample_time_returns_the_sample() {
        let tr = two(20);
        let p = tr.pose(t(20)).unwrap();
        assert_eq!(p.t, t(20));
        assert!(dist(&p.position, &tr.samples()[1].position) < ROUNDTRIP_M);
        assert!(p.r_nb.angle_to(&tr.samples()[1].attitude) < ATTITUDE_RAD);
        assert_eq!(tr.span(), (t(0), t(20)));
    }

    #[test]
    fn gap_of_50_ms_is_bridged_60_ms_is_not() {
        assert!(two(50).pose(t(25)).is_some());
        assert!(two(60).pose(t(30)).is_none());
        // the samples themselves stay available across a gap
        assert!(two(60).pose(t(60)).is_some());
    }

    #[test]
    fn outside_the_span_is_none() {
        let tr = two(20);
        assert!(tr.pose(t(-1)).is_none() && tr.pose(t(21)).is_none());
    }

    #[test]
    fn bad_sample_lists_are_rejected() {
        assert!(matches!(
            Trajectory::from_samples(vec![]),
            Err(TrajectoryError::NoSamples)
        ));
        let s = sample(0, [6_378_137.0, 0.0, 0.0], 0.0);
        for list in [vec![s, s], vec![sample(20, [1.0; 3], 0.0), s]] {
            assert!(matches!(
                Trajectory::from_samples(list),
                Err(TrajectoryError::NonIncreasingTime { index: 1 })
            ));
        }
    }

    #[test]
    fn debug_hides_coordinates() {
        let tr = two(20);
        let s = format!("{tr:?} {:?} {:?}", tr.samples()[0], tr.pose(t(10)).unwrap());
        assert!(!s.contains("6378137") && !s.contains("Vec3"), "{s}");
    }

    fn frame(msg: u8, payload: &[u8]) -> Vec<u8> {
        let mut f = vec![0xFF, 0x5A, msg, 0];
        f.extend((payload.len() as u16).to_le_bytes());
        f.extend(payload);
        f.extend(crc16(&f[2..]).to_le_bytes());
        f.push(0x33);
        f
    }

    /// Status 0x00a7: clock valid, UTC accurate, UTC status 2 (a time reference).
    fn utc(device_us: u32, tow_ms: u32, second: u8) -> Vec<u8> {
        let mut p = device_us.to_le_bytes().to_vec();
        p.extend(0x00a7u16.to_le_bytes());
        p.extend(2026u16.to_le_bytes());
        p.extend([12, 19, 0, 0, second]);
        p.extend(0u32.to_le_bytes());
        p.extend(tow_ms.to_le_bytes());
        p.extend([0u8; 12]);
        frame(2, &p)
    }

    fn nav(us: u32, lat_deg: f64, status: u32) -> Vec<u8> {
        let mut p = us.to_le_bytes().to_vec();
        p.extend([0u8; 24]); // velocity and its std
        p.extend(lat_deg.to_le_bytes());
        p.extend(110.25f64.to_le_bytes());
        p.extend(123.5f64.to_le_bytes());
        p.extend(26.0f32.to_le_bytes());
        p.extend([0u8; 12]);
        p.extend(status.to_le_bytes());
        frame(8, &p)
    }

    fn euler(us: u32, rpy: [f32; 3], status: u32) -> Vec<u8> {
        let mut p = us.to_le_bytes().to_vec();
        for v in rpy {
            p.extend(v.to_le_bytes());
        }
        p.extend([0u8; 12]);
        p.extend(status.to_le_bytes());
        frame(6, &p)
    }

    #[test]
    fn sbg_stream_pairs_filters_and_maps_to_gpst() {
        // ties 1 s apart; 2026-12-19 is a Saturday, GPST = UTC + 18 s
        let tow0 = (6 * 86_400 + 18) * 1000;
        let mut d = vec![9, 9]; // garbage before the first frame
        for i in 0..3u32 {
            d.extend(utc(1_000_000 * i, tow0 + 1000 * i, i as u8));
        }
        d.extend(nav(100_000, -6.5, 4));
        d.extend(euler(100_000, [0.0, 0.0, 0.5], 4));
        d.extend(euler(120_000, [0.0, 0.0, 0.5], 1)); // mode 1 pair
        d.extend(nav(120_000, -6.5, 1)); // EULER first: either order pairs
        d.extend(nav(140_000, -6.25, 4));
        d.extend(euler(140_000, [0.25, -0.125, 1.5], 4));
        d.extend(euler(180_000, [0.0, 0.0, 0.5], 4)); // no NAV partner
        let (tr, rep) = trajectory_from_sbg(&d[..]).unwrap();
        assert_eq!(
            (
                rep.nav,
                rep.euler,
                rep.paired,
                rep.dropped_mode,
                rep.unpaired,
                rep.accepted
            ),
            (3, 4, 3, 1, 1, 2)
        );
        assert_eq!((rep.clock.tie_points, rep.clock.leap_seconds), (3, 18));
        assert_eq!(tr.samples().len(), 2);

        let at = GpsTime::from_week_tow_ms(2449, tow0 + 140);
        let p = tr.pose(at).unwrap();
        let want = Geodetic {
            lat_rad: (-6.25f64).to_radians(),
            lon_rad: 110.25f64.to_radians(),
            h_m: 123.5 + 26.0,
        }
        .to_ecef();
        assert!(dist(&p.position, &want) < ROUNDTRIP_M);
        let rpy = [0.25f64, -0.125, 1.5];
        assert!(p.r_nb.angle_to(&Rot::from_rpy(rpy[0], rpy[1], rpy[2])) < ATTITUDE_RAD);
        // 40 ms between the two accepted samples: bridged, the mode-1 pair does not matter
        assert!(
            tr.pose(GpsTime::from_week_tow_ms(2449, tow0 + 120))
                .is_some()
        );
    }

    #[test]
    fn sbg_stream_errors() {
        assert!(matches!(
            trajectory_from_sbg(&[][..]),
            Err(TrajectoryError::Clock(_))
        ));
        let tow0 = (6 * 86_400 + 18) * 1000;
        let mut d = utc(0, tow0, 0);
        d.extend(nav(100_000, -6.5, 1));
        d.extend(euler(100_000, [0.0; 3], 1));
        assert!(matches!(
            trajectory_from_sbg(&d[..]),
            Err(TrajectoryError::NoSamples)
        ));
    }

    proptest! {
        #[test]
        fn interpolation_stays_between_the_endpoints(
            lat in -80.0f64..80.0, lon in -180.0f64..180.0,
            dx in -2.0f64..2.0, dy in -2.0f64..2.0, dz in -2.0f64..2.0,
            y0 in -180.0f64..180.0, y1 in -180.0f64..180.0,
            p0 in -80.0f64..80.0, p1 in -80.0f64..80.0,
            gap in 1i64..=50, frac in 0.0f64..=1.0,
        ) {
            let a = Geodetic { lat_rad: lat.to_radians(), lon_rad: lon.to_radians(), h_m: 100.0 }.to_ecef();
            let b = a + Vec3::new(dx, dy, dz);
            let att = |pitch: f64, yaw: f64| Rot::<Body, Ned>::from_rpy(0.1, pitch.to_radians(), yaw.to_radians());
            let tr = Trajectory::from_samples(vec![
                Sample { t: t(0), position: a, attitude: att(p0, y0) },
                Sample { t: t(gap), position: b, attitude: att(p1, y1) },
            ]).unwrap();
            let q = GpsTime::from_ns(t(0).as_ns() + (frac * (gap * MS) as f64) as i64);
            let p = tr.pose(q).unwrap();
            prop_assert!(dist(&p.position, &a) + dist(&p.position, &b) - dist(&a, &b) < ROUNDTRIP_M);
            let total = tr.samples()[0].attitude.angle_to(&tr.samples()[1].attitude);
            prop_assert!(p.r_nb.angle_to(&tr.samples()[0].attitude) <= total + ATTITUDE_RAD);
            prop_assert!(p.r_nb.angle_to(&tr.samples()[1].attitude) <= total + ATTITUDE_RAD);
        }
    }
}
