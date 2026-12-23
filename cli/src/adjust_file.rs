//! `<stem>_adjust.txt`: the strip adjustment corrections, written by `process --adjust` and read
//! back by `--apply-adjust`. Calibration values: kept on disk only, never printed, and parse errors
//! carry line numbers only.

use rustation_geo::tolerance::STRIP_PRECISE_MAX_INTERVALS;
use rustation_geo::{AdjustMethod, Adjustment, LineCorrection};

/// `inputs` names the trajectory, calibration and overrides the corrections were solved with.
pub fn format(adj: &Adjustment, inputs: &str) -> String {
    let mut t = String::from(
        "# RUSTATION strip adjustment. Contains calibration values: do not share.\n# boresight correction in degrees (roll pitch yaw, body frame); per line a (m, offset) and b (m, drift over the line).\n",
    );
    let [r, p, y] = adj.delta_rad.map(f64::to_degrees);
    t.push_str(&format!("inputs {inputs}\nlines {}\n", adj.lines.len()));
    // left out for robust, so that those files stay as they were
    if adj.method == AdjustMethod::Precise {
        t.push_str("method precise\n");
    }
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
        if !l.nodes.is_empty() {
            t.push_str(&format!("nodes {} {}", l.line, l.nodes.len()));
            for c in &l.nodes {
                t.push_str(&format!(" {c:.4}"));
            }
            t.push('\n');
        }
    }
    t
}

/// What a joint solve of several flights (`rustation adjust`) adds to the file of one flight.
#[derive(Debug, PartialEq)]
pub struct Joint {
    pub group: usize,
    /// Of the whole group, like `robust_sigma_m`, `iterations` and `gcp_used`.
    pub observations: usize,
    pub robust_sigma_m: f64,
    pub iterations: usize,
    pub gcp_used: usize,
    /// Digest of the ties file the corrections were solved from.
    pub ties: u64,
    /// Names of the other flights of the group.
    pub with: Vec<String>,
}

/// The entries of `j`, appended to the text of `format`.
pub fn format_joint(j: &Joint) -> String {
    let mut t = format!(
        "group {}\nsolve {} {} {:.4} {}\nties {:016x}\n",
        j.group, j.iterations, j.observations, j.robust_sigma_m, j.gcp_used, j.ties
    );
    for name in &j.with {
        t.push_str(&format!("with {name}\n"));
    }
    t
}

/// Parse the text written by `format`. Only the corrections are restored; the solver statistics
/// of the returned value are zero (those of a joint solve are in the second value). `inputs` must
/// equal the text given to `format`, and the line count must match (a cut file would leave steps
/// between strips).
pub fn parse(text: &str, inputs: &str) -> Result<(Adjustment, Option<Joint>), String> {
    let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
    let (mut delta, mut offset, mut lines) = (None, None, Vec::<LineCorrection>::new());
    let (mut other, mut method) = (None, None);
    let (mut solved_with, mut count) = (None, None);
    let (mut group, mut solve, mut ties, mut with) = (None, None, None, Vec::<String>::new());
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
            ["method", m] if method.is_none() => {
                method = Some(AdjustMethod::from_key(m).ok_or_else(bad)?);
            }
            ["nodes", id, n, values @ ..] => {
                let id: u16 = id.parse().map_err(|_| bad())?;
                let at = lines
                    .binary_search_by_key(&id, |c| c.line)
                    .map_err(|_| bad())?;
                let count = n.parse() == Ok(values.len())
                    && (2..=STRIP_PRECISE_MAX_INTERVALS + 1).contains(&values.len());
                if !count || !lines[at].nodes.is_empty() {
                    return Err(bad());
                }
                lines[at].nodes = values
                    .iter()
                    .map(|v| num(v).ok_or_else(bad))
                    .collect::<Result<_, _>>()?;
            }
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
                        nodes: Vec::new(),
                    },
                );
            }
            ["group", k] if group.is_none() => group = Some(k.parse().map_err(|_| bad())?),
            ["solve", i, n, sigma, g] if solve.is_none() => {
                let int = |s: &str| s.parse::<usize>().map_err(|_| bad());
                solve = Some((int(i)?, int(n)?, num(sigma).ok_or_else(bad)?, int(g)?));
            }
            ["ties", d] if ties.is_none() => {
                ties = Some(u64::from_str_radix(d, 16).map_err(|_| bad())?);
            }
            ["with", ..] => {
                // the rest of the line is the name, spaces and all
                let name = l.strip_prefix("with ").ok_or_else(bad)?;
                if name.trim().is_empty() || with.iter().any(|w| w == name) {
                    return Err(bad());
                }
                with.push(name.to_string());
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
    let method = method.unwrap_or_default();
    let precise = method == AdjustMethod::Precise;
    if lines.iter().any(|l| l.nodes.is_empty() == precise) {
        return Err("node entries are missing or not expected".into());
    }
    // a cut inside the last number would still read as a number
    if precise && !text.ends_with('\n') {
        return Err("the last line is cut".into());
    }
    let joint = match (group, solve, ties) {
        (None, None, None) if with.is_empty() => None,
        (Some(group), Some((iterations, observations, robust_sigma_m, gcp_used)), Some(ties)) => {
            Some(Joint {
                group,
                observations,
                robust_sigma_m,
                iterations,
                gcp_used,
                ties,
                with,
            })
        }
        _ => return Err("group, solve or ties entries are missing".into()),
    };
    let adj = Adjustment {
        method,
        delta_rad: delta.ok_or("no delta_deg entry")?,
        offset_m: offset.ok_or("no offset_m entry")?,
        other_m: other.unwrap_or(0.0),
        gcp_used: 0,
        lines,
        observations: 0,
        robust_sigma_m: 0.0,
        iterations: 0,
    };
    Ok((adj, joint))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_within_printed_precision() {
        let line = |line, a_m, b_m| LineCorrection {
            line,
            a_m,
            b_m,
            nodes: Vec::new(),
        };
        let adj = Adjustment {
            method: AdjustMethod::Robust,
            delta_rad: [0.0123, -0.0045, 0.0006],
            offset_m: -0.21234,
            other_m: 0.31416,
            gcp_used: 3,
            lines: vec![line(1, 0.05678, -0.01234), line(7, -0.1, 0.00009)],
            observations: 10,
            robust_sigma_m: 0.03,
            iterations: 5,
        };
        let (back, joint) =
            parse(&format(&adj, "sbet user none"), "sbet user none").expect("parse");
        assert_eq!(joint, None);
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
    fn precise_adds_the_method_and_nodes() {
        let head = "inputs x\nlines 1\ndelta_deg 0 0 0\noffset_m 0\n";
        let line = "line 2 a_m 0.1000 b_m 0.0000\n";
        let (robust, _) = parse(&format!("{head}{line}"), "x").expect("old file");
        assert_eq!(robust.method, AdjustMethod::Robust);
        assert!(!format(&robust, "x").contains("method"));
        let mut adj = robust;
        adj.method = AdjustMethod::Precise;
        adj.lines[0].nodes = vec![0.0125, -0.03, 0.5];
        let text = format(&adj, "x");
        assert!(
            text.contains("method precise\n") && text.contains("nodes 2 3 0.0125 -0.0300 0.5000\n")
        );
        assert!(parse(&text, "x").expect("parse").0 == adj);
        // cut anywhere after the entries every file has
        for n in text.find("line 2").unwrap()..text.len() {
            assert!(parse(&text[..n], "x").is_err(), "{n}");
        }
        for bad in [
            "nodes 2 3 9.875 0 0",
            "nodes 3 2 9.875 0",
            "method precise",
            "method other",
        ] {
            let e = parse(&format!("{text}{bad}\n"), "x").expect_err(bad);
            assert!(e.starts_with("line ") && !e.contains("9.875"), "{e}");
        }
        let many = format!("nodes 2 400{}", " 0".repeat(400));
        for nodes in [
            "nodes 2 1 9.875",
            "nodes 2 3 0 0",
            "nodes 2 2 0 NaN",
            many.as_str(),
        ] {
            let t = format!("{head}method precise\n{line}{nodes}\n");
            let e = parse(&t, "x").expect_err(nodes);
            assert!(e.starts_with("line 7:") && !e.contains("9.875"), "{e}");
        }
        // nodes without the method
        assert!(parse(&text.replace("method precise\n", ""), "x").is_err());
    }

    #[test]
    fn joint_entries_round_trip_and_are_strict() {
        let head = "inputs x\nlines 0\ndelta_deg 0 0 0\noffset_m 0\n";
        let joint = Joint {
            group: 2,
            observations: 1234,
            robust_sigma_m: 0.0312,
            iterations: 3,
            gcp_used: 4,
            ties: 0xab,
            with: vec!["flight b".into(), "c".into()],
        };
        let text = format!("{head}{}", format_joint(&joint));
        assert_eq!(parse(&text, "x").expect("parse").1, Some(joint));
        for bad in [
            "group 9875",
            "solve 1 2 0.1 9875",
            "ties 9875",
            "with flight b",
            "with ",
            "with",
        ] {
            let e = parse(&format!("{text}{bad}\n"), "x").expect_err(bad);
            assert!(e.starts_with("line 10:") && !e.contains("9875"), "{e}");
        }
        for bad in ["group x", "ties x", "solve 1 2 NaN 4", "solve 1 2 0.1"] {
            let e = parse(&format!("{head}{bad}\n"), "x").expect_err(bad);
            assert!(e.starts_with("line 5:"), "{e}");
        }
        for half in [
            "group 1\n",
            "ties 1\n",
            "group 1\nsolve 1 2 0.1 4\n",
            "solve 1 2 0.1 4\n",
            "with a\n",
        ] {
            assert!(parse(&format!("{head}{half}"), "x").is_err(), "{half}");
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
