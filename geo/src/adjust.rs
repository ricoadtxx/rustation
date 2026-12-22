//! Strip adjustment without control: one boresight correction for the whole sensor plus a height
//! offset and drift per survey line, fitted so that lines agree where they cover the same cell.
//! With GCP a common height offset is added after the relative solve.
//!
//! Model (all small, linear): the height of a point of line `L` at normalised time `tau` becomes
//! `z + J . delta + a_L + b_L * tau`, with `J` from `Georeferencer::height_jacobian` (computed at
//! `delta = 0`).
//! shortcut: vertical-only, horizontal effect of delta on sloped cells ignored; upgrade to a plane
//! fit per cell if yaw stays unobservable (in level flight `J_yaw` is 0 and the prior holds it).
//!
//! Sensitive data: the result holds calibration values and positions are never kept, so `Debug` of
//! `Adjustment` prints nothing of the values and errors carry no data.
use std::collections::BTreeMap;
use std::fmt;

use nalgebra::{DMatrix, DVector};

use crate::gcp::Gcp;
use crate::tolerance::{
    GCP_MIN_POINTS, GCP_RADIUS_M, STRIP_ADJUST_ITERATIONS, STRIP_CELL_M, STRIP_GAUGE_WEIGHT,
    STRIP_HUBER_K, STRIP_MAX_CELL_STD_M, STRIP_MIN_POINTS, STRIP_OBS_SIGMA_M, STRIP_PRIOR_A_M,
    STRIP_PRIOR_B_M, STRIP_PRIOR_DELTA_RAD, STRIP_TIE_MAX_POINTS, STRIP_TIE_STRIDE,
};

/// One kept point: normalised time in its line, ellipsoid height (or `z - gcp.h` near a GCP), and
/// the height derivative with respect to the boresight correction.
#[derive(Clone, Copy)]
pub struct TiePoint {
    pub tau: f64,
    pub z_m: f64,
    pub j: [f64; 3],
}

/// Collects the points the adjustment needs while a cloud is georeferenced (no LAS written).
pub struct TieCollector {
    gcps: Vec<Gcp>,
    // Sorted by (cell, line): the observation order is fixed.
    cells: BTreeMap<(i64, i64, u16), Vec<TiePoint>>,
    /// Per GCP: (line, point with `z_m = z - gcp.h`).
    gcp_pts: Vec<Vec<(u16, TiePoint)>>,
}

impl TieCollector {
    pub fn new(gcps: &[Gcp]) -> Self {
        Self {
            gcps: gcps.to_vec(),
            cells: BTreeMap::new(),
            gcp_pts: vec![Vec::new(); gcps.len()],
        }
    }

    fn tie_cell(e: f64, n: f64) -> Option<(i64, i64)> {
        // `as` saturates and maps NaN to 0: a bad coordinate lands in an edge cell, never a panic.
        let (ix, iy) = (
            (e / STRIP_CELL_M).floor() as i64,
            (n / STRIP_CELL_M).floor() as i64,
        );
        (ix.rem_euclid(STRIP_TIE_STRIDE) == 0 && iy.rem_euclid(STRIP_TIE_STRIDE) == 0)
            .then_some((ix, iy))
    }

    fn near(g: &Gcp, e: f64, n: f64) -> bool {
        (e - g.easting_m).hypot(n - g.northing_m) <= GCP_RADIUS_M
    }

    /// Whether `add` would keep a point here; the caller computes the Jacobian only then.
    pub fn wants(&self, e: f64, n: f64, line: u16, single: bool) -> bool {
        (single && line > 0 && Self::tie_cell(e, n).is_some())
            || self.gcps.iter().any(|g| Self::near(g, e, n))
    }

    /// Record one point (UTM metres, ellipsoid height `p.z_m`) of survey line `line` (0 = none);
    /// `single` = the return is the only one of its pulse.
    pub fn add(&mut self, e: f64, n: f64, line: u16, single: bool, p: TiePoint) {
        if let Some((ix, iy)) = Self::tie_cell(e, n).filter(|_| single && line > 0) {
            let v = self.cells.entry((ix, iy, line)).or_default();
            if v.len() < STRIP_TIE_MAX_POINTS {
                v.push(p);
            }
        }
        for (g, v) in self.gcps.iter().zip(&mut self.gcp_pts) {
            if Self::near(g, e, n) {
                v.push((
                    line,
                    TiePoint {
                        z_m: p.z_m - g.h_m,
                        ..p
                    },
                ));
            }
        }
    }

    /// Fit the corrections.
    pub fn solve(self) -> Result<Adjustment, AdjustError> {
        let obs = self.observations();
        if obs.is_empty() {
            return Err(AdjustError::NoObservations);
        }
        let mut ids: Vec<u16> = obs.iter().flat_map(|o| [o.a.0, o.b.0]).collect();
        ids.sort_unstable();
        ids.dedup();
        let nl = ids.len();
        let idx = |l: u16| ids.binary_search(&l).unwrap_or(0); // every id came from `ids`
        let dim = 3 + 2 * nl;
        // Sparse rows: (column, value) pairs, and the right side y with `row . x = y`.
        let rows: Vec<(Vec<(usize, f64)>, f64)> = obs
            .iter()
            .map(|o| {
                let (ia, ib) = (idx(o.a.0), idx(o.b.0));
                let mut r: Vec<(usize, f64)> = o.dj.iter().copied().enumerate().collect();
                r.extend([
                    (3 + ia, 1.0),
                    (3 + ib, -1.0),
                    (3 + nl + ia, o.a.1),
                    (3 + nl + ib, -o.b.1),
                ]);
                (r, -o.dz)
            })
            .collect();
        let prior = |k: usize| {
            let s = match k {
                0..3 => STRIP_PRIOR_DELTA_RAD,
                _ if k < 3 + nl => STRIP_PRIOR_A_M,
                _ => STRIP_PRIOR_B_M,
            };
            1.0 / (s * s)
        };
        let base_w = 1.0 / (STRIP_OBS_SIGMA_M * STRIP_OBS_SIGMA_M);
        let fit = |w: &[f64]| -> Result<DVector<f64>, AdjustError> {
            let mut n = DMatrix::<f64>::zeros(dim, dim);
            let mut b = DVector::<f64>::zeros(dim);
            for ((r, y), wi) in rows.iter().zip(w) {
                let wi = wi * base_w;
                for &(ci, vi) in r {
                    b[ci] += wi * vi * y;
                    for &(cj, vj) in r {
                        n[(ci, cj)] += wi * vi * vj;
                    }
                }
            }
            for k in 0..dim {
                n[(k, k)] += prior(k);
            }
            for i in 0..nl {
                for j in 0..nl {
                    n[(3 + i, 3 + j)] += STRIP_GAUGE_WEIGHT;
                }
            }
            let x = n.cholesky().ok_or(AdjustError::Singular)?.solve(&b);
            if x.iter().all(|v| v.is_finite()) {
                Ok(x)
            } else {
                Err(AdjustError::Singular)
            }
        };
        let residuals = |x: &DVector<f64>| -> Vec<f64> {
            rows.iter()
                .map(|(r, y)| r.iter().map(|&(c, v)| v * x[c]).sum::<f64>() - y)
                .collect()
        };
        let mut w = vec![1.0; rows.len()];
        let mut x = fit(&w)?;
        for _ in 0..STRIP_ADJUST_ITERATIONS {
            let k = STRIP_HUBER_K * robust_sigma(&residuals(&x)).max(STRIP_OBS_SIGMA_M * 0.1);
            for (wi, r) in w.iter_mut().zip(residuals(&x)) {
                *wi = if r.abs() <= k { 1.0 } else { k / r.abs() };
            }
            x = fit(&w)?;
        }
        let mut adj = Adjustment {
            delta_rad: [x[0], x[1], x[2]],
            offset_m: 0.0,
            gcp_used: 0,
            lines: ids
                .iter()
                .enumerate()
                .map(|(i, &l)| LineCorrection {
                    line: l,
                    a_m: x[3 + i],
                    b_m: x[3 + nl + i],
                })
                .collect(),
            observations: rows.len(),
            robust_sigma_m: robust_sigma(&residuals(&x)),
            iterations: STRIP_ADJUST_ITERATIONS,
        };
        // GCP tie: the median over GCPs of the median corrected dz of each GCP.
        let mut per_gcp: Vec<f64> = self
            .gcp_pts
            .iter()
            .filter(|v| v.len() >= GCP_MIN_POINTS)
            .map(|v| {
                let mut d: Vec<f64> = v
                    .iter()
                    .map(|(l, p)| {
                        let dj: f64 = p.j.iter().zip(adj.delta_rad).map(|(a, b)| a * b).sum();
                        p.z_m + dj + adj.height_m(*l, p.tau)
                    })
                    .collect();
                median(&mut d)
            })
            .collect();
        adj.gcp_used = per_gcp.len();
        if !per_gcp.is_empty() {
            adj.offset_m = -median(&mut per_gcp);
        }
        Ok(adj)
    }

    /// One observation per pair of valid (cell, line) means in the same cell, in sorted order.
    fn observations(&self) -> Vec<Obs> {
        // (cell, line, mean z, mean j, mean tau) of the valid (cell, line)s.
        let mut valid = Vec::new();
        for (&(ix, iy, line), v) in &self.cells {
            let n = v.len();
            if n < STRIP_MIN_POINTS {
                continue;
            }
            let nf = n as f64;
            let z = v.iter().map(|p| p.z_m).sum::<f64>() / nf;
            let var = v.iter().map(|p| (p.z_m - z).powi(2)).sum::<f64>() / (nf - 1.0);
            if var.sqrt() > STRIP_MAX_CELL_STD_M || !var.is_finite() {
                continue;
            }
            let mean = |f: &dyn Fn(&TiePoint) -> f64| v.iter().map(f).sum::<f64>() / nf;
            let j = [mean(&|p| p.j[0]), mean(&|p| p.j[1]), mean(&|p| p.j[2])];
            valid.push(((ix, iy), line, z, j, mean(&|p| p.tau)));
        }
        let mut obs = Vec::new();
        for cell in valid.chunk_by(|a, b| a.0 == b.0) {
            for (i, a) in cell.iter().enumerate() {
                for b in &cell[i + 1..] {
                    obs.push(Obs {
                        a: (a.1, a.4),
                        b: (b.1, b.4),
                        dz: a.2 - b.2,
                        dj: [a.3[0] - b.3[0], a.3[1] - b.3[1], a.3[2] - b.3[2]],
                    });
                }
            }
        }
        obs
    }
}

/// Observation `0 = dz + dj . delta + (a_a + b_a tau_a) - (a_b + b_b tau_b)`; lines as (id, tau).
struct Obs {
    a: (u16, f64),
    b: (u16, f64),
    dz: f64,
    dj: [f64; 3],
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match (n.checked_sub(1).map(|l| l / 2), v.get(n / 2)) {
        (Some(lo), Some(hi)) => (v[lo] + hi) / 2.0,
        _ => 0.0,
    }
}

/// 1.4826 x median absolute deviation (about the median).
fn robust_sigma(r: &[f64]) -> f64 {
    let mut v = r.to_vec();
    let m = median(&mut v);
    let mut d: Vec<f64> = r.iter().map(|x| (x - m).abs()).collect();
    1.4826 * median(&mut d)
}

/// Height offset and drift of one line, metres.
#[derive(Clone, Copy, PartialEq)]
pub struct LineCorrection {
    pub line: u16,
    pub a_m: f64,
    pub b_m: f64,
}

/// Result of the strip adjustment: calibration values, never printed by `Debug`.
#[derive(Clone, PartialEq)]
pub struct Adjustment {
    /// Boresight correction (roll, pitch, yaw), radians, body frame.
    pub delta_rad: [f64; 3],
    /// Common height offset from the GCP tie, metres; 0 without GCP.
    pub offset_m: f64,
    /// GCPs with enough points that set `offset_m` (all of them: a GCP check after the tie measures
    /// the spread between GCPs, not an independent accuracy).
    pub gcp_used: usize,
    /// By line id.
    pub lines: Vec<LineCorrection>,
    pub observations: usize,
    /// 1.4826 x MAD of the final residuals, metres.
    pub robust_sigma_m: f64,
    pub iterations: usize,
}

impl fmt::Debug for Adjustment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Adjustment { .. }")
    }
}

impl Adjustment {
    /// Height correction of a point of `line` at normalised time `tau`, metres (0 offset and drift
    /// for a line without observations, only the common offset).
    pub fn height_m(&self, line: u16, tau: f64) -> f64 {
        let l = self
            .lines
            .binary_search_by_key(&line, |c| c.line)
            .ok()
            .and_then(|i| self.lines.get(i));
        self.offset_m + l.map_or(0.0, |c| c.a_m + c.b_m * tau)
    }
}

/// Why the adjustment could not be solved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustError {
    /// No cell is covered by two lines (valid cells only).
    NoObservations,
    /// The normal equations are not positive definite or the data is not finite.
    Singular,
}

impl fmt::Display for AdjustError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoObservations => f.write_str("strip adjustment: no cell is covered by two lines"),
            Self::Singular => f.write_str(
                "strip adjustment: normal equations are not positive definite or data is not finite",
            ),
        }
    }
}

impl std::error::Error for AdjustError {}

#[cfg(test)]
mod tests {
    use super::*;

    const DELTA: [f64; 3] = [0.05, -0.03, 0.02]; // degrees; yaw has J = 0 below
    // (a, b) per line, a sums to 0.
    const AB: [(f64, f64); 3] = [(0.12, 0.05), (-0.07, -0.03), (-0.05, 0.02)];

    /// Deterministic pseudo-random in [-0.5, 0.5).
    fn rnd(state: &mut u64) -> f64 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (*state >> 11) as f64 / (1u64 << 53) as f64 - 0.5
    }

    /// Flat world at height `h`: 3 lines over `cells` tie cells. A level body has `J = (-vy, vx, 0)`
    /// (yaw does not move the height), with `vy` across track (sign flips for the opposite
    /// direction) and `vx` along track, both varying per line and cell.
    fn collector(cells: usize, blunder_every: usize, reversed: bool) -> TieCollector {
        let mut c = TieCollector::new(&[]);
        let d = DELTA.map(f64::to_radians);
        let mut s = 7u64;
        let order: Vec<usize> = if reversed {
            (0..cells).rev().collect()
        } else {
            (0..cells).collect()
        };
        let all: Vec<_> = (0..cells)
            .map(|_| {
                (0..3)
                    .map(|l| {
                        let sign = if l == 1 { -1.0 } else { 1.0 };
                        let vy = sign * (20.0 * rnd(&mut s) + 10.0 * l as f64 * 0.1);
                        (vy, 6.0 * rnd(&mut s), rnd(&mut s))
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        for &k in &order {
            let e = 4.0 * (k % 40) as f64 + 0.5;
            let n = 4.0 * (k / 40) as f64 + 0.5;
            for (l, &(vy, vx, tau)) in all[k].iter().enumerate() {
                let j = [-vy, vx, 0.0];
                let jd: f64 = j.iter().zip(d).map(|(a, b)| a * b).sum();
                let (a, b) = AB[l];
                let mut z = 50.0 - jd - a - b * tau;
                if blunder_every > 0 && l == 2 && k % blunder_every == 0 {
                    z += 1.0;
                }
                for i in 0..STRIP_MIN_POINTS + 1 {
                    let spread = if i % 2 == 0 { 0.01 } else { -0.01 };
                    c.add(
                        e,
                        n,
                        l as u16 + 1,
                        true,
                        TiePoint {
                            tau,
                            z_m: z + spread,
                            j,
                        },
                    );
                }
            }
        }
        c
    }

    #[test]
    fn recovers_boresight_and_line_terms() {
        let a = collector(800, 0, false).solve().unwrap();
        assert_eq!(a.iterations, STRIP_ADJUST_ITERATIONS);
        assert_eq!(a.lines.len(), 3);
        assert_eq!(a.observations, 800 * 3);
        // Roll and pitch are observable (J varies between lines in a cell); yaw has J = 0 and stays
        // at its prior (0).
        assert!((a.delta_rad[0] - 0.05f64.to_radians()).abs() < 2e-5, "roll");
        assert!(
            (a.delta_rad[1] - (-0.03f64).to_radians()).abs() < 2e-5,
            "pitch"
        );
        assert!(a.delta_rad[2].abs() < 1e-9, "yaw");
        for (c, (ta, tb)) in a.lines.iter().zip(AB) {
            assert!((c.a_m - ta).abs() < 5e-3, "a {} {}", c.a_m, ta);
            assert!((c.b_m - tb).abs() < 1e-2, "b {} {}", c.b_m, tb);
        }
        // Gauge.
        assert!(a.lines.iter().map(|c| c.a_m).sum::<f64>().abs() < 1e-6);
        assert_eq!(a.offset_m, 0.0);
    }

    #[test]
    fn blunders_are_downweighted() {
        let a = collector(800, 20, false).solve().unwrap();
        assert!((a.delta_rad[0] - 0.05f64.to_radians()).abs() < 1e-4);
        assert!((a.delta_rad[1] - (-0.03f64).to_radians()).abs() < 1e-4);
        for (c, (ta, _)) in a.lines.iter().zip(AB) {
            assert!((c.a_m - ta).abs() < 2e-2, "a {} {}", c.a_m, ta);
        }
        // 1 m blunders in 5% of the cells: the robust sigma stays at the noise level.
        assert!(a.robust_sigma_m < 0.05);
    }

    #[test]
    fn order_does_not_matter() {
        assert_eq!(
            collector(200, 0, false).solve().unwrap(),
            collector(200, 0, true).solve().unwrap()
        );
    }

    #[test]
    fn nan_is_singular_and_empty_is_an_error() {
        let mut c = collector(20, 0, false);
        let nan = TiePoint {
            tau: 0.0,
            z_m: 1.0,
            j: [f64::NAN; 3],
        };
        for _ in 0..STRIP_MIN_POINTS {
            c.add(400.5, 0.5, 1, true, nan);
            c.add(400.5, 0.5, 2, true, nan);
        }
        assert_eq!(c.solve().unwrap_err(), AdjustError::Singular);
        assert_eq!(
            TieCollector::new(&[]).solve().unwrap_err(),
            AdjustError::NoObservations
        );
    }

    #[test]
    fn gcp_offset_ties_the_cloud() {
        let g = Gcp {
            easting_m: 2.25,
            northing_m: 2.25,
            h_m: 50.0,
        };
        let mut c = collector(200, 0, false);
        c.gcps = vec![g];
        c.gcp_pts = vec![Vec::new()];
        // Not a tie cell (cell index 2): only the GCP wants these points.
        assert!(c.wants(2.25, 2.25, 1, true));
        for _ in 0..GCP_MIN_POINTS {
            c.add(
                2.25,
                2.25,
                1,
                true,
                TiePoint {
                    tau: 0.0,
                    z_m: 50.3,
                    j: [0.0; 3],
                },
            );
        }
        let a = c.solve().unwrap();
        // Line 1 has a_1 = 0.12 in the truth, so after the relative solve the GCP dz is 0.3 + a_1.
        let want = -(0.3 + a.lines[0].a_m);
        assert!((a.offset_m - want).abs() < 1e-9);
        assert!((a.height_m(1, 0.0) - (a.lines[0].a_m + want)).abs() < 1e-9);
        assert!((a.height_m(99, 0.3) - want).abs() < 1e-9);
    }

    #[test]
    fn does_not_want_off_grid_or_multiple_returns() {
        let c = TieCollector::new(&[]);
        assert!(c.wants(0.5, 0.5, 1, true));
        assert!(!c.wants(0.5, 0.5, 1, false));
        assert!(!c.wants(0.5, 0.5, 0, true));
        assert!(!c.wants(1.5, 0.5, 1, true));
    }
}
