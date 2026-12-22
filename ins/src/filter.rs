//! Error-state EKF, loosely coupled: IMU mechanization in ECEF plus position updates from PPK.
//!
//! Error state (15, order below), all "truth minus estimate" and closed loop (the nominal state is
//! corrected and the error state reset to zero after each update):
//! `[dr (ECEF, m), dv (ECEF, m/s), psi (attitude, rad), dba (m/s^2), dbg (rad/s)]`.
//! `psi` is defined by `C_true = (I + [psi]x) C_est`, `C = C_eb` (body to ECEF), `psi` resolved in
//! ECEF. Linearisation (derived in `docs/frames.md`, same structure as Groves 2013 §14.2.4):
//!
//! ```text
//! d(dr)/dt  = dv
//! d(dv)/dt  = G dr - 2 W dv - [C f]x psi - C dba        W = [w_ie]x, G = dg/dr
//! d(psi)/dt = -W psi - C dbg
//! ```
//!
//! Sensitive data: `Debug` of the output types hides positions.
use nalgebra::{Matrix3, SMatrix, SVector, Vector3};
use rustation_geo::wgs84::Geodetic;
use rustation_geo::{Body, Ecef, Ned, Rot, Trajectory, Vec3};
use rustation_gnss::{PosEpoch, Quality};
use rustation_time::GpsTime;

use crate::error::InsError;
use crate::imu::ImuSample;
use crate::mech::{NavSample, exp_so3, gravity_gradient, omega_ie, skew, step};
use crate::tolerance::{GATE_RESET_EPOCHS, IMU_GAP_NS, RTS_NODE_NS};

pub(crate) type M15 = SMatrix<f64, 15, 15>;
pub(crate) type V15 = SVector<f64, 15>;

pub(crate) const IR: usize = 0;
pub(crate) const IV: usize = 3;
pub(crate) const IP: usize = 6;
pub(crate) const IBA: usize = 9;
pub(crate) const IBG: usize = 12;

const NS_PER_S: f64 = 1e9;
/// Half the base of the initial velocity difference (central difference over 1 s).
const INIT_HALF_NS: i64 = 500_000_000;

/// Filter parameters. Every default is `asumsi`, tuned from the normalised innovation squared (NIS,
/// mean 3 for a consistent 3-DOF filter) on sample1 and sample2 (2026-12-22): the two noise
/// densities are the smallest round values for which both flights stay stable with at most 1 %
/// of the epochs rejected. Below `gyro_arw` 5e-4 the filter loses the track (the vibration and the
/// missing coning compensation act as extra attitude noise); mean NIS stays at about 1 (2026-12-22, after the covariance-term fix and the gate reset).
/// The initial bias sigmas come from the vendor report ("laporan Qinertia sample1": estimated gyro
/// bias up to about 360 deg/h and accel bias about 1 mg for this IMU).
#[derive(Debug, Clone, PartialEq)]
pub struct InsConfig {
    /// Accelerometer velocity random walk, m/s/sqrt(s). Includes vibration (the laporan Qinertia
    /// sample1 gives 95 to 130 mg of vibration, which is not white-noise density): tune from NIS.
    pub accel_vrw: f64,
    /// Gyro angle random walk, rad/sqrt(s). Includes vibration; tune from NIS.
    pub gyro_arw: f64,
    /// Accelerometer bias random-walk density, m/s^2/sqrt(s).
    pub accel_bias_rw: f64,
    /// Gyro bias random-walk density, rad/s/sqrt(s).
    pub gyro_bias_rw: f64,
    /// Smallest position standard deviation used for a fix epoch, metres.
    pub fix_sd_floor_m: f64,
    /// Smallest position standard deviation used for a float epoch, metres. RTKLIB float sigmas
    /// are too confident (ADR-004 B), so this is a parameter.
    pub float_sd_floor_m: f64,
    /// An update is rejected when its NIS exceeds this chi-square quantile (3 DOF; 16.27 = 99.9 %).
    pub gate_chi2: f64,
    /// Initial standard deviation of position, metres.
    pub init_pos_sd_m: f64,
    /// Initial standard deviation of velocity, m/s.
    pub init_vel_sd_mps: f64,
    /// Initial standard deviation of attitude, rad.
    pub init_att_sd_rad: f64,
    /// Initial standard deviation of the accelerometer bias, m/s^2 (laporan Qinertia sample1: 2 mg).
    pub init_accel_bias_sd: f64,
    /// Initial standard deviation of the gyro bias, rad/s (laporan Qinertia sample1: about 500 deg/h).
    pub init_gyro_bias_sd: f64,
}

impl Default for InsConfig {
    fn default() -> Self {
        Self {
            accel_vrw: 0.004,
            gyro_arw: 6e-4,
            accel_bias_rw: 1e-4,
            gyro_bias_rw: 1e-6,
            fix_sd_floor_m: 0.02,
            float_sd_floor_m: 0.30,
            gate_chi2: 16.27,
            init_pos_sd_m: 0.5,
            init_vel_sd_mps: 0.5,
            init_att_sd_rad: 0.02,
            init_accel_bias_sd: 0.02,
            init_gyro_bias_sd: 2.4e-3,
        }
    }
}

/// Kind of a smoother record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordKind {
    /// An accepted position update.
    Update,
    /// A periodic node (`RTS_NODE_NS`) emitted when no update happened since the last record:
    /// `dx = 0`, `p_prior = p_post`. It only gives the smoother a point to interpolate between.
    Node,
}

/// One smoother record (an accepted position update or a periodic node), for the RTS of step 4b.
///
/// Closed loop: after an update the error state is zero. `dx` is the correction applied to the
/// nominal state at `t` (zero for a node); `prior` is the nominal state before it. `phi` maps the
/// error state from the previous record (or the start) to this one: `x_k = phi x_{k-1} + w`.
#[derive(Debug, Clone, Copy)]
pub struct UpdateRecord {
    pub kind: RecordKind,
    pub t: GpsTime,
    pub prior: NavSample,
    pub p_prior: SMatrix<f64, 15, 15>,
    pub p_post: SMatrix<f64, 15, 15>,
    pub phi: SMatrix<f64, 15, 15>,
    pub dx: SVector<f64, 15>,
    /// Innovation (measurement minus prediction), east, north, up, metres; `None` for a node.
    pub innov_enu: Option<[f64; 3]>,
    pub nis: Option<f64>,
}

/// Counts of one `forward` run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// Updates applied (includes the forced ones).
    pub used: usize,
    /// Updates rejected by the gate or because S was not positive definite.
    pub rejected: usize,
    /// Updates applied without the gate after `GATE_RESET_EPOCHS` rejections in a row.
    pub forced: usize,
    /// Sum and count of the NIS of every tested epoch (accepted and rejected, S positive definite).
    pub nis_sum_tested: f64,
    pub nis_n_tested: usize,
    /// Epochs skipped because the quality is not fix or float.
    pub skipped_quality: usize,
    /// IMU intervals longer than `IMU_GAP_NS` (the last sample is held over them).
    pub imu_gaps: usize,
}

/// Result of the forward filter.
#[derive(Debug)]
pub struct Forward {
    /// State after each IMU sample from the start epoch on (updates included).
    pub nav: Vec<NavSample>,
    pub updates: Vec<UpdateRecord>,
    /// Initial covariance at the start epoch (first `phi` of `updates` starts from it).
    pub p0: SMatrix<f64, 15, 15>,
    pub stats: Stats,
}

impl Forward {
    /// Share of tested epochs (used plus rejected) that were rejected; `NaN` when none.
    pub fn reject_fraction(&self) -> f64 {
        self.stats.rejected as f64 / (self.stats.used + self.stats.rejected) as f64
    }

    /// Mean NIS over all tested epochs, accepted and rejected; `NaN` when none.
    pub fn mean_nis_tested(&self) -> f64 {
        self.stats.nis_sum_tested / self.stats.nis_n_tested as f64
    }

    /// Mean NIS of the applied updates; `NaN` when there are none.
    pub fn mean_nis(&self) -> f64 {
        let n: Vec<f64> = self.updates.iter().filter_map(|u| u.nis).collect();
        n.iter().sum::<f64>() / n.len() as f64
    }

    /// RMS of the innovations of the applied updates, east, north, up, metres.
    pub fn innovation_rms_enu(&self) -> [f64; 3] {
        let mut n = 0.0;
        let mut s = [0.0; 3];
        for u in self.updates.iter().filter_map(|u| u.innov_enu) {
            n += 1.0;
            {
                for (a, v) in s.iter_mut().zip(u) {
                    *a += v * v;
                }
            }
        }
        s.map(|v| (v / n).sqrt())
    }
}

struct Ekf<'a> {
    s: NavSample,
    p: M15,
    /// Product of the step transition matrices since the last accepted update.
    phi_acc: M15,
    lever: Vector3<f64>,
    cfg: &'a InsConfig,
}

fn f_matrix(s: &NavSample, f_b: &Vector3<f64>) -> M15 {
    let w = skew(&omega_ie());
    let mut f = M15::zeros();
    f.fixed_view_mut::<3, 3>(IR, IV)
        .copy_from(&Matrix3::identity());
    f.fixed_view_mut::<3, 3>(IV, IR)
        .copy_from(&gravity_gradient(&s.r_e));
    f.fixed_view_mut::<3, 3>(IV, IV).copy_from(&(-2.0 * w));
    f.fixed_view_mut::<3, 3>(IV, IP)
        .copy_from(&(-skew(&(s.c_eb * f_b))));
    f.fixed_view_mut::<3, 3>(IV, IBA).copy_from(&(-s.c_eb));
    f.fixed_view_mut::<3, 3>(IP, IP).copy_from(&(-w));
    f.fixed_view_mut::<3, 3>(IP, IBG).copy_from(&(-s.c_eb));
    f
}

impl Ekf<'_> {
    /// Propagate state and covariance to `t` with one held IMU sample.
    ///
    /// `Phi = I + F dt` (first order) per step of at most one IMU interval (5 ms); `Q dt` is
    /// diagonal (white velocity and angle noise, random-walk biases), no cross terms.
    fn predict(&mut self, imu: &ImuSample, t: GpsTime) {
        if t <= self.s.t {
            return;
        }
        let dt = (t.as_ns() - self.s.t.as_ns()) as f64 / NS_PER_S;
        let f_b = Vector3::from(imu.accel) - self.s.ba;
        let phi = M15::identity() + f_matrix(&self.s, &f_b) * dt;
        let mut p = phi * self.p * phi.transpose();
        let c = self.cfg;
        for (range, density) in [
            (IV, c.accel_vrw),
            (IP, c.gyro_arw),
            (IBA, c.accel_bias_rw),
            (IBG, c.gyro_bias_rw),
        ] {
            for i in range..range + 3 {
                p[(i, i)] += density * density * dt;
            }
        }
        self.p = (p + p.transpose()) * 0.5;
        self.phi_acc = phi * self.phi_acc;
        self.s = step(&self.s, imu.accel, imu.gyro, t);
    }

    /// Position update with one `.pos` epoch at the current time. Returns the NIS (`None` when S is
    /// not positive definite) and the record (`None` when rejected). `force` skips the gate.
    /// `Err` only for a bad measurement covariance or a non-finite P.
    fn update(
        &mut self,
        e: &PosEpoch,
        floor: f64,
        force: bool,
    ) -> Result<(Option<f64>, Option<UpdateRecord>), InsError> {
        let t = self.s.t;
        let ant = Geodetic {
            lat_rad: e.lat_rad,
            lon_rad: e.lon_rad,
            h_m: e.h_m,
        }
        .to_ecef();
        let z = Vector3::new(ant.x(), ant.y(), ant.z());
        let r_ne = Rot::<Ned, Ecef>::at(e.lat_rad, e.lon_rad).matrix();
        let r = meas_cov(e, floor, &r_ne).ok_or(InsError::BadCovariance { t })?;

        let cl = self.s.c_eb * self.lever;
        let y = z - (self.s.r_e + cl);
        let mut h = SMatrix::<f64, 3, 15>::zeros();
        h.fixed_view_mut::<3, 3>(0, IR)
            .copy_from(&Matrix3::identity());
        h.fixed_view_mut::<3, 3>(0, IP).copy_from(&(-skew(&cl)));
        let pht = self.p * h.transpose();
        let s_mat = h * pht + r;
        let Some(chol) = s_mat.cholesky() else {
            // a non-positive S at one epoch is a rejected epoch; only a broken P is an error
            return if self.p.iter().all(|v| v.is_finite()) {
                Ok((None, None))
            } else {
                Err(InsError::Cholesky { t })
            };
        };
        let s_inv = chol.inverse();
        let nis = (y.transpose() * s_inv * y)[(0, 0)];
        if nis.is_nan() || (!force && nis > self.cfg.gate_chi2) {
            return Ok((Some(nis), None));
        }
        let k = pht * s_inv;
        let dx: V15 = k * y;
        let ikh = M15::identity() - k * h;
        let p_prior = self.p;
        let p = ikh * self.p * ikh.transpose() + k * r * k.transpose();
        self.p = (p + p.transpose()) * 0.5;

        let prior = self.s;
        self.s = correct(&prior, &dx);

        // ENU innovation: rotate to NED, then down -> up
        let n = r_ne.transpose() * y;
        let phi = std::mem::replace(&mut self.phi_acc, M15::identity());
        Ok((
            Some(nis),
            Some(UpdateRecord {
                kind: RecordKind::Update,
                t,
                prior,
                p_prior,
                p_post: self.p,
                phi,
                dx,
                innov_enu: Some([n.y, n.x, -n.z]),
                nis: Some(nis),
            }),
        ))
    }
}

/// Apply an error-state correction (truth minus estimate) to a nominal state, closed loop:
/// `r += dr`, `v += dv`, `C = exp([psi]x) C`, biases added.
pub(crate) fn correct(s: &NavSample, dx: &V15) -> NavSample {
    let psi: Vector3<f64> = dx.fixed_rows::<3>(IP).into_owned();
    NavSample {
        t: s.t,
        r_e: s.r_e + dx.fixed_rows::<3>(IR),
        v_e: s.v_e + dx.fixed_rows::<3>(IV),
        c_eb: orthonormal(&(exp_so3(&psi) * s.c_eb)),
        ba: s.ba + dx.fixed_rows::<3>(IBA),
        bg: s.bg + dx.fixed_rows::<3>(IBG),
    }
}

/// Nearest rotation matrix (removes the rounding drift of repeated products). The quaternion is
/// normalised explicitly: `from_rotation_matrix` does not do it, and an unnormalised quaternion
/// would scale the matrix at every call.
fn orthonormal(m: &Matrix3<f64>) -> Matrix3<f64> {
    let q = nalgebra::UnitQuaternion::from_rotation_matrix(
        &nalgebra::Rotation3::from_matrix_unchecked(*m),
    );
    nalgebra::UnitQuaternion::from_quaternion(q.into_inner())
        .to_rotation_matrix()
        .into_inner()
}

/// ECEF covariance of a `.pos` epoch: each sd floored, the correlations of RTKLIB kept, NED to ECEF.
/// `None` when a standard deviation is negative, not finite, or zero after flooring.
fn meas_cov(e: &PosEpoch, floor: f64, r_ne: &Matrix3<f64>) -> Option<Matrix3<f64>> {
    if !e.sd_m.iter().all(|s| s.is_finite() && *s >= 0.0) {
        return None;
    }
    let [sn, se, su] = e.sd_m.map(|s| s.max(floor));
    if ![sn, se, su].iter().all(|s| *s > 0.0 && s.is_finite()) {
        return None;
    }
    // correlation from the raw sds; 0 when a raw sd is 0 (its floored sd carries no correlation)
    // `cross` is RTKLIB's sign(cov) * sqrt(|cov|), so the covariance is sign * cross^2
    let rho = |cross: f64, a: usize, b: usize| {
        let d = e.sd_m.get(a).copied().unwrap_or(0.0) * e.sd_m.get(b).copied().unwrap_or(0.0);
        if d > 0.0 && cross.is_finite() {
            (cross.signum() * cross * cross / d).clamp(-1.0, 1.0)
        } else {
            0.0
        }
    };
    let [ne, eu, un] = e.sd_cross_m;
    let (r_n_e, r_e_u, r_u_n) = (rho(ne, 0, 1), rho(eu, 1, 2), rho(un, 2, 0));
    // north, east, down: the up axis flips the sign of the two terms that involve it
    let ned = Matrix3::new(
        sn * sn,
        r_n_e * sn * se,
        -r_u_n * sn * su,
        r_n_e * sn * se,
        se * se,
        -r_e_u * se * su,
        -r_u_n * sn * su,
        -r_e_u * se * su,
        su * su,
    );
    // `.pos` prints sds and covariance terms with 4 decimals, so the correlations of small sds are
    // rounding noise and can make the matrix indefinite: fall back to the diagonal then
    let ned = if ned.cholesky().is_some() {
        ned
    } else {
        Matrix3::from_diagonal(&Vector3::new(sn * sn, se * se, su * su))
    };
    Some(r_ne * ned * r_ne.transpose())
}

/// Run the forward filter.
///
/// - `imu`: strictly increasing times; sample `i` is held over the interval ending at its time.
/// - `pos`: strictly increasing times. Fix and float epochs update the filter; the others are
///   counted and skipped.
/// - `lever_arm_b`: IMU to GNSS antenna in the body frame, metres (assumed FRD, see `docs/frames.md`).
/// - `traj`: the SBG EKF trajectory, used only to start the filter (attitude, velocity) at the first
///   fix or float epoch that has trajectory samples within 0.5 s on both sides and lies inside the
///   IMU span.
///
/// The start epoch is consumed (not an update). A `.pos` epoch between IMU samples splits the step
/// there, so the update is applied at its exact time.
pub fn forward(
    imu: &[ImuSample],
    pos: &[PosEpoch],
    lever_arm_b: Vec3<Body>,
    traj: &Trajectory,
    cfg: &InsConfig,
) -> Result<Forward, InsError> {
    let (Some(first), Some(last)) = (imu.first(), imu.last()) else {
        return Err(InsError::NoImu);
    };
    if pos.is_empty() {
        return Err(InsError::NoPos);
    }
    if let Some(i) = pos.windows(2).position(|w| match w {
        [a, b] => b.t <= a.t,
        _ => false,
    }) {
        return Err(InsError::PosTime { index: i + 1 });
    }
    let lever = Vector3::new(lever_arm_b.x(), lever_arm_b.y(), lever_arm_b.z());

    let at = |t: GpsTime, off_ns: i64| traj.pose(GpsTime::from_ns(t.as_ns() + off_ns));
    let (k0, start, pose, before, after) = pos
        .iter()
        .enumerate()
        .find_map(|(k, e)| {
            if !matches!(e.q, Quality::Fix | Quality::Float) || e.t < first.t || e.t >= last.t {
                return None;
            }
            Some((
                k,
                e,
                at(e.t, 0)?,
                at(e.t, -INIT_HALF_NS)?,
                at(e.t, INIT_HALF_NS)?,
            ))
        })
        .ok_or(InsError::NoInit)?;

    let c_eb = pose.r_ne.matrix() * pose.r_nb.matrix();
    let ant = Geodetic {
        lat_rad: start.lat_rad,
        lon_rad: start.lon_rad,
        h_m: start.h_m,
    }
    .to_ecef();
    let d = after.position - before.position;
    let span_s = (2 * INIT_HALF_NS) as f64 / NS_PER_S;
    let s0 = NavSample {
        t: start.t,
        r_e: Vector3::new(ant.x(), ant.y(), ant.z()) - c_eb * lever,
        v_e: Vector3::new(d.x(), d.y(), d.z()) / span_s,
        c_eb,
        ba: Vector3::zeros(),
        bg: Vector3::zeros(),
    };
    let sd2 = |x: f64| [x * x; 3];
    let diag: Vec<f64> = [
        sd2(cfg.init_pos_sd_m),
        sd2(cfg.init_vel_sd_mps),
        sd2(cfg.init_att_sd_rad),
        sd2(cfg.init_accel_bias_sd),
        sd2(cfg.init_gyro_bias_sd),
    ]
    .concat();
    let mut ekf = Ekf {
        s: s0,
        p: M15::from_diagonal(&V15::from_column_slice(&diag)),
        phi_acc: M15::identity(),
        lever,
        cfg,
    };

    let mut stats = Stats {
        used: 0,
        rejected: 0,
        forced: 0,
        nis_sum_tested: 0.0,
        nis_n_tested: 0,
        skipped_quality: 0,
        imu_gaps: 0,
    };
    let p0 = ekf.p;
    let mut streak = 0;
    let mut last_rec = start.t;
    let i0 = imu.partition_point(|s| s.t <= start.t);
    let mut nav = Vec::with_capacity(imu.len() - i0);
    let mut updates = Vec::new();
    let mut prev_t = i0.checked_sub(1).and_then(|i| imu.get(i)).map(|s| s.t);
    let mut pk = k0 + 1;
    for s in imu.iter().skip(i0) {
        if prev_t.is_some_and(|p| s.t.as_ns() - p.as_ns() > IMU_GAP_NS) {
            stats.imu_gaps += 1;
        }
        prev_t = Some(s.t);
        while let Some(e) = pos.get(pk).filter(|e| e.t <= s.t) {
            pk += 1;
            let floor = match e.q {
                Quality::Fix => cfg.fix_sd_floor_m,
                Quality::Float => cfg.float_sd_floor_m,
                _ => {
                    stats.skipped_quality += 1;
                    continue;
                }
            };
            ekf.predict(s, e.t);
            let force = streak >= GATE_RESET_EPOCHS;
            let (nis, rec) = ekf.update(e, floor, force)?;
            if let Some(n) = nis.filter(|n| n.is_finite()) {
                stats.nis_sum_tested += n;
                stats.nis_n_tested += 1;
            }
            match rec {
                Some(u) => {
                    stats.used += 1;
                    stats.forced += usize::from(force);
                    streak = 0;
                    last_rec = u.t;
                    updates.push(u);
                }
                None => {
                    stats.rejected += 1;
                    streak += 1;
                }
            }
        }
        ekf.predict(s, s.t);
        nav.push(ekf.s);
        if s.t.as_ns() - last_rec.as_ns() >= RTS_NODE_NS {
            last_rec = s.t;
            updates.push(UpdateRecord {
                kind: RecordKind::Node,
                t: s.t,
                prior: ekf.s,
                p_prior: ekf.p,
                p_post: ekf.p,
                phi: std::mem::replace(&mut ekf.phi_acc, M15::identity()),
                dx: V15::zeros(),
                innov_enu: None,
                nis: None,
            });
        }
    }
    Ok(Forward {
        nav,
        updates,
        p0,
        stats,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mech::gravity;
    use rustation_geo::wgs84::ecef_to_geodetic;
    use rustation_geo::{Sample, Trajectory};

    pub(crate) const T0: i64 = 1_000_000_000_000_000_000;

    pub(crate) fn tn(ms: i64) -> GpsTime {
        GpsTime::from_ns(T0 + ms * 1_000_000)
    }

    pub(crate) struct Sim {
        pub imu: Vec<ImuSample>,
        pub pos: Vec<PosEpoch>,
        pub traj: Trajectory,
        pub truth: Vec<NavSample>, // at imu[i].t
        pub lever: Vec3<Body>,
    }

    pub(crate) type Inputs = ([f64; 3], [f64; 3]);

    /// Synthetic flight at a made-up place. The truth is integrated with the filter's own
    /// mechanization from prescribed body-frame inputs, so these tests check the EKF (linearisation,
    /// bias estimation, gating), not the integrator.
    pub(crate) fn sim(
        secs: i64,
        speed_north: f64,
        profile: impl Fn(f64, &NavSample) -> Inputs,
        ba: [f64; 3],
        bg: [f64; 3],
    ) -> Sim {
        let g = Geodetic {
            lat_rad: 10.0_f64.to_radians(),
            lon_rad: 20.0_f64.to_radians(),
            h_m: 100.0,
        };
        let p0 = g.to_ecef();
        let r_ne = Rot::<Ned, Ecef>::at(g.lat_rad, g.lon_rad);
        let att = Rot::<Body, Ned>::from_rpy(0.1, 0.05, 0.7);
        let v0 = r_ne * Vec3::<Ned>::new(speed_north, 0.0, 0.0);
        let mut s = NavSample {
            t: tn(0),
            r_e: Vector3::new(p0.x(), p0.y(), p0.z()),
            v_e: Vector3::new(v0.x(), v0.y(), v0.z()),
            c_eb: r_ne.matrix() * att.matrix(),
            ba: Vector3::zeros(),
            bg: Vector3::zeros(),
        };
        let lever = Vec3::<Body>::new(0.3, -0.2, -0.8);
        let lv = Vector3::new(0.3, -0.2, -0.8);
        let mut traj = vec![Sample {
            t: s.t,
            position: Vec3::new(s.r_e.x, s.r_e.y, s.r_e.z),
            attitude: att,
        }];
        let (mut imu, mut pos, mut truth) = (Vec::new(), Vec::new(), Vec::new());
        for i in 1..=secs * 200 {
            let t = tn(i * 5);
            let (f, w) = profile(i as f64 * 0.005, &s);
            s = step(&s, f, w, t);
            imu.push(ImuSample {
                t,
                accel: [f[0] + ba[0], f[1] + ba[1], f[2] + ba[2]],
                gyro: [w[0] + bg[0], w[1] + bg[1], w[2] + bg[2]],
            });
            truth.push(s);
            if i % 4 == 0 {
                traj.push(Sample {
                    t,
                    position: Vec3::new(s.r_e.x, s.r_e.y, s.r_e.z),
                    attitude: att,
                });
            }
            if i % 40 == 0 && i >= 200 {
                let a = s.r_e + s.c_eb * lv;
                let g = ecef_to_geodetic(&Vec3::new(a.x, a.y, a.z));
                pos.push(PosEpoch {
                    t,
                    lat_rad: g.lat_rad,
                    lon_rad: g.lon_rad,
                    h_m: g.h_m,
                    q: Quality::Fix,
                    ns: 20,
                    sd_m: [0.02; 3],
                    sd_cross_m: [0.0; 3],
                });
            }
        }
        Sim {
            imu,
            pos,
            traj: Trajectory::from_samples(traj).unwrap(),
            truth,
            lever,
        }
    }

    pub(crate) fn still(_: f64, s: &NavSample) -> Inputs {
        let f = s.c_eb.transpose() * (-gravity(&s.r_e) + 2.0 * omega_ie().cross(&s.v_e));
        let w = s.c_eb.transpose() * omega_ie();
        ([f.x, f.y, f.z], [w.x, w.y, w.z])
    }

    /// Level turn at 0.1 rad/s from t = 5 s.
    pub(crate) fn turn(t: f64, s: &NavSample) -> Inputs {
        let (mut f, mut w) = still(t, s);
        if t >= 5.0 {
            w[2] += 0.1;
            f[1] += 2.0;
        }
        (f, w)
    }

    fn run(sm: &Sim, pos: &[PosEpoch]) -> Result<Forward, InsError> {
        forward(&sm.imu, pos, sm.lever, &sm.traj, &InsConfig::default())
    }

    fn err_at(sm: &Sim, fw: &Forward, j: usize) -> f64 {
        let off = sm.imu.len() - fw.nav.len();
        (fw.nav[j].r_e - sm.truth[off + j].r_e).norm()
    }

    #[test]
    fn static_filter_estimates_the_vertical_accel_bias() {
        let ba = [0.0, 0.0, 0.05];
        let sm = sim(120, 0.0, still, ba, [0.0; 3]);
        let fw = run(&sm, &sm.pos).unwrap();
        let end = fw.nav.len() - 1;
        assert!(err_at(&sm, &fw, end) < 0.05);
        // only the component along local down is observable when static
        let s = fw.nav[end];
        let down = (s.c_eb.transpose() * gravity(&s.r_e)).normalize();
        let (est, tru) = (s.ba.dot(&down), Vector3::from(ba).dot(&down));
        assert!((est - tru).abs() < 0.1 * tru.abs(), "est {est} true {tru}");
        assert_eq!(fw.stats.rejected, 0);
    }

    /// Error state (truth minus estimate) of two nominal states.
    fn err_state(tr: &NavSample, es: &NavSample) -> V15 {
        let mut x = V15::zeros();
        x.fixed_rows_mut::<3>(IR).copy_from(&(tr.r_e - es.r_e));
        x.fixed_rows_mut::<3>(IV).copy_from(&(tr.v_e - es.v_e));
        let d = tr.c_eb * es.c_eb.transpose();
        x.fixed_rows_mut::<3>(IP).copy_from(
            &Vector3::new(
                d[(2, 1)] - d[(1, 2)],
                d[(0, 2)] - d[(2, 0)],
                d[(1, 0)] - d[(0, 1)],
            )
            .scale(0.5),
        );
        x.fixed_rows_mut::<3>(IBA).copy_from(&(tr.ba - es.ba));
        x.fixed_rows_mut::<3>(IBG).copy_from(&(tr.bg - es.bg));
        x
    }

    #[test]
    fn transition_matrix_matches_the_nonlinear_propagation() {
        let sm = sim(8, 20.0, turn, [0.0; 3], [0.0; 3]);
        let tr0 = sm.truth[600];
        let cfg = InsConfig::default();
        let mut worst = 0.0f64;
        for col in 0..15 {
            let mut d = V15::zeros();
            d[col] = [
                1e-3, 1e-3, 1e-3, 1e-4, 1e-4, 1e-4, 1e-5, 1e-5, 1e-5, 1e-5, 1e-5, 1e-5, 1e-4, 1e-4,
                1e-4,
            ][col];
            let mut es = tr0;
            es.r_e -= d.fixed_rows::<3>(IR);
            es.v_e -= d.fixed_rows::<3>(IV);
            es.c_eb = exp_so3(&(-d.fixed_rows::<3>(IP).into_owned())) * es.c_eb;
            es.ba -= d.fixed_rows::<3>(IBA);
            es.bg -= d.fixed_rows::<3>(IBG);
            let mut tr = tr0;
            let mut ekf = Ekf {
                s: es,
                p: M15::identity(),
                phi_acc: M15::identity(),
                lever: Vector3::zeros(),
                cfg: &cfg,
            };
            for imu in &sm.imu[601..801] {
                let (f, w) = (imu.accel, imu.gyro);
                tr = step(&tr, f, w, imu.t);
                ekf.predict(imu, imu.t);
            }
            let want = err_state(&tr, &ekf.s);
            let got = ekf.phi_acc * d;
            let scale = d[col].abs();
            let e = (want - got).amax() / scale;
            worst = worst.max(e);
        }
        // first-order Phi: about F*dt/2 (2.5 %) relative error is expected
        assert!(worst < 5e-2, "{worst}");
    }

    #[test]
    fn constant_velocity_tracks_the_truth() {
        let sm = sim(60, 20.0, still, [0.0; 3], [0.0; 3]);
        let fw = run(&sm, &sm.pos).unwrap();
        assert!(err_at(&sm, &fw, fw.nav.len() - 1) < 0.05);
        assert!(fw.mean_nis().is_finite() && fw.mean_nis() < 10.0);
        assert!(fw.stats.used > 200);
    }

    #[test]
    fn coordinated_turn_with_biases_tracks_the_truth() {
        let sm = sim(60, 20.0, turn, [0.02, 0.0, 0.0], [0.0, 0.0, 2e-4]);
        let fw = run(&sm, &sm.pos).unwrap();
        assert!(err_at(&sm, &fw, fw.nav.len() - 1) < 0.1);
        assert_eq!(fw.stats.rejected, 0);
    }

    #[test]
    fn gnss_gap_of_20_s_grows_then_recovers() {
        let sm = sim(90, 20.0, turn, [0.02, 0.0, 0.0], [1e-4, 0.0, 2e-4]);
        let (g0, g1) = (tn(40_000), tn(60_000));
        let pos: Vec<PosEpoch> = sm
            .pos
            .iter()
            .filter(|e| e.t < g0 || e.t > g1)
            .copied()
            .collect();
        let fw = run(&sm, &pos).unwrap();
        let off = sm.imu.len() - fw.nav.len();
        let idx = |t: GpsTime| fw.nav.partition_point(|s| s.t < t);
        let _ = off;
        let before = err_at(&sm, &fw, idx(g0));
        let end = err_at(&sm, &fw, idx(g1));
        let after = err_at(&sm, &fw, idx(tn(70_000)));
        assert!(end > before, "before {before} end {end}");
        assert!(end < 20.0, "end {end}");
        assert!(after < 0.2, "after {after}");
    }

    #[test]
    fn rtklib_cross_terms_are_signed_roots_of_covariances() {
        let mut e = sim(2, 0.0, still, [0.0; 3], [0.0; 3]).pos[0];
        // cov_ne = 2.5e-5 is written by RTKLIB as sqrt(2.5e-5) = 0.005
        e.sd_m = [0.01, 0.01, 0.01];
        e.sd_cross_m = [0.005, 0.0, -0.005];
        let c = meas_cov(&e, 0.001, &Matrix3::identity()).unwrap();
        // NED order: (n, e) = rho_ne sn se; (n, d) = -rho_un sn su, rho_un = -0.25
        assert!((c[(0, 1)] - 2.5e-5).abs() < 1e-12, "{}", c[(0, 1)]);
        assert!((c[(0, 2)] - 2.5e-5).abs() < 1e-12);
        assert!((c[(0, 0)] - 1e-4).abs() < 1e-12);
    }

    #[test]
    fn long_drift_without_gnss_recovers_through_the_forced_updates() {
        // 0.1 m/s^2 of unmodelled bias for 60 s drifts the position by 180 m
        let sm = sim(150, 20.0, turn, [0.1, 0.0, 0.0], [0.0; 3]);
        let (g0, g1) = (tn(30_000), tn(90_000));
        let pos: Vec<PosEpoch> = sm
            .pos
            .iter()
            .filter(|e| e.t < g0 || e.t > g1)
            .copied()
            .collect();
        // an overconfident filter (tiny noise and bias uncertainty) cannot follow the drift
        let cfg = InsConfig {
            accel_vrw: 1e-6,
            gyro_arw: 1e-6,
            accel_bias_rw: 0.0,
            gyro_bias_rw: 0.0,
            init_accel_bias_sd: 1e-6,
            init_gyro_bias_sd: 1e-6,
            ..InsConfig::default()
        };
        let fw = forward(&sm.imu, &pos, sm.lever, &sm.traj, &cfg).unwrap();
        assert!(
            fw.stats.rejected >= 5 && fw.stats.forced >= 1,
            "{:?}",
            fw.stats
        );
        let end = err_at(&sm, &fw, fw.nav.len() - 1);
        // the drift reaches 180 m; an overconfident filter converges slowly, but it does converge
        assert!(end < 5.0, "end {end} {:?}", fw.stats);
    }

    #[test]
    fn outlier_epoch_is_rejected() {
        let mut sm = sim(40, 20.0, still, [0.0; 3], [0.0; 3]);
        let k = 100;
        sm.pos[k].lat_rad += 50.0 / 6.4e6;
        let fw = run(&sm, &sm.pos).unwrap();
        assert_eq!(fw.stats.rejected, 1);
        assert!(err_at(&sm, &fw, fw.nav.len() - 1) < 0.05);
    }

    #[test]
    fn typed_errors() {
        let sm = sim(10, 0.0, still, [0.0; 3], [0.0; 3]);
        assert!(matches!(run(&sm, &[]), Err(InsError::NoPos)));
        let cfg = InsConfig {
            fix_sd_floor_m: 0.0,
            ..InsConfig::default()
        };
        let mut pos = sm.pos.clone();
        pos[3].sd_m = [0.0; 3];
        assert!(matches!(
            forward(&sm.imu, &pos, sm.lever, &sm.traj, &cfg),
            Err(InsError::BadCovariance { .. })
        ));
        let mut rev = sm.pos.clone();
        rev.reverse();
        assert!(matches!(run(&sm, &rev), Err(InsError::PosTime { .. })));
        assert!(matches!(
            forward(&[], &sm.pos, sm.lever, &sm.traj, &InsConfig::default()),
            Err(InsError::NoImu)
        ));
        let mut single = sm.pos.clone();
        for e in &mut single {
            e.q = Quality::Single;
        }
        assert!(matches!(run(&sm, &single), Err(InsError::NoInit)));
    }

    #[test]
    fn two_runs_are_bit_identical() {
        let sm = sim(30, 20.0, turn, [0.02, 0.0, 0.0], [0.0, 0.0, 2e-4]);
        let (a, b) = (run(&sm, &sm.pos).unwrap(), run(&sm, &sm.pos).unwrap());
        assert_eq!(a.nav.len(), b.nav.len());
        for (x, y) in a.nav.iter().zip(&b.nav) {
            let bits = |s: &NavSample| {
                s.r_e
                    .iter()
                    .chain(s.v_e.iter())
                    .chain(s.c_eb.iter())
                    .chain(s.ba.iter())
                    .map(|v| v.to_bits())
                    .collect::<Vec<_>>()
            };
            assert_eq!(bits(x), bits(y));
        }
    }

    #[test]
    fn split_step_matches_whole_step() {
        let sm = sim(2, 20.0, turn, [0.0; 3], [0.0; 3]);
        let s = sm.truth[10];
        let (f, w) = ([0.1, 2.0, -9.8], [0.01, 0.0, 0.1]);
        let whole = step(&s, f, w, tn(s.t.as_ns() / 1_000_000 - T0 / 1_000_000 + 5));
        let mid = step(&s, f, w, GpsTime::from_ns(s.t.as_ns() + 2_000_000));
        let two = step(&mid, f, w, whole.t);
        assert!((whole.r_e - two.r_e).norm() < 1e-6);
        assert!((whole.v_e - two.v_e).norm() < 1e-6);
        assert!((whole.c_eb - two.c_eb).amax() < 1e-9);
    }
}
