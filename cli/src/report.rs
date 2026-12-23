//! `<stem>_strip_report.pdf` of `process --adjust`: main measures, project summary, strip and GCP
//! misadjustment, terms. The same sections with and without GCP. Counts, strip and GCP numbers and
//! dz statistics only: no corrections, positions, GCP ids, file names or clock time (the bytes are
//! deterministic).

use std::collections::BTreeSet;

use rustation_geo::{Adjustment, GcpResidual, LineDz, StripReport, dz_stats};

use crate::pdf::{BLACK, GREY, MARGIN, Pdf, TEAL, TEXT_W, Table, WHITE, ZEBRA};

/// Mean |dz|, standard deviation of |dz|, RMSE of dz; metres.
type Figures = [Option<f64>; 3];

const GROUPS: [&str; 3] = ["Mean (m)", "Std. dev. (m)", "RMSE (m)"];
const NO_GCP: &str = "No GCP file was given, so heights are only relative between strips.";
const NO_USABLE_GCP: &str =
    "No GCP was usable for the height tie, so heights are only relative between strips.";

fn m(v: Option<f64>) -> String {
    v.filter(|v| v.is_finite())
        .map_or_else(|| "-".to_string(), |v| format!("{v:.3}"))
}

fn change(before: Option<f64>, after: Option<f64>) -> String {
    let with_unit = |v: Option<f64>| match v.filter(|v| v.is_finite()) {
        Some(v) => format!("{v:.3} m"),
        None => "-".to_string(),
    };
    format!("{} -> {}", with_unit(before), with_unit(after))
}

/// Mean initial and final, then std, then RMSE: the cells under [`GROUPS`].
fn cells(before: Figures, after: Figures) -> impl Iterator<Item = String> {
    before
        .into_iter()
        .zip(after)
        .flat_map(|(b, a)| [m(b), m(a)])
}

fn figures(dz: &[f64]) -> Figures {
    match dz_stats(dz) {
        Some((mean, std, rmse)) => [Some(mean), Some(std), Some(rmse)],
        None => [None; 3],
    }
}

fn overall(r: &StripReport) -> Figures {
    [r.mean_abs_m, r.std_abs_m, r.rmse_m]
}

fn line_of(r: &StripReport, id: u16) -> Option<&LineDz> {
    r.per_line.iter().find(|l| l.line == id)
}

fn strip_figures(l: Option<&LineDz>) -> Figures {
    l.map_or([None; 3], |l| {
        [Some(l.mean_abs_m), Some(l.std_abs_m), Some(l.rmse_m)]
    })
}

/// The two cells of "Main measures".
fn main_measures(pdf: &mut Pdf, cells: [(&str, String); 2]) {
    const HEIGHT: f64 = 40.0;
    pdf.subtitle("Main measures", HEIGHT + 24.0, false);
    let (top, half) = (pdf.top(), TEXT_W / 2.0);
    for (k, (title, value)) in cells.iter().enumerate() {
        let x = MARGIN + k as f64 * half;
        pdf.rect(x + 1.0, top, half - 2.0, 15.0, TEAL);
        pdf.rect(x + 1.0, top + 15.0, half - 2.0, HEIGHT - 15.0, ZEBRA);
        pdf.text_centre(x + half / 2.0, top + 10.5, 8.0, true, WHITE, title);
        pdf.text_centre(x + half / 2.0, top + 31.5, 13.0, true, BLACK, value);
    }
    pdf.space(HEIGHT + 3.0);
    pdf.text(
        MARGIN,
        pdf.top() + 8.0,
        7.0,
        false,
        GREY,
        "Mean |dz|, initial -> final. Lower is better.",
    );
    pdf.space(18.0);
}

fn wide(rows: Vec<(&str, String)>) -> Table {
    Table {
        widths: vec![1.0, 3.0],
        ..Table::pairs("", rows)
    }
}

/// `run` lists the inputs used, in words; `strips` are the survey lines of the processed window; `gcp` holds the
/// residuals (before, after), from the same GCP file.
pub fn write_report(
    name: &str,
    run: &[(&str, &str)],
    strips: &[u16],
    before: &StripReport,
    after: &StripReport,
    gcp: Option<(&[GcpResidual], &[GcpResidual])>,
    adj: &Adjustment,
) -> Vec<u8> {
    let (gcp_before, gcp_after) = gcp.unwrap_or((&[], &[]));
    let ids: BTreeSet<u16> = strips
        .iter()
        .copied()
        .chain(before.per_line.iter().map(|l| l.line))
        .chain(after.per_line.iter().map(|l| l.line))
        .collect();
    // only the GCPs measured in both clouds, so that initial and final compare the same points
    let (dz_before, dz_after): (Vec<f64>, Vec<f64>) = gcp_before
        .iter()
        .zip(gcp_after)
        .filter_map(|(b, a)| b.dz_median_m.zip(a.dz_median_m))
        .unzip();
    let (global_before, global_after) = (figures(&dz_before), figures(&dz_after));

    let mut pdf = Pdf::new("RUSTATION strip adjustment report");
    pdf.header("Strip adjustment report", name, None);
    main_measures(
        &mut pdf,
        [
            (
                "Strip misadjustment",
                change(before.mean_abs_m, after.mean_abs_m),
            ),
            (
                "GCP misadjustment",
                if gcp.is_some() {
                    change(global_before[0], global_after[0])
                } else {
                    "not used".to_string()
                },
            ),
        ],
    );
    pdf.subtitle("Project summary", 60.0, false);
    let mut summary = vec![("Output name", name.to_string())];
    summary.extend(run.iter().map(|&(k, v)| (k, v.to_string())));
    summary.push(("number of strips", ids.len().to_string()));
    pdf.table(&wide(summary));

    pdf.section(
        "Strip adjustment results",
        "Height differences dz between strips, before and after the adjustment.",
        false,
        150.0,
    );
    pdf.subtitle("Method", 90.0, false);
    pdf.table(&wide(vec![
        ("Iterations", adj.iterations.to_string()),
        (
            "Adjustment method",
            "Robust weighted least squares (Huber weights) on the height differences of strips \
             in shared cells: one boresight correction for the sensor, and a height offset and \
             drift per strip. GCPs, when usable, then add one common height shift."
                .to_string(),
        ),
        ("Observations", adj.observations.to_string()),
        ("Robust sigma (m)", m(Some(adj.robust_sigma_m))),
        ("Lines adjusted", adj.lines.len().to_string()),
    ]));

    let strip_row = |label: String, b: Figures, a: Figures, pairs: [usize; 2]| {
        let mut row = vec![label];
        row.extend(cells(b, a));
        row.extend(pairs.map(|p| p.to_string()));
        row
    };
    let strip_groups: Vec<&str> = GROUPS.into_iter().chain(["Pairs"]).collect();
    pdf.subtitle("Strip misadjustment", 50.0, false);
    pdf.grouped_table(
        &[""],
        &strip_groups,
        &[strip_row(
            "Global".to_string(),
            overall(before),
            overall(after),
            [before.pairs, after.pairs],
        )],
    );
    pdf.subtitle("Strip-to-strip measurements", 105.0, false);
    pdf.paragraph("Distance unit: m. Mean and std. dev. are of |dz|, RMSE is of dz.");
    let rows: Vec<Vec<String>> = ids
        .iter()
        .map(|&id| {
            let (b, a) = (line_of(before, id), line_of(after, id));
            strip_row(
                format!("Strip {id}"),
                strip_figures(b),
                strip_figures(a),
                [b, a].map(|l| l.map_or(0, |l| l.pairs)),
            )
        })
        .collect();
    pdf.grouped_table(&["Strip"], &strip_groups, &rows);

    pdf.section(
        "Ground control points",
        "Height of the cloud minus the height of each GCP (dz).",
        false,
        110.0,
    );
    if gcp.is_none() {
        pdf.paragraph(NO_GCP);
    } else if adj.gcp_used == 0 {
        pdf.paragraph(NO_USABLE_GCP);
    }
    pdf.subtitle("Usage", 50.0, false);
    pdf.table(&Table::pairs(
        "",
        vec![
            ("Total GCPs provided", gcp_after.len().to_string()),
            (
                "Usable GCPs (used for the height tie)",
                adj.gcp_used.to_string(),
            ),
        ],
    ));
    if adj.gcp_used > 0 {
        pdf.paragraph(&format!(
            "GCPs used for the height tie: {}. The GCP check after the tie is not independent.",
            adj.gcp_used
        ));
    }
    pdf.subtitle("GCP misadjustment", 50.0, false);
    let mut row = vec!["Global".to_string(), dz_after.len().to_string()];
    row.extend(cells(global_before, global_after));
    pdf.grouped_table(&["", "GCPs measured"], &GROUPS, &[row]);

    pdf.subtitle("Strip-to-GCP misadjustment", 90.0, false);
    // final only: with the initial figures the height correction of a strip could be derived
    pdf.paragraph("After the adjustment only.");
    let rows = ids
        .iter()
        .map(|&id| {
            let dz: Vec<f64> = gcp_after
                .iter()
                .filter_map(|r| r.per_line.iter().find(|p| p.0 == id).map(|p| p.2))
                .collect();
            let mut row = vec![format!("Strip {id}"), dz.len().to_string()];
            row.extend(figures(&dz).map(m));
            row
        })
        .collect();
    pdf.table(&Table {
        caption: "",
        head: ["Strip", "GCPs measured"]
            .into_iter()
            .chain(GROUPS)
            .collect(),
        rows,
        widths: vec![1.0; 5],
    });

    // not per strip: signed dz before and after would give each strip's height correction
    pdf.subtitle("Distribution per GCP", 105.0, false);
    pdf.paragraph(
        "GCP number is the position in the GCP file. The points of every strip are taken together.",
    );
    let mut rows = Vec::new();
    for (b, a) in gcp_before.iter().zip(gcp_after) {
        rows.push(vec![
            (a.index + 1).to_string(),
            a.points.to_string(),
            m(b.dz_median_m),
            m(a.dz_median_m),
        ]);
    }
    if rows.is_empty() {
        rows.push(vec!["-".to_string(); 4]);
    }
    pdf.grouped_table(&["GCP", "Points"], &["dz (m)"], &rows);

    pdf.section("Terms", "Words used in the tables.", false, 100.0);
    pdf.table(&wide(vec![
        (
            "dz",
            "A height difference: between two strips in a shared cell, or cloud minus GCP.".into(),
        ),
        (
            "Mean",
            "The average of |dz|, the size of the differences without their sign.".into(),
        ),
        (
            "Std. dev.",
            "How far the values of |dz| spread around their mean.".into(),
        ),
        (
            "RMSE",
            "Root mean square of dz: the square root of the average of dz squared.".into(),
        ),
        ("Initial", "Before the adjustment.".into()),
        ("Final", "After the adjustment.".into()),
    ]));
    pdf.paragraph(
        "The boresight and height corrections are not printed in this report. They are in the \
         adjustment file that the run writes beside the cloud.",
    );
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustation_geo::LineCorrection;

    /// The strings of the pages in drawing order, joined with `|`.
    fn text(pdf: &[u8]) -> String {
        String::from_utf8_lossy(pdf)
            .lines()
            .filter_map(|l| Some(l.split_once('(')?.1.rsplit_once(") Tj")?.0))
            .map(|s| s.replace('\\', ""))
            .collect::<Vec<_>>()
            .join("|")
    }

    fn adjustment(gcp_used: usize) -> Adjustment {
        Adjustment {
            delta_rad: [0.777, 0.777, 0.777],
            offset_m: 0.666,
            other_m: 0.0,
            gcp_used,
            lines: vec![LineCorrection {
                line: 1,
                a_m: 0.999,
                b_m: 0.999,
            }],
            observations: 42,
            robust_sigma_m: 0.031,
            iterations: 3,
        }
    }

    fn strip_report(strips: u16, pairs: usize, rmse: f64) -> StripReport {
        StripReport {
            pairs,
            mean_abs_m: Some(0.05),
            std_abs_m: None,
            rmse_m: Some(rmse),
            per_line: (1..=strips)
                .map(|line| LineDz {
                    line,
                    pairs,
                    mean_abs_m: rmse,
                    std_abs_m: 0.0,
                    rmse_m: rmse,
                })
                .collect(),
        }
    }

    fn gcp(dz: &[Option<f64>]) -> Vec<GcpResidual> {
        dz.iter()
            .enumerate()
            .map(|(index, &dz)| GcpResidual {
                index,
                points: if dz.is_some() { 12 } else { 0 },
                dz_median_m: dz,
                per_line: dz.map_or_else(Vec::new, |d| vec![(1, 7, d), (2, 5, d + 0.01)]),
            })
            .collect()
    }

    const TITLES: [&str; 12] = [
        "Main measures",
        "Project summary",
        "Strip adjustment results",
        "Method",
        "Strip misadjustment",
        "Strip-to-strip measurements",
        "Ground control points",
        "Usage",
        "GCP misadjustment",
        "Strip-to-GCP misadjustment",
        "Distribution per GCP",
        "Terms",
    ];

    /// Titles in order, by the size they are drawn with (15 a section, 11 a sub title).
    fn titles(pdf: &[u8]) -> Vec<String> {
        String::from_utf8_lossy(pdf)
            .lines()
            .filter(|l| l.contains(" 15.0 Tf") || l.contains(" 11.0 Tf"))
            .map(|l| text(l.as_bytes()))
            .collect()
    }

    fn assert_no_secrets(text: &str) {
        // the corrections and their degree form (0.777 rad = 44.5 deg) stay out
        for secret in ["777", "666", "999", "44.5", "http"] {
            assert!(!text.contains(secret), "{secret}");
        }
    }

    #[test]
    fn report_shows_statistics_and_no_corrections() {
        let before = gcp(&[Some(-0.221)]);
        let after = gcp(&[None]);
        let pdf = write_report(
            "flight_a",
            &[("overrides", "applied")],
            &[1],
            &strip_report(1, 10, 0.143),
            &strip_report(1, 11, 0.109),
            Some((&before, &after)),
            &adjustment(1),
        );
        let text = text(&pdf);
        for want in [
            "Strip adjustment report|flight_a",
            "overrides|applied",
            "Global|0.050|0.050|-|-|0.143|0.109|10|11",
            "Strip 1|0.143|0.109|0.000|0.000|0.143|0.109|10|11",
            "1|0|-0.221|-",
            // not measured in both clouds: no figure, not even the initial one
            "- -> -",
            "Global|0|-|-|-|-|-|-",
            "GCPs used for the height tie: 1.",
            "not independent",
            "Observations|42",
            "are not printed in this report",
        ] {
            assert!(text.contains(want), "missing {want} in {text}");
        }
        assert!(!text.contains(NO_GCP));
        assert_no_secrets(&text);
    }

    /// 14 strips, 5 GCPs of which 2 usable.
    fn sample(with_gcp: bool) -> Vec<u8> {
        let before = gcp(&[Some(-0.084), None, Some(0.052), None, None]);
        let after = gcp(&[Some(-0.022), None, Some(0.018), None, None]);
        write_report(
            "sample_flight",
            &[
                ("trajectory", "sbet"),
                ("calibration", "flight"),
                ("overrides", "none"),
                ("color", "photos"),
                ("camera calibration", "flight"),
            ],
            &(1..=14).collect::<Vec<_>>(),
            &StripReport {
                mean_abs_m: Some(0.066),
                std_abs_m: Some(0.052),
                ..strip_report(13, 5321, 0.084)
            },
            &StripReport {
                mean_abs_m: Some(0.024),
                std_abs_m: Some(0.020),
                ..strip_report(13, 5307, 0.031)
            },
            with_gcp.then_some((before.as_slice(), after.as_slice())),
            &adjustment(if with_gcp { 2 } else { 0 }),
        )
    }

    #[test]
    fn the_sections_are_the_same_with_and_without_gcp() {
        let (with, without) = (sample(true), sample(false));
        assert!(with == sample(true));
        if let Some(folder) = std::env::var_os("RUSTATION_SAMPLE_STRIP_PDF") {
            let folder = std::path::PathBuf::from(folder);
            std::fs::write(folder.join("strip-gcp.pdf"), &with).expect("write sample");
            std::fs::write(folder.join("strip-nogcp.pdf"), &without).expect("write sample");
        }
        assert_eq!(titles(&with), TITLES);
        assert_eq!(titles(&without), TITLES);
        let (with, without) = (text(&with), text(&without));
        // strip 14 has no pairs; GCP figures: |dz| 0.084 and 0.052, then 0.022 and 0.018
        for want in [
            "Strip 14|-|-|-|-|-|-|0|0",
            "0.068 m -> 0.020 m",
            "Global|2|0.068|0.020|0.016|0.002|0.070|0.020",
            "Strip 1|2|0.020|0.002|0.020",
            "Strip 3|0|-|-|-",
            "1|12|-0.084|-0.022",
            "2|0|-|-",
        ] {
            assert!(with.contains(want), "missing {want} in {with}");
        }
        for want in [
            "0.066 m -> 0.024 m|GCP misadjustment|not used",
            "Total GCPs provided|0",
            "Global|0|-|-|-|-|-|-",
            "Strip 14|0|-|-|-",
            "-|-|-|-|-",
            NO_GCP,
        ] {
            assert!(without.contains(want), "missing {want} in {without}");
        }
        // the signed dz of one strip would reveal its height correction
        assert!(!with.contains("-0.074"));
        assert_no_secrets(&with);
        assert_no_secrets(&without);
    }

    #[test]
    fn a_part_of_the_flight_keeps_its_strip_numbers_and_an_unusable_gcp_is_said() {
        let none = StripReport {
            per_line: Vec::new(),
            ..strip_report(1, 0, 0.1)
        };
        let res = gcp(&[None]);
        let gcps = Some((res.as_slice(), res.as_slice()));
        let pdf = write_report("f", &[], &[2, 5], &none, &none, gcps, &adjustment(0));
        let text = text(&pdf);
        assert!(text.contains("number of strips|2") && text.contains(NO_USABLE_GCP));
        assert!(text.contains("Strip 5|") && !text.contains("Strip 1|"));
        assert!(!text.contains("not independent"));
    }

    #[test]
    fn long_strip_lists_break_over_pages_and_keep_the_header() {
        let report = strip_report(150, 10, 0.1);
        let pdf = write_report(
            "f",
            &[],
            &(1..=150).collect::<Vec<_>>(),
            &report,
            &report,
            None,
            &adjustment(0),
        );
        let raw = String::from_utf8_lossy(&pdf);
        let pages = raw.matches("/Type /Page /Parent").count();
        let text = text(&pdf);
        assert!(pages >= 6, "{pages}");
        assert!(text.contains("Strip 150|0.100|0.100"));
        // every page of the two long tables has its own header; the last page may hold neither
        assert!(raw.matches("(Strip) Tj").count() >= pages - 1);
        assert!(!text.contains("NaN"));
    }
}
