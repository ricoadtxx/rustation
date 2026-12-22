//! SBET (navigation) and smrmsg (accuracy) writer, plus minimal readers for tests. Layout, units and
//! the `asumsi` items: `docs/research/sbet.md`.
//!
//! SBET: no header, little-endian `f64` records of 17 values (136 bytes): time (GPS seconds of week),
//! latitude, longitude (rad), ellipsoid height (m), velocity north/east/down (m/s), roll, pitch,
//! heading (rad), wander angle (rad, always 0 here), body acceleration (m/s^2), body angular rate
//! (rad/s). The reference point is the IMU.
//! smrmsg: records of 10 values (80 bytes): time, position RMS north/east/down (m), velocity RMS
//! north/east/down (m/s), roll/pitch/heading RMS (arc-minutes).
use std::io::{Read, Write};

use rustation_geo::wgs84::{Geodetic, ecef_to_geodetic};
use rustation_geo::{Body, Ecef, Ned, Rot, Sample, Trajectory, TrajectoryError, Vec3};
use rustation_time::GpsTime;

use crate::error::InsError;
use crate::imu::ImuSample;
use crate::smooth::{Smoothed, r_ne, rpy};

pub const SBET_RECORD_BYTES: usize = 17 * 8;
pub const SMRMSG_RECORD_BYTES: usize = 10 * 8;
const ARCMIN_PER_RAD: f64 = 180.0 * 60.0 / std::f64::consts::PI;
const TWO_PI: f64 = std::f64::consts::TAU;

/// One SBET record, in file units.
#[derive(Clone, Copy, PartialEq)]
pub struct SbetRecord {
    pub sow_s: f64,
    pub lat_rad: f64,
    pub lon_rad: f64,
    pub h_m: f64,
    pub vel_ned_mps: [f64; 3],
    pub roll_rad: f64,
    pub pitch_rad: f64,
    /// True heading, `[0, 2 pi)`.
    pub heading_rad: f64,
    pub wander_rad: f64,
    pub accel_b_mps2: [f64; 3],
    pub rate_b_radps: [f64; 3],
}

/// One smrmsg record, in file units.
#[derive(Clone, Copy, PartialEq)]
pub struct SmrmsgRecord {
    pub sow_s: f64,
    pub pos_ned_m: [f64; 3],
    pub vel_ned_mps: [f64; 3],
    /// Roll, pitch, heading, arc-minutes.
    pub att_rph_arcmin: [f64; 3],
}

// Sensitive: a record is a position.
impl std::fmt::Debug for SbetRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SbetRecord(t={} s, <redacted>)", self.sow_s)
    }
}
impl std::fmt::Debug for SmrmsgRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SmrmsgRecord(t={} s)", self.sow_s)
    }
}

impl SbetRecord {
    fn to_array(self) -> [f64; 17] {
        let (v, a, g) = (self.vel_ned_mps, self.accel_b_mps2, self.rate_b_radps);
        [
            self.sow_s,
            self.lat_rad,
            self.lon_rad,
            self.h_m,
            v[0],
            v[1],
            v[2],
            self.roll_rad,
            self.pitch_rad,
            self.heading_rad,
            self.wander_rad,
            a[0],
            a[1],
            a[2],
            g[0],
            g[1],
            g[2],
        ]
    }
    fn from_array(x: [f64; 17]) -> Self {
        Self {
            sow_s: x[0],
            lat_rad: x[1],
            lon_rad: x[2],
            h_m: x[3],
            vel_ned_mps: [x[4], x[5], x[6]],
            roll_rad: x[7],
            pitch_rad: x[8],
            heading_rad: x[9],
            wander_rad: x[10],
            accel_b_mps2: [x[11], x[12], x[13]],
            rate_b_radps: [x[14], x[15], x[16]],
        }
    }
}

impl SmrmsgRecord {
    fn to_array(self) -> [f64; 10] {
        let (p, v, a) = (self.pos_ned_m, self.vel_ned_mps, self.att_rph_arcmin);
        [
            self.sow_s, p[0], p[1], p[2], v[0], v[1], v[2], a[0], a[1], a[2],
        ]
    }
    fn from_array(x: [f64; 10]) -> Self {
        Self {
            sow_s: x[0],
            pos_ned_m: [x[1], x[2], x[3]],
            vel_ned_mps: [x[4], x[5], x[6]],
            att_rph_arcmin: [x[7], x[8], x[9]],
        }
    }
}

/// Seconds of week, or `WeekCrossing` when `t` is not in `week`.
fn sow(t: GpsTime, week: i64) -> Result<f64, InsError> {
    let (w, s) = t.week_sow();
    if w == week {
        Ok(s)
    } else {
        Err(InsError::WeekCrossing)
    }
}

fn put<W: Write>(w: &mut W, x: &[f64]) -> Result<(), InsError> {
    let mut buf = Vec::with_capacity(x.len() * 8);
    for v in x {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    w.write_all(&buf).map_err(InsError::Io)
}

/// Write the smoothed trajectory at IMU rate as SBET; returns the record count.
///
/// `imu` holds the samples the filter ran on: each smoothed sample must have an IMU sample at the same
/// time (`ImuMismatch` otherwise). Body acceleration and angular rate are the IMU sample minus the
/// estimated bias (specific force, rate relative to inertial space), in the body frame (FRD). All
/// times must lie in one GPS week (`WeekCrossing`).
pub fn write_sbet<W: Write>(
    w: &mut W,
    sm: &Smoothed,
    imu: &[ImuSample],
) -> Result<usize, InsError> {
    let (Some(a), Some(b)) = (sm.nav.first(), sm.nav.last()) else {
        return Ok(0);
    };
    let week = a.t.week_sow().0;
    sow(b.t, week)?;
    let tail = imu
        .get(imu.partition_point(|s| s.t < a.t)..)
        .unwrap_or_default();
    if let Some(i) = (0..sm.nav.len()).find(|&i| match (sm.nav.get(i), tail.get(i)) {
        (Some(x), Some(s)) => s.t != x.t,
        _ => true,
    }) {
        return Err(InsError::ImuMismatch { index: i });
    }
    for (x, s) in sm.nav.iter().zip(tail) {
        let g = ecef_to_geodetic(&Vec3::<Ecef>::new(x.r_e.x, x.r_e.y, x.r_e.z));
        let r = r_ne(&x.r_e);
        let [roll, pitch, heading] = rpy(&(r.transpose() * x.c_eb));
        let v = r.transpose() * x.v_e;
        let f = nalgebra::Vector3::from(s.accel) - x.ba;
        let om = nalgebra::Vector3::from(s.gyro) - x.bg;
        let rec = SbetRecord {
            sow_s: sow(x.t, week)?,
            lat_rad: g.lat_rad,
            lon_rad: g.lon_rad,
            h_m: g.h_m,
            vel_ned_mps: [v.x, v.y, v.z],
            roll_rad: roll,
            pitch_rad: pitch,
            // rem_euclid of a tiny negative angle rounds to exactly 2 pi: keep [0, 2 pi)
            heading_rad: Some(heading.rem_euclid(TWO_PI))
                .filter(|h| *h < TWO_PI)
                .unwrap_or(0.0),
            wander_rad: 0.0,
            accel_b_mps2: [f.x, f.y, f.z],
            rate_b_radps: [om.x, om.y, om.z],
        };
        put(w, &rec.to_array())?;
    }
    Ok(sm.nav.len())
}

/// Write the smoothed 1-sigma values at the smoother epochs (updates and nodes) as smrmsg; returns
/// the record count. Roll/pitch/heading are in arc-minutes.
pub fn write_smrmsg<W: Write>(w: &mut W, sm: &Smoothed) -> Result<usize, InsError> {
    let Some(a) = sm.epochs.first() else {
        return Ok(0);
    };
    let week = a.t.week_sow().0;
    for e in &sm.epochs {
        let g = &e.sigma;
        let rec = SmrmsgRecord {
            sow_s: sow(e.t, week)?,
            pos_ned_m: g.pos_ned_m,
            vel_ned_mps: g.vel_ned_mps,
            att_rph_arcmin: g.att_rph_rad.map(|a| a * ARCMIN_PER_RAD),
        };
        put(w, &rec.to_array())?;
    }
    Ok(sm.epochs.len())
}

/// Read whole `N`-value records until the end of the stream; a cut-off record is an error.
fn read_records<R: Read, const N: usize>(mut r: R) -> Result<Vec<[f64; N]>, InsError> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; N * 8];
    loop {
        let mut got = 0;
        while got < buf.len() {
            match r.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) => return Err(InsError::Io(e)),
            }
        }
        if got == 0 {
            return Ok(out);
        }
        if got < buf.len() {
            return Err(InsError::Io(std::io::ErrorKind::UnexpectedEof.into()));
        }
        let mut x = [0.0; N];
        for (v, c) in x.iter_mut().zip(buf.as_chunks::<8>().0) {
            *v = f64::from_le_bytes(*c);
        }
        out.push(x);
    }
}

pub fn read_sbet<R: Read>(r: R) -> Result<Vec<SbetRecord>, InsError> {
    Ok(read_records::<_, 17>(r)?
        .into_iter()
        .map(SbetRecord::from_array)
        .collect())
}

const SECONDS_PER_WEEK: i64 = 604_800;
const NS_PER_S: i64 = 1_000_000_000;

/// Why SBET records cannot be used as a trajectory.
#[derive(Debug)]
pub enum SbetTrajectoryError {
    NoRecords,
    /// A time outside `[0, 604800)`.
    NotSecondOfWeek,
    Trajectory(TrajectoryError),
}

impl std::fmt::Display for SbetTrajectoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoRecords => f.write_str("no records"),
            Self::NotSecondOfWeek => f.write_str("time is not a second of week in [0, 604800)"),
            Self::Trajectory(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SbetTrajectoryError {}

/// Trajectory from SBET records. SBET time is seconds of week: the week is the one that puts the
/// first record closest to `near` (the start of the flight's `.sbg`; handles a start near a week
/// boundary).
pub fn sbet_trajectory(
    recs: &[SbetRecord],
    near: GpsTime,
) -> Result<Trajectory, SbetTrajectoryError> {
    let first = recs.first().ok_or(SbetTrajectoryError::NoRecords)?;
    if !recs
        .iter()
        .all(|r| (0.0..SECONDS_PER_WEEK as f64).contains(&r.sow_s))
    {
        return Err(SbetTrajectoryError::NotSecondOfWeek);
    }
    let at = |week: i64, sow: f64| {
        GpsTime::from_ns(
            week.saturating_mul(SECONDS_PER_WEEK)
                .saturating_mul(NS_PER_S)
                .saturating_add((sow * NS_PER_S as f64).round() as i64),
        )
    };
    let w0 = near.week_sow().0;
    let week = (w0 - 1..=w0 + 1)
        .min_by_key(|&w| (at(w, first.sow_s).as_ns() - near.as_ns()).abs())
        .unwrap_or(w0);
    let samples = recs
        .iter()
        .map(|r| Sample {
            t: at(week, r.sow_s),
            position: Geodetic {
                lat_rad: r.lat_rad,
                lon_rad: r.lon_rad,
                h_m: r.h_m,
            }
            .to_ecef(),
            attitude: Rot::<Body, Ned>::from_rpy(r.roll_rad, r.pitch_rad, r.heading_rad),
        })
        .collect();
    Trajectory::from_samples(samples).map_err(SbetTrajectoryError::Trajectory)
}

pub fn read_smrmsg<R: Read>(r: R) -> Result<Vec<SmrmsgRecord>, InsError> {
    Ok(read_records::<_, 10>(r)?
        .into_iter()
        .map(SmrmsgRecord::from_array)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mech::NavSample;
    use crate::smooth::{Separation, Sigma, SmoothEpoch, Stat};
    use nalgebra::{Matrix3, Vector3};

    const W: i64 = 2400;

    fn t(ms: i64) -> GpsTime {
        GpsTime::from_week_tow_ms(W, (100_000 + ms) as u32)
    }

    fn zero() -> Stat {
        Stat {
            median_abs: 0.0,
            rms: 0.0,
            max_abs: 0.0,
        }
    }

    /// Level platform at (lat, lon, h), heading `psi` (FRD body), moving `v_ned`.
    fn sample(ms: i64, lat: f64, lon: f64, psi: f64, v_ned: [f64; 3]) -> NavSample {
        let r_e = Geodetic {
            lat_rad: lat,
            lon_rad: lon,
            h_m: 123.0,
        }
        .to_ecef();
        let r = Rot::<Ned, Ecef>::at(lat, lon).matrix();
        let c_nb = Matrix3::new(
            psi.cos(),
            -psi.sin(),
            0.0,
            psi.sin(),
            psi.cos(),
            0.0,
            0.0,
            0.0,
            1.0,
        );
        NavSample {
            t: t(ms),
            r_e: Vector3::new(r_e.x(), r_e.y(), r_e.z()),
            v_e: r * Vector3::from(v_ned),
            c_eb: r * c_nb,
            ba: Vector3::new(0.1, 0.0, 0.0),
            bg: Vector3::new(0.0, 0.0, 0.001),
        }
    }

    fn smoothed(nav: Vec<NavSample>, epochs: Vec<SmoothEpoch>) -> Smoothed {
        Smoothed {
            nav,
            epochs,
            separation: Separation {
                horizontal_m: zero(),
                vertical_m: zero(),
                att_rad: [zero(); 3],
            },
        }
    }

    fn imu_for(nav: &[NavSample]) -> Vec<ImuSample> {
        // one extra sample before the first smoothed one, as in the filter
        std::iter::once(ImuSample {
            t: t(-5),
            accel: [0.0; 3],
            gyro: [0.0; 3],
        })
        .chain(nav.iter().map(|x| ImuSample {
            t: x.t,
            accel: [1.1, 2.0, -9.8],
            gyro: [0.01, 0.02, 0.031],
        }))
        .collect()
    }

    fn epoch(nav: &NavSample) -> SmoothEpoch {
        SmoothEpoch {
            t: nav.t,
            s: Default::default(),
            p: Default::default(),
            sigma: Sigma {
                pos_ned_m: [0.01, 0.02, 0.03],
                vel_ned_mps: [0.001, 0.002, 0.003],
                att_rph_rad: [1e-4, 2e-4, 3e-4],
            },
        }
    }

    #[test]
    fn roundtrip_and_conventions() {
        let (lat, lon) = (-0.12, 1.9);
        // level, heading east, moving east at 5 m/s
        let nav = vec![
            sample(0, lat, lon, std::f64::consts::FRAC_PI_2, [0.0, 5.0, 0.0]),
            sample(5, lat, lon, -std::f64::consts::FRAC_PI_2, [1.0, 0.0, 0.5]),
        ];
        let imu = imu_for(&nav);
        let sm = smoothed(nav.clone(), vec![epoch(&nav[0])]);
        let mut buf = Vec::new();
        assert_eq!(write_sbet(&mut buf, &sm, &imu).unwrap(), 2);
        assert_eq!(buf.len(), 2 * SBET_RECORD_BYTES);
        assert_eq!(SBET_RECORD_BYTES, 136);
        let r = read_sbet(buf.as_slice()).unwrap();
        let (a, b) = (r[0], r[1]);
        assert!((a.sow_s - 100.0).abs() < 1e-9 && (b.sow_s - 100.005).abs() < 1e-9);
        assert!((a.lat_rad - lat).abs() < 1e-12 && (a.lon_rad - lon).abs() < 1e-12);
        assert!((a.h_m - 123.0).abs() < 1e-6);
        // east heading is +90 deg; west is -90 deg wrapped to 270 deg
        assert!((a.heading_rad - 90f64.to_radians()).abs() < 1e-12);
        assert!((b.heading_rad - 270f64.to_radians()).abs() < 1e-12);
        assert!(a.roll_rad.abs() < 1e-12 && a.pitch_rad.abs() < 1e-12);
        assert!((a.vel_ned_mps[1] - 5.0).abs() < 1e-9 && a.vel_ned_mps[0].abs() < 1e-9);
        assert!((b.vel_ned_mps[0] - 1.0).abs() < 1e-9 && (b.vel_ned_mps[2] - 0.5).abs() < 1e-9);
        assert_eq!(a.wander_rad, 0.0);
        // bias-corrected IMU sample
        assert!((a.accel_b_mps2[0] - 1.0).abs() < 1e-12 && (a.accel_b_mps2[2] + 9.8).abs() < 1e-12);
        assert!((a.rate_b_radps[2] - 0.030).abs() < 1e-12);

        let mut sb = Vec::new();
        assert_eq!(write_smrmsg(&mut sb, &sm).unwrap(), 1);
        assert_eq!(sb.len(), SMRMSG_RECORD_BYTES);
        let m = read_smrmsg(sb.as_slice()).unwrap()[0];
        assert_eq!(m.pos_ned_m, [0.01, 0.02, 0.03]);
        assert!((m.att_rph_arcmin[0] - 1e-4 * 180.0 * 60.0 / std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn week_crossing_is_a_typed_error() {
        let mut late = sample(5, 0.1, 0.1, 0.0, [0.0; 3]);
        late.t = GpsTime::from_week_tow_ms(W + 1, 5);
        let nav = vec![sample(0, 0.1, 0.1, 0.0, [0.0; 3]), late];
        let imu = imu_for(&nav);
        let sm = smoothed(nav, vec![]);
        assert!(matches!(
            write_sbet(&mut Vec::new(), &sm, &imu),
            Err(InsError::WeekCrossing)
        ));
    }

    #[test]
    fn missing_imu_sample_is_a_typed_error() {
        let nav = vec![
            sample(0, 0.1, 0.1, 0.0, [0.0; 3]),
            sample(5, 0.1, 0.1, 0.0, [0.0; 3]),
        ];
        let mut imu = imu_for(&nav);
        imu.pop();
        let sm = smoothed(nav, vec![]);
        assert!(matches!(
            write_sbet(&mut Vec::new(), &sm, &imu),
            Err(InsError::ImuMismatch { index: 1 })
        ));
    }

    #[test]
    fn cut_off_record_is_an_error() {
        assert!(read_sbet(&[0u8; 100][..]).is_err());
        assert!(read_sbet(&[][..]).unwrap().is_empty());
    }

    #[test]
    fn sbet_time_takes_the_week_nearest_the_flight() {
        let rec = |sow_s| {
            let mut x = [0.0; 17];
            x[0] = sow_s;
            SbetRecord::from_array(x)
        };
        let week = 2_000 * SECONDS_PER_WEEK * NS_PER_S;
        // the .sbg starts just before the week ends, the SBET just after
        let near = GpsTime::from_ns(week - NS_PER_S);
        let t = sbet_trajectory(&[rec(1.0), rec(2.0)], near).unwrap();
        assert_eq!(t.span().0.as_ns(), week + NS_PER_S);
        assert!(matches!(
            sbet_trajectory(&[], near),
            Err(SbetTrajectoryError::NoRecords)
        ));
        assert!(matches!(
            sbet_trajectory(&[rec(604_800.0)], near),
            Err(SbetTrajectoryError::NotSecondOfWeek)
        ));
    }
}
