//! Typed frames: a vector or rotation carries its frame in its type, so a mix-up does not compile.
use std::marker::PhantomData;
use std::ops::{Add, Mul, Neg, Sub};

use nalgebra::{Matrix3, Rotation3, UnitQuaternion, Vector3};

/// LiDAR sensor frame (Hesai: Z spin axis, Y azimuth 0, X right).
pub enum Sensor {}
/// Vehicle body frame, FRD (x forward, y right, z down).
pub enum Body {}
/// Local navigation frame, NED (x north, y east, z down).
pub enum Ned {}
/// Earth-centred earth-fixed frame, WGS84.
pub enum Ecef {}

/// A 3-vector expressed in frame `F`.
///
/// Adding vectors of different frames does not compile:
/// ```compile_fail
/// use rustation_geo::{Body, Sensor, Vec3};
/// let _ = Vec3::<Body>::new(1.0, 0.0, 0.0) + Vec3::<Sensor>::new(1.0, 0.0, 0.0);
/// ```
pub struct Vec3<F>(Vector3<f64>, PhantomData<fn() -> F>);

impl<F> Clone for Vec3<F> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<F> Copy for Vec3<F> {}
impl<F> std::fmt::Debug for Vec3<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Vec3({}, {}, {})", self.0.x, self.0.y, self.0.z)
    }
}

impl<F> Vec3<F> {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self(Vector3::new(x, y, z), PhantomData)
    }
    pub fn x(&self) -> f64 {
        self.0.x
    }
    pub fn y(&self) -> f64 {
        self.0.y
    }
    pub fn z(&self) -> f64 {
        self.0.z
    }
    pub fn norm(&self) -> f64 {
        self.0.norm()
    }
}

impl<F> Add for Vec3<F> {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0, PhantomData)
    }
}
impl<F> Sub for Vec3<F> {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0, PhantomData)
    }
}
impl<F> Neg for Vec3<F> {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0, PhantomData)
    }
}

/// Rotation that maps coordinates in frame `From` to coordinates in frame `To`.
///
/// Applying it to a vector of another frame does not compile:
/// ```compile_fail
/// use rustation_geo::{Body, Ned, Rot, Sensor, Vec3};
/// let r = Rot::<Body, Ned>::from_rpy(0.0, 0.0, 0.0);
/// let _ = r * Vec3::<Sensor>::new(1.0, 0.0, 0.0);
/// ```
pub struct Rot<From, To>(UnitQuaternion<f64>, PhantomData<fn(From) -> To>);

impl<A, B> Clone for Rot<A, B> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<A, B> Copy for Rot<A, B> {}
impl<A, B> std::fmt::Debug for Rot<A, B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Rot({:?})", self.0.coords)
    }
}

impl<A, B> Rot<A, B> {
    pub(crate) fn from_unit_quaternion(q: UnitQuaternion<f64>) -> Self {
        Self(q, PhantomData)
    }

    /// `m` must be a proper rotation matrix; callers inside the crate build it from orthonormal columns.
    pub(crate) fn from_matrix(m: Matrix3<f64>) -> Self {
        Self::from_unit_quaternion(UnitQuaternion::from_rotation_matrix(
            &Rotation3::from_matrix_unchecked(m),
        ))
    }

    pub fn inverse(&self) -> Rot<B, A> {
        Rot::from_unit_quaternion(self.0.inverse())
    }

    /// Spherical interpolation along the shortest arc, `t` in `[0, 1]`.
    pub(crate) fn slerp(&self, other: &Self, t: f64) -> Self {
        // shortcut: try_slerp fails only for rotations 180 degrees apart, where the path is undefined;
        // impossible between 50 Hz EKF samples. Handle it properly if slerp is used on sparse attitudes.
        match self.0.try_slerp(&other.0, t, f64::EPSILON) {
            Some(q) => Self::from_unit_quaternion(q),
            None if t < 0.5 => *self,
            None => *other,
        }
    }

    /// Smallest rotation angle between two rotations, radians.
    #[cfg(test)]
    pub(crate) fn angle_to(&self, other: &Self) -> f64 {
        self.0.angle_to(&other.0)
    }

    /// The 3x3 rotation matrix, `v_to = M * v_from`.
    pub fn matrix(&self) -> Matrix3<f64> {
        self.0.to_rotation_matrix().into_inner()
    }
}

impl<A, B, C> Mul<Rot<A, B>> for Rot<B, C> {
    type Output = Rot<A, C>;
    fn mul(self, rhs: Rot<A, B>) -> Rot<A, C> {
        Rot::from_unit_quaternion(self.0 * rhs.0)
    }
}

impl<A, B> Mul<Vec3<A>> for Rot<A, B> {
    type Output = Vec3<B>;
    fn mul(self, v: Vec3<A>) -> Vec3<B> {
        Vec3(self.0 * v.0, PhantomData)
    }
}

/// `Rz(yaw) * Ry(pitch) * Rx(roll)`, radians.
pub(crate) fn rpy_quaternion(roll: f64, pitch: f64, yaw: f64) -> UnitQuaternion<f64> {
    UnitQuaternion::from_euler_angles(roll, pitch, yaw)
}

impl Rot<Body, Ned> {
    /// Attitude `R_nb = Rz(yaw) * Ry(pitch) * Rx(roll)`, radians. See `docs/frames.md`.
    pub fn from_rpy(roll: f64, pitch: f64, yaw: f64) -> Self {
        Self::from_unit_quaternion(rpy_quaternion(roll, pitch, yaw))
    }
}

impl Rot<Body, Body> {
    /// Small correction `Rz(yaw) * Ry(pitch) * Rx(roll)` applied in the body frame, radians.
    pub fn from_delta_rpy(roll: f64, pitch: f64, yaw: f64) -> Self {
        Self::from_unit_quaternion(rpy_quaternion(roll, pitch, yaw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::ROTATION;
    use proptest::prelude::*;
    use std::f64::consts::FRAC_PI_2;

    fn ned(v: Vec3<Ned>, x: f64, y: f64, z: f64) {
        assert!((v.x() - x).abs() < ROTATION, "x {v:?}");
        assert!((v.y() - y).abs() < ROTATION, "y {v:?}");
        assert!((v.z() - z).abs() < ROTATION, "z {v:?}");
    }

    #[test]
    fn yaw_90_points_body_x_east() {
        ned(
            Rot::<Body, Ned>::from_rpy(0.0, 0.0, FRAC_PI_2) * Vec3::new(1.0, 0.0, 0.0),
            0.0,
            1.0,
            0.0,
        );
    }

    #[test]
    fn pitch_up_10_deg_gives_negative_down_component() {
        let p = 10.0_f64.to_radians();
        ned(
            Rot::<Body, Ned>::from_rpy(0.0, p, 0.0) * Vec3::new(1.0, 0.0, 0.0),
            p.cos(),
            0.0,
            -p.sin(),
        );
    }

    #[test]
    fn roll_90_points_body_y_down() {
        ned(
            Rot::<Body, Ned>::from_rpy(FRAC_PI_2, 0.0, 0.0) * Vec3::new(0.0, 1.0, 0.0),
            0.0,
            0.0,
            1.0,
        );
    }

    fn rz(a: f64) -> Matrix3<f64> {
        Matrix3::new(a.cos(), -a.sin(), 0.0, a.sin(), a.cos(), 0.0, 0.0, 0.0, 1.0)
    }
    fn ry(a: f64) -> Matrix3<f64> {
        Matrix3::new(a.cos(), 0.0, a.sin(), 0.0, 1.0, 0.0, -a.sin(), 0.0, a.cos())
    }
    fn rx(a: f64) -> Matrix3<f64> {
        Matrix3::new(1.0, 0.0, 0.0, 0.0, a.cos(), -a.sin(), 0.0, a.sin(), a.cos())
    }

    proptest! {
        #[test]
        fn from_rpy_is_rz_ry_rx(roll in -3.1f64..3.1, pitch in -1.5f64..1.5, yaw in -3.1f64..3.1) {
            let m = Rot::<Body, Ned>::from_rpy(roll, pitch, yaw).matrix();
            prop_assert!((m - rz(yaw) * ry(pitch) * rx(roll)).amax() < ROTATION);
        }

        #[test]
        fn compose_and_inverse(r1 in -3.1f64..3.1, p1 in -1.5f64..1.5, y1 in -3.1f64..3.1,
                               r2 in -3.1f64..3.1, p2 in -1.5f64..1.5, y2 in -3.1f64..3.1) {
            let a = Rot::<Body, Ned>::from_rpy(r1, p1, y1);
            let b = Rot::<Body, Ned>::from_rpy(r2, p2, y2).inverse();
            let _: Rot<Body, Body> = b * a; // frames line up at compile time
            prop_assert!(((b * a).matrix() - b.matrix() * a.matrix()).amax() < ROTATION);
            let id: Rot<Body, Body> = a.inverse() * a;
            prop_assert!((id.matrix() - Matrix3::identity()).amax() < ROTATION);
        }
    }
}
