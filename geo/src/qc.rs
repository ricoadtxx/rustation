//! QC metric for checking mounting and timing hypotheses against data: vertical spread of georeferenced
//! points inside small N-E cells. A wrong axis map or time offset makes overlapping strips disagree,
//! which widens the spread. It is a ranking tool, not an accuracy figure.
use std::collections::HashMap;

use crate::frame::{Ned, Vec3};
use crate::tolerance::{QC_CELL_M, QC_MIN_CELL_POINTS};

/// Spread statistics over the cells that passed `QC_MIN_CELL_POINTS`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spread {
    /// Median over cells of (p90 - p10 of the down component), metres.
    pub median_m: f64,
    /// 25th and 75th percentile of the per-cell spreads, metres.
    pub p25_m: f64,
    pub p75_m: f64,
    /// Cells used.
    pub cells: usize,
    /// Points inside those cells.
    pub points: usize,
}

/// Value at percentile `pct` (0..=100) of a sorted, non-empty slice (lower nearest rank).
fn pick(sorted: &[f64], pct: usize) -> f64 {
    let i = sorted.len().saturating_sub(1) * pct / 100;
    sorted.get(i).copied().unwrap_or(f64::NAN)
}

/// Spread of `points` on a `QC_CELL_M` N-E grid. Non-finite points are skipped. `None` when no
/// cell has `QC_MIN_CELL_POINTS` points.
pub fn spread_metric(points: &[Vec3<Ned>]) -> Option<Spread> {
    let mut grid: HashMap<(i64, i64), Vec<f64>> = HashMap::new();
    for p in points {
        if p.x().is_finite() && p.y().is_finite() && p.z().is_finite() {
            // `as` saturates for huge values; such points are not near a flight anyway.
            let key = (
                (p.x() / QC_CELL_M).floor() as i64,
                (p.y() / QC_CELL_M).floor() as i64,
            );
            grid.entry(key).or_default().push(p.z());
        }
    }
    let (mut spreads, mut used) = (Vec::new(), 0);
    for downs in grid.values_mut().filter(|d| d.len() >= QC_MIN_CELL_POINTS) {
        downs.sort_by(f64::total_cmp);
        spreads.push(pick(downs, 90) - pick(downs, 10));
        used += downs.len();
    }
    if spreads.is_empty() {
        return None;
    }
    spreads.sort_by(f64::total_cmp); // order of HashMap iteration does not matter after sorting
    Some(Spread {
        median_m: pick(&spreads, 50),
        p25_m: pick(&spreads, 25),
        p75_m: pick(&spreads, 75),
        cells: spreads.len(),
        points: used,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::EXAMPLE_M;

    fn cell(x: f64, y: f64, downs: &[f64]) -> Vec<Vec3<Ned>> {
        downs.iter().map(|&z| Vec3::new(x, y, z)).collect()
    }

    #[test]
    fn spread_of_a_linear_ramp() {
        // 11 down values 0.0..=1.0: p10 index 1 (0.1), p90 index 9 (0.9) -> spread 0.8
        let downs: Vec<f64> = (0..11).map(|i| f64::from(i) / 10.0).collect();
        let s = spread_metric(&cell(0.5, 0.5, &downs)).unwrap();
        assert_eq!((s.cells, s.points), (1, 11));
        assert!((s.median_m - 0.8).abs() < EXAMPLE_M);
    }

    #[test]
    fn sparse_cells_and_non_finite_are_ignored() {
        let mut pts = cell(0.5, 0.5, &[0.0; 9]); // 9 points: too few
        pts.push(Vec3::new(f64::NAN, 0.0, 0.0));
        assert_eq!(spread_metric(&pts), None);
        assert_eq!(spread_metric(&[]), None);
    }

    #[test]
    fn cells_split_at_the_cell_edge_and_negative_side() {
        let mut pts = cell(0.99, 0.0, &[0.0; 10]);
        pts.extend(cell(1.01, 0.0, &[0.0; 10]));
        pts.extend(cell(-0.01, 0.0, &[0.0; 10]));
        assert_eq!(spread_metric(&pts).unwrap().cells, 3);
    }
}
