//! Strip adjustment without control: one boresight correction for the whole sensor plus a height
//! offset and drift per survey line, fitted so that lines agree where they cover the same cell.
//! With GCP a common height offset is added after the relative solve.
//! Several overlapping flights are solved jointly (`solve_flights`); a line is then (flight, line)
//! and flights of the same sensor and calibration share one boresight correction.
//!
//! Model (all small, linear): the height of a point of line `L` at normalised time `tau` becomes
//! `z + J . delta + a_L + b_L * tau`, with `J` from `Georeferencer::height_jacobian` (computed at
//! `delta = 0`).
//!
//! `AdjustMethod::Precise` adds a height correction `c_L(tau)` per line, piecewise linear on equally
//! spaced nodes, so an error that changes along a line can be followed.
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
    STRIP_HUBER_K, STRIP_MAX_CELL_STD_M, STRIP_MIN_FLIGHT_CELLS, STRIP_MIN_POINTS,
    STRIP_OBS_SIGMA_M, STRIP_PRECISE_MAX_INTERVALS, STRIP_PRECISE_NODE_SIGMA_M,
    STRIP_PRECISE_STEP_SIGMA_M, STRIP_PRECISE_WINDOW_S, STRIP_PRIOR_A_M, STRIP_PRIOR_B_M,
    STRIP_PRIOR_DELTA_RAD, STRIP_TIE_MAX_POINTS, STRIP_TIE_STRIDE,
};

/// Which unknowns the adjustment solves for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdjustMethod {
    /// Boresight, and an offset and drift per line.
    #[default]
    Robust,
    /// `Robust` plus height nodes about every `STRIP_PRECISE_WINDOW_S` along each line.
    Precise,
}

impl AdjustMethod {
    /// The word in command lines and files.
    pub fn key(self) -> &'static str {
        match self {
            Self::Robust => "robust",
            Self::Precise => "precise",
        }
    }

    /// The word shown to people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Robust => "Robust",
            Self::Precise => "Precise",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Robust, Self::Precise]
            .into_iter()
            .find(|m| m.key() == key)
    }
}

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
        let one = FlightTies {
            ties: self.reduce(),
            boresight: 0,
        };
        solve_flights(vec![one])?
            .pop()
            .ok_or(AdjustError::NoObservations)
    }

    /// What the solver needs of the collected points.
    pub fn reduce(self) -> Ties {
        Ties {
            means: self.means(),
            gcp: self.gcp_pts,
            durations: Vec::new(),
        }
    }

    /// The valid (cell, line) means, sorted by (cell, line).
    fn means(&self) -> Vec<TieMean> {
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
            valid.push(TieMean {
                cell: (ix, iy),
                line,
                z,
                j,
                tau: mean(&|p| p.tau),
            });
        }
        valid
    }
}

/// Mean of the tie points of one (cell, line); a position, so there is no `Debug`.
#[derive(Clone, Copy)]
pub struct TieMean {
    pub cell: (i64, i64),
    pub line: u16,
    pub z: f64,
    pub j: [f64; 3],
    pub tau: f64,
}

/// The reduced tie points of one flight (`TieCollector::reduce`), small enough to keep in a file.
#[derive(Clone, Default)]
pub struct Ties {
    /// Sorted by (cell, line).
    pub means: Vec<TieMean>,
    /// Per GCP: (line, point with `z_m = z - gcp.h`).
    pub gcp: Vec<Vec<(u16, TiePoint)>>,
    /// (line, duration in seconds), filled by the caller that knows the survey lines. Only
    /// `AdjustMethod::Precise` uses it; a line without one gets a single interval.
    pub durations: Vec<(u16, f64)>,
}

/// The tie points of one flight for `solve_flights`.
pub struct FlightTies {
    pub ties: Ties,
    /// Boresight group: flights with the same value (same sensor and calibration) share one
    /// correction.
    pub boresight: usize,
}

/// Groups of flights that are connected by shared cells, directly or through other flights: each
/// group ascending, groups ordered by their first index. `solve_flights` accepts one group.
pub fn connected_flights(flights: &[FlightTies]) -> Vec<Vec<usize>> {
    let means: Vec<_> = flights.iter().map(|f| f.ties.means.as_slice()).collect();
    connected(&means)
}

fn connected(flights: &[&[TieMean]]) -> Vec<Vec<usize>> {
    let n = flights.len();
    let mut cells: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (f, means) in flights.iter().enumerate() {
        for m in *means {
            let v = cells.entry(m.cell).or_default();
            if v.last() != Some(&f) {
                v.push(f);
            }
        }
    }
    let mut shared = vec![0usize; n * n];
    for v in cells.values() {
        for (i, &a) in v.iter().enumerate() {
            for &b in &v[i + 1..] {
                shared[a * n + b] += 1;
                shared[b * n + a] += 1;
            }
        }
    }
    let mut seen = vec![false; n];
    let mut groups = Vec::new();
    for first in 0..n {
        if seen[first] {
            continue;
        }
        seen[first] = true;
        let mut group = vec![first];
        let mut i = 0;
        while let Some(&a) = group.get(i) {
            for b in 0..n {
                if !seen[b] && shared[a * n + b] >= STRIP_MIN_FLIGHT_CELLS {
                    seen[b] = true;
                    group.push(b);
                }
            }
            i += 1;
        }
        group.sort_unstable();
        groups.push(group);
    }
    groups
}

/// [`solve_flights_as`] with `AdjustMethod::Robust`.
pub fn solve_flights(flights: Vec<FlightTies>) -> Result<Vec<Adjustment>, AdjustError> {
    solve_flights_as(flights, AdjustMethod::Robust)
}

/// Fit the corrections of all flights together; the results are in the order of `flights`. Every
/// collector must have been made with the same GCP list, and the same UTM zone (not checkable here).
pub fn solve_flights_as(
    flights: Vec<FlightTies>,
    method: AdjustMethod,
) -> Result<Vec<Adjustment>, AdjustError> {
    let gcps = flights.first().map_or(0, |f| f.ties.gcp.len());
    if let Some(flight) = flights.iter().position(|f| f.ties.gcp.len() != gcps) {
        return Err(AdjustError::GcpMismatch { flight });
    }
    let means: Vec<_> = flights.iter().map(|f| f.ties.means.as_slice()).collect();
    let obs = observations(&means);
    if obs.is_empty() {
        return Err(AdjustError::NoObservations);
    }
    // Group 0 holds flight 0, so the second group starts with the first flight not connected to it.
    if let Some(&flight) = connected(&means).get(1).and_then(|g| g.first()) {
        return Err(AdjustError::Unconnected { flight });
    }
    let mut ids: Vec<(usize, u16)> = obs
        .iter()
        .flat_map(|o| [(o.a.0, o.a.1), (o.b.0, o.b.1)])
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut groups: Vec<usize> = flights.iter().map(|f| f.boresight).collect();
    groups.sort_unstable();
    groups.dedup();
    // Every id and group came from the lists searched.
    let idx = |l: (usize, u16)| ids.binary_search(&l).unwrap_or(0);
    let col: Vec<usize> = flights
        .iter()
        .map(|f| 3 * groups.binary_search(&f.boresight).unwrap_or(0))
        .collect();
    let (nd, nl) = (3 * groups.len(), ids.len());
    // Per line: the column of its first node and its intervals (0: no nodes).
    let mut dim = nd + 2 * nl;
    let nodes: Vec<(usize, usize)> = ids
        .iter()
        .map(|&(f, line)| {
            if method == AdjustMethod::Robust {
                return (dim, 0);
            }
            let duration = flights[f].ties.durations.iter().find(|d| d.0 == line);
            let m = intervals(duration.map_or(0.0, |d| d.1));
            let first = dim;
            dim += m + 1;
            (first, m)
        })
        .collect();
    // Sparse rows: (column, value) pairs, and the right side y with `row . x = y`.
    let rows: Vec<(Vec<(usize, f64)>, f64)> = obs
        .iter()
        .map(|o| {
            let (ia, ib) = (idx((o.a.0, o.a.1)), idx((o.b.0, o.b.1)));
            let (ca, cb) = (col[o.a.0], col[o.b.0]);
            let mut r: Vec<(usize, f64)> = Vec::with_capacity(10);
            if ca == cb {
                r.extend((0..3).map(|k| (ca + k, o.a.3[k] - o.b.3[k])));
            } else {
                r.extend((0..3).map(|k| (ca + k, o.a.3[k])));
                r.extend((0..3).map(|k| (cb + k, -o.b.3[k])));
            }
            r.extend([
                (nd + ia, 1.0),
                (nd + ib, -1.0),
                (nd + nl + ia, o.a.2),
                (nd + nl + ib, -o.b.2),
            ]);
            for (i, tau, sign) in [(ia, o.a.2, 1.0), (ib, o.b.2, -1.0)] {
                let (first, m) = nodes[i];
                if m > 0 {
                    let (k, t) = segment(m, tau);
                    r.extend([(first + k, sign * (1.0 - t)), (first + k + 1, sign * t)]);
                }
            }
            (r, -o.dz)
        })
        .collect();
    // With several flights the prior of `a` is about the mean of the line's own flight: a flight
    // moves as a whole at no cost, and lines that share no cell with the rest of it move along.
    let mut per_flight = vec![0.0; flights.len()];
    for id in &ids {
        per_flight[id.0] += 1.0;
    }
    let prior = |k: usize| {
        let s = if k < nd {
            STRIP_PRIOR_DELTA_RAD
        } else if k < nd + nl {
            STRIP_PRIOR_A_M
        } else {
            STRIP_PRIOR_B_M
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
        for k in 0..nd + 2 * nl {
            n[(k, k)] += prior(k);
        }
        let node_w = 1.0 / (STRIP_PRECISE_NODE_SIGMA_M * STRIP_PRECISE_NODE_SIGMA_M);
        let step_w = 1.0 / (STRIP_PRECISE_STEP_SIGMA_M * STRIP_PRECISE_STEP_SIGMA_M);
        for &(first, m) in nodes.iter().filter(|n| n.1 > 0) {
            for k in first..=first + m {
                n[(k, k)] += node_w;
            }
            for k in first..first + m {
                n[(k, k)] += step_w;
                n[(k + 1, k + 1)] += step_w;
                n[(k, k + 1)] -= step_w;
                n[(k + 1, k)] -= step_w;
            }
        }
        for i in 0..nl {
            for j in 0..nl {
                n[(nd + i, nd + j)] += STRIP_GAUGE_WEIGHT;
                if flights.len() > 1 && ids[i].0 == ids[j].0 {
                    n[(nd + i, nd + j)] -= prior(nd) / per_flight[ids[i].0];
                }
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
    let sigma = robust_sigma(&residuals(&x));
    let mut adjs: Vec<Adjustment> = col
        .iter()
        .enumerate()
        .map(|(f, &c)| Adjustment {
            method,
            delta_rad: [x[c], x[c + 1], x[c + 2]],
            offset_m: 0.0,
            other_m: 0.0,
            gcp_used: 0,
            lines: ids
                .iter()
                .enumerate()
                .filter(|(_, id)| id.0 == f)
                .map(|(i, &(_, line))| LineCorrection {
                    line,
                    a_m: x[nd + i],
                    b_m: x[nd + nl + i],
                    nodes: match nodes[i] {
                        (_, 0) => Vec::new(),
                        (first, m) => (first..=first + m).map(|k| x[k]).collect(),
                    },
                })
                .collect(),
            observations: rows.len(),
            robust_sigma_m: sigma,
            iterations: STRIP_ADJUST_ITERATIONS,
        })
        .collect();
    if adjs.len() > 1 {
        for adj in &mut adjs {
            let n = adj.lines.len().max(1) as f64;
            adj.other_m = adj.lines.iter().map(|l| l.a_m).sum::<f64>() / n;
        }
    }
    // GCP tie: the median over GCPs of the median corrected dz of each GCP, all flights together.
    let mut per_gcp: Vec<f64> = (0..gcps)
        .filter_map(|g| {
            let mut d: Vec<f64> = flights
                .iter()
                .zip(&adjs)
                .flat_map(|(f, adj)| {
                    f.ties.gcp[g].iter().map(|(l, p)| {
                        let dj: f64 = p.j.iter().zip(adj.delta_rad).map(|(a, b)| a * b).sum();
                        p.z_m + dj + adj.height_m(*l, p.tau)
                    })
                })
                .filter(|v| v.is_finite())
                .collect();
            (d.len() >= GCP_MIN_POINTS).then(|| median(&mut d))
        })
        .collect();
    let gcp_used = per_gcp.len();
    if gcp_used > 0 {
        let offset_m = -median(&mut per_gcp);
        for adj in &mut adjs {
            adj.gcp_used = gcp_used;
            adj.offset_m = offset_m;
        }
    }
    Ok(adjs)
}

/// One observation per pair of (flight, line) means in the same cell, sorted by (cell, flight, line).
fn observations(flights: &[&[TieMean]]) -> Vec<Obs> {
    let mut all: Vec<(usize, &TieMean)> = flights
        .iter()
        .enumerate()
        .flat_map(|(f, v)| v.iter().map(move |m| (f, m)))
        .collect();
    // Stable, and each flight is already in (cell, line) order.
    all.sort_by_key(|(_, m)| m.cell);
    let mut obs = Vec::new();
    for cell in all.chunk_by(|a, b| a.1.cell == b.1.cell) {
        for (i, &(fa, a)) in cell.iter().enumerate() {
            for &(fb, b) in &cell[i + 1..] {
                obs.push(Obs {
                    a: (fa, a.line, a.tau, a.j),
                    b: (fb, b.line, b.tau, b.j),
                    dz: a.z - b.z,
                });
            }
        }
    }
    obs
}

/// Observation `0 = dz + J_a . delta_a - J_b . delta_b + (a_a + b_a tau_a) - (a_b + b_b tau_b)`;
/// sides as (flight, line, tau, J).
struct Obs {
    a: (usize, u16, f64, [f64; 3]),
    b: (usize, u16, f64, [f64; 3]),
    dz: f64,
}

/// Node intervals of a line that lasts `duration_s`.
fn intervals(duration_s: f64) -> usize {
    // `as` maps NaN and negatives to 0
    ((duration_s / STRIP_PRECISE_WINDOW_S).round() as usize).clamp(1, STRIP_PRECISE_MAX_INTERVALS)
}

/// The interval of `m` that holds `tau` and the weight of its upper node; the ends hold outside.
fn segment(m: usize, tau: f64) -> (usize, f64) {
    let s = (tau.clamp(-0.5, 0.5) + 0.5) * m as f64;
    let k = (s.floor() as usize).min(m - 1);
    (k, s - k as f64)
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
#[derive(Clone, PartialEq)]
pub struct LineCorrection {
    pub line: u16,
    pub a_m: f64,
    pub b_m: f64,
    /// `c` at equally spaced tau from -0.5 to 0.5; empty for `AdjustMethod::Robust`.
    pub nodes: Vec<f64>,
}

impl LineCorrection {
    /// `a + b * tau + c(tau)`, metres.
    pub fn height_m(&self, tau: f64) -> f64 {
        let straight = self.a_m + self.b_m * tau;
        match self.nodes.len() {
            0 => straight,
            1 => straight + self.nodes[0],
            n => {
                let (k, t) = segment(n - 1, tau);
                straight + self.nodes[k] * (1.0 - t) + self.nodes[k + 1] * t
            }
        }
    }
}

/// Result of the strip adjustment: calibration values, never printed by `Debug`.
#[derive(Clone, PartialEq)]
pub struct Adjustment {
    pub method: AdjustMethod,
    /// Boresight correction (roll, pitch, yaw), radians, body frame.
    pub delta_rad: [f64; 3],
    /// Common height offset from the GCP tie, metres; 0 without GCP.
    pub offset_m: f64,
    /// Height offset of what is in no adjusted line (turns, lines without observations), metres: the
    /// mean `a_m` of the flight, so that a jointly solved flight moves as a whole. 0 for one flight,
    /// whose `a_m` sum to zero.
    pub other_m: f64,
    /// GCPs with enough points that set `offset_m` (all of them: a GCP check after the tie measures
    /// the spread between GCPs, not an independent accuracy).
    pub gcp_used: usize,
    /// By line id.
    pub lines: Vec<LineCorrection>,
    /// Of the joint solve, like `robust_sigma_m` and `iterations`.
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
    /// Height correction of a point of `line` at normalised time `tau`, metres (`other_m` and no
    /// drift for a line without observations).
    pub fn height_m(&self, line: u16, tau: f64) -> f64 {
        let l = self
            .lines
            .binary_search_by_key(&line, |c| c.line)
            .ok()
            .and_then(|i| self.lines.get(i));
        self.offset_m + l.map_or(self.other_m, |c| c.height_m(tau))
    }
}

/// Why the adjustment could not be solved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustError {
    /// No cell is covered by two lines (valid cells only).
    NoObservations,
    /// The normal equations are not positive definite or the data is not finite.
    Singular,
    /// The flight with this index shares too few cells to be tied to flight 0.
    Unconnected { flight: usize },
    /// The flight with this index was collected with a different number of GCPs than flight 0.
    GcpMismatch { flight: usize },
}

impl fmt::Display for AdjustError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unconnected { flight } => write!(
                f,
                "strip adjustment: flight {flight} does not overlap flight 0 enough, directly or through others"
            ),
            Self::GcpMismatch { flight } => write!(
                f,
                "strip adjustment: flight {flight} was collected with a different GCP list"
            ),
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
    use crate::strips::{StripTally, flights_report};
    use crate::tolerance::STRIP_CELL_M;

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

    /// Cells crossed by 3 lines of 120 s with the height error `error(line, tau)`, no boresight
    /// error. `tau_of` places each (cell, line); blunders of 1 m every `blunder_every` cells.
    fn varying(
        cells: std::ops::Range<usize>,
        error: impl Fn(u16, f64) -> f64,
        tau_of: impl Fn(u16, f64) -> f64,
        blunder_every: usize,
    ) -> Vec<(f64, f64, u16, TiePoint)> {
        let mut s = 5u64;
        let mut out = Vec::new();
        for k in cells {
            let e = 4.0 * (k % 40) as f64 + 0.5;
            let n = 4.0 * (k / 40) as f64 + 0.5;
            for line in 1..=3u16 {
                let sign = if line == 2 { -1.0 } else { 1.0 };
                let j = [sign * 20.0 * rnd(&mut s), 6.0 * rnd(&mut s), 0.0];
                let tau = tau_of(line, rnd(&mut s));
                let mut z_m = 50.0 - error(line, tau);
                if blunder_every > 0 && line == 3 && k % blunder_every == 0 {
                    z_m += 1.0;
                }
                for _ in 0..STRIP_MIN_POINTS {
                    out.push((e, n, line, TiePoint { tau, z_m, j }));
                }
            }
        }
        out
    }

    /// 8 cm, period 60 s, on line 1 only.
    fn wave(line: u16, tau: f64) -> f64 {
        if line == 1 {
            0.08 * (std::f64::consts::TAU * (tau + 0.5) * 120.0 / 60.0).sin()
        } else {
            0.0
        }
    }

    fn timed(points: &[(f64, f64, u16, TiePoint)]) -> FlightTies {
        let mut f = ties(points, &[], 0);
        f.ties.durations = (1..=3).map(|l| (l, 120.0)).collect();
        f
    }

    fn solve_one(points: &[(f64, f64, u16, TiePoint)], method: AdjustMethod) -> Adjustment {
        solve_flights_as(vec![timed(points)], method)
            .unwrap()
            .remove(0)
    }

    /// RMSE of dz between lines and flights of the corrected clouds.
    fn rmse(points: &[Vec<(f64, f64, u16, TiePoint)>], adjs: &[Adjustment]) -> f64 {
        let (mut sum, mut n) = (0.0, 0);
        let mut cells: BTreeMap<(i64, i64), Vec<f64>> = BTreeMap::new();
        for (points, adj) in points.iter().zip(adjs) {
            for &(e, north, line, p) in points.iter().step_by(STRIP_MIN_POINTS) {
                let jd: f64 = p.j.iter().zip(adj.delta_rad).map(|(a, b)| a * b).sum();
                let z = p.z_m + jd + adj.height_m(line, p.tau);
                cells.entry((e as i64, north as i64)).or_default().push(z);
            }
        }
        for v in cells.values() {
            for (i, a) in v.iter().enumerate() {
                for b in &v[i + 1..] {
                    sum += (a - b) * (a - b);
                    n += 1;
                }
            }
        }
        (sum / f64::from(n)).sqrt()
    }

    #[test]
    fn precise_follows_a_height_error_that_changes_along_a_line() {
        let points = varying(0..800, wave, |_, t| t, 0);
        let robust = solve_one(&points, AdjustMethod::Robust);
        let precise = solve_one(&points, AdjustMethod::Precise);
        assert_eq!(precise.method, AdjustMethod::Precise);
        assert!(robust.lines.iter().all(|l| l.nodes.is_empty()));
        assert!(precise.lines.iter().all(|l| l.nodes.len() == 13));
        let all = [points];
        let (r, p) = (
            rmse(&all, &[robust]),
            rmse(&all, std::slice::from_ref(&precise)),
        );
        assert!(p < 0.3 * r, "precise {p} robust {r}");
        assert_eq!(precise, solve_one(&all[0], AdjustMethod::Precise));
        let mut reversed = all[0].clone();
        reversed.reverse();
        assert_eq!(precise, solve_one(&reversed, AdjustMethod::Precise));
    }

    #[test]
    fn precise_leaves_clean_data_alone_and_resists_blunders() {
        for blunder_every in [0, 20] {
            let points = varying(0..800, |_, _| 0.0, |_, t| t, blunder_every);
            let a = solve_one(&points, AdjustMethod::Precise);
            let limit = if blunder_every == 0 { 1e-9 } else { 0.01 };
            assert!(a.delta_rad.iter().all(|d| d.abs() <= limit / 10.0));
            for l in &a.lines {
                assert!(l.a_m.abs() <= limit && l.b_m.abs() <= limit);
                assert!(l.nodes.iter().all(|c| c.abs() <= limit), "{blunder_every}");
            }
        }
    }

    #[test]
    fn nodes_without_overlap_stay_near_their_neighbours() {
        // line 1 is crossed only in its first half
        let half = |line, t: f64| if line == 1 { t / 2.0 - 0.25 } else { t };
        let a = solve_one(&varying(0..800, wave, half, 0), AdjustMethod::Precise);
        let nodes = &a.lines[0].nodes;
        assert!(nodes.iter().all(|c| c.abs() < 0.1));
        assert!(nodes[7..].windows(2).all(|w| (w[0] - w[1]).abs() < 0.02));
        assert!(nodes[12].abs() < 0.02);
    }

    #[test]
    fn precise_solves_two_flights_together_and_needs_no_duration() {
        let points = [
            varying(0..400, |_, _| 0.0, |_, t| t, 0),
            varying(0..400, |l, t| 0.3 + wave(l, t), |_, t| t, 0),
        ];
        let flights = || points.iter().map(|p| timed(p)).collect();
        let robust = solve_flights(flights()).unwrap();
        let precise = solve_flights_as(flights(), AdjustMethod::Precise).unwrap();
        let (r, p) = (rmse(&points, &robust), rmse(&points, &precise));
        assert!(p < 0.3 * r, "precise {p} robust {r}");
        let untimed = vec![ties(&points[0], &[], 0)];
        let a = solve_flights_as(untimed, AdjustMethod::Precise).unwrap();
        assert!(a[0].lines.iter().all(|l| l.nodes.len() == 2));
    }

    #[test]
    fn node_intervals_and_the_ends() {
        for (s, m) in [(f64::NAN, 1), (-5.0, 1), (4.0, 1), (15.0, 2), (120.0, 12)] {
            assert_eq!(intervals(s), m, "{s}");
        }
        assert_eq!(intervals(1e300), STRIP_PRECISE_MAX_INTERVALS);
        let l = LineCorrection {
            line: 1,
            a_m: 1.0,
            b_m: 0.5,
            nodes: vec![0.25, 0.75, -0.25],
        };
        for (tau, c) in [
            (-2.0, 0.25),
            (-0.5, 0.25),
            (-0.25, 0.5),
            (0.0, 0.75),
            (2.0, -0.25),
        ] {
            assert!(
                (l.height_m(tau) - (1.0 + 0.5 * tau + c)).abs() < 1e-12,
                "{tau}"
            );
        }
    }

    /// Bits taken from the solver as it was before `AdjustMethod` came.
    #[test]
    fn robust_is_unchanged() {
        let flights = [0..200, 100..300]
            .into_iter()
            .enumerate()
            .map(|(f, r)| {
                let p = flight_points(r, &FLIGHT_AB[f], DELTA, 71 + f as u64);
                let mut t = ties(&p, &[], 0);
                t.ties.durations = vec![(1, 90.0), (2, 90.0)];
                t
            })
            .collect();
        let got: Vec<Vec<u64>> = solve_flights(flights)
            .unwrap()
            .iter()
            .map(|a| {
                let lines = a.lines.iter().flat_map(|l| [l.a_m, l.b_m]);
                let all = a.delta_rad.into_iter().chain([a.other_m, a.robust_sigma_m]);
                all.chain(lines).map(f64::to_bits).collect()
            })
            .collect();
        #[rustfmt::skip]
        let want: [[u64; 9]; 2] = [
            [0x3f4c3094ca11c6d2, 0xbf42930b08d3466d, 0x0, 0x3fcadea6cf2a0382, 0x3f7141735f053cf8,
             0x3fcd697ff411aac5, 0x3fa8f9882986d75b, 0x3fc853cdaa425c3f, 0xbf9ea200aba0b1ab],
            [0x3f4c3094ca11c6d2, 0xbf42930b08d3466d, 0x0, 0xbfcadea6cf2a0382, 0x3f7141735f053cf8,
             0xbfc8502b3a08314c, 0x3f9502352af5dff6, 0xbfcd6d22644bd5b9, 0x3fa4b9a36fa26011],
        ];
        assert_eq!(got, want);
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

        // the tie sees the nodes too: the GCP dz after all corrections is zero
        let mut c = collector(200, 0, false);
        c.gcps = vec![g];
        c.gcp_pts = vec![Vec::new()];
        for _ in 0..GCP_MIN_POINTS {
            let p = TiePoint {
                tau: 0.2,
                z_m: 50.3,
                j: [0.0; 3],
            };
            c.add(2.25, 2.25, 1, true, p);
        }
        let mut t = c.reduce();
        t.durations = vec![(1, 60.0), (2, 60.0), (3, 60.0)];
        let one = FlightTies {
            ties: t,
            boresight: 0,
        };
        let a = solve_flights_as(vec![one], AdjustMethod::Precise)
            .unwrap()
            .remove(0);
        assert!((0.3 + a.height_m(1, 0.2)).abs() < 1e-9);
    }

    /// One flight over the tie cells `cells`: `ab.len()` lines, each with its true (a, b); `delta`
    /// is the boresight error of its sensor, degrees. Opposite lines flip `vy` as in `collector`.
    fn flight_points(
        cells: std::ops::Range<usize>,
        ab: &[(f64, f64)],
        delta: [f64; 3],
        seed: u64,
    ) -> Vec<(f64, f64, u16, TiePoint)> {
        let d = delta.map(f64::to_radians);
        let mut s = seed;
        let mut out = Vec::new();
        for k in cells {
            let e = 4.0 * (k % 40) as f64 + 0.5;
            let n = 4.0 * (k / 40) as f64 + 0.5;
            for (l, &(a, b)) in ab.iter().enumerate() {
                let sign = if l % 2 == 1 { -1.0 } else { 1.0 };
                let vy = sign * (20.0 * rnd(&mut s) + l as f64);
                let j = [-vy, 6.0 * rnd(&mut s), 0.0];
                let tau = rnd(&mut s);
                let jd: f64 = j.iter().zip(d).map(|(a, b)| a * b).sum();
                let z_m = 50.0 - jd - a - b * tau + 0.01 * rnd(&mut s);
                for i in 0..STRIP_MIN_POINTS + 1 {
                    let spread = if i % 2 == 0 { 0.01 } else { -0.01 };
                    let p = TiePoint {
                        tau,
                        z_m: z_m + spread,
                        j,
                    };
                    out.push((e, n, l as u16 + 1, p));
                }
            }
        }
        out
    }

    fn ties(points: &[(f64, f64, u16, TiePoint)], gcps: &[Gcp], boresight: usize) -> FlightTies {
        let mut ties = TieCollector::new(gcps);
        for &(e, n, line, p) in points {
            ties.add(e, n, line, true, p);
        }
        FlightTies {
            ties: ties.reduce(),
            boresight,
        }
    }

    const FLIGHT_AB: [[(f64, f64); 2]; 3] = [
        [(0.12, 0.05), (0.08, -0.03)],
        [(-0.30, 0.02), (-0.34, 0.04)],
        [(0.25, -0.02), (0.19, 0.01)],
    ];

    /// Corrections equal the truth up to the common gauge, and the corrected cloud has no more dz
    /// between flights than the noise.
    fn check(points: &[Vec<(f64, f64, u16, TiePoint)>], deltas: &[[f64; 3]], adjs: &[Adjustment]) {
        let truth: Vec<(f64, f64)> = FLIGHT_AB[..points.len()].concat();
        let gauge = truth.iter().map(|t| t.0).sum::<f64>() / truth.len() as f64;
        let got: Vec<&LineCorrection> = adjs.iter().flat_map(|a| &a.lines).collect();
        assert_eq!(got.len(), truth.len());
        for (c, (a, b)) in got.iter().zip(truth) {
            assert!(
                (c.a_m - (a - gauge)).abs() < 5e-3,
                "a {} {}",
                c.a_m,
                a - gauge
            );
            assert!((c.b_m - b).abs() < 1e-2, "b {} {}", c.b_m, b);
        }
        assert!(got.iter().map(|c| c.a_m).sum::<f64>().abs() < 1e-6);
        for (adj, d) in adjs.iter().zip(deltas) {
            for (got, want) in adj.delta_rad.iter().zip(d).take(2) {
                // Pitch has the short lever (6 m against 20 m): its noise is several 1e-5 rad.
                assert!((got - want.to_radians()).abs() < 1e-4, "delta");
            }
        }
        let cells: Vec<_> = points
            .iter()
            .zip(adjs)
            .map(|(points, adj)| {
                let mut t = StripTally::new(STRIP_CELL_M);
                for &(e, n, line, p) in points {
                    let jd: f64 = p.j.iter().zip(adj.delta_rad).map(|(a, b)| a * b).sum();
                    t.add(e, n, p.z_m + jd + adj.height_m(line, p.tau), line);
                }
                t.cells()
            })
            .collect();
        // turns and lines without observations move with their flight
        for (f, adj) in adjs.iter().enumerate() {
            let mean = (FLIGHT_AB[f][0].0 + FLIGHT_AB[f][1].0) / 2.0 - gauge;
            assert!((adj.height_m(0, 0.4) - adj.offset_m - mean).abs() < 5e-3);
        }
        let r = flights_report(&cells);
        assert!(r.between.pairs > 0);
        assert!(r.between.rmse_m.unwrap() < 0.01);
    }

    #[test]
    fn two_and_three_flights_are_brought_together() {
        // Flight 2 overlaps flight 1 only.
        let ranges = [0..400, 300..700, 600..1000];
        for n in [2, 3] {
            let points: Vec<_> = (0..n)
                .map(|f| flight_points(ranges[f].clone(), &FLIGHT_AB[f], DELTA, 11 + f as u64))
                .collect();
            let adjs = solve_flights(points.iter().map(|p| ties(p, &[], 4)).collect()).unwrap();
            assert_eq!(adjs.len(), n);
            assert!(adjs.windows(2).all(|w| w[0].delta_rad == w[1].delta_rad));
            assert!(
                adjs.iter()
                    .all(|a| a.lines.iter().map(|c| c.line).eq([1, 2]))
            );
            check(&points, &vec![DELTA; n], &adjs);
        }
    }

    #[test]
    fn lines_apart_from_their_flight_move_with_it() {
        // Lines 3 and 4 of flight 2 overlap only each other; the whole flight is 1 m too high.
        let mut b = flight_points(0..400, &[(-1.0, 0.0); 2], DELTA, 52);
        let apart = flight_points(800..1000, &[(-1.0, 0.0); 2], DELTA, 53);
        b.extend(apart.into_iter().map(|(e, n, line, p)| (e, n, line + 2, p)));
        let a = flight_points(0..400, &[(0.0, 0.0); 2], DELTA, 51);
        let adjs = solve_flights(vec![ties(&a, &[], 0), ties(&b, &[], 0)]).unwrap();
        let shift: Vec<f64> = adjs[1].lines.iter().map(|l| l.a_m).collect();
        assert_eq!(shift.len(), 4);
        for l in &adjs[0].lines {
            assert!(shift.iter().all(|s| (l.a_m - s - 1.0).abs() < 0.01));
        }
        assert!((adjs[0].other_m - adjs[1].other_m - 1.0).abs() < 0.01);
    }

    #[test]
    fn boresight_groups_are_solved_apart() {
        let deltas = [DELTA, [-0.04, 0.06, 0.0], DELTA];
        let points: Vec<_> = (0..3)
            .map(|f| flight_points(0..400, &FLIGHT_AB[f], deltas[f], 21 + f as u64))
            .collect();
        let flights = points
            .iter()
            .zip([9, 2, 9])
            .map(|(p, g)| ties(p, &[], g))
            .collect();
        let adjs = solve_flights(flights).unwrap();
        assert_eq!(adjs[0].delta_rad, adjs[2].delta_rad);
        check(&points, &deltas, &adjs);
    }

    fn groups_of(ranges: &[std::ops::Range<usize>]) -> (Vec<Vec<usize>>, Option<AdjustError>) {
        let flights: Vec<_> = ranges
            .iter()
            .map(|r| ties(&flight_points(r.clone(), &FLIGHT_AB[0], DELTA, 3), &[], 0))
            .collect();
        let groups = connected_flights(&flights);
        (groups, solve_flights(flights).err())
    }

    #[test]
    fn flights_are_grouped_by_shared_cells() {
        let un = |flight| Some(AdjustError::Unconnected { flight });
        assert_eq!(
            groups_of(&[0..100, 50..150, 500..600]),
            (vec![vec![0, 1], vec![2]], un(2))
        );
        // Chain in which the first and the second share nothing.
        assert_eq!(
            groups_of(&[0..100, 160..260, 60..200]),
            (vec![vec![0, 1, 2]], None)
        );
        assert_eq!(
            groups_of(&[0..100, 200..300, 400..500]),
            (vec![vec![0], vec![1], vec![2]], un(1))
        );
        // 30 shared cells connect, 29 do not (each cell gives several pairs).
        assert_eq!(groups_of(&[0..100, 70..170]), (vec![vec![0, 1]], None));
        assert_eq!(
            groups_of(&[0..100, 71..171]),
            (vec![vec![0], vec![1]], un(1))
        );
        assert!(connected_flights(&[]).is_empty());
        assert_eq!(
            solve_flights(Vec::new()).unwrap_err(),
            AdjustError::NoObservations
        );
    }

    #[test]
    fn gcp_tie_is_common_to_all_flights() {
        let g = Gcp {
            easting_m: 2.25,
            northing_m: 2.25,
            h_m: 50.0,
        };
        let p = TiePoint {
            tau: 0.0,
            z_m: 50.3,
            j: [0.0; 3],
        };
        // `at[f]` GCP points in flight f, plus a NaN height that must not count.
        let solve = |at: [usize; 2]| {
            let flights = (0..2)
                .map(|f| {
                    let mut points = flight_points(0..200, &FLIGHT_AB[f], DELTA, 31 + f as u64);
                    points.extend(vec![(2.25, 2.25, 1, p); at[f]]);
                    points.push((2.25, 2.25, 1, TiePoint { z_m: f64::NAN, ..p }));
                    ties(&points, &[g], 0)
                })
                .collect();
            solve_flights(flights).unwrap()
        };
        let a = solve([0, GCP_MIN_POINTS]);
        let want = -(0.3 + a[1].lines[0].a_m);
        for adj in &a {
            assert_eq!(adj.gcp_used, 1);
            assert!((adj.offset_m - want).abs() < 1e-9);
        }
        // Neither flight has enough points alone, both together do.
        assert_eq!(solve([GCP_MIN_POINTS - 1, 1])[0].gcp_used, 1);
        let none = solve([GCP_MIN_POINTS - 1, 0]);
        assert!(none.iter().all(|a| a.gcp_used == 0 && a.offset_m == 0.0));

        let points = flight_points(0..100, &FLIGHT_AB[0], DELTA, 3);
        assert_eq!(
            solve_flights(vec![ties(&points, &[g], 0), ties(&points, &[], 0)]).unwrap_err(),
            AdjustError::GcpMismatch { flight: 1 }
        );
    }

    #[test]
    fn flight_point_order_and_nan() {
        let run = |reverse: bool, bad: Option<TiePoint>| {
            let flights = (0..2)
                .map(|f| {
                    let mut points = flight_points(0..100, &FLIGHT_AB[f], DELTA, 41 + f as u64);
                    if reverse {
                        // Cells in reverse order, the points of one (cell, line) kept in order.
                        points = points
                            .chunks(STRIP_MIN_POINTS + 1)
                            .rev()
                            .flatten()
                            .copied()
                            .collect();
                    }
                    if let Some(p) = bad {
                        for line in [1, 2] {
                            points.extend(vec![(400.5, 0.5, line, p); STRIP_MIN_POINTS]);
                        }
                    }
                    ties(&points, &[], 0)
                })
                .collect();
            solve_flights(flights)
        };
        let clean = run(false, None).unwrap();
        assert_eq!(run(true, None).unwrap(), clean);
        let p = TiePoint {
            tau: 0.0,
            z_m: 1.0,
            j: [0.0; 3],
        };
        // A NaN height drops the cell.
        assert_eq!(
            run(false, Some(TiePoint { z_m: f64::NAN, ..p })).unwrap(),
            clean
        );
        let j = [f64::NAN; 3];
        assert_eq!(
            run(false, Some(TiePoint { j, ..p })).unwrap_err(),
            AdjustError::Singular
        );
    }

    /// Result bits of the solver as it was before the joint solve: one flight must not change.
    #[test]
    fn one_flight_is_bit_identical_to_the_single_flight_solver() {
        let g = Gcp {
            easting_m: 2.25,
            northing_m: 2.25,
            h_m: 50.0,
        };
        let make = || {
            let mut c = collector(60, 7, false);
            c.gcps = vec![g];
            c.gcp_pts = vec![Vec::new()];
            for i in 0..GCP_MIN_POINTS {
                let p = TiePoint {
                    tau: 0.1,
                    z_m: 50.3 + 0.01 * i as f64,
                    j: [1.0, 2.0, 0.0],
                };
                c.add(2.25, 2.25, 1, true, p);
            }
            c
        };
        let a = make().solve().unwrap();
        let joint = solve_flights(vec![FlightTies {
            ties: make().reduce(),
            boresight: 3,
        }]);
        assert_eq!(joint.unwrap(), std::slice::from_ref(&a));
        assert_eq!(a.observations, 180);
        let mut got: Vec<f64> = a.delta_rad.to_vec();
        got.extend([a.offset_m, a.robust_sigma_m]);
        got.extend(a.lines.iter().flat_map(|l| [l.a_m, l.b_m]));
        let got: Vec<u64> = got.iter().map(|x| x.to_bits()).collect();
        assert!(
            got == [
                0x3f492cfcb542b128,
                0xbf2c28f476259b7b,
                0x0000000000000000,
                0xbfdc92bdd1454b1b,
                0x3f63897e8ebea14b,
                0x3fbefe23586c376e,
                0x3fa9de53b3b5402a,
                0xbfb1a3cfd5067a65,
                0xbfa019f9fbe1b92f,
                0xbfaab4a706cb7a13,
                0x3f8c3367cd28f235,
            ]
        );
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
