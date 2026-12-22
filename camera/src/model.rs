//! Camera frame, mounting and pinhole projection with radial-tangential distortion.
//! Formulas and frames: `docs/frames.md`.

use std::f64::consts::FRAC_PI_2;
use std::fmt;

use rustation_geo::{AxisMap, Body, Ecef, Pose, Rot, Vec3};
use rustation_parse::calib::{CameraCalibration, Mounting};

use crate::CameraError;
use crate::tolerance::MIN_DEPTH_M;

/// Camera frame: x right in the image, y down, z forward (optical axis).
pub enum Camera {}

/// Step and end of the search for the radius where radial distortion folds back, in normalised
/// image coordinates (`X / Z`). 10 is 84 degrees off axis, past any frame lens.
const FOLD_STEP: f64 = 1e-3;
const FOLD_MAX: f64 = 10.0;

/// How the mounting boresight of the `.camera` is used on top of the axis map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boresight {
    /// Axis map only.
    Ignored,
    /// Each angle minus its nearest multiple of 90 degrees (the axis map carries the large part).
    Small,
    /// `Small` with the sign of each angle reversed: the measured convention, see
    /// [`QUBE640_BORESIGHT`].
    SmallNegated,
    /// The angles as written (the axis map is then whatever remains).
    Full,
}

/// Nominal camera-to-body axis map of the Qube 640 embedded camera: image right = body +y, image
/// down = body -x, optical axis = body +z. Body x points aft on this IMU mounting, so the bottom
/// of the image faces the direction of flight. Measured on both sample flights
/// (`docs/research/kamera.md`).
pub const QUBE640_CAMERA_AXIS_MAP: AxisMap = AxisMap::ALL[8];
/// Boresight use that fits both sample flights (same document).
pub const QUBE640_BORESIGHT: Boresight = Boresight::SmallNegated;

/// Camera mounting in the body frame: `R_bc` (camera to body) and the lever arm (metres).
#[derive(Clone, Copy)]
pub struct CameraMount {
    pub r_bc: Rot<Camera, Body>,
    pub lever_b: Vec3<Body>,
}

impl fmt::Debug for CameraMount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CameraMount { .. }")
    }
}

impl CameraMount {
    /// `R_bc = Rz(heading) * Ry(pitch) * Rx(roll) * R_nominal(axis)`, angles chosen by `boresight`.
    pub fn new(m: &Mounting, axis: AxisMap, boresight: Boresight) -> Self {
        let small = |a: f64| a - (a / FRAC_PI_2).round() * FRAC_PI_2;
        let [r, p, y] = m.boresight_rad.map(|a| match boresight {
            Boresight::Ignored => 0.0,
            Boresight::Small => small(a),
            Boresight::SmallNegated => -small(a),
            Boresight::Full => a,
        });
        let [x, y_m, z] = m.lever_arm_m;
        Self {
            r_bc: Rot::<Body, Body>::from_delta_rpy(r, p, y) * axis.to_rot_from::<Camera>(),
            lever_b: Vec3::new(x, y_m, z),
        }
    }

    /// An ECEF point in the camera frame at `pose`:
    /// `p_c = R_bc^T (R_nb^T R_ne^T (p_e - r_e) - l_b)`.
    pub fn to_camera(&self, p: Vec3<Ecef>, pose: &Pose) -> Vec3<Camera> {
        let p_b = pose.r_nb.inverse() * (pose.r_ne.inverse() * (p - pose.position));
        self.r_bc.inverse() * (p_b - self.lever_b)
    }
}

/// Meaning of `px`, `py`. Not documented by the vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalPoint {
    /// Pixel position from the top left corner.
    Absolute,
    /// Offset from the image centre.
    FromCentre,
}

/// Pinhole camera with Brown radial (`k1..k3`) and tangential distortion, in pixels. `t1` belongs
/// to the `r^2 + 2 x^2` term of `x` and `t2` to the `r^2 + 2 y^2` term of `y` (the reverse of the
/// OpenCV `p1`, `p2` order; both flights fit better this way).
#[derive(Clone, Copy)]
pub struct CameraModel {
    width: f64,
    height: f64,
    focal: [f64; 2],
    centre: [f64; 2],
    skew: f64,
    k: [f64; 3],
    t: [f64; 2],
    /// Squared normalised radius up to which the radial polynomial grows with the radius.
    max_r2: f64,
}

impl fmt::Debug for CameraModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CameraModel { .. }")
    }
}

impl CameraModel {
    /// `focal = [fx, fy]`, `centre = [cx, cy]` and `skew` in pixels.
    pub fn new(
        size: [u32; 2],
        focal: [f64; 2],
        centre: [f64; 2],
        skew: f64,
        k: [f64; 3],
        t: [f64; 2],
    ) -> Result<Self, CameraError> {
        let finite = focal
            .iter()
            .chain(&centre)
            .chain(&k)
            .chain(&t)
            .chain([&skew])
            .all(|v| v.is_finite());
        if !(finite && focal.iter().all(|&f| f > 0.0)) {
            return Err(CameraError::BadIntrinsics);
        }
        Ok(Self {
            width: f64::from(size[0]),
            height: f64::from(size[1]),
            focal,
            centre,
            skew,
            k,
            t,
            max_r2: fold_radius(k).powi(2),
        })
    }

    /// From a `.camera` entry: `fx = f` in pixels, `s` is the skew term, `a` the pixel aspect ratio
    /// (`fy = f * a`; a value near zero is read as `fy = f * (1 + a)`). The roles of `s` and `a`
    /// are assumptions (`docs/research/kamera.md`).
    pub fn from_calibration(
        c: &CameraCalibration,
        principal: PrincipalPoint,
    ) -> Result<Self, CameraError> {
        let i = c.intrinsics;
        let aspect = if i.a.abs() < 0.5 { 1.0 + i.a } else { i.a };
        let centre = match principal {
            PrincipalPoint::Absolute => [i.px, i.py],
            PrincipalPoint::FromCentre => [
                f64::from(c.width) / 2.0 + i.px,
                f64::from(c.height) / 2.0 + i.py,
            ],
        };
        Self::new(
            [c.width, c.height],
            [i.f, i.f * aspect],
            centre,
            i.s,
            [i.k1, i.k2, i.k3],
            [i.t1, i.t2],
        )
    }

    /// Image width in pixels, from the calibration.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// Image height in pixels, from the calibration.
    pub fn height(&self) -> f64 {
        self.height
    }

    /// Pixel `[u, v]` (u right, v down, origin at the top left corner) of a point. `None` behind
    /// the camera, beyond the radius where the distortion folds back, or outside the image.
    pub fn project(&self, p: Vec3<Camera>) -> Option<[f64; 2]> {
        if p.z().is_nan() || p.z() <= MIN_DEPTH_M {
            return None;
        }
        let (x, y) = (p.x() / p.z(), p.y() / p.z());
        let r2 = x * x + y * y;
        if r2.is_nan() || r2 >= self.max_r2 {
            return None;
        }
        let [k1, k2, k3] = self.k;
        let [t1, t2] = self.t;
        let radial = 1.0 + r2 * (k1 + r2 * (k2 + r2 * k3));
        let xd = x * radial + t1 * (r2 + 2.0 * x * x) + 2.0 * t2 * x * y;
        let yd = y * radial + 2.0 * t1 * x * y + t2 * (r2 + 2.0 * y * y);
        let u = self.centre[0] + self.focal[0] * xd + self.skew * yd;
        let v = self.centre[1] + self.focal[1] * yd;
        (u >= 0.0 && v >= 0.0 && u < self.width && v < self.height).then_some([u, v])
    }
}

/// First radius where `d/dr [r (1 + k1 r^2 + k2 r^4 + k3 r^6)]` is not positive, else `FOLD_MAX`.
fn fold_radius([k1, k2, k3]: [f64; 3]) -> f64 {
    let mut r = 0.0;
    while r < FOLD_MAX {
        let r2: f64 = (r + FOLD_STEP) * (r + FOLD_STEP);
        if 1.0 + r2 * (3.0 * k1 + r2 * (5.0 * k2 + r2 * 7.0 * k3)) <= 0.0 {
            return r;
        }
        r += FOLD_STEP;
    }
    FOLD_MAX
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rustation_geo::{Sample, Trajectory, wgs84::Geodetic};
    use rustation_time::GpsTime;

    use crate::tolerance::{EXAMPLE_M, PIXEL, ROTATION};

    fn model(k: [f64; 3]) -> CameraModel {
        CameraModel::new(
            [1000, 800],
            [500.0, 500.0],
            [500.0, 400.0],
            0.0,
            k,
            [0.0; 2],
        )
        .unwrap()
    }

    fn px(m: &CameraModel, x: f64, y: f64, z: f64) -> Option<[f64; 2]> {
        m.project(Vec3::new(x, y, z))
    }

    fn near(a: Option<[f64; 2]>, u: f64, v: f64) {
        let a = a.unwrap();
        assert!(
            (a[0] - u).abs() < PIXEL && (a[1] - v).abs() < PIXEL,
            "{a:?}"
        );
    }

    #[test]
    fn centre_right_down_behind_and_outside() {
        let m = model([0.0; 3]);
        near(px(&m, 0.0, 0.0, 10.0), 500.0, 400.0);
        near(px(&m, 1.0, 0.0, 10.0), 550.0, 400.0);
        near(px(&m, 0.0, 1.0, 10.0), 500.0, 450.0);
        assert_eq!(px(&m, 0.0, 0.0, -10.0), None);
        assert_eq!(px(&m, 0.0, 0.0, 0.0), None);
        assert_eq!(px(&m, 11.0, 0.0, 10.0), None);
        assert_eq!(px(&m, f64::NAN, 0.0, 10.0), None);
    }

    #[test]
    fn distortion_fold_is_cut_off() {
        // r (1 - 0.3 r^2) peaks at r = 1.054: a point at r = 1.8 would land back inside the image
        let m = model([-0.3, 0.0, 0.0]);
        near(px(&m, 0.5, 0.0, 1.0), 500.0 + 500.0 * 0.5 * 0.925, 400.0);
        assert!((fold_radius([-0.3, 0.0, 0.0]) - (1.0_f64 / 0.9).sqrt()).abs() < 2.0 * FOLD_STEP);
        assert_eq!(px(&m, 1.8, 0.0, 1.0), None);
        assert!((fold_radius([0.0; 3]) - FOLD_MAX).abs() < 2.0 * FOLD_STEP);
    }

    #[test]
    fn bad_intrinsics_are_rejected() {
        for f in [0.0, -1.0, f64::INFINITY] {
            let r = CameraModel::new([10, 10], [f, 1.0], [0.0; 2], 0.0, [0.0; 3], [0.0; 2]);
            assert_eq!(r.err(), Some(CameraError::BadIntrinsics));
        }
    }

    /// The numeric example of `docs/frames.md`: nadir camera, aircraft level and flying north,
    /// image bottom towards the direction of flight.
    #[test]
    fn nadir_example_of_frames_md() {
        // body x points aft here, as on the Qube 640: an aircraft "heading north" has yaw 180
        let axis = QUBE640_CAMERA_AXIS_MAP;
        assert_eq!(
            AxisMap::from_matrix([[0, -1, 0], [1, 0, 0], [0, 0, 1]]),
            Ok(axis)
        );
        let mounting = Mounting {
            boresight_rad: [0.0; 3],
            lever_arm_m: [0.0; 3],
        };
        let mount = CameraMount::new(&mounting, axis, Boresight::Ignored);
        let g = |lat: f64| Geodetic {
            lat_rad: lat.to_radians(),
            lon_rad: 100.0_f64.to_radians(),
            h_m: 100.0,
        };
        let traj = Trajectory::from_samples(vec![Sample {
            t: GpsTime::from_ns(0),
            position: g(0.0).to_ecef(),
            attitude: Rot::from_rpy(0.0, 0.0, std::f64::consts::PI),
        }])
        .unwrap();
        let pose = traj.pose(GpsTime::from_ns(0)).unwrap();
        // 10 m north of the aircraft and 100 m below, built in the local NED frame
        let ground = pose.position + pose.r_ne * Vec3::new(10.0, 0.0, 100.0);
        let p = mount.to_camera(ground, &pose);
        assert!(
            p.x().abs() < EXAMPLE_M
                && (p.y() - 10.0).abs() < EXAMPLE_M
                && (p.z() - 100.0).abs() < EXAMPLE_M
        );
        near(model([0.0; 3]).project(p), 500.0, 450.0);
    }

    #[test]
    fn small_boresight_is_the_angle_modulo_quarter_turns() {
        let m = Mounting {
            boresight_rad: [0.01, -0.02, FRAC_PI_2 + 0.03],
            lever_arm_m: [0.0; 3],
        };
        let axis = AxisMap::ALL[0];
        let small = CameraMount::new(&m, axis, Boresight::Small).r_bc.matrix();
        let want = Rot::<Body, Body>::from_delta_rpy(0.01, -0.02, 0.03).matrix();
        assert!((small - want).amax() < ROTATION);
        let negated = CameraMount::new(&m, axis, Boresight::SmallNegated)
            .r_bc
            .matrix();
        let want = Rot::<Body, Body>::from_delta_rpy(-0.01, 0.02, -0.03).matrix();
        assert!((negated - want).amax() < ROTATION);
    }

    proptest! {
        #[test]
        fn projection_is_finite_and_inside(x in -1e6f64..1e6, y in -1e6f64..1e6, z in -1e6f64..1e6,
                                           k1 in -0.5f64..0.5, k2 in -0.5f64..0.5) {
            if let Some([u, v]) = model([k1, k2, 0.0]).project(Vec3::new(x, y, z)) {
                prop_assert!((0.0..1000.0).contains(&u) && (0.0..800.0).contains(&v));
            }
        }
    }
}
