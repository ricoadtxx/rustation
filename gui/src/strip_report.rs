//! What a result made with strip adjustment says about it, read from the stored report lines.
//! Counts and dz statistics only: never corrections, positions or GCP names.

use rustation_geo::AdjustMethod;
use std::path::Path;

/// The value of the last report line `<key>: <value>`.
pub fn value<'a>(report: &'a [String], key: &str) -> Option<&'a str> {
    let line = report.iter().rev();
    line.filter_map(|l| l.strip_prefix(key)?.strip_prefix(": "))
        .next()
}

/// Whether the report is of a run that solved an adjustment.
pub fn has_result(report: &[String]) -> bool {
    value(report, "adjust") == Some("solved")
}

/// One figure before and after the adjustment, in metres; `None` when the report has none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    pub before: Option<f64>,
    pub after: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Better,
    Worse,
    Unchanged,
}

impl Change {
    fn read(report: &[String], before: &str, after: &str) -> Self {
        let number = |key| {
            value(report, key)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        };
        Self {
            before: number(before),
            after: number(after),
        }
    }

    /// Lower is better. The figures are compared as printed.
    pub fn verdict(self) -> Option<Verdict> {
        let order = self.after?.total_cmp(&self.before?);
        Some(match order {
            std::cmp::Ordering::Less => Verdict::Better,
            std::cmp::Ordering::Greater => Verdict::Worse,
            std::cmp::Ordering::Equal => Verdict::Unchanged,
        })
    }

    pub fn percent(self) -> Option<f64> {
        let (before, after) = (self.before?, self.after?);
        (before > 0.0).then(|| (after - before) / before * 100.0)
    }
}

pub struct Summary {
    /// Mean |dz| between lines.
    pub mean_abs: Change,
    /// RMSE of dz between lines.
    pub rmse: Change,
    /// RMSE against the GCPs; `None` without any.
    pub gcp: Option<Change>,
}

pub fn summary(report: &[String]) -> Summary {
    let gcp = Change::read(report, "gcp_before_rmse_dz_m", "gcp_rmse_dz_m");
    Summary {
        mean_abs: Change::read(report, "strip_before_mean_abs_dz_m", "strip_mean_abs_dz_m"),
        rmse: Change::read(report, "strip_before_rmse_dz_m", "strip_rmse_dz_m"),
        gcp: (gcp != Change::default()).then_some(gcp),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Pairs,
    StdAbs,
    Points,
    Outliers,
    Iterations,
    Lines,
    Observations,
    RobustSigma,
    GcpUsed,
    GcpTie,
    Method,
    /// The k-th processed line, from 1.
    LineRmse(u16),
    LinePairs(u16),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub item: Item,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// The pairs and RMSE of `<prefix> line <k>: pairs <n> rmse_m <x>`.
fn line_figures(report: &[String], prefix: &str, k: u16) -> (Option<String>, Option<String>) {
    let figures = value(report, &format!("{prefix} line {k}")).unwrap_or_default();
    let words: Vec<&str> = figures.split(' ').collect();
    match words[..] {
        ["pairs", pairs, "rmse_m", rmse] => (Some(pairs.to_owned()), Some(rmse.to_owned())),
        _ => (None, None),
    }
}

/// The table of the result; a row the report says nothing about is left out.
pub fn rows(report: &[String]) -> Vec<Row> {
    let get = |key: &str| value(report, key).map(str::to_owned);
    let row = |item, before, after| Row {
        item,
        before,
        after,
    };
    let mut rows = vec![
        row(Item::Pairs, get("strip_before_pairs"), get("strip_pairs")),
        row(
            Item::StdAbs,
            get("strip_before_std_abs_dz_m"),
            get("strip_std_abs_dz_m"),
        ),
    ];
    let mut lines: Vec<u16> = report
        .iter()
        .filter_map(|l| {
            l.strip_prefix("strip line ")?
                .split(':')
                .next()?
                .parse()
                .ok()
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    for k in lines {
        let (pairs_before, rmse_before) = line_figures(report, "strip_before", k);
        let (pairs, rmse) = line_figures(report, "strip", k);
        rows.push(row(Item::LineRmse(k), rmse_before, rmse));
        rows.push(row(Item::LinePairs(k), pairs_before, pairs));
    }
    for (item, key) in [
        (Item::Outliers, "outliers_removed"),
        (Item::Points, "points_written"),
        (Item::Iterations, "adjust_iterations"),
        (Item::Lines, "adjust_lines"),
        (Item::Observations, "adjust_observations"),
        (Item::RobustSigma, "adjust_robust_sigma_m"),
        (Item::GcpUsed, "gcp_used"),
        (Item::GcpTie, "adjust_gcp_used"),
    ] {
        rows.push(row(item, None, get(key)));
    }
    let method = value(report, "adjust_method").and_then(AdjustMethod::from_key);
    rows.push(row(Item::Method, None, method.map(|m| m.name().to_owned())));
    rows.retain(|r| r.before.is_some() || r.after.is_some());
    rows
}

/// Copies the report to a temporary name beside `to` and renames it, so that a failed copy
/// leaves what was there.
pub fn copy_report(from: &Path, to: &Path) -> std::io::Result<()> {
    let name = to.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut temp = std::ffi::OsString::from(".");
    temp.push(name);
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = to.with_file_name(temp);
    let done = std::fs::copy(from, &temp).and_then(|_| std::fs::rename(&temp, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|&s| s.to_owned()).collect()
    }

    #[test]
    fn figures_and_rows_come_from_the_report_lines() {
        let report = report(&[
            "adjust: solved",
            "points_written: 10",
            "strip_before_pairs: 8",
            "strip_before_mean_abs_dz_m: 0.080",
            "strip_before_rmse_dz_m: 0.100",
            "strip_before line 1: pairs 4 rmse_m 0.090",
            "gcp 1: points 9 dz_m 0.010",
            "gcp_used: 1",
            "gcp_rmse_dz_m: 0.010",
            "strip_pairs: 8",
            "strip_mean_abs_dz_m: 0.020",
            "strip_rmse_dz_m: 0.100",
            "strip line 1: pairs 4 rmse_m 0.030",
        ]);
        assert!(has_result(&report));
        let s = summary(&report);
        assert_eq!(s.mean_abs.verdict(), Some(Verdict::Better));
        assert!(s.mean_abs.percent().is_some_and(|p| p.round() == -75.0));
        assert_eq!(s.rmse.verdict(), Some(Verdict::Unchanged));
        // no figure before: said so, never 0
        let gcp = s.gcp.unwrap();
        assert_eq!(
            (gcp.before, gcp.after, gcp.verdict()),
            (None, Some(0.01), None)
        );
        let rows = rows(&report);
        let line = rows.iter().find(|r| r.item == Item::LineRmse(1)).unwrap();
        assert_eq!(line.before.as_deref(), Some("0.090"));
        assert_eq!(line.after.as_deref(), Some("0.030"));
        assert!(rows.iter().all(|r| r.item != Item::Iterations));
        assert!(summary(&[]).gcp.is_none() && !has_result(&[]));
    }

    #[test]
    fn the_method_is_a_row_only_when_the_report_names_it() {
        let method = |lines: &[&str]| {
            let row = rows(&report(lines))
                .into_iter()
                .find(|r| r.item == Item::Method);
            row.and_then(|r| r.after)
        };
        assert_eq!(
            method(&["adjust_method: precise"]).as_deref(),
            Some("Precise")
        );
        assert_eq!(
            method(&["adjust_method: robust"]).as_deref(),
            Some("Robust")
        );
        assert_eq!(method(&["adjust: solved"]), None);
    }

    #[test]
    fn a_report_saved_onto_itself_is_kept() {
        let dir = std::env::temp_dir().join(format!("rustation-report-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.html"), dir.join("b.html"));
        std::fs::write(&a, "report").unwrap();
        copy_report(&a, &a).unwrap();
        copy_report(&a, &b).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "report");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "report");
        assert!(copy_report(&dir.join("none"), &b).is_err());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "report");
        // a folder cannot be replaced: nothing is left behind
        std::fs::create_dir(dir.join("c.html")).unwrap();
        assert!(copy_report(&a, &dir.join("c.html")).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
