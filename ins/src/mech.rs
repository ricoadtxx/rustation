//! Strapdown mechanization in the ECEF frame (Groves 2013, §5.4 and §2.4.3). Frames are in
//! `docs/frames.md`: `c_eb` maps body (FRD) coordinates to ECEF, `r_e`/`v_e` are ECEF position and
//! the velocity of the IMU relative to the rotating Earth, resolved in ECEF.
use nalgebra::{Matrix3, Vector3};
use rustation_time::GpsTime;

use crate::tolerance::SMALL_ANGLE_RAD;

/// Earth rotation rate, rad/s (WGS84 / IERS value used by Groves 2013 Table 2.1).
pub const OMEGA_IE: f64 = 7.292_115e-5;
/// Earth gravitational constant GM, m^3/s^2 (WGS84).
const GM: f64 = 3.986_004_418e14;
/// Second zonal harmonic (Groves 2013 §2.4.3).
const J2: f64 = 1.082_627e-3;
/// Equatorial radius, m (WGS84 a).
const R0: f64 = 6_378_137.0;
const NS_PER_S: f64 = 1e9;

/// Navigation state at one time. Position is sensitive: `Debug` prints the time only.
#[derive(Clone, Copy)]
pub struct NavSample {
    pub t: GpsTime,
    /// IMU position, ECEF, metres.
    pub r_e: Vector3<f64>,
    /// Velocity relative to the Earth, ECEF, m/s.
    pub v_e: Vector3<f64>,
    /// Attitude: rotation matrix body (FRD) to ECEF.
    pub c_eb: Matrix3<f64>,
    /// Accelerometer bias estimate, m/s^2 (body).
    pub ba: Vector3<f64>,
    /// Gyro bias estimate, rad/s (body).
    pub bg: Vector3<f64>,
}

impl std::fmt::Debug for NavSample {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NavSample(t={} ns, <redacted>)", self.t.as_ns())
    }
}

pub(crate) fn skew(v: &Vector3<f64>) -> Matrix3<f64> {
    Matrix3::new(0.0, -v.z, v.y, v.z, 0.0, -v.x, -v.y, v.x, 0.0)
}

pub(crate) fn omega_ie() -> Vector3<f64> {
    Vector3::new(0.0, 0.0, OMEGA_IE)
}

/// Rotation matrix of the rotation vector `v` (Rodrigues).
pub(crate) fn exp_so3(v: &Vector3<f64>) -> Matrix3<f64> {
    let th2 = v.norm_squared();
    let k = skew(v);
    let (a, b) = if th2.sqrt() < SMALL_ANGLE_RAD {
        (1.0 - th2 / 6.0, 0.5 - th2 / 24.0)
    } else {
        let th = th2.sqrt();
        (th.sin() / th, 2.0 * (th / 2.0).sin().powi(2) / th2)
    };
    Matrix3::identity() + k * a + k * k * b
}

/// Gravity (gravitation plus centrifugal) in ECEF at `r`, m/s^2. Gravitation with the J2 term, as
/// in Groves 2013 §2.4.3: `-mu/|r|^3 * (r + 1.5 J2 (R0/|r|)^2 * (x(1-5s), y(1-5s), z(3-5s)))`, `s = (z/|r|)^2`;
/// centrifugal `omega^2 (x, y, 0)`.
pub fn gravity(r: &Vector3<f64>) -> Vector3<f64> {
    let rn = r.norm();
    let k = 1.5 * J2 * (R0 / rn).powi(2);
    let s = 5.0 * (r.z / rn).powi(2);
    let g = -GM / rn.powi(3)
        * Vector3::new(
            r.x * (1.0 + k * (1.0 - s)),
            r.y * (1.0 + k * (1.0 - s)),
            r.z * (1.0 + k * (3.0 - s)),
        );
    g + OMEGA_IE * OMEGA_IE * Vector3::new(r.x, r.y, 0.0)
}

/// Gravity gradient `d g / d r` (point mass term and centrifugal term; J2 ignored: its gradient is
/// 1e-3 of the point-mass one and only enters the error dynamics).
pub(crate) fn gravity_gradient(r: &Vector3<f64>) -> Matrix3<f64> {
    let rn = r.norm();
    let u = r / rn;
    let om = skew(&omega_ie());
    -GM / rn.powi(3) * (Matrix3::identity() - 3.0 * u * u.transpose()) - om * om
}

/// Advance `s` to time `t` with one IMU sample held over the interval (specific force `accel`,
/// angular rate `gyro`, both raw: the state biases are subtracted here).
///
/// Attitude: `C(+) = exp(-w_ie dt) C(-) exp((w_ib - b_g) dt)`, exact for constant rates. Specific
/// force is resolved with the mid-interval attitude. Velocity: `v += (C f + g - 2 w_ie x v) dt`;
/// position by the trapezoid rule.
// shortcut: no coning or sculling compensation; at 200 Hz the error is far below the GNSS noise
// for a UAV, upgrade if the 4d comparison shows an attitude-rate dependent error.
pub(crate) fn step(s: &NavSample, accel: [f64; 3], gyro: [f64; 3], t: GpsTime) -> NavSample {
    let dt = (t.as_ns() - s.t.as_ns()) as f64 / NS_PER_S;
    let f_b = Vector3::from(accel) - s.ba;
    let alpha = (Vector3::from(gyro) - s.bg) * dt;
    let w_ie = omega_ie();
    let c_mid = exp_so3(&(-w_ie * (dt / 2.0))) * s.c_eb * exp_so3(&(alpha / 2.0));
    let a = c_mid * f_b + gravity(&s.r_e) - 2.0 * w_ie.cross(&s.v_e);
    let v_e = s.v_e + a * dt;
    NavSample {
        t,
        r_e: s.r_e + (s.v_e + v_e) * (0.5 * dt),
        v_e,
        c_eb: exp_so3(&(-w_ie * dt)) * s.c_eb * exp_so3(&alpha),
        ba: s.ba,
        bg: s.bg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::{GRAVITY_MPS2, STATIC_DRIFT_M};

    fn t(ms: i64) -> GpsTime {
        GpsTime::from_ns(1_000_000_000_000_000_000 + ms * 1_000_000)
    }

    #[test]
    fn exp_so3_matches_axis_angle() {
        let r = exp_so3(&Vector3::new(0.0, 0.0, std::f64::consts::FRAC_PI_2));
        let x = r * Vector3::new(1.0, 0.0, 0.0);
        assert!((x - Vector3::new(0.0, 1.0, 0.0)).norm() < 1e-15);
        // both branches match I + [v]x to second order around the switch
        for k in [0.5, 2.0] {
            let v = Vector3::new(SMALL_ANGLE_RAD * k, 0.0, 0.0);
            assert!((exp_so3(&v) - Matrix3::identity() - skew(&v)).amax() < 1e-15);
        }
        assert!((exp_so3(&Vector3::zeros()) - Matrix3::identity()).amax() < 1e-15);
    }

    #[test]
    fn gravity_matches_normal_gravity_at_equator_and_pole() {
        // WGS84 normal gravity (Somigliana): 9.7803253359 equator, 9.8321849378 pole, surface.
        let eq = gravity(&Vector3::new(R0, 0.0, 0.0)).norm();
        assert!((eq - 9.780_325_335_9).abs() < GRAVITY_MPS2, "equator {eq}");
        let b = R0 * (1.0 - 1.0 / 298.257_223_563);
        let pole = gravity(&Vector3::new(0.0, 0.0, b));
        assert!((pole.norm() - 9.832_184_937_8).abs() < GRAVITY_MPS2);
        assert!(pole.z < 0.0, "gravity points to the centre");
    }

    #[test]
    fn static_imu_stays_put_for_60_s() {
        // synthetic place; body = ECEF axes, so the gyro reads the Earth rate and the
        // accelerometer reads -gravity
        let r = Vector3::new(6_378_137.0 * 0.9, 6_378_137.0 * 0.4, 600_000.0);
        let mut s = NavSample {
            t: t(0),
            r_e: r,
            v_e: Vector3::zeros(),
            c_eb: Matrix3::identity(),
            ba: Vector3::zeros(),
            bg: Vector3::zeros(),
        };
        let f = -gravity(&r);
        let w = omega_ie();
        for i in 1..=12_000 {
            s = step(&s, [f.x, f.y, f.z], [w.x, w.y, w.z], t(i * 5));
        }
        assert!((s.r_e - r).norm() < STATIC_DRIFT_M);
        assert!(s.v_e.norm() < STATIC_DRIFT_M);
        let d = (s.c_eb - Matrix3::identity()).amax();
        assert!(d < 1e-10, "{d} {}", (s.r_e - r).norm());
    }
}
