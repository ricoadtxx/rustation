//! Strip-to-strip vertical misadjustment: where two survey lines cover the same N-E cell, the
//! difference of their mean heights. Counts and dz statistics only; positions never leave this module.
use std::collections::{BTreeMap, HashMap};

use crate::tolerance::{STRIP_MAX_CELL_STD_M, STRIP_MIN_POINTS};

/// Running count, mean and sum of squared deviations (Welford).
#[derive(Clone, Copy, Default)]
struct Welford {
    n: usize,
    mean: f64,
    m2: f64,
}

impl Welford {
    fn add(&mut self, x: f64) {
        self.n += 1;
        let d = x - self.mean;
        self.mean += d / self.n as f64;
        self.m2 += d * (x - self.mean);
    }
}

/// The dz of all pairs that involve one line, metres. `std_abs_m`: population, of |dz|.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineDz {
    pub line: u16,
    pub pairs: usize,
    pub mean_abs_m: f64,
    pub std_abs_m: f64,
    pub rmse_m: f64,
}

/// Mean and population standard deviation of |dz|, RMSE of dz; `None` without values.
pub fn dz_stats(dz: &[f64]) -> Option<(f64, f64, f64)> {
    let n = dz.len() as f64;
    (!dz.is_empty()).then(|| {
        let mean = dz.iter().map(|d| d.abs()).sum::<f64>() / n;
        let var = dz.iter().map(|d| (d.abs() - mean).powi(2)).sum::<f64>() / n;
        let rmse = (dz.iter().map(|d| d * d).sum::<f64>() / n).sqrt();
        (mean, var.sqrt(), rmse)
    })
}

/// Summary of the dz between lines over all cells they share.
#[derive(Debug, Clone, PartialEq)]
pub struct StripReport {
    /// Number of (cell, line pair) differences.
    pub pairs: usize,
    /// Mean, standard deviation (population) of |dz| and RMSE of dz, metres; `None` with no pairs.
    pub mean_abs_m: Option<f64>,
    pub std_abs_m: Option<f64>,
    pub rmse_m: Option<f64>,
    /// By line id; only lines with pairs.
    pub per_line: Vec<LineDz>,
}

/// Collects heights per (cell, line) while a cloud is written.
pub struct StripTally {
    cell_m: f64,
    // shortcut: one entry per (1 m cell, line) of the whole flight, memory grows with the area flown
    // (about 1.3 GB process peak on sample1); subsample cells or tile the area when flights get larger.
    cells: HashMap<(i64, i64, u16), Welford>,
}

impl StripTally {
    pub fn new(cell_m: f64) -> Self {
        Self {
            cell_m,
            cells: HashMap::new(),
        }
    }

    /// Record one point (UTM metres, ellipsoid height) of survey line `line`; line 0 (none) is ignored.
    pub fn add(&mut self, easting_m: f64, northing_m: f64, z_m: f64, line: u16) {
        if line == 0 {
            return;
        }
        // `as` saturates and maps NaN to 0: a bad coordinate lands in an edge cell, never a panic.
        let key = (
            (easting_m / self.cell_m).floor() as i64,
            (northing_m / self.cell_m).floor() as i64,
            line,
        );
        self.cells.entry(key).or_default().add(z_m);
    }

    pub fn finish(self) -> StripReport {
        // Sorted by (cell, line): HashMap order is random, and the sums below must be bit-identical.
        let mut valid: Vec<((i64, i64, u16), f64)> = self
            .cells
            .into_iter()
            .filter(|(_, w)| {
                w.n >= STRIP_MIN_POINTS && (w.m2 / (w.n - 1) as f64).sqrt() <= STRIP_MAX_CELL_STD_M
            })
            .map(|(k, w)| (k, w.mean))
            .collect();
        valid.sort_by_key(|(k, _)| *k);
        // (line a, line b, dz) per pair, in sorted order.
        let mut dz: Vec<(u16, u16, f64)> = Vec::new();
        for cell in valid.chunk_by(|a, b| (a.0.0, a.0.1) == (b.0.0, b.0.1)) {
            for (i, ((_, _, la), ma)) in cell.iter().enumerate() {
                for ((_, _, lb), mb) in &cell[i + 1..] {
                    dz.push((*la, *lb, ma - mb));
                }
            }
        }
        let mut per: BTreeMap<u16, Vec<f64>> = BTreeMap::new();
        for &(la, lb, d) in &dz {
            for l in [la, lb] {
                per.entry(l).or_default().push(d);
            }
        }
        let per_line = per
            .iter()
            .filter_map(|(&line, d)| {
                let (mean_abs_m, std_abs_m, rmse_m) = dz_stats(d)?;
                Some(LineDz {
                    line,
                    pairs: d.len(),
                    mean_abs_m,
                    std_abs_m,
                    rmse_m,
                })
            })
            .collect();
        let stats = dz_stats(&dz.iter().map(|p| p.2).collect::<Vec<_>>());
        StripReport {
            pairs: dz.len(),
            mean_abs_m: stats.map(|s| s.0),
            std_abs_m: stats.map(|s| s.1),
            rmse_m: stats.map(|s| s.2),
            per_line,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::{EXAMPLE_M, STRIP_CELL_M};

    /// `n` points in cell (x, 0) of `line`, heights `z` plus a +-`spread` alternation.
    fn fill(t: &mut StripTally, x: f64, line: u16, z: f64, spread: f64, n: usize) {
        for i in 0..n {
            let s = if i % 2 == 0 { spread } else { -spread };
            t.add(x + 0.5, 0.5, z + s, line);
        }
    }

    fn two_lines(order_rev: bool) -> StripReport {
        let mut t = StripTally::new(STRIP_CELL_M);
        let cells: Vec<f64> = (0..20).map(f64::from).collect();
        let it: Box<dyn Iterator<Item = &f64>> = if order_rev {
            Box::new(cells.iter().rev())
        } else {
            Box::new(cells.iter())
        };
        for &x in it {
            fill(&mut t, x, 2, 10.10, 0.01, STRIP_MIN_POINTS);
            fill(&mut t, x, 1, 10.00, 0.01, STRIP_MIN_POINTS);
        }
        t.finish()
    }

    #[test]
    fn known_offset() {
        let r = two_lines(false);
        assert_eq!(r.pairs, 20);
        assert!((r.rmse_m.unwrap() - 0.10).abs() < EXAMPLE_M);
        assert!((r.mean_abs_m.unwrap() - 0.10).abs() < EXAMPLE_M);
        assert!(r.std_abs_m.unwrap() < EXAMPLE_M);
        assert_eq!(r.per_line.len(), 2);
        let first = r.per_line[0];
        assert_eq!((first.line, first.pairs), (1, 20));
        assert!((first.mean_abs_m - 0.10).abs() < EXAMPLE_M && first.std_abs_m < EXAMPLE_M);
        assert!((first.rmse_m - 0.10).abs() < EXAMPLE_M);
    }

    #[test]
    fn line_statistics_differ_per_line() {
        // line 2 is 0.1 above line 1 in one cell; line 3 is 0.3 above line 1 in another
        let mut t = StripTally::new(STRIP_CELL_M);
        for (x, line, z) in [
            (0.0, 1, 10.0),
            (0.0, 2, 10.1),
            (1.0, 1, 10.0),
            (1.0, 3, 10.3),
        ] {
            fill(&mut t, x, line, z, 0.01, STRIP_MIN_POINTS);
        }
        let r = t.finish();
        let near = |a: f64, b: f64| (a - b).abs() < EXAMPLE_M;
        let one = r.per_line[0];
        assert!(one.pairs == 2 && near(one.mean_abs_m, 0.2) && near(one.std_abs_m, 0.1));
        assert!(near(one.rmse_m, 0.05f64.sqrt()));
        assert!(near(r.per_line[2].rmse_m, 0.3) && near(r.per_line[2].std_abs_m, 0.0));
    }

    #[test]
    fn order_does_not_matter() {
        assert_eq!(two_lines(false), two_lines(true));
    }

    #[test]
    fn rejects_noisy_few_and_line_zero() {
        let mut t = StripTally::new(STRIP_CELL_M);
        fill(&mut t, 0.0, 1, 10.0, 0.01, STRIP_MIN_POINTS);
        fill(&mut t, 0.0, 2, 10.0, 0.5, STRIP_MIN_POINTS); // std above the limit
        fill(&mut t, 1.0, 1, 10.0, 0.01, STRIP_MIN_POINTS);
        fill(&mut t, 1.0, 2, 10.0, 0.01, STRIP_MIN_POINTS - 1); // too few
        fill(&mut t, 2.0, 1, 10.0, 0.01, STRIP_MIN_POINTS);
        fill(&mut t, 2.0, 0, 10.0, 0.01, STRIP_MIN_POINTS); // line 0
        let r = t.finish();
        assert_eq!(r.pairs, 0);
        assert!(r.rmse_m.is_none() && r.per_line.is_empty());
    }
}
