//! `<stem>_adjust.txt`: the strip adjustment corrections, written by `process --adjust` and read
//! back by `--apply-adjust`. Calibration values: kept on disk only, never printed, and parse errors
//! carry line numbers only.

use rustation_geo::{Adjustment, LineCorrection};

/// `inputs` names the trajectory, calibration and overrides the corrections were solved with.
pub fn format(adj: &Adjustment, inputs: &str) -> String {
    let mut t = String::from(
        "# RUSTATION strip adjustment. Contains calibration values: do not share.\n# boresight correction in degrees (roll pitch yaw, body frame); per line a (m, offset) and b (m, drift over the line).\n",
    );
    let [r, p, y] = adj.delta_rad.map(f64::to_degrees);
    t.push_str(&format!("inputs {inputs}\nlines {}\n", adj.lines.len()));
    t.push_str(&format!(
        "delta_deg {r:.6} {p:.6} {y:.6}\noffset_m {:.4}\n",
        adj.offset_m
    ));
    // only of a joint solve of several flights
    if adj.other_m != 0.0 {
        t.push_str(&format!("other_m {:.4}\n", adj.other_m));
    }
    for l in &adj.lines {
        t.push_str(&format!(
            "line {} a_m {:.4} b_m {:.4}\n",
            l.line, l.a_m, l.b_m
        ));
    }
    t
}

/// Parse the text written by `format`. Only the corrections are restored; the solver statistics
/// of the returned value are zero. `inputs` must equal the text given to `format`, and the line
/// count must match (a cut file would leave steps between strips).
pub fn parse(text: &str, inputs: &str) -> Result<Adjustment, String> {
    let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
    let (mut delta, mut offset, mut lines) = (None, None, Vec::<LineCorrection>::new());
    let mut other = None;
    let (mut solved_with, mut count) = (None, None);
    for (i, l) in text.lines().enumerate() {
        let bad = || format!("line {}: malformed or repeated entry", i + 1);
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            [] => {}
            [first, ..] if first.starts_with('#') => {}
            ["delta_deg", r, p, y] if delta.is_none() => {
                let deg = |s| num(s).map(f64::to_radians).ok_or_else(bad);
                delta = Some([deg(r)?, deg(p)?, deg(y)?]);
            }
            ["inputs", rest @ ..] if solved_with.is_none() => solved_with = Some(rest.join(" ")),
            ["lines", n] if count.is_none() => count = Some(n.parse::<usize>().map_err(|_| bad())?),
            ["offset_m", x] if offset.is_none() => offset = Some(num(x).ok_or_else(bad)?),
            ["other_m", x] if other.is_none() => other = Some(num(x).ok_or_else(bad)?),
            ["line", id, "a_m", a, "b_m", b] => {
                let id = id.parse::<u16>().ok().filter(|&v| v > 0).ok_or_else(bad)?;
                // `Adjustment::height_m` searches by id: keep the list sorted and unique.
                let at = lines
                    .binary_search_by_key(&id, |c| c.line)
                    .err()
                    .ok_or_else(bad)?;
                lines.insert(
                    at,
                    LineCorrection {
                        line: id,
                        a_m: num(a).ok_or_else(bad)?,
                        b_m: num(b).ok_or_else(bad)?,
                    },
                );
            }
            _ => return Err(bad()),
        }
    }
    if solved_with.ok_or("no inputs entry")? != inputs {
        return Err(
            "solved with another trajectory, calibration, overrides or survey line choice".into(),
        );
    }
    if count.ok_or("no lines entry")? != lines.len() {
        return Err("line entries are missing".into());
    }
    Ok(Adjustment {
        delta_rad: delta.ok_or("no delta_deg entry")?,
        offset_m: offset.ok_or("no offset_m entry")?,
        other_m: other.unwrap_or(0.0),
        gcp_used: 0,
        lines,
        observations: 0,
        robust_sigma_m: 0.0,
        iterations: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_within_printed_precision() {
        let line = |line, a_m, b_m| LineCorrection { line, a_m, b_m };
        let adj = Adjustment {
            delta_rad: [0.0123, -0.0045, 0.0006],
            offset_m: -0.21234,
            other_m: 0.31416,
            gcp_used: 3,
            lines: vec![line(1, 0.05678, -0.01234), line(7, -0.1, 0.00009)],
            observations: 10,
            robust_sigma_m: 0.03,
            iterations: 5,
        };
        let back = parse(&format(&adj, "sbet user none"), "sbet user none").expect("parse");
        for (a, b) in adj.delta_rad.iter().zip(back.delta_rad) {
            assert!((a - b).to_degrees().abs() <= 1e-6);
        }
        assert!((adj.offset_m - back.offset_m).abs() <= 1e-4);
        assert!((adj.other_m - back.other_m).abs() <= 1e-4);
        assert_eq!(adj.lines.len(), back.lines.len());
        for (a, b) in adj.lines.iter().zip(&back.lines) {
            assert_eq!(a.line, b.line);
            assert!((a.a_m - b.a_m).abs() <= 1e-4 && (a.b_m - b.b_m).abs() <= 1e-4);
        }
    }

    #[test]
    fn bad_input_names_the_line_and_never_the_value() {
        let head = "inputs x\nlines 0\ndelta_deg 0 0 0\noffset_m 0\n";
        let parse = |t: &str| super::parse(t, "x");
        for bad in [
            "delta_deg 0 0 0",
            "offset_m 9.875",
            "other_m x9.875",
            "line 0 a_m 9.875 b_m 0",
            "line 1 a_m NaN b_m 0",
            "line 1 a_m 9.875",
            "line 70000 a_m 9.875 b_m 0",
            "bogus 9.875",
        ] {
            let e = parse(&format!("{head}{bad}\n")).expect_err(bad);
            assert!(e.starts_with("line 5:") && !e.contains("9.875"), "{e}");
        }
        let twice = format!("{head}line 1 a_m 0 b_m 0\nline 1 a_m 0 b_m 0\n");
        assert!(parse(&twice).expect_err("twice").starts_with("line 6:"));
        assert!(parse(head).is_ok());
        for drop in [
            "inputs x\n",
            "lines 0\n",
            "delta_deg 0 0 0\n",
            "offset_m 0\n",
        ] {
            assert!(parse(&head.replace(drop, "")).is_err(), "{drop}");
        }
        assert!(parse(&head.replace("0 0 0", "0 0")).is_err());
        assert!(parse(&head.replace("inputs x", "inputs y")).is_err());
        assert!(parse(&head.replace("lines 0", "lines 1")).is_err());
    }
}
