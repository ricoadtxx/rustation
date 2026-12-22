//! `<stem>_sbet_report.html` of `sbet`: inputs, PPK quality, filter statistics and an inline SVG plot of
//! the estimated standard deviations. Counts and statistics only: no positions, base coordinate,
//! lever arm, names, calibration values or clock time (the text is deterministic).

use crate::report::{end_page, escape, page, table};

/// Widest and highest the plot gets, in SVG units, and its margins.
const W: f64 = 800.0;
const H: f64 = 320.0;
const LEFT: f64 = 70.0;
const RIGHT: f64 = 20.0;
const TOP: f64 = 20.0;
const BOTTOM: f64 = 50.0;
/// Most points per plotted line.
const PLOT_POINTS: usize = 1000;

/// Everything the page shows. Fix percentages are 0..100.
pub struct SbetReport<'a> {
    /// The `key: value` lines of the PPK chain (`ppk::Solved::inputs`).
    pub inputs: &'a str,
    /// PPK epochs of the flight and fix, float, single percent.
    pub ppk_epochs: usize,
    pub ppk_pct: [f64; 3],
    pub lines: &'a [crate::ppk::LineStats],
    /// Used, rejected, forced.
    pub updates: [usize; 3],
    pub mean_nis: f64,
    /// RMS of horizontal (m), vertical (m), roll/pitch (deg), heading (deg).
    pub separation: [f64; 4],
    /// Mean horizontal (m), vertical (m), roll, pitch, heading (deg).
    pub sigma: [f64; 5],
    /// Seconds since the start of the trajectory, horizontal and vertical sigma in metres.
    pub series: &'a [[f64; 3]],
}

fn num(v: f64, decimals: usize) -> String {
    if v.is_finite() {
        format!("{v:.decimals$}")
    } else {
        "-".to_string()
    }
}

fn note(s: &mut String, text: &str) {
    s.push_str(&format!("<p>{text}</p>\n"));
}

/// The largest value of each of at most `PLOT_POINTS` consecutive groups, so short peaks (GNSS
/// gaps) stay visible; non-finite samples are left out.
fn thin(series: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let finite: Vec<[f64; 3]> = series
        .iter()
        .copied()
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .collect();
    finite
        .chunks(finite.len().div_ceil(PLOT_POINTS).max(1))
        .map(|c| {
            c.iter()
                .skip(1)
                .fold(c[0], |m, p| [m[0], m[1].max(p[1]), m[2].max(p[2])])
        })
        .collect()
}

fn plot(series: &[[f64; 3]]) -> String {
    let p = thin(series);
    let (Some(first), Some(last)) = (p.first(), p.last()) else {
        return "<p>No data to plot.</p>\n".to_string();
    };
    let (x0, x1) = (first[0], last[0]);
    let span = if x1 > x0 { x1 - x0 } else { 1.0 };
    let top = p.iter().fold(0.0_f64, |m, v| m.max(v[1]).max(v[2]));
    let top = if top > 0.0 { top } else { 1.0 };
    let (pw, ph) = (W - LEFT - RIGHT, H - TOP - BOTTOM);
    let line = |i: usize, style: &str| {
        let pts: Vec<String> = p
            .iter()
            .map(|v| {
                format!(
                    "{:.1},{:.1}",
                    LEFT + (v[0] - x0) / span * pw,
                    TOP + ph - v[i] / top * ph
                )
            })
            .collect();
        format!(
            "<polyline fill=\"none\" {style} points=\"{}\"/>\n",
            pts.join(" ")
        )
    };
    let text = |x: f64, y: f64, anchor: &str, t: String| {
        format!("<text x=\"{x:.0}\" y=\"{y:.0}\" text-anchor=\"{anchor}\">{t}</text>\n")
    };
    let mut s = format!(
        "<svg viewBox=\"0 0 {W} {H}\" width=\"100%\" font-size=\"13\" role=\"img\" aria-label=\"Estimated horizontal and vertical standard deviation over time\">\n<path d=\"M{LEFT} {TOP}V{y}H{x}\" fill=\"none\" stroke=\"#000\"/>\n",
        y = TOP + ph,
        x = LEFT + pw
    );
    s.push_str(&line(1, "stroke=\"#0057b8\""));
    s.push_str(&line(2, "stroke=\"#c24e00\" stroke-dasharray=\"6 3\""));
    for k in [0.0, 0.5, 1.0] {
        let y = TOP + ph - k * ph;
        s.push_str(&text(LEFT - 6.0, y + 4.0, "end", format!("{:.3}", k * top)));
        let x = LEFT + k * pw;
        s.push_str(&text(
            x,
            TOP + ph + 18.0,
            "middle",
            format!("{:.0}", x0 + k * span),
        ));
    }
    s.push_str(&text(
        LEFT + pw / 2.0,
        H - 8.0,
        "middle",
        "time since start (s)".into(),
    ));
    s.push_str(&format!(
        "<text transform=\"translate(14 {:.0}) rotate(-90)\" text-anchor=\"middle\">sigma (m)</text>\n",
        TOP + ph / 2.0
    ));
    s.push_str("</svg>\n");
    s
}

pub fn write_report(r: &SbetReport<'_>) -> String {
    let mut s = page("RUSTATION trajectory report");
    let mut rows = vec![vec![
        "trajectory source".to_string(),
        "PPK (RTKLIB-EX) with INS forward filter and smoother".to_string(),
    ]];
    let shown = [
        ("base_height_type", "base height type"),
        ("geoid_n_source", "geoid undulation source"),
        ("base_antenna_h_m", "base antenna height (m)"),
        ("base_antenna_source", "antenna height source"),
        ("snr_mask_l1_dbhz", "L1 SNR mask (dB-Hz)"),
    ];
    for (key, label) in shown {
        let value = r
            .inputs
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(": "));
        rows.push(vec![label.to_string(), escape(value.unwrap_or("-"))]);
    }
    table(&mut s, "Inputs", &["", "value"], &rows);
    note(&mut s, "The settings this run used.");

    let [fix, float, single] = r.ppk_pct.map(|v| num(v, 2));
    let row = |k: &str, v: String| vec![k.to_string(), v];
    table(
        &mut s,
        "PPK",
        &["", "value"],
        &[
            row("epochs", r.ppk_epochs.to_string()),
            row("fix (%)", fix),
            row("float (%)", float),
            row("single (%)", single),
        ],
    );
    note(
        &mut s,
        "Share of GNSS epochs per solution type (fix is the best); this is the solver's own classification, not measured accuracy.",
    );
    let rows: Vec<Vec<String>> = r
        .lines
        .iter()
        .enumerate()
        .map(|(k, l)| {
            vec![
                (k + 1).to_string(),
                num(l.start_s, 1),
                num(l.duration_s, 1),
                l.epochs.to_string(),
                num(l.fix_pct, 2),
            ]
        })
        .collect();
    table(
        &mut s,
        "Survey lines",
        &["line", "start (s)", "duration (s)", "epochs", "fix (%)"],
        &rows,
    );
    note(
        &mut s,
        "The same solution types counted inside each survey line; it is not measured accuracy.",
    );

    let [used, rejected, forced] = r.updates.map(|v| v.to_string());
    table(
        &mut s,
        "Filter",
        &["", "value"],
        &[
            row("updates used", used),
            row("updates rejected", rejected),
            row("updates forced", forced),
            row("mean NIS", num(r.mean_nis, 2)),
        ],
    );
    note(
        &mut s,
        "How many GNSS positions the filter used, refused or had to accept, and how large their surprise was compared with what it expected (NIS); this is the filter's own estimate, not measured accuracy.",
    );
    let [h, v, rp, heading] = r.separation;
    table(
        &mut s,
        "Forward/backward separation",
        &["", "RMS"],
        &[
            row("horizontal (m)", num(h, 4)),
            row("vertical (m)", num(v, 4)),
            row("roll/pitch (deg)", num(rp, 4)),
            row("heading (deg)", num(heading, 4)),
        ],
    );
    note(
        &mut s,
        "Difference between the forward-only and the smoothed trajectory; small values mean both agree, which is the filter's own estimate and not measured accuracy.",
    );
    let labels = [
        "horizontal (m)",
        "vertical (m)",
        "roll (deg)",
        "pitch (deg)",
        "heading (deg)",
    ];
    let rows: Vec<Vec<String>> = labels
        .iter()
        .zip(r.sigma)
        .map(|(k, v)| row(k, num(v, 4)))
        .collect();
    table(
        &mut s,
        "Estimated standard deviations",
        &["", "mean"],
        &rows,
    );
    note(
        &mut s,
        "Average uncertainty the smoother assigns to its own result; it is the filter's own estimate, not measured accuracy.",
    );
    s.push_str("<h2>Estimated standard deviation over time</h2>\n");
    s.push_str(&plot(r.series));
    note(
        &mut s,
        "Solid blue: horizontal. Dashed orange: vertical. Long flights show the largest value of each interval. This is the filter's own estimate, not measured accuracy.",
    );
    end_page(&mut s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_escapes_text_shows_dashes_and_thins_the_plot() {
        let series: Vec<[f64; 3]> = (0..5000)
            .map(|i| [f64::from(i), if i == 4321 { 9.0 } else { 0.01 }, f64::NAN])
            .chain([[5000.0, 0.02, 0.03]])
            .collect();
        let thinned = thin(&series);
        assert!(thinned.len() <= PLOT_POINTS);
        let series: Vec<[f64; 3]> = (0..5000)
            .map(|i| [f64::from(i), if i == 4321 { 9.0 } else { 0.01 }, 0.02])
            .collect();
        assert_eq!(thin(&series).len(), 1000);
        assert!(thin(&series).iter().any(|p| p[1] == 9.0));
        let html = write_report(&SbetReport {
            inputs: "base_height_type: a<b&c\ngeoid_n_m: 77.777\nsnr_mask_l1_dbhz: 35.0\n",
            ppk_epochs: 0,
            ppk_pct: [f64::NAN; 3],
            lines: &[crate::ppk::LineStats {
                start_s: 12.0,
                duration_s: 30.5,
                epochs: 7,
                fix_pct: 50.0,
                fixed: 3,
            }],
            updates: [1, 2, 3],
            mean_nis: f64::NAN,
            separation: [f64::INFINITY; 4],
            sigma: [f64::NAN; 5],
            series: &series,
        });
        for want in [
            "<td>base height type</td><td>a&lt;b&amp;c</td>",
            "<td>geoid undulation source</td><td>-</td>",
            "<td>1</td><td>12.0</td><td>30.5</td><td>7</td><td>50.00</td>",
            "<td>mean NIS</td><td>-</td>",
            "<polyline",
            "time since start (s)",
        ] {
            assert!(html.contains(want), "missing {want}");
        }
        assert!(!html.contains("NaN") && !html.contains(">inf<") && !html.contains("77.777"));
        assert!(!html.contains("http") && !html.contains("<script"));
        assert!(plot(&[]).contains("No data"));
    }
}
