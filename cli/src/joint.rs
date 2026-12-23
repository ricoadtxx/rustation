//! `rustation adjust` and `adjust-report`: the strip adjustment of several flights from the
//! `<stem>.ties` files of a work folder. Flight names, counts and dz statistics only on stdout.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use rustation_geo::{Adjustment, FlightTies, connected_flights, solve_flights_as};

use crate::info::{fail, read_text, usage};
use crate::process::parse_method;
use crate::report::{JointFlight, write_joint_report};
use crate::ties_file::{self, TiesFile};
use crate::{CliError, adjust_file};

/// The flights of the work folder (`<stem>.ties`, not the `.after.ties`), sorted by name.
fn stems(dir: &Path) -> Result<Vec<String>, CliError> {
    let list_error = |e: std::io::Error| fail(format!("cannot list the work folder: {e}"));
    let mut stems = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(list_error)? {
        let name = entry.map_err(list_error)?.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| fail("a file name in the work folder is not valid Unicode"))?;
        if let Some(stem) = name.strip_suffix(".ties")
            && !stem.ends_with(".after")
        {
            stems.push(stem.to_string());
        }
    }
    stems.sort();
    Ok(stems)
}

/// The three files of a flight: before, after and corrections.
fn files(dir: &Path, stem: &str) -> [PathBuf; 3] {
    [".ties", ".after.ties", "_adjust.txt"].map(|s| dir.join(format!("{stem}{s}")))
}

fn print(out: &str) -> Result<(), CliError> {
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}

pub fn run(args: &[String]) -> Result<(), CliError> {
    let (dir, method) = match args {
        [dir] if !dir.starts_with('-') => (dir, None),
        [dir, flag, m] | [flag, m, dir] if flag == "--method" && !dir.starts_with('-') => {
            (dir, Some(parse_method(m)?))
        }
        _ => {
            return Err(usage(
                "adjust takes one work folder and at most one --method <robust|precise>",
            ));
        }
    };
    let (dir, method) = (Path::new(dir), method.unwrap_or_default());
    let stems = stems(dir)?;
    if stems.is_empty() {
        return Err(fail("no *.ties file in the work folder"));
    }
    // Corrections and after files of an earlier run would pass for those of this one.
    for stem in &stems {
        let [_, after, adjust] = files(dir, stem);
        for old in [after, adjust] {
            match std::fs::remove_file(old) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(fail(format!("cannot replace an old adjust file: {e}")));
                }
                _ => {}
            }
        }
    }
    let flights: Vec<TiesFile> = stems
        .iter()
        .map(|s| ties_file::read(&files(dir, s)[0]))
        .collect::<Result<_, _>>()?;
    if flights.windows(2).any(|w| w[0].gcp != w[1].gcp) {
        return Err(fail(
            "the ties files were collected with different GCP lists",
        ));
    }
    // flights with equal calibration share one boresight correction
    let boresight: Vec<usize> = flights
        .iter()
        .map(|f| {
            let same = |o: &TiesFile| o.calibration == f.calibration;
            flights.iter().position(same).unwrap_or(0)
        })
        .collect();
    let inputs: Vec<String> = flights.iter().map(|f| f.inputs.clone()).collect();
    let mut zones: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (k, f) in flights.iter().enumerate() {
        zones.entry(f.epsg).or_default().push(k);
    }
    let ties = |members: &[usize]| -> Vec<FlightTies> {
        members
            .iter()
            .map(|&k| FlightTies {
                ties: flights[k].ties.clone(),
                boresight: boresight[k],
            })
            .collect()
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for members in zones.values() {
        for group in connected_flights(&ties(members)) {
            groups.push(group.into_iter().map(|i| members[i]).collect());
        }
    }
    groups.sort();

    let mut out = format!("flights: {}\ngroups: {}\n", stems.len(), groups.len());
    let mut adjusted = 0;
    for (k, members) in (1..).zip(&groups) {
        let names: Vec<&str> = members.iter().map(|&i| stems[i].as_str()).collect();
        out.push_str(&format!("group {k}: {}\n", names.join(", ")));
        let adjustments = match solve_flights_as(ties(members), method) {
            Ok(a) => a,
            Err(e) => {
                for name in names {
                    out.push_str(&format!("flight {name}: not adjusted: {e}\n"));
                }
                continue;
            }
        };
        if let Some(a) = adjustments.first() {
            out.push_str(&format!(
                "adjust_method: {}\nadjust_iterations: {}\nadjust_lines: {}\nadjust_observations: {}\nadjust_robust_sigma_m: {:.3}\nadjust_gcp_used: {}\n",
                a.method.key(),
                a.iterations,
                adjustments.iter().map(|a| a.lines.len()).sum::<usize>(),
                a.observations,
                a.robust_sigma_m,
                a.gcp_used
            ));
        }
        for (&i, adj) in members.iter().zip(&adjustments) {
            let joint = adjust_file::Joint {
                group: k,
                observations: adj.observations,
                robust_sigma_m: adj.robust_sigma_m,
                iterations: adj.iterations,
                gcp_used: adj.gcp_used,
                ties: flights[i].digest,
                with: members
                    .iter()
                    .filter(|&&o| o != i)
                    .map(|&o| stems[o].clone())
                    .collect(),
            };
            let text = adjust_file::format(adj, &inputs[i]) + &adjust_file::format_joint(&joint);
            std::fs::write(&files(dir, &stems[i])[2], text)
                .map_err(|e| fail(format!("cannot write an adjust file: {e}")))?;
            adjusted += 1;
        }
    }
    print(&out)?;
    if adjusted == 0 {
        return Err(fail("no flight was adjusted"));
    }
    Ok(())
}

/// The three files of one flight, checked against each other.
fn load(dir: &Path, stem: &str) -> Result<(JointFlight, Adjustment, adjust_file::Joint), CliError> {
    let [before, after, adjust] = files(dir, stem);
    let (before, after) = (ties_file::read(&before)?, ties_file::read(&after)?);
    if !before.same_run(&after) {
        return Err(fail(format!(
            "the before and after files of {stem} are of different runs"
        )));
    }
    let (adj, joint) = adjust_file::parse(&read_text(&adjust, "adjust")?, &before.inputs)
        .map_err(|e| fail(format!("adjust file of {stem}: {e}")))?;
    let joint = joint.ok_or_else(|| fail(format!("adjust file of {stem}: not of `adjust`")))?;
    if joint.ties != before.digest {
        return Err(fail(format!(
            "adjust file of {stem}: solved from another ties file"
        )));
    }
    let flight = JointFlight {
        name: stem.to_string(),
        run: before.run,
        strips: before.strips,
        cells: [before.cells, after.cells],
        gcp_dz: [before.gcp_dz, after.gcp_dz],
        lines: adj.lines.len(),
    };
    Ok((flight, adj, joint))
}

/// A file name without a folder.
fn plain_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(|c: char| matches!(c, '/' | '\\' | ':') || c.is_control())
}

/// Removes `<name>_strip_report.pdf` and the numbered ones: they would pass for those of this run.
fn remove_reports(dir: &Path, name: &str) -> Result<(), CliError> {
    let error = |e: std::io::Error| fail(format!("cannot replace an old report: {e}"));
    for entry in std::fs::read_dir(dir).map_err(error)? {
        let entry = entry.map_err(error)?;
        let file = entry.file_name();
        let number = file.to_str().and_then(|f| {
            f.strip_prefix(name)?
                .strip_prefix("_strip_report")?
                .strip_suffix(".pdf")
        });
        let ours = |n: &str| {
            n.is_empty()
                || n.strip_prefix('_')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        };
        if number.is_some_and(ours) {
            std::fs::remove_file(entry.path()).map_err(error)?;
        }
    }
    Ok(())
}

pub fn run_report(args: &[String]) -> Result<(), CliError> {
    let (dir, name) = match args {
        [dir, flag, name] | [flag, name, dir] if flag == "--name" && !dir.starts_with('-') => {
            (Path::new(dir), name)
        }
        _ => {
            return Err(usage(
                "adjust-report needs a work folder and --name <project>",
            ));
        }
    };
    if !plain_name(name) {
        return Err(usage("--name must be a plain file name"));
    }
    remove_reports(dir, name)?;
    // The groups of two or more flights, by their number in the adjust files.
    let mut groups: BTreeSet<(usize, Vec<String>)> = BTreeSet::new();
    for stem in stems(dir)? {
        let [before, _, adjust] = files(dir, &stem);
        if !adjust.is_file() {
            continue;
        }
        let (_, joint) = adjust_file::parse(
            &read_text(&adjust, "adjust")?,
            &ties_file::read(&before)?.inputs,
        )
        .map_err(|e| fail(format!("adjust file of {stem}: {e}")))?;
        if let Some(j) = joint.filter(|j| !j.with.is_empty()) {
            let mut members = j.with;
            members.push(stem);
            members.sort();
            groups.insert((j.group, members));
        }
    }
    let mut out = String::new();
    let mut complete = Vec::new();
    for (k, members) in &groups {
        let missing = members
            .iter()
            .find(|m| files(dir, m).iter().any(|f| !f.is_file()));
        match missing {
            Some(m) => out.push_str(&format!("group {k}: no report: files of {m} are missing\n")),
            None => complete.push((*k, members)),
        }
    }
    let several = complete.len() > 1;
    for (k, members) in complete {
        let mut flights = Vec::with_capacity(members.len());
        let mut solved = None;
        for stem in members {
            let (flight, mut adj, joint) = load(dir, stem)?;
            let mut all = joint.with;
            all.push(stem.clone());
            all.sort();
            if joint.group != k || &all != members {
                return Err(fail(format!(
                    "adjust file of {stem}: of another group than the others"
                )));
            }
            adj.iterations = joint.iterations;
            adj.observations = joint.observations;
            adj.robust_sigma_m = joint.robust_sigma_m;
            adj.gcp_used = joint.gcp_used;
            flights.push(flight);
            solved = Some(adj);
        }
        let Some(adj) = solved else { continue };
        let file = if several {
            format!("{name}_strip_report_{k}.pdf")
        } else {
            format!("{name}_strip_report.pdf")
        };
        std::fs::write(dir.join(&file), write_joint_report(name, &flights, &adj))
            .map_err(|e| fail(format!("cannot write the report: {e}")))?;
        out.push_str(&format!("report: {file}\n"));
    }
    if groups.is_empty() {
        out.push_str("report: none\n");
    }
    print(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_name_is_a_plain_file_name() {
        assert!(plain_name("Site A.1"));
        for bad in ["", ".", "..", "a/b", "a\\b", "C:x", "a\nb"] {
            assert!(!plain_name(bad), "{bad:?}");
        }
    }
}
