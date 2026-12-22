//! Georeferencing: a lidar point in the sensor frame to ECEF, using the pose at the firing time
//! and the mounting. Formula and frames: `docs/frames.md`.
//!
//! Sensitive data: positions and calibration, so `Debug` of the types here prints nothing of them.
use std::fmt;

use rustation_parse::calib::{LidarCalibration, Mounting};
use rustation_parse::hesai::LidarReturn;

use crate::axis_map::AxisMap;
use crate::frame::{Body, Ecef, Ned, Rot, Sensor, Vec3};
use crate::sensor::hesai_point;
use crate::trajectory::{Pose, Trajectory};

/// Number of Hesai channels.
const CHANNELS: usize = 32;

/// Nominal Hesai-to-IMU axis map of the Qube 640 (rows: body x = sensor z, body y = -sensor x,
/// body z = -sensor y). Chosen by `axis_search` on both sample flights: it is the only candidate
/// with a sub-metre median cell spread (see `docs/research/georef-axis.md`).
pub const QUBE640_AXIS_MAP: AxisMap = AxisMap::ALL[19];

/// Lidar mounting in the body frame: `R_bs` (sensor to body) and the lever arm `l_b` (metres).
#[derive(Clone, Copy)]
pub struct LidarMount {
    pub r_bs: Rot<Sensor, Body>,
    pub lever_b: Vec3<Body>,
}

impl fmt::Debug for LidarMount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LidarMount { .. }")
    }
}

impl LidarMount {
    /// `R_bs = R_boresight * R_nominal(axis)`, lever arm as given.
    pub fn new(m: &Mounting, axis: AxisMap) -> Self {
        let [x, y, z] = m.lever_arm_m;
        Self {
            r_bs: Rot::<Sensor, Body>::mounting(m.boresight_rad, axis),
            lever_b: Vec3::new(x, y, z),
        }
    }
}

impl LidarMount {
    /// Boresight correction `R(delta)` in the body frame on top of the mounting: `R_bs' = R(delta) * R_bs`.
    pub fn with_boresight_delta(mut self, rpy_rad: [f64; 3]) -> Self {
        let [r, p, y] = rpy_rad;
        self.r_bs = Rot::<Body, Body>::from_delta_rpy(r, p, y) * self.r_bs;
        self
    }
}

/// `p_e = r_e + R_ne * R_nb * (R_bs * p_s + l_b)`.
pub fn georeference(p_s: Vec3<Sensor>, pose: &Pose, mount: &LidarMount) -> Vec3<Ecef> {
    let p_b = mount.r_bs * p_s + mount.lever_b;
    pose.position + pose.r_ne * (pose.r_nb * p_b)
}

/// Georeferences returns of one flight: trajectory, the 32 per-channel mountings, and the axis map.
pub struct Georeferencer<'a> {
    trajectory: &'a Trajectory,
    mounts: [LidarMount; CHANNELS],
}

impl fmt::Debug for Georeferencer<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Georeferencer { .. }")
    }
}

impl<'a> Georeferencer<'a> {
    /// `None` when a channel has no mounting (cannot happen for a parsed `.profile`).
    pub fn new(
        trajectory: &'a Trajectory,
        lidar: &LidarCalibration,
        axis: AxisMap,
    ) -> Option<Self> {
        let mut mounts = [LidarMount {
            r_bs: axis.to_rot(),
            lever_b: Vec3::new(0.0, 0.0, 0.0),
        }; CHANNELS];
        for (i, slot) in mounts.iter_mut().enumerate() {
            *slot = LidarMount::new(lidar.mounting_for_channel(u8::try_from(i + 1).ok()?)?, axis);
        }
        Some(Self { trajectory, mounts })
    }

    /// Boresight correction (roll, pitch, yaw radians, body frame) applied to every channel.
    pub fn with_boresight_delta(mut self, rpy_rad: [f64; 3]) -> Self {
        for m in &mut self.mounts {
            *m = m.with_boresight_delta(rpy_rad);
        }
        self
    }

    /// Derivative of the ellipsoid height of a return with respect to a small boresight correction
    /// `delta` (roll, pitch, yaw in the body frame), metres per radian: `u_e^T (-R_eb [v_b]x)` with
    /// `v_b = R_bs p_s`. With `u_e` the local up and `R_eb = R_ne R_nb`, this is `-(w x v_b)` where
    /// `w = R_nb^T (0, 0, -1)` is up in the body frame. `None` as for `point`.
    pub fn height_jacobian(&self, r: &LidarReturn) -> Option<[f64; 3]> {
        let mount = self.mounts.get(usize::from(r.channel).checked_sub(1)?)?;
        let pose = self.trajectory.pose(r.time)?;
        let v = mount.r_bs * hesai_point(r.range_m, r.azimuth_rad, r.elevation_rad);
        let w = pose.r_nb.matrix().transpose() * nalgebra::Vector3::new(0.0, 0.0, -1.0);
        Some([
            -(w.y * v.z() - w.z * v.y()),
            -(w.z * v.x() - w.x * v.z()),
            -(w.x * v.y() - w.y * v.x()),
        ])
    }

    /// ECEF position of a return. `None` outside the trajectory (or in a gap), or for a channel
    /// outside 1..=32.
    pub fn point(&self, r: &LidarReturn) -> Option<Vec3<Ecef>> {
        let mount = self.mounts.get(usize::from(r.channel).checked_sub(1)?)?;
        let pose = self.trajectory.pose(r.time)?;
        Some(georeference(
            hesai_point(r.range_m, r.azimuth_rad, r.elevation_rad),
            &pose,
            mount,
        ))
    }

    /// Cross-track scan angle of a return, radians (body FRD: 0 straight down, positive towards
    /// body +y, range [-pi, pi]). Direction only: no lever arm, no pose. `None` for a channel
    /// outside 1..=32.
    pub fn scan_angle_rad(&self, r: &LidarReturn) -> Option<f64> {
        let mount = self.mounts.get(usize::from(r.channel).checked_sub(1)?)?;
        Some(scan_angle(
            mount.r_bs * hesai_point(1.0, r.azimuth_rad, r.elevation_rad),
        ))
    }
}

/// Cross-track angle of a body-frame direction: 0 straight down (body z), positive towards body +y
/// (right), in [-pi, pi].
fn scan_angle(d: Vec3<Body>) -> f64 {
    d.y().atan2(d.z())
}

/// Local tangent frame at an origin pose, for QC. Not a CRS.
#[derive(Clone, Copy)]
pub struct LocalNed {
    origin: Vec3<Ecef>,
    r_ne: Rot<Ned, Ecef>,
}

impl fmt::Debug for LocalNed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LocalNed { .. }")
    }
}

impl LocalNed {
    pub fn new(origin: &Pose) -> Self {
        Self {
            origin: origin.position,
            r_ne: origin.r_ne,
        }
    }

    pub fn to_ned(&self, p: Vec3<Ecef>) -> Vec3<Ned> {
        self.r_ne.inverse() * (p - self.origin)
    }

    pub fn to_ecef(&self, p: Vec3<Ned>) -> Vec3<Ecef> {
        self.origin + self.r_ne * p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::{EXAMPLE_M, ROUNDTRIP_M};
    use crate::wgs84::{A, Geodetic};
    use proptest::prelude::*;
    use std::f64::consts::FRAC_PI_2;

    fn pose_at(lat_deg: f64, lon_deg: f64, rpy: [f64; 3]) -> Pose {
        let g = Geodetic {
            lat_rad: lat_deg.to_radians(),
            lon_rad: lon_deg.to_radians(),
            h_m: 100.0,
        };
        Pose {
            t: rustation_time::GpsTime::from_ns(0),
            position: g.to_ecef(),
            r_ne: Rot::<Ned, Ecef>::at(g.lat_rad, g.lon_rad),
            r_nb: Rot::<Body, Ned>::from_rpy(rpy[0], rpy[1], rpy[2]),
        }
    }

    fn mount(axis: AxisMap, lever: [f64; 3]) -> LidarMount {
        LidarMount {
            r_bs: axis.to_rot(),
            lever_b: Vec3::new(lever[0], lever[1], lever[2]),
        }
    }

    fn close(v: Vec3<Ecef>, want: [f64; 3]) {
        assert!((v.x() - want[0]).abs() < EXAMPLE_M, "x {v:?}");
        assert!((v.y() - want[1]).abs() < EXAMPLE_M, "y {v:?}");
        assert!((v.z() - want[2]).abs() < EXAMPLE_M, "z {v:?}");
    }

    // At (0, 0): N = +Z, E = +Y, D = -X (ECEF), height 100 m -> r_e = (A + 100, 0, 0).
    #[test]
    fn identity_attitude_at_the_equator() {
        let pose = pose_at(0.0, 0.0, [0.0; 3]);
        // body x (forward) = north, y = east, z = down
        let p = georeference(
            Vec3::new(1.0, 2.0, 3.0),
            &pose,
            &mount(AxisMap::ALL[0], [0.0; 3]),
        );
        close(p, [A + 100.0 - 3.0, 2.0, 1.0]);
    }

    #[test]
    fn lever_arm_only() {
        let pose = pose_at(0.0, 0.0, [0.0; 3]);
        let p = georeference(
            Vec3::new(0.0, 0.0, 0.0),
            &pose,
            &mount(AxisMap::ALL[0], [0.5, -0.25, 0.1]),
        );
        close(p, [A + 100.0 - 0.1, -0.25, 0.5]);
    }

    #[test]
    fn yaw_90_turns_forward_to_east() {
        let pose = pose_at(0.0, 0.0, [0.0, 0.0, FRAC_PI_2]);
        let p = georeference(
            Vec3::new(10.0, 0.0, 0.0),
            &pose,
            &mount(AxisMap::ALL[0], [0.0; 3]),
        );
        close(p, [A + 100.0, 10.0, 0.0]);
    }

    #[test]
    fn local_ned_roundtrip_and_axes() {
        let pose = pose_at(-6.2, 106.8, [0.0; 3]);
        let l = LocalNed::new(&pose);
        let n = l.to_ned(pose.position);
        assert!(n.norm() < ROUNDTRIP_M);
        let q = Vec3::<Ned>::new(12.0, -7.0, 3.5);
        let back = l.to_ned(l.to_ecef(q));
        assert!((back - q).norm() < ROUNDTRIP_M);
        // 10 m up in ECEF terms is -10 m down
        let up = pose.position + pose.r_ne * Vec3::new(0.0, 0.0, -10.0);
        assert!((l.to_ned(up).z() + 10.0).abs() < ROUNDTRIP_M);
    }

    fn yaml_identity_mount() -> String {
        let mut s = "calibration:\n  selected: mounting-parameters\n  mounting-parameters:\n    \
                     boresights: [0.0, 0.0, 0.0]\n    lever-arms: [0.0, 0.0, 0.0]\n  \
                     mounting-parameters-per-beam:\n"
            .to_string();
        for k in 0..32 {
            s.push_str(&format!(
                "    {k}:\n      boresights: [0.0, 0.0, 0.0]\n      lever-arms: [0.0, 0.0, 0.0]\n"
            ));
        }
        s
    }

    fn ret(channel: u8, azimuth_rad: f64, elevation_rad: f64) -> LidarReturn {
        LidarReturn {
            time: rustation_time::GpsTime::from_ns(0),
            range_m: 10.0,
            azimuth_rad,
            elevation_rad,
            reflectivity: 1,
            channel,
            return_number: 1,
            number_of_returns: 1,
            first: true,
            last: true,
            strongest: true,
        }
    }

    #[test]
    fn scan_angle_of_body_directions() {
        use crate::tolerance::ATTITUDE_RAD;
        for (d, want) in [
            ((0.0, 0.0, 1.0), 0.0),
            ((0.0, 1.0, 0.0), FRAC_PI_2),
            ((0.0, -1.0, 0.0), -FRAC_PI_2),
            ((5.0, 1.0, 1.0), std::f64::consts::FRAC_PI_4),
        ] {
            let a = scan_angle(Vec3::<Body>::new(d.0, d.1, d.2));
            assert!((a - want).abs() < ATTITUDE_RAD, "{d:?} {a}");
        }
        assert!(
            (scan_angle(Vec3::<Body>::new(0.0, 0.0, -1.0)).abs() - std::f64::consts::PI).abs()
                < ATTITUDE_RAD
        );
    }

    // Identity axis map: sensor = body. Sensor +z (elevation 90 deg) is body down, azimuth 0 is +y
    // (right), azimuth 180 deg is -y (left).
    #[test]
    fn georeferencer_scan_angle() {
        use crate::tolerance::ATTITUDE_RAD;
        use crate::trajectory::Sample;
        let pose = pose_at(0.0, 0.0, [0.0; 3]);
        let traj = Trajectory::from_samples(vec![Sample {
            t: pose.t,
            position: pose.position,
            attitude: pose.r_nb,
        }])
        .unwrap();
        let cal = LidarCalibration::from_yaml(&yaml_identity_mount()).unwrap();
        let g = Georeferencer::new(&traj, &cal, AxisMap::ALL[0]).unwrap();
        for (az, el, want) in [
            (0.3, FRAC_PI_2, 0.0),
            (0.0, 0.0, FRAC_PI_2),
            (std::f64::consts::PI, 0.0, -FRAC_PI_2),
        ] {
            let a = g.scan_angle_rad(&ret(1, az, el)).unwrap();
            assert!((a - want).abs() < ATTITUDE_RAD, "{az} {el} {a}");
        }
        assert!(g.scan_angle_rad(&ret(0, 0.0, 0.0)).is_none());
        assert!(g.scan_angle_rad(&ret(33, 0.0, 0.0)).is_none());
    }

    // The analytic height derivative against a central finite difference of the georeferenced height.
    #[test]
    fn height_jacobian_matches_finite_difference() {
        use crate::trajectory::Sample;
        use crate::wgs84::ecef_to_geodetic;
        let pose = pose_at(-6.2, 106.8, [0.1, -0.05, 2.0]);
        let traj = Trajectory::from_samples(vec![Sample {
            t: pose.t,
            position: pose.position,
            attitude: pose.r_nb,
        }])
        .unwrap();
        let cal = LidarCalibration::from_yaml(&yaml_identity_mount()).unwrap();
        let g = Georeferencer::new(&traj, &cal, AxisMap::ALL[19]).unwrap();
        let r = ret(5, 0.7, -0.4);
        let h = |d: [f64; 3]| {
            let g = Georeferencer::new(&traj, &cal, AxisMap::ALL[19])
                .unwrap()
                .with_boresight_delta(d);
            ecef_to_geodetic(&g.point(&r).unwrap()).h_m
        };
        let j = g.height_jacobian(&r).unwrap();
        let eps = 1e-5;
        for (k, jk) in j.iter().enumerate() {
            let (mut p, mut m) = ([0.0; 3], [0.0; 3]);
            p[k] = eps;
            m[k] = -eps;
            let fd = (h(p) - h(m)) / (2.0 * eps);
            assert!(fd.abs() > 0.1 || k == 2, "axis {k} too weak to test");
            assert!((fd - jk).abs() < 1e-3, "axis {k}: {fd} vs {jk}");
        }
    }

    proptest! {
        #[test]
        fn distance_from_the_lever_point_is_preserved(
            lat in -80.0f64..80.0, lon in -180.0f64..180.0,
            roll in -3.1f64..3.1, pitch in -1.5f64..1.5, yaw in -3.1f64..3.1,
            idx in 0usize..24,
            ps in prop::array::uniform3(-100.0f64..100.0),
            lever in prop::array::uniform3(-1.0f64..1.0),
        ) {
            let pose = pose_at(lat, lon, [roll, pitch, yaw]);
            let m = mount(AxisMap::ALL[idx], lever);
            let p = georeference(Vec3::new(ps[0], ps[1], ps[2]), &pose, &m);
            let anchor = georeference(Vec3::new(0.0, 0.0, 0.0), &pose, &m);
            let norm = (ps[0] * ps[0] + ps[1] * ps[1] + ps[2] * ps[2]).sqrt();
            // 1e-8 m: ECEF values near 6.4e6 m carry about 1e-9 m of rounding
            prop_assert!(((p - anchor).norm() - norm).abs() < EXAMPLE_M);
        }
    }
}
