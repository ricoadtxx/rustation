//! `<stem>_strip_report.pdf` of `process --adjust`, and the combined one of `adjust-report`: main
//! measures, project summary, strip and GCP misadjustment, terms. The same sections with and
//! without GCP. Counts, strip and GCP numbers and dz statistics only: no corrections, positions,
//! GCP ids, file names or clock time (the bytes are deterministic).

use std::collections::BTreeSet;

use rustation_geo::{
    Adjustment, CellHeight, GcpResidual, LineDz, PairStats, StripReport, dz_stats, flights_report,
    gcp_residuals,
};

use crate::pdf::{BLACK, GREY, MARGIN, Pdf, TEAL, TEXT_W, Table, WHITE, ZEBRA, width};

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

/// The cells of "Main measures".
fn main_measures(pdf: &mut Pdf, cells: &[(&str, String)]) {
    const HEIGHT: f64 = 40.0;
    pdf.subtitle("Main measures", HEIGHT + 24.0, false);
    let (top, part) = (pdf.top(), TEXT_W / cells.len() as f64);
    for (k, (title, value)) in cells.iter().enumerate() {
        let x = MARGIN + k as f64 * part;
        pdf.rect(x + 1.0, top, part - 2.0, 15.0, TEAL);
        pdf.rect(x + 1.0, top + 15.0, part - 2.0, HEIGHT - 15.0, ZEBRA);
        pdf.text_centre(x + part / 2.0, top + 10.5, 8.0, true, WHITE, title);
        pdf.text_centre(x + part / 2.0, top + 31.5, 13.0, true, BLACK, value);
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

fn method(pdf: &mut Pdf, adj: &Adjustment, lines: usize) {
    pdf.subtitle("Method", 90.0, false);
    pdf.table(&wide(vec![
        ("Iterations", adj.iterations.to_string()),
        ("Adjustment method", adj.method.name().to_string()),
        ("Observations", adj.observations.to_string()),
        ("Robust sigma (m)", m(Some(adj.robust_sigma_m))),
        ("Lines adjusted", lines.to_string()),
    ]));
}

fn strip_row(label: String, b: Figures, a: Figures, pairs: [usize; 2]) -> Vec<String> {
    let mut row = vec![label];
    row.extend(cells(b, a));
    row.extend(pairs.map(|p| p.to_string()));
    row
}

/// The dz of strip `id` at the GCPs where it has a median.
fn strip_dz(gcp: &[GcpResidual], id: u16) -> Vec<f64> {
    gcp.iter()
        .filter_map(|r| r.per_line.iter().find(|p| p.0 == id).map(|p| p.2))
        .collect()
}

/// Figures of the GCPs measured in both clouds, initial and final, and how many there are.
fn gcp_figures(before: &[GcpResidual], after: &[GcpResidual]) -> (usize, Figures, Figures) {
    let (b, a): (Vec<f64>, Vec<f64>) = before
        .iter()
        .zip(after)
        .filter_map(|(b, a)| b.dz_median_m.zip(a.dz_median_m))
        .unzip();
    (a.len(), figures(&b), figures(&a))
}

/// `per_strip`: the label of each strip and its dz at the GCPs, after the adjustment.
fn gcp_section(
    pdf: &mut Pdf,
    gcp: Option<(&[GcpResidual], &[GcpResidual])>,
    used: usize,
    per_strip: Vec<(String, Vec<f64>)>,
    [no_gcp, no_usable]: [&str; 2],
) {
    let (gcp_before, gcp_after) = gcp.unwrap_or((&[], &[]));
    pdf.section(
        "Ground control points",
        "Height of the cloud minus the height of each GCP (dz).",
        false,
        110.0,
    );
    if gcp.is_none() {
        pdf.paragraph(no_gcp);
    } else if used == 0 {
        pdf.paragraph(no_usable);
    }
    pdf.subtitle("Usage", 50.0, false);
    pdf.table(&Table::pairs(
        "",
        vec![
            ("Total GCPs provided", gcp_after.len().to_string()),
            ("Usable GCPs (used for the height tie)", used.to_string()),
        ],
    ));
    if used > 0 {
        pdf.paragraph(&format!(
            "GCPs used for the height tie: {}. The GCP check after the tie is not independent.",
            used
        ));
    }
    pdf.subtitle("GCP misadjustment", 50.0, false);
    let (measured, global_before, global_after) = gcp_figures(gcp_before, gcp_after);
    let mut row = vec!["Global".to_string(), measured.to_string()];
    row.extend(cells(global_before, global_after));
    pdf.grouped_table(&["", "GCPs measured"], &GROUPS, &[row]);

    pdf.subtitle("Strip-to-GCP misadjustment", 90.0, false);
    // final only: with the initial figures the height correction of a strip could be derived
    pdf.paragraph("After the adjustment only.");
    let rows = per_strip
        .into_iter()
        .map(|(label, dz)| {
            let mut row = vec![label, dz.len().to_string()];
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
}

/// The terms (with `more` of them) and the closing sentence.
fn terms(pdf: &mut Pdf, more: &[(&str, &str)]) {
    pdf.section("Terms", "Words used in the tables.", false, 100.0);
    let mut rows = vec![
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
    ];
    rows.extend(more.iter().map(|&(k, v)| (k, v.to_string())));
    pdf.table(&wide(rows));
    pdf.paragraph(
        "The boresight and height corrections are not printed in this report. They are in the \
         adjustment file that the run writes beside the cloud.",
    );
}

/// `run` lists the inputs used, in words; `strips` are the survey lines of the processed window; `gcp` holds the
/// residuals (before, after), from the same GCP file.
#[allow(clippy::too_many_arguments)]
pub fn write_report(
    name: &str,
    run: &[(&str, &str)],
    strips: &[u16],
    before: &StripReport,
    after: &StripReport,
    gcp: Option<(&[GcpResidual], &[GcpResidual])>,
    adj: &Adjustment,
    with: &[String],
) -> Vec<u8> {
    let (gcp_before, gcp_after) = gcp.unwrap_or((&[], &[]));
    let ids: BTreeSet<u16> = strips
        .iter()
        .copied()
        .chain(before.per_line.iter().map(|l| l.line))
        .chain(after.per_line.iter().map(|l| l.line))
        .collect();
    let (_, global_before, global_after) = gcp_figures(gcp_before, gcp_after);

    let mut pdf = Pdf::new("RUSTATION strip adjustment report");
    pdf.header("Strip adjustment report", name, None);
    main_measures(
        &mut pdf,
        &[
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
    method(&mut pdf, adj, adj.lines.len());
    if !with.is_empty() {
        pdf.paragraph(&format!(
            "The corrections were solved together with the flights {}. The pairs in this report \
             are within this flight only, so they can be slightly larger than when the flight is \
             adjusted alone.",
            with.join(", ")
        ));
    }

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

    let per_strip = ids
        .iter()
        .map(|&id| (format!("Strip {id}"), strip_dz(gcp_after, id)))
        .collect();
    gcp_section(
        &mut pdf,
        gcp,
        adj.gcp_used,
        per_strip,
        [NO_GCP, NO_USABLE_GCP],
    );
    terms(&mut pdf, &[]);
    pdf.finish()
}

/// One flight of the combined report: `run` and `strips` as in [`write_report`], the cells and
/// GCP (line, dz) lists before and after, and the lines adjusted.
pub struct JointFlight {
    pub name: String,
    pub run: Vec<(String, String)>,
    pub strips: Vec<u16>,
    pub cells: [Vec<CellHeight>; 2],
    pub gcp_dz: [Vec<Vec<(u16, f64)>>; 2],
    pub lines: usize,
}

const NO_GCP_JOINT: &str =
    "No GCP file was given, so heights are only relative between strips and flights.";
const NO_USABLE_GCP_JOINT: &str = "No GCP was usable for the height tie, so heights are only \
     relative between strips and flights.";

fn pair_figures(s: &PairStats) -> Figures {
    [s.mean_abs_m, s.std_abs_m, s.rmse_m]
}

/// The label cut to one line of a sub title.
fn one_line(s: &str) -> String {
    let fits = |s: &str| width(s, 11.0, true) <= TEXT_W - 12.0;
    if fits(s) {
        return s.to_string();
    }
    let mut s = s.to_string();
    while !s.is_empty() && !fits(&s) {
        s.pop();
    }
    s.push_str("...");
    s
}

/// The GCP residuals of all flights together.
fn joined(flights: &[JointFlight], cloud: usize) -> Vec<GcpResidual> {
    let mut all: Vec<Vec<(u16, f64)>> = Vec::new();
    for f in flights {
        all.resize(all.len().max(f.gcp_dz[cloud].len()), Vec::new());
        for (to, from) in all.iter_mut().zip(&f.gcp_dz[cloud]) {
            to.extend_from_slice(from);
        }
    }
    gcp_residuals(all)
}

/// The combined report of flights solved together; `adj` holds the figures of the joint solve.
pub fn write_joint_report(name: &str, flights: &[JointFlight], adj: &Adjustment) -> Vec<u8> {
    let cells_of =
        |k: usize| -> Vec<Vec<CellHeight>> { flights.iter().map(|f| f.cells[k].clone()).collect() };
    let (before, after) = (flights_report(&cells_of(0)), flights_report(&cells_of(1)));
    let (gcp_before, gcp_after) = (joined(flights, 0), joined(flights, 1));
    let gcp = (!gcp_after.is_empty()).then_some((gcp_before.as_slice(), gcp_after.as_slice()));
    let (_, global_before, global_after) = gcp_figures(&gcp_before, &gcp_after);
    let ids: Vec<BTreeSet<u16>> = flights
        .iter()
        .zip(before.per_line.iter().zip(&after.per_line))
        .map(|(f, (b, a))| {
            let measured = b.iter().chain(a).map(|l| l.line);
            f.strips.iter().copied().chain(measured).collect()
        })
        .collect();

    let mut pdf = Pdf::new("RUSTATION strip adjustment report");
    pdf.header("Strip adjustment report", name, None);
    main_measures(
        &mut pdf,
        &[
            (
                "Between flights",
                change(before.between.mean_abs_m, after.between.mean_abs_m),
            ),
            (
                "Within flights",
                change(before.within.mean_abs_m, after.within.mean_abs_m),
            ),
            (
                "GCP",
                if gcp.is_some() {
                    change(global_before[0], global_after[0])
                } else {
                    "not used".to_string()
                },
            ),
        ],
    );
    pdf.subtitle("Project summary", 60.0, false);
    let rows = flights
        .iter()
        .zip(&ids)
        .enumerate()
        .map(|(k, (f, ids))| {
            let word = |key: &str| {
                f.run
                    .iter()
                    .find(|r| r.0 == key)
                    .map_or_else(|| "-".to_string(), |r| r.1.clone())
            };
            vec![
                format!("F{}", k + 1),
                f.name.clone(),
                ids.len().to_string(),
                word("trajectory"),
                word("calibration"),
                word("color"),
            ]
        })
        .collect();
    pdf.table(&Table {
        caption: "",
        head: vec!["", "Flight", "Strips", "Trajectory", "Calibration", "Color"],
        rows,
        widths: vec![0.6, 2.8, 0.7, 1.0, 1.0, 1.2],
    });
    pdf.table(&wide(vec![
        ("number of flights", flights.len().to_string()),
        (
            "number of strips",
            ids.iter().map(BTreeSet::len).sum::<usize>().to_string(),
        ),
    ]));

    pdf.section(
        "Strip adjustment results",
        "Height differences dz between strips, before and after the adjustment.",
        false,
        150.0,
    );
    method(&mut pdf, adj, flights.iter().map(|f| f.lines).sum());

    let groups: Vec<&str> = GROUPS.into_iter().chain(["Pairs"]).collect();
    let stats_row = |label: String, b: &PairStats, a: &PairStats| {
        strip_row(label, pair_figures(b), pair_figures(a), [b.pairs, a.pairs])
    };
    pdf.subtitle("Misadjustment", 80.0, false);
    pdf.grouped_table(
        &[""],
        &groups,
        &[
            stats_row("All".to_string(), &before.all, &after.all),
            stats_row("Within flights".to_string(), &before.within, &after.within),
            stats_row(
                "Between flights".to_string(),
                &before.between,
                &after.between,
            ),
        ],
    );
    pdf.subtitle("Flight-to-flight measurements", 105.0, false);
    pdf.paragraph("Distance unit: m. Mean and std. dev. are of |dz|, RMSE is of dz.");
    let rows: Vec<Vec<String>> = before
        .per_pair
        .iter()
        .zip(&after.per_pair)
        .map(|(b, a)| {
            let label = format!("F{} - F{}", b.a + 1, b.b + 1);
            stats_row(label, &b.stats, &a.stats)
        })
        .collect();
    pdf.grouped_table(&["Flights"], &groups, &rows);

    pdf.subtitle("Strip-to-strip measurements", 127.0, false);
    pdf.paragraph("Pairs of a strip with the strips of its own and of the other flights.");
    let strips_of = before.per_line.iter().zip(&after.per_line).zip(&ids);
    for (k, (f, ((b, a), ids))) in flights.iter().zip(strips_of).enumerate() {
        pdf.subtitle(&one_line(&format!("F{} {}", k + 1, f.name)), 83.0, false);
        let rows: Vec<Vec<String>> = ids
            .iter()
            .map(|&id| {
                let [b, a] = [b, a].map(|v| v.iter().find(|l| l.line == id));
                strip_row(
                    format!("Strip {id}"),
                    strip_figures(b),
                    strip_figures(a),
                    [b, a].map(|l| l.map_or(0, |l| l.pairs)),
                )
            })
            .collect();
        pdf.grouped_table(&["Strip"], &groups, &rows);
    }

    let mut per_strip = Vec::new();
    for (k, (f, ids)) in flights.iter().zip(&ids).enumerate() {
        let res = gcp_residuals(f.gcp_dz[1].clone());
        per_strip.extend(
            ids.iter()
                .map(|&id| (format!("F{} strip {id}", k + 1), strip_dz(&res, id))),
        );
    }
    gcp_section(
        &mut pdf,
        gcp,
        adj.gcp_used,
        per_strip,
        [NO_GCP_JOINT, NO_USABLE_GCP_JOINT],
    );
    terms(
        &mut pdf,
        &[
            (
                "Between flights",
                "Pairs of strips of two different flights.",
            ),
            ("Within flights", "Pairs of strips of the same flight."),
        ],
    );
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustation_geo::{AdjustMethod, LineCorrection};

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
            method: AdjustMethod::Robust,
            delta_rad: [0.777, 0.777, 0.777],
            offset_m: 0.666,
            other_m: 0.0,
            gcp_used,
            lines: vec![LineCorrection {
                line: 1,
                a_m: 0.999,
                b_m: 0.999,
                nodes: vec![0.555, 0.555],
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
            &[],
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
            &[],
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
        let pdf = write_report("f", &[], &[2, 5], &none, &none, gcps, &adjustment(0), &[]);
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
            &[],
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

    fn flight(k: usize, strips: u16, gcps: bool) -> JointFlight {
        // strips of one flight share the cells with each other and with the next flight
        let cells = |error: f64| -> Vec<CellHeight> {
            (0..strips)
                .flat_map(|line| {
                    (0..20).map(move |i| CellHeight {
                        ix: i + 10 * k as i64,
                        iy: 0,
                        line: line + 1,
                        mean_m: 50.0 + error * (f64::from(line) + 3.0 * k as f64),
                    })
                })
                .collect()
        };
        let dz = |v: f64| {
            if gcps {
                vec![(0..12).map(|i| (1 + i % 2, v)).collect(), Vec::new()]
            } else {
                Vec::new()
            }
        };
        JointFlight {
            name: format!(
                "YS-20260101-{k:06}_a_very_long_flight_name_{}",
                "x".repeat(60)
            ),
            run: ["trajectory", "calibration", "color"]
                .iter()
                .zip(["sbet", "flight", "orthomosaic"])
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            strips: (1..=strips).collect(),
            cells: [cells(0.02), cells(0.004)],
            gcp_dz: [dz(-0.081), dz(-0.013)],
            lines: usize::from(strips),
        }
    }

    fn joint(flights: usize, strips: u16, gcps: bool) -> Vec<u8> {
        let flights: Vec<JointFlight> = (0..flights).map(|k| flight(k, strips, gcps)).collect();
        write_joint_report("project", &flights, &adjustment(usize::from(gcps)))
    }

    fn pages(pdf: &[u8]) -> usize {
        String::from_utf8_lossy(pdf)
            .matches("/Type /Page /Parent")
            .count()
    }

    #[test]
    fn the_combined_report_has_flights_pairs_and_no_corrections() {
        let pdf = joint(3, 3, true);
        assert!(pdf == joint(3, 3, true));
        let titles = titles(&pdf);
        for want in [
            "Misadjustment",
            "Flight-to-flight measurements",
            "Strip-to-strip measurements",
            "Ground control points",
            "Terms",
        ] {
            assert!(titles.iter().any(|t| t == want), "{want}: {titles:?}");
        }
        let text = text(&pdf);
        for want in [
            "Strip adjustment report|project",
            "Between flights|",
            "Within flights|",
            "number of flights|3",
            "number of strips|9",
            "F1 - F2|",
            // no shared cells
            "F1 - F3|-|-|-|-|-|-|0|0",
            "F3 strip 1|1|",
            "F1 YS-20260101-000000_a_very_long_flight_name_xxx",
            "Lines adjusted|9",
            "Adjustment method|Robust|",
            "0.081 m -> 0.013 m",
            "are not printed in this report",
        ] {
            assert!(text.contains(want), "missing {want} in {text}");
        }
        // signed dz per strip appears only after the adjustment
        assert!(!text.contains("F1 strip 1|1|-0.0"));
        let mut adj = adjustment(1);
        adj.method = AdjustMethod::Precise;
        let precise = write_joint_report("project", &[flight(0, 3, true)], &adj);
        assert!(self::text(&precise).contains("Adjustment method|Precise|"));
        let single = write_report(
            "p",
            &[],
            &[1],
            &strip_report(1, 1, 0.1),
            &strip_report(1, 1, 0.1),
            None,
            &adj,
            &[],
        );
        assert!(self::text(&single).contains("Adjustment method|Precise|"));
        assert_no_secrets(&self::text(&single));
        assert_no_secrets(&text);
        let without = self::text(&joint(2, 3, false));
        assert!(without.contains(NO_GCP_JOINT) && without.contains("not used"));
    }

    #[test]
    fn many_strips_and_flights_break_over_pages() {
        for (flights, strips) in [(3, 20), (8, 14)] {
            let pdf = joint(flights, strips, true);
            let text = text(&pdf);
            assert!(pages(&pdf) >= 4, "{}", pages(&pdf));
            assert!(text.contains(&format!("F{flights} strip {strips}|")));
            assert!(!text.contains("NaN"));
            // nothing is drawn below the foot or outside the page
            for line in String::from_utf8_lossy(&pdf).lines() {
                if let Some((head, _)) = line.split_once(" Td (") {
                    let xy: Vec<f64> = head
                        .rsplit(' ')
                        .take(2)
                        .filter_map(|v| v.parse().ok())
                        .collect();
                    assert!(
                        xy[0] > 0.0 && xy[1] >= 0.0 && xy[1] < crate::pdf::PAGE_W,
                        "{line}"
                    );
                }
            }
        }
    }
}
