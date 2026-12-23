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

    /// The valid cell means, sorted by (cell, line).
    pub fn cells(self) -> Vec<CellHeight> {
        let mut valid: Vec<CellHeight> = self
            .cells
            .into_iter()
            .filter(|(_, w)| {
                w.n >= STRIP_MIN_POINTS && (w.m2 / (w.n - 1) as f64).sqrt() <= STRIP_MAX_CELL_STD_M
            })
            .map(|((ix, iy, line), w)| CellHeight {
                ix,
                iy,
                line,
                mean_m: w.mean,
            })
            .collect();
        // HashMap order is random, and the sums of the report must be bit-identical.
        valid.sort_by_key(|c| (c.ix, c.iy, c.line));
        valid
    }

    pub fn finish(self) -> StripReport {
        strip_report(&self.cells())
    }
}

/// Mean height of one valid (cell, line); a position, so there is no `Debug`.
#[derive(Clone, Copy)]
pub struct CellHeight {
    pub ix: i64,
    pub iy: i64,
    pub line: u16,
    pub mean_m: f64,
}

/// dz statistics of a set of line pairs, as in `StripReport`; `None` with no pairs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PairStats {
    pub pairs: usize,
    pub mean_abs_m: Option<f64>,
    pub std_abs_m: Option<f64>,
    pub rmse_m: Option<f64>,
}

impl PairStats {
    fn of(dz: impl Iterator<Item = f64>) -> Self {
        let dz: Vec<f64> = dz.collect();
        let stats = dz_stats(&dz);
        Self {
            pairs: dz.len(),
            mean_abs_m: stats.map(|s| s.0),
            std_abs_m: stats.map(|s| s.1),
            rmse_m: stats.map(|s| s.2),
        }
    }
}

/// The dz between flights `a < b`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlightPair {
    pub a: usize,
    pub b: usize,
    pub stats: PairStats,
}

/// Summary of the dz between lines of several flights over all cells they share.
#[derive(Debug, Clone, PartialEq)]
pub struct FlightsReport {
    /// Every pair of lines that share a cell.
    pub all: PairStats,
    /// Both lines of the same flight.
    pub within: PairStats,
    /// Lines of different flights.
    pub between: PairStats,
    /// Every pair of flights, also those that share nothing.
    pub per_pair: Vec<FlightPair>,
    /// Per flight, by line id: the pairs within and between flights that involve the line.
    pub per_line: Vec<Vec<LineDz>>,
}

/// The report of one flight from its `StripTally::cells`, the same as `StripTally::finish`.
pub fn strip_report(cells: &[CellHeight]) -> StripReport {
    let r = report(&[cells]);
    StripReport {
        pairs: r.all.pairs,
        mean_abs_m: r.all.mean_abs_m,
        std_abs_m: r.all.std_abs_m,
        rmse_m: r.all.rmse_m,
        per_line: r.per_line.into_iter().flatten().collect(),
    }
}

/// The report over the cells of several flights (one `StripTally::cells` each, same UTM zone).
pub fn flights_report(flights: &[Vec<CellHeight>]) -> FlightsReport {
    report(&flights.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

/// (flight index, line id).
type Line = (usize, u16);

fn report(flights: &[&[CellHeight]]) -> FlightsReport {
    let mut all: Vec<(usize, CellHeight)> = flights
        .iter()
        .enumerate()
        .flat_map(|(f, v)| v.iter().map(move |&c| (f, c)))
        .collect();
    all.sort_by_key(|&(f, c)| (c.ix, c.iy, f, c.line));
    // (line a, line b, dz) per pair, a line as (flight, line id), in sorted order.
    let mut dz: Vec<(Line, Line, f64)> = Vec::new();
    for cell in all.chunk_by(|a, b| (a.1.ix, a.1.iy) == (b.1.ix, b.1.iy)) {
        for (i, (fa, a)) in cell.iter().enumerate() {
            for (fb, b) in &cell[i + 1..] {
                dz.push(((*fa, a.line), (*fb, b.line), a.mean_m - b.mean_m));
            }
        }
    }
    let mut per: BTreeMap<(usize, u16), Vec<f64>> = BTreeMap::new();
    for &(a, b, d) in &dz {
        for l in [a, b] {
            per.entry(l).or_default().push(d);
        }
    }
    let mut per_line = vec![Vec::new(); flights.len()];
    for (&(f, line), d) in &per {
        if let Some((mean_abs_m, std_abs_m, rmse_m)) = dz_stats(d) {
            per_line[f].push(LineDz {
                line,
                pairs: d.len(),
                mean_abs_m,
                std_abs_m,
                rmse_m,
            });
        }
    }
    let of = |keep: &dyn Fn(usize, usize) -> bool| {
        PairStats::of(dz.iter().filter(|p| keep(p.0.0, p.1.0)).map(|p| p.2))
    };
    let n = flights.len();
    FlightsReport {
        all: of(&|_, _| true),
        within: of(&|a, b| a == b),
        between: of(&|a, b| a != b),
        per_pair: (0..n)
            .flat_map(|a| (a + 1..n).map(move |b| (a, b)))
            .map(|(a, b)| FlightPair {
                a,
                b,
                stats: of(&|x, y| (x, y) == (a, b)),
            })
            .collect(),
        per_line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::{EXAMPLE_M, STRIP_CELL_M};
    use proptest::prelude::*;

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

    fn cell(ix: i64, line: u16, mean_m: f64) -> CellHeight {
        CellHeight {
            ix,
            iy: 0,
            line,
            mean_m,
        }
    }

    #[test]
    fn flights_report_splits_within_and_between() {
        let r = flights_report(&[
            vec![cell(0, 1, 10.0), cell(0, 2, 10.1), cell(1, 1, 10.0)],
            vec![cell(0, 1, 10.3)],
            vec![cell(9, 1, 10.0)],
        ]);
        let near = |a: Option<f64>, b: f64| (a.unwrap() - b).abs() < EXAMPLE_M;
        // Pairs in cell 0: -0.1 within flight 0; -0.3 and -0.2 between flights 0 and 1.
        assert_eq!((r.all.pairs, r.within.pairs, r.between.pairs), (3, 1, 2));
        assert!(near(r.all.mean_abs_m, 0.2) && near(r.within.rmse_m, 0.1));
        assert!(near(r.between.mean_abs_m, 0.25) && near(r.between.std_abs_m, 0.05));
        assert!(near(r.between.rmse_m, 0.065f64.sqrt()));
        let pairs: Vec<_> = r
            .per_pair
            .iter()
            .map(|p| (p.a, p.b, p.stats.pairs))
            .collect();
        assert_eq!(pairs, [(0, 1, 2), (0, 2, 0), (1, 2, 0)]);
        assert_eq!(r.per_pair[0].stats, r.between);
        assert!(r.per_pair[1].stats.rmse_m.is_none());
        let lines: Vec<Vec<_>> = r
            .per_line
            .iter()
            .map(|f| f.iter().map(|l| (l.line, l.pairs)).collect())
            .collect();
        assert_eq!(lines, [vec![(1, 2), (2, 2)], vec![(1, 2)], vec![]]);
    }

    #[test]
    fn report_from_cells_equals_finish() {
        let tally = || {
            let mut t = StripTally::new(STRIP_CELL_M);
            for (x, line, z) in [(0.0, 1, 10.0), (0.0, 2, 10.1), (1.0, 1, 10.0)] {
                fill(&mut t, x, line, z, 0.01, STRIP_MIN_POINTS);
            }
            t.add(1.5, 0.5, f64::NAN, 2);
            t
        };
        let cells = tally().cells();
        assert_eq!(cells.len(), 3);
        assert_eq!(strip_report(&cells), tally().finish());
    }

    proptest! {
        #[test]
        fn flights_report_counts_add_up(
            flights in prop::collection::vec(
                prop::collection::vec((-2i64..2, 0u16..3, any::<f64>()), 0..12),
                0..4,
            )
        ) {
            let flights: Vec<Vec<CellHeight>> = flights
                .into_iter()
                .map(|f| f.into_iter().map(|(x, l, z)| cell(x, l, z)).collect())
                .collect();
            let r = flights_report(&flights);
            prop_assert_eq!(r.all.pairs, r.within.pairs + r.between.pairs);
            prop_assert_eq!(
                r.between.pairs,
                r.per_pair.iter().map(|p| p.stats.pairs).sum::<usize>()
            );
            prop_assert_eq!(
                2 * r.all.pairs,
                r.per_line.iter().flatten().map(|l| l.pairs).sum::<usize>()
            );
        }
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
