//! Isolated-point test on a grid of cubic cells.

use std::collections::HashMap;

/// Point counts per cubic cell; memory grows with the occupied cells, not with the points.
/// Used for lookups only (never iterated), so results do not depend on the hash order.
pub struct PointDensity {
    cell_m: f64,
    cells: HashMap<[i64; 3], u32>,
}

impl PointDensity {
    pub fn new(cell_m: f64) -> Self {
        Self {
            cell_m,
            cells: HashMap::new(),
        }
    }

    fn cell(&self, e: f64, n: f64, h: f64) -> Option<[i64; 3]> {
        let c = [e, n, h].map(|v| (v / self.cell_m).floor());
        c.iter().all(|v| v.is_finite()).then(|| c.map(|v| v as i64))
    }

    /// A non-finite position is not counted.
    pub fn add(&mut self, e: f64, n: f64, h: f64) {
        if let Some(c) = self.cell(e, n, h) {
            let count = self.cells.entry(c).or_insert(0);
            *count = count.saturating_add(1);
        }
    }

    /// Whether the 3 x 3 x 3 cells around the point hold at most `max_others` points besides the
    /// point itself, which must have been added. `false` for a non-finite position.
    pub fn is_isolated(&self, e: f64, n: f64, h: f64, max_others: u32) -> bool {
        let Some(c) = self.cell(e, n, h) else {
            return false;
        };
        let get = |k: [i64; 3]| u64::from(self.cells.get(&k).copied().unwrap_or(0));
        let limit = u64::from(max_others) + 1;
        // The own cell settles almost every point with one lookup.
        let mut total = get(c);
        for i in 0..27 {
            if total > limit {
                return false;
            }
            if i != 13 {
                let d = [i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1];
                total += get(std::array::from_fn(|a| c[a].wrapping_add(d[a])));
            }
        }
        total <= limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn density(points: &[[f64; 3]]) -> PointDensity {
        let mut d = PointDensity::new(2.0);
        for p in points {
            d.add(p[0], p[1], p[2]);
        }
        d
    }

    fn isolated(d: &PointDensity, p: [f64; 3]) -> bool {
        d.is_isolated(p[0], p[1], p[2], 5)
    }

    #[test]
    fn a_cluster_is_kept_and_a_lone_point_is_not() {
        let mut points = vec![[1.0, 1.0, 1.0]; 50];
        points.push([1.0, 1.0, -30.0]);
        let d = density(&points);
        assert!(!isolated(&d, points[0]));
        assert!(isolated(&d, points[50]));
    }

    #[test]
    fn five_others_are_isolated_and_six_are_not() {
        // spread over neighbouring cells, so the own cell alone decides nothing
        let mut points = vec![[1.0, 1.0, 1.0]];
        points.extend((0..5).map(|i| [3.0, 1.0, f64::from(i % 3) * 2.0 - 1.0]));
        assert!(isolated(&density(&points), points[0]));
        points.push([-1.0, -1.0, -1.0]);
        assert!(!isolated(&density(&points), points[0]));
        // two cells away does not count
        points[6] = [5.0, 1.0, 1.0];
        assert!(isolated(&density(&points), points[0]));
    }

    #[test]
    fn neighbours_count_across_borders_and_zero() {
        let mut points = vec![[-0.001, -4000.001, -0.001]];
        points.extend([[0.001, -3999.999, 0.001]; 6]);
        assert!(!isolated(&density(&points), points[0]));
        // floor, not truncation: -3.9 is two cells below 0.1
        let mut points = vec![[0.1, 0.1, 0.1]];
        points.extend([[-3.9, 0.1, 0.1]; 6]);
        assert!(isolated(&density(&points), points[0]));
    }

    #[test]
    fn non_finite_and_huge_positions_do_not_panic_or_count() {
        let bad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
        let mut points = vec![[1.0, 1.0, 1.0]];
        for v in bad {
            points.extend([[v, 1.0, 1.0]; 6]);
        }
        points.extend([[1e300, -1e300, 0.0]; 2]);
        let d = density(&points);
        assert!(isolated(&d, points[0]));
        assert!(!isolated(&d, [f64::NAN, 1.0, 1.0]));
        assert!(isolated(&d, [1e300, -1e300, 0.0]));
    }

    #[test]
    fn the_order_of_the_points_does_not_matter() {
        let mut points: Vec<[f64; 3]> = (0..200)
            .map(|i| {
                let i = f64::from(i);
                [i * 7.3 % 41.0, i * 3.1 % 23.0, i * 1.7 % 11.0]
            })
            .collect();
        let verdicts = |d: &PointDensity, p: &[[f64; 3]]| -> Vec<bool> {
            p.iter().map(|&p| isolated(d, p)).collect()
        };
        let a = verdicts(&density(&points), &points);
        assert!(a.contains(&true) && a.contains(&false));
        let original = points.clone();
        points.reverse();
        assert_eq!(a, verdicts(&density(&points), &original));
    }
}
