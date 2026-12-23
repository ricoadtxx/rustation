//! Ground control points (GCP) and the vertical residual of a point cloud against them.
//!
//! Sensitive data: GCP coordinates never leave this module in text; `Debug` of `Gcp` is redacted and
//! errors carry only a line number.
use std::fmt;

use crate::tolerance::GCP_MIN_POINTS;

/// One GCP in the project UTM zone: easting, northing and ellipsoid height, metres.
#[derive(Clone, Copy, PartialEq)]
pub struct Gcp {
    pub easting_m: f64,
    pub northing_m: f64,
    pub h_m: f64,
}

impl fmt::Debug for Gcp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Gcp(<redacted>)")
    }
}

/// Why a GCP file was rejected; `line` is 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcpError {
    /// The first line is not `ID X Y Z`.
    BadHeader,
    /// A line does not have 4 columns.
    BadColumns { line: usize },
    /// X, Y or Z is not a finite number.
    BadNumber { line: usize },
    /// No GCP after the header.
    Empty,
}

impl fmt::Display for GcpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadHeader => f.write_str("gcp file: first line must be the header ID X Y Z"),
            Self::BadColumns { line } => write!(f, "gcp file: line {line} needs 4 columns"),
            Self::BadNumber { line } => {
                write!(
                    f,
                    "gcp file: line {line} has a value that is not a finite number"
                )
            }
            Self::Empty => f.write_str("gcp file: no GCP"),
        }
    }
}

impl std::error::Error for GcpError {}

/// Read a whitespace-separated GCP file: header `ID X Y Z`, then `ID easting northing height` per line.
/// IDs are ignored; empty lines are skipped.
pub fn read_gcp(text: &str) -> Result<Vec<Gcp>, GcpError> {
    // Excel and Notepad may save a UTF-8 byte order mark
    let mut lines = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let header_ok = lines.next().is_some_and(|(_, l)| {
        let h: Vec<String> = l.split_whitespace().map(str::to_ascii_lowercase).collect();
        h == ["id", "x", "y", "z"]
    });
    if !header_ok {
        return Err(GcpError::BadHeader);
    }
    let mut out = Vec::new();
    for (i, l) in lines {
        let line = i + 1;
        let c: Vec<&str> = l.split_whitespace().collect();
        let [_, x, y, z] = c[..] else {
            return Err(GcpError::BadColumns { line });
        };
        let num = |s: &str| {
            s.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(GcpError::BadNumber { line })
        };
        out.push(Gcp {
            easting_m: num(x)?,
            northing_m: num(y)?,
            h_m: num(z)?,
        });
    }
    if out.is_empty() {
        return Err(GcpError::Empty);
    }
    Ok(out)
}

/// Residual of the point cloud at one GCP.
#[derive(Debug, Clone, PartialEq)]
pub struct GcpResidual {
    /// 0-based position in the GCP file.
    pub index: usize,
    /// Points within the radius.
    pub points: usize,
    /// Median of `z - gcp.h`; `None` with fewer than `GCP_MIN_POINTS` points.
    pub dz_median_m: Option<f64>,
    /// (line id, points, median dz) for lines with at least `GCP_MIN_POINTS` points, by line id.
    pub per_line: Vec<(u16, usize, f64)>,
}

/// Collects the points around each GCP while a cloud is written.
pub struct GcpTally {
    gcps: Vec<Gcp>,
    radius_m: f64,
    /// Per GCP: (line, dz).
    dz: Vec<Vec<(u16, f64)>>,
}

impl GcpTally {
    pub fn new(gcps: &[Gcp], radius_m: f64) -> Self {
        Self {
            gcps: gcps.to_vec(),
            radius_m,
            dz: vec![Vec::new(); gcps.len()],
        }
    }

    /// Record one point (UTM metres, ellipsoid height) of survey line `line` (0 = none).
    pub fn add(&mut self, easting_m: f64, northing_m: f64, z_m: f64, line: u16) {
        for (g, v) in self.gcps.iter().zip(&mut self.dz) {
            let (de, dn) = (easting_m - g.easting_m, northing_m - g.northing_m);
            if de.hypot(dn) <= self.radius_m {
                v.push((line, z_m - g.h_m));
            }
        }
    }

    pub fn finish(self) -> Vec<GcpResidual> {
        gcp_residuals(self.dz)
    }

    /// Per GCP the collected (line, dz), for a later `gcp_residuals`.
    pub fn into_points(self) -> Vec<Vec<(u16, f64)>> {
        self.dz
    }
}

/// The residuals from the (line, dz) lists of each GCP (`GcpTally::into_points`); the lists of
/// several flights may be joined first.
pub fn gcp_residuals(dz: Vec<Vec<(u16, f64)>>) -> Vec<GcpResidual> {
    dz.into_iter()
        .enumerate()
        .map(|(index, mut v)| {
            // Sort by (line, dz): deterministic, and groups the lines.
            v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let dz_all = || {
                let mut all: Vec<f64> = v.iter().map(|p| p.1).collect();
                all.sort_by(f64::total_cmp);
                all
            };
            let mut per_line = Vec::new();
            for g in v.chunk_by(|a, b| a.0 == b.0) {
                if g.len() >= GCP_MIN_POINTS {
                    let d: Vec<f64> = g.iter().map(|p| p.1).collect();
                    per_line.push((g[0].0, g.len(), median_sorted(&d)));
                }
            }
            GcpResidual {
                index,
                points: v.len(),
                dz_median_m: (v.len() >= GCP_MIN_POINTS).then(|| median_sorted(&dz_all())),
                per_line,
            }
        })
        .collect()
}

/// Median of a sorted slice (mean of the two middle values); 0 for an empty one (callers check the count).
fn median_sorted(s: &[f64]) -> f64 {
    let n = s.len();
    match (s.get(n / 2), s.get(n.saturating_sub(1) / 2)) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::GCP_RADIUS_M;

    const FILE: &str = "ID\tX\tY\tZ\nA1\t500000.5\t9000000.25\t10.0\n\nB2 500100 9000100 20\n";

    #[test]
    fn parses_good_file() {
        let g = read_gcp(FILE).unwrap();
        assert_eq!(g.len(), 2);
        assert!((g[0].northing_m - 9_000_000.25).abs() < 1e-9);
        assert!((g[1].h_m - 20.0).abs() < 1e-9);
        assert!(read_gcp("id x y z\nA 1 2 3").is_ok());
        assert!(read_gcp("\u{feff}ID X Y Z\nA 1 2 3").is_ok());
    }

    #[test]
    fn rejects_bad_files() {
        assert_eq!(read_gcp("ID X Y\nA 1 2 3"), Err(GcpError::BadHeader));
        assert_eq!(read_gcp(""), Err(GcpError::BadHeader));
        assert_eq!(read_gcp("ID X Y Z\n\n"), Err(GcpError::Empty));
        assert_eq!(
            read_gcp("ID X Y Z\nA 1 2 3\nB 1 2"),
            Err(GcpError::BadColumns { line: 3 })
        );
        assert_eq!(
            read_gcp("ID X Y Z\nA 1 2 3\n\nB 1 x 3"),
            Err(GcpError::BadNumber { line: 4 })
        );
        assert_eq!(
            read_gcp("ID X Y Z\nA 1 inf 3"),
            Err(GcpError::BadNumber { line: 2 })
        );
    }

    #[test]
    fn tally_median_radius_lines_and_min_points() {
        let gcps = read_gcp("ID X Y Z\nA 100 200 10\nB 300 400 10").unwrap();
        let mut t = GcpTally::new(&gcps, GCP_RADIUS_M);
        // GCP A: line 1 has 5 points (dz 1..5), line 2 has 4 (below the minimum), one point outside.
        for dz in [3.0, 1.0, 5.0, 2.0, 4.0] {
            t.add(100.1, 200.0, 10.0 + dz, 1);
        }
        for _ in 0..4 {
            t.add(100.0, 200.3, 20.0, 2);
        }
        t.add(100.0, 200.0 + GCP_RADIUS_M + 0.01, 99.0, 1);
        // GCP B: 2 points only.
        t.add(300.0, 400.0, 11.0, 1);
        t.add(300.0, 400.0, 11.0, 1);
        let r = t.finish();
        assert_eq!((r[0].index, r[0].points), (0, 9));
        // dz of A: 1..5 and four 10s -> sorted median is 5.
        assert!((r[0].dz_median_m.unwrap() - 5.0).abs() < 1e-12);
        assert_eq!(r[0].per_line.len(), 1);
        assert_eq!((r[0].per_line[0].0, r[0].per_line[0].1), (1, 5));
        assert!((r[0].per_line[0].2 - 3.0).abs() < 1e-12);
        assert_eq!((r[1].index, r[1].points), (1, 2));
        assert_eq!(r[1].dz_median_m, None);
        assert!(r[1].per_line.is_empty());
    }
}
