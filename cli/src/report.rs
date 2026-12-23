//! `<stem>_report.html` of `process --adjust`: one self-contained page (inline CSS, no script, no
//! external resource), printable to PDF. Counts, line ids and dz statistics only: no corrections,
//! positions, names or clock time (the text is deterministic).

use std::collections::BTreeSet;

use rustation_geo::{Adjustment, GcpResidual, StripReport};

use crate::process::gcp_stats;

/// Document head, style and heading.
fn page(title: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<style>\nbody{{font-family:sans-serif;margin:2em;color:#000}}\ntable{{border-collapse:collapse;margin-bottom:1.5em}}\nth,td{{border:1px solid #888;padding:.25em .8em;text-align:right}}\ntr{{break-inside:avoid}}\nsvg{{break-inside:avoid}}\n</style>\n</head>\n<body>\n<h1>{title}</h1>\n"
    )
}

fn end_page(s: &mut String) {
    s.push_str(&format!(
        "<footer>rustation {}</footer>\n</body>\n</html>\n",
        env!("CARGO_PKG_VERSION")
    ));
}

fn m(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_string(), |v| format!("{v:.3}"))
}

fn table(s: &mut String, title: &str, head: &[&str], rows: &[Vec<String>]) {
    s.push_str(&format!(
        "<h2>{title}</h2>\n<table>\n<tr><th>{}</th></tr>\n",
        head.join("</th><th>")
    ));
    for r in rows {
        s.push_str(&format!("<tr><td>{}</td></tr>\n", r.join("</td><td>")));
    }
    s.push_str("</table>\n");
}

/// `run` lists the inputs used, in words; `gcp` holds the residuals (before, after), from the same
/// GCP file.
pub fn write_report(
    run: &[(&str, &str)],
    before: &StripReport,
    after: &StripReport,
    gcp: Option<(&[GcpResidual], &[GcpResidual])>,
    adj: &Adjustment,
) -> String {
    let mut s = page("RUSTATION strip adjustment report");
    let rows: Vec<Vec<String>> = run
        .iter()
        .map(|(k, v)| vec![k.to_string(), v.to_string()])
        .collect();
    table(&mut s, "Inputs", &["", "value"], &rows);
    let row = |k: &str, b: String, a: String| vec![k.to_string(), b, a];
    table(
        &mut s,
        "Strip-to-strip height differences",
        &["", "before", "after"],
        &[
            row("pairs", before.pairs.to_string(), after.pairs.to_string()),
            row("mean |dz| (m)", m(before.mean_abs_m), m(after.mean_abs_m)),
            row("std |dz| (m)", m(before.std_abs_m), m(after.std_abs_m)),
            row("RMSE (m)", m(before.rmse_m), m(after.rmse_m)),
        ],
    );
    let ids: BTreeSet<u16> = before
        .per_line
        .iter()
        .chain(&after.per_line)
        .map(|l| l.line)
        .collect();
    let rows: Vec<Vec<String>> = ids
        .into_iter()
        .map(|id| {
            let of = |r: &StripReport| r.per_line.iter().find(|l| l.line == id).copied();
            let (b, a) = (of(before), of(after));
            vec![
                id.to_string(),
                m(b.map(|l| l.rmse_m)),
                m(a.map(|l| l.rmse_m)),
                a.map_or(0, |l| l.pairs).to_string(),
            ]
        })
        .collect();
    table(
        &mut s,
        "Survey lines",
        &["line", "RMSE before (m)", "RMSE after (m)", "pairs after"],
        &rows,
    );
    if let Some((b, a)) = gcp {
        let mut rows: Vec<Vec<String>> = b
            .iter()
            .zip(a)
            .map(|(b, a)| {
                vec![
                    (a.index + 1).to_string(),
                    a.points.to_string(),
                    m(b.dz_median_m),
                    m(a.dz_median_m),
                ]
            })
            .collect();
        let rmse = |r| m(gcp_stats(r).map(|x| x.2));
        rows.push(vec!["RMSE".into(), "-".into(), rmse(b), rmse(a)]);
        table(
            &mut s,
            "Ground control points",
            &["GCP", "points after", "dz before (m)", "dz after (m)"],
            &rows,
        );
        s.push_str(&format!(
            "<p>GCPs used for the height tie: {}. The GCP check after the tie is not independent.</p>\n",
            adj.gcp_used
        ));
    }
    let row = |k: &str, v: String| vec![k.to_string(), v];
    table(
        &mut s,
        "Solver",
        &["", "value"],
        &[
            row("iterations", adj.iterations.to_string()),
            row("lines", adj.lines.len().to_string()),
            row("observations", adj.observations.to_string()),
            row("robust sigma (m)", format!("{:.3}", adj.robust_sigma_m)),
        ],
    );
    end_page(&mut s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustation_geo::LineDz;

    #[test]
    fn report_shows_statistics_and_no_corrections() {
        let strip = |pairs, rmse| StripReport {
            pairs,
            mean_abs_m: Some(0.05),
            std_abs_m: None,
            rmse_m: Some(rmse),
            per_line: vec![LineDz {
                line: 1,
                pairs,
                mean_abs_m: rmse,
                std_abs_m: 0.0,
                rmse_m: rmse,
            }],
        };
        let gcp = |dz| {
            [GcpResidual {
                index: 0,
                points: 12,
                dz_median_m: dz,
                per_line: vec![],
            }]
        };
        let adj = Adjustment {
            delta_rad: [0.777, 0.777, 0.777],
            offset_m: 0.666,
            gcp_used: 1,
            lines: vec![rustation_geo::LineCorrection {
                line: 1,
                a_m: 0.999,
                b_m: 0.999,
            }],
            observations: 42,
            robust_sigma_m: 0.031,
            iterations: 3,
        };
        let html = write_report(
            &[("overrides", "applied")],
            &strip(10, 0.143),
            &strip(11, 0.109),
            Some((&gcp(Some(-0.221)), &gcp(None))),
            &adj,
        );
        for want in [
            "<td>overrides</td><td>applied</td>",
            "<td>RMSE (m)</td><td>0.143</td><td>0.109</td>",
            "<td>1</td><td>0.143</td><td>0.109</td><td>11</td>",
            "<td>1</td><td>12</td><td>-0.221</td><td>-</td>",
            "<td>observations</td><td>42</td>",
        ] {
            assert!(html.contains(want), "missing {want}");
        }
        // the corrections and their degree form (0.777 rad = 44.5 deg) stay out
        for secret in ["777", "666", "999", "44.5"] {
            assert!(!html.contains(secret));
        }
        assert!(!html.contains("http") && !html.contains("<script"));
    }
}
