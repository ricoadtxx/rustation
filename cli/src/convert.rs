//! `rustation convert` (LAS to LAZ and back) and `rustation merge` (several files into one). The work
//! is in `rustation_lasio`.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use rustation_lasio::{convert, merge};

use crate::CliError;
use crate::info::{fail, usage};

struct Args<'a> {
    inputs: Vec<&'a Path>,
    output: &'a Path,
    overwrite: bool,
    progress: bool,
}

fn parse<'a>(command: &str, args: &'a [String]) -> Result<Args<'a>, CliError> {
    let (mut inputs, mut output) = (Vec::new(), None);
    let (mut overwrite, mut progress) = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let taken = match a.as_str() {
            "-o" => {
                let v = it.next().ok_or_else(|| usage("-o needs a value"))?;
                output.replace(Path::new(v)).is_some()
            }
            "--overwrite" => std::mem::replace(&mut overwrite, true),
            "--progress" => std::mem::replace(&mut progress, true),
            _ if a.starts_with('-') => return Err(usage(format!("unknown option: {a}"))),
            _ => {
                inputs.push(Path::new(a));
                false
            }
        };
        if taken {
            return Err(usage(format!("{command} takes one -o and each flag once")));
        }
    }
    let output = output.ok_or_else(|| usage(format!("{command} needs -o <out.las|out.laz>")))?;
    if !output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz"))
    {
        return Err(usage("output extension must be .las or .laz"));
    }
    Ok(Args {
        inputs,
        output,
        overwrite,
        progress,
    })
}

/// Percent done; 100 is for success.
fn percent(done: u64, total: u64) -> u64 {
    (u128::from(done) * 100 / u128::from(total.max(1))).min(99) as u64
}

/// Prints `progress: <percent>` on stderr when `on`, each value once.
fn reporter(on: bool) -> impl FnMut(u64) {
    let mut last = None;
    // shortcut: same lines as the private `Progress` of `process`; merge the two when
    // `process.rs` is next edited.
    move |percent| {
        if on && last.is_none_or(|l| percent > l) {
            last = Some(percent);
            // A closed stderr must not stop the run.
            let _ = writeln!(std::io::stderr(), "progress: {percent}");
        }
    }
}

fn print(out: &str) -> Result<(), CliError> {
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}

pub fn run(args: &[String]) -> Result<(), CliError> {
    let a = parse("convert", args)?;
    let [input] = a.inputs[..] else {
        return Err(usage("convert needs exactly one input file"));
    };
    let start = Instant::now();
    let mut report = reporter(a.progress);
    let points = convert(input, a.output, a.overwrite, &mut |done, total| {
        report(percent(done, total));
        true
    })
    .map_err(|e| fail(e.to_string()))?;
    report(100);
    print(&format!(
        "points: {points}\nseconds: {:.1}\n",
        start.elapsed().as_secs_f64()
    ))
}

pub fn run_merge(args: &[String]) -> Result<(), CliError> {
    let a = parse("merge", args)?;
    if a.inputs.len() < 2 {
        return Err(usage("merge needs at least two input files"));
    }
    let start = Instant::now();
    let mut report = reporter(a.progress);
    let merged = merge(&a.inputs, a.output, a.overwrite, &mut |done, total| {
        report(percent(done, total));
        true
    })
    .map_err(|e| fail(e.to_string()))?;
    report(100);
    let mut out = format!("points: {}\n", merged.points);
    for (input, shift) in a.inputs.iter().zip(&merged.id_shifts) {
        let name = input.file_name().unwrap_or_default().to_string_lossy();
        out.push_str(&format!("id_shift: {name} {shift}\n"));
    }
    out.push_str(&format!("seconds: {:.1}\n", start.elapsed().as_secs_f64()));
    print(&out)
}
