//! Rauch-Tung-Striebel smoother over the update epochs of the forward filter, in error-state form.
//!
//! Derivation (Groves 2013 §14.3; Rauch, Tung and Striebel 1965). The forward filter is closed loop:
//! at update epoch `k` the nominal state is `x_k+ = prior_k + dx_k` and the error `e_k` (truth minus
//! `x_k+`) has mean 0 and covariance `P_k+`. Between epochs the nominal runs on, so the error
//! relative to the prior nominal of epoch `k+1` is `e'_{k+1} = Phi e_k + w`, with `Phi = updates[k+1].phi`
//! and prior covariance `P_{k+1}-`. The forward estimate of `e'_{k+1}` is `dx_{k+1}` and its prior
//! mean is 0. The standard RTS gain for the linear error system is
//!
//! ```text
//! A_k = P_k+ Phi^T (P_{k+1}-)^-1
//! ```
//!
//! Let `s_k` be the smoothed error relative to the post nominal `x_k+`. The smoothed error of epoch
//! `k+1` relative to its *prior* nominal is `s_{k+1} + dx_{k+1}` (post = prior + dx). The RTS mean
//! update `e_k^s = e_k+ + A_k (e'^s_{k+1} - e'_{k+1}^-)` has `e_k+ = 0` and predicted `e'_{k+1}^- = 0`:
//!
//! ```text
//! s_N = 0          s_k = A_k (s_{k+1} + dx_{k+1})
//! P_k^s = P_k+ + A_k (P_{k+1}^s - P_{k+1}-) A_k^T
//! ```
//!
//! Records include periodic nodes (`dx = 0`, `P- = P+`) so that the interpolation in `smooth` spans
//! at most `RTS_NODE_S` (also inside GNSS gaps).
//! Sensitive data: `Debug` of `Smoothed` shows counts only.
use nalgebra::{Matrix3, SMatrix, Vector3};
use rustation_geo::Ecef;
use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_geo::{Ned, Rot, Vec3};
use rustation_time::GpsTime;

use crate::error::InsError;
use crate::filter::{Forward, IP, IR, IV, M15, V15, correct};
use crate::mech::NavSample;
use crate::tolerance::GIMBAL_COS_MIN;

/// Smoothed state of one update epoch.
#[derive(Clone, Copy)]
pub struct SmoothEpoch {
    pub t: GpsTime,
    /// Smoothed error relative to the forward post-update nominal state (order of `forward`'s state).
    pub s: V15,
    /// Smoothed covariance `P^s`.
    pub p: M15,
    pub sigma: Sigma,
}

/// Standard deviations of the smoothed state of one epoch, resolved in NED (position, velocity) and
/// as roll, pitch, heading errors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sigma {
    /// North, east, down, metres.
    pub pos_ned_m: [f64; 3],
    /// North, east, down, m/s.
    pub vel_ned_mps: [f64; 3],
    /// Roll, pitch, heading, radians.
    pub att_rph_rad: [f64; 3],
}

/// Median of the absolute values, RMS, and largest absolute value of a set of differences.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stat {
    pub median_abs: f64,
    pub rms: f64,
    pub max_abs: f64,
}

/// Forward versus smoothed trajectory over all IMU samples. Position in metres, attitude in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Separation {
    pub horizontal_m: Stat,
    /// Signed vertical difference (down), statistics of its magnitude.
    pub vertical_m: Stat,
    /// Roll, pitch, heading.
    pub att_rad: [Stat; 3],
}

pub struct Smoothed {
    /// Smoothed state at every sample of `Forward::nav`.
    pub nav: Vec<NavSample>,
    pub epochs: Vec<SmoothEpoch>,
    pub separation: Separation,
}

impl std::fmt::Debug for Smoothed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Smoothed(nav={}, epochs={}, <redacted>)",
            self.nav.len(),
            self.epochs.len()
        )
    }
}

fn sym(m: M15) -> M15 {
    (m + m.transpose()) * 0.5
}

/// Roll, pitch, heading of `C_nb` (ZYX).
pub(crate) fn rpy(m: &Matrix3<f64>) -> [f64; 3] {
    [
        m[(2, 1)].atan2(m[(2, 2)]),
        -m[(2, 0)].clamp(-1.0, 1.0).asin(),
        m[(1, 0)].atan2(m[(0, 0)]),
    ]
}

fn wrap(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}

pub(crate) fn r_ne(r_e: &Vector3<f64>) -> Matrix3<f64> {
    let g = ecef_to_geodetic(&Vec3::<Ecef>::new(r_e.x, r_e.y, r_e.z));
    Rot::<Ned, Ecef>::at(g.lat_rad, g.lon_rad).matrix()
}

/// Standard deviations of `p` (error state at nominal `s`) in NED and as Euler angles.
///
/// Attitude: `ψ` is resolved in ECEF; the body-frame rotation error is `ε_b = C_eb^T ψ` (from
/// `C_true = (I + [ψ]x) C = C (I + [ε_b]x)`), and the ZYX Euler-angle errors follow from the
/// Euler-rate relation `[dφ, dθ, dψ] = T(φ, θ) ε_b` with
/// `T = [[1, sφ tθ, cφ tθ], [0, cφ, -sφ], [0, sφ/cθ, cφ/cθ]]`.
fn sigma(p: &M15, s: &NavSample) -> Sigma {
    let r = r_ne(&s.r_e);
    let [roll, pitch, _] = rpy(&(r.transpose() * s.c_eb));
    let cp = pitch.cos().max(GIMBAL_COS_MIN);
    let (sr, cr, tp) = (roll.sin(), roll.cos(), pitch.sin() / cp);
    let t = Matrix3::new(1.0, sr * tp, cr * tp, 0.0, cr, -sr, 0.0, sr / cp, cr / cp);
    let mut m = SMatrix::<f64, 9, 15>::zeros();
    m.fixed_view_mut::<3, 3>(0, IR).copy_from(&r.transpose());
    m.fixed_view_mut::<3, 3>(3, IV).copy_from(&r.transpose());
    m.fixed_view_mut::<3, 3>(6, IP)
        .copy_from(&(t * s.c_eb.transpose()));
    let c = m * p * m.transpose();
    let sd = |i: usize| c[(i, i)].max(0.0).sqrt();
    Sigma {
        pos_ned_m: [sd(0), sd(1), sd(2)],
        vel_ned_mps: [sd(3), sd(4), sd(5)],
        att_rph_rad: [sd(6), sd(7), sd(8)],
    }
}

fn stat(v: &mut [f64]) -> Stat {
    let n = v.len() as f64;
    let rms = (v.iter().map(|x| x * x).sum::<f64>() / n).sqrt();
    for x in v.iter_mut() {
        *x = x.abs();
    }
    v.sort_by(f64::total_cmp);
    Stat {
        median_abs: v.get(v.len() / 2).copied().unwrap_or(f64::NAN),
        rms,
        max_abs: v.last().copied().unwrap_or(f64::NAN),
    }
}

fn separation(fw: &[NavSample], sm: &[NavSample]) -> Separation {
    let (mut h, mut v) = (Vec::new(), Vec::new());
    let mut a: [Vec<f64>; 3] = Default::default();
    for (f, s) in fw.iter().zip(sm) {
        let r = r_ne(&f.r_e);
        let d = r.transpose() * (s.r_e - f.r_e);
        h.push(d.x.hypot(d.y));
        v.push(d.z);
        let (pf, ps) = (
            rpy(&(r.transpose() * f.c_eb)),
            rpy(&(r.transpose() * s.c_eb)),
        );
        for ((x, pf), ps) in a.iter_mut().zip(pf).zip(ps) {
            x.push(wrap(ps - pf));
        }
    }
    let [mut a0, mut a1, mut a2] = a;
    Separation {
        horizontal_m: stat(&mut h),
        vertical_m: stat(&mut v),
        att_rad: [stat(&mut a0), stat(&mut a1), stat(&mut a2)],
    }
}

/// RTS smoother over the update epochs of a forward run, and the smoothed trajectory at IMU rate.
///
/// Epoch recursion and derivation: see the module doc. Samples of `fw.nav` get a correction in the
/// error-state form: for a sample at `t` with `t_k <= t < t_{k+1}` the correction is interpolated
/// linearly in time between `s_k` (relative to the post nominal of `k`, which the sample's forward
/// chain follows) and `s_{k+1} + dx_{k+1}` (relative to the prior nominal of `k+1`, the end of that
/// same chain), then applied like a filter update. Samples before the first epoch use
/// `s_0 + dx_0` (they belong to the chain before the first update); samples from the last epoch on
/// are unchanged (`s_N = 0`).
///
/// `Err(Cholesky)` names the epoch whose prior covariance is not positive definite.
pub fn smooth(fw: &Forward) -> Result<Smoothed, InsError> {
    // shortcut: linear interpolation of the corrections between records (updates and nodes, at most
    // RTS_NODE_S apart), not a smoothed propagation; upgrade if 4d shows errors between nodes.
    let u = &fw.updates;
    let n = u.len();
    let mut s = vec![V15::zeros(); n];
    let mut ps: Vec<M15> = u.iter().map(|r| r.p_post).collect();
    for k in (0..n.saturating_sub(1)).rev() {
        let (cur, nxt) = (&u[k], &u[k + 1]);
        let chol = nxt
            .p_prior
            .cholesky()
            .ok_or(InsError::Cholesky { t: nxt.t })?;
        // A = P+ Phi^T (P-)^-1, so A^T = (P-)^-1 Phi P+ (P symmetric)
        let a = chol.solve(&(nxt.phi * cur.p_post)).transpose();
        s[k] = a * (s[k + 1] + nxt.dx);
        ps[k] = sym(cur.p_post + a * (ps[k + 1] - nxt.p_prior) * a.transpose());
    }

    let epochs: Vec<SmoothEpoch> = u
        .iter()
        .zip(&s)
        .zip(&ps)
        .map(|((r, s), p)| SmoothEpoch {
            t: r.t,
            s: *s,
            p: *p,
            // at the forward post-update nominal: the smoothed one differs by s, a second-order effect
            sigma: sigma(p, &correct(&r.prior, &r.dx)),
        })
        .collect();

    // correction at the end of the chain that starts at epoch k: relative to the prior of k+1
    let end = |k: usize| match (s.get(k + 1), u.get(k + 1)) {
        (Some(s1), Some(r1)) => Some(s1 + r1.dx),
        _ => None,
    };
    let mut nav = Vec::with_capacity(fw.nav.len());
    for x in &fw.nav {
        let c = match u.partition_point(|r| r.t <= x.t).checked_sub(1) {
            // shortcut: samples before the first record share its correction (p0 is not smoothed
            // back), at most one node interval of drift; add a start record if that shows in 4d
            None => s.first().zip(u.first()).map(|(s0, r0)| s0 + r0.dx),
            Some(k) => match (end(k), s.get(k), u.get(k), u.get(k + 1)) {
                (Some(e), Some(sk), Some(r0), Some(r1)) => {
                    // two records at the same time (duplicated epoch): take the earlier correction
                    let span = r1.t.as_ns() - r0.t.as_ns();
                    let w = if span > 0 {
                        (x.t.as_ns() - r0.t.as_ns()) as f64 / span as f64
                    } else {
                        0.0
                    };
                    Some(sk * (1.0 - w) + e * w)
                }
                _ => None,
            },
        };
        nav.push(c.map_or(*x, |c| correct(x, &c)));
    }
    let separation = separation(&fw.nav, &nav);
    Ok(Smoothed {
        nav,
        epochs,
        separation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{InsConfig, RecordKind, UpdateRecord, forward, tests::*};
    use rustation_gnss::PosEpoch;

    fn smoothed(sm: &Sim, pos: &[PosEpoch]) -> (Forward, Smoothed) {
        let fw = forward(&sm.imu, pos, sm.lever, &sm.traj, &InsConfig::default()).unwrap();
        let s = smooth(&fw).unwrap();
        (fw, s)
    }

    /// Position error against the truth at every nav sample in `[a, b]`: (max, rms).
    fn err_range(sm: &Sim, nav: &[NavSample], a: GpsTime, b: GpsTime) -> (f64, f64) {
        let off = sm.imu.len() - nav.len();
        let e: Vec<f64> = nav
            .iter()
            .enumerate()
            .filter(|(_, s)| s.t >= a && s.t <= b)
            .map(|(j, s)| (s.r_e - sm.truth[off + j].r_e).norm())
            .collect();
        let rms = (e.iter().map(|v| v * v).sum::<f64>() / e.len() as f64).sqrt();
        (e.iter().copied().fold(0.0, f64::max), rms)
    }

    fn gap(sm: &Sim) -> (GpsTime, GpsTime, Vec<PosEpoch>) {
        let (g0, g1) = (tn(40_000), tn(60_000));
        let pos = sm
            .pos
            .iter()
            .filter(|e| e.t < g0 || e.t > g1)
            .copied()
            .collect();
        (g0, g1, pos)
    }

    #[test]
    fn smoothing_shrinks_the_error_inside_a_gnss_gap() {
        let sm = sim(90, 20.0, turn, [0.05, 0.0, 0.0], [5e-4, 0.0, 1e-3]);
        let (g0, g1, pos) = gap(&sm);
        let (fw, s) = smoothed(&sm, &pos);
        let (fmax, _) = err_range(&sm, &fw.nav, g0, g1);
        let (smax, _) = err_range(&sm, &s.nav, g0, g1);
        assert!(fmax > 0.5, "forward gap error {fmax}");
        assert!(smax < 0.5 * fmax, "smoothed {smax} forward {fmax}");
        // the middle of the gap, where linear interpolation between updates 20 s apart failed
        let (m0, m1) = (tn(48_000), tn(52_000));
        let (fmid, _) = err_range(&sm, &fw.nav, m0, m1);
        let (smid, _) = err_range(&sm, &s.nav, m0, m1);
        assert!(smid < 0.5 * fmid, "mid: smoothed {smid} forward {fmid}");
    }

    #[test]
    fn without_a_gap_smoothing_does_not_hurt() {
        let sm = sim(60, 20.0, turn, [0.02, 0.0, 0.0], [0.0, 0.0, 2e-4]);
        let (fw, s) = smoothed(&sm, &sm.pos);
        let (a, b) = (fw.nav[0].t, fw.nav[fw.nav.len() - 1].t);
        let (_, fr) = err_range(&sm, &fw.nav, a, b);
        let (_, sr) = err_range(&sm, &s.nav, a, b);
        assert!(sr <= fr, "smoothed rms {sr} forward rms {fr}");
        for (e, u) in s.epochs.iter().zip(&fw.updates) {
            assert!(e.p.trace() <= u.p_post.trace() * (1.0 + 1e-9));
        }
        assert!(s.separation.horizontal_m.rms.is_finite());
    }

    #[test]
    fn single_update_is_handled() {
        let sm = sim(10, 0.0, still, [0.0; 3], [0.0; 3]);
        let mut fw = forward(&sm.imu, &sm.pos, sm.lever, &sm.traj, &InsConfig::default()).unwrap();
        fw.updates.retain(|r| r.kind == RecordKind::Update);
        fw.updates.truncate(1);
        let s = smooth(&fw).unwrap();
        assert_eq!(s.epochs.len(), 1);
        assert_eq!(s.nav.len(), fw.nav.len());
        assert_eq!(s.epochs[0].s, V15::zeros());
        // samples before the only epoch carry its correction, later ones are unchanged
        let last = s.nav.len() - 1;
        assert_eq!(s.nav[last].r_e, fw.nav[last].r_e);
    }

    #[test]
    fn no_updates_leaves_the_trajectory_alone() {
        let sm = sim(10, 0.0, still, [0.0; 3], [0.0; 3]);
        let mut fw = forward(&sm.imu, &sm.pos, sm.lever, &sm.traj, &InsConfig::default()).unwrap();
        fw.updates.clear();
        let s = smooth(&fw).unwrap();
        assert!(s.epochs.is_empty());
        assert_eq!(s.nav[5].r_e, fw.nav[5].r_e);
    }

    #[test]
    fn two_runs_are_bit_identical() {
        let sm = sim(40, 20.0, turn, [0.02, 0.0, 0.0], [0.0, 0.0, 2e-4]);
        let (_, _, pos) = gap(&sm);
        let (_, a) = smoothed(&sm, &pos);
        let (_, b) = smoothed(&sm, &pos);
        let bits = |s: &Smoothed| {
            s.nav
                .iter()
                .flat_map(|x| x.r_e.iter().chain(x.c_eb.iter()).map(|v| v.to_bits()))
                .chain(
                    s.epochs
                        .iter()
                        .flat_map(|e| e.p.iter().map(|v| v.to_bits())),
                )
                .collect::<Vec<_>>()
        };
        assert_eq!(bits(&a), bits(&b));
    }

    #[test]
    fn non_positive_prior_covariance_is_a_typed_error() {
        let sm = sim(10, 0.0, still, [0.0; 3], [0.0; 3]);
        let mut fw = forward(&sm.imu, &sm.pos, sm.lever, &sm.traj, &InsConfig::default()).unwrap();
        let bad: &mut UpdateRecord = &mut fw.updates[3];
        bad.p_prior[(0, 0)] = -1.0;
        let t = bad.t;
        match smooth(&fw) {
            Err(InsError::Cholesky { t: e }) => assert_eq!(e, t),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn attitude_sigma_maps_a_yaw_error_to_heading() {
        // a pure rotation error about local down is a pure heading error
        let sm = sim(2, 0.0, still, [0.0; 3], [0.0; 3]);
        let s = sm.truth[10];
        let r = r_ne(&s.r_e);
        let mut p = M15::zeros();
        let psi = r * Vector3::new(0.0, 0.0, 1e-3);
        p.fixed_view_mut::<3, 3>(IP, IP)
            .copy_from(&(psi * psi.transpose()));
        let g = sigma(&p, &s);
        // exact: with eps_b = C^T psi, T eps_b = (0, 0, |psi|) for any roll and pitch
        assert!((g.att_rph_rad[2] - 1e-3).abs() < 1e-12, "{g:?}");
        assert!(
            g.att_rph_rad[0] < 1e-12 && g.att_rph_rad[1] < 1e-12,
            "{g:?}"
        );
    }
}
