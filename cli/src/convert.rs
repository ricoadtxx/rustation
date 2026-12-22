//! `rustation convert`: LAS to LAZ and back. The work is in `rustation_lasio::convert`.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use rustation_lasio::convert;

use crate::CliError;
use crate::info::{fail, usage};

pub fn run(args: &[String]) -> Result<(), CliError> {
    let (mut input, mut output) = (None, None);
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
            _ => input.replace(Path::new(a)).is_some(),
        };
        if taken {
            return Err(usage("convert takes one input, one -o and each flag once"));
        }
    }
    let input = input.ok_or_else(|| usage("convert needs an input file"))?;
    let output = output.ok_or_else(|| usage("convert needs -o <out.las|out.laz>"))?;
    if !output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz"))
    {
        return Err(usage("output extension must be .las or .laz"));
    }

    let start = Instant::now();
    let mut last = None;
    // shortcut: same lines as the private `Progress` of `process`; merge the two when
    // `process.rs` is next edited.
    let mut report = |percent: u64| {
        if progress && last.is_none_or(|l| percent > l) {
            last = Some(percent);
            // A closed stderr must not stop the run.
            let _ = writeln!(std::io::stderr(), "progress: {percent}");
        }
    };
    let points = convert(input, output, overwrite, &mut |done, total| {
        // 100 is for success
        report((u128::from(done) * 100 / u128::from(total.max(1))).min(99) as u64);
        true
    })
    .map_err(|e| fail(e.to_string()))?;
    report(100);
    let out = format!(
        "points: {points}\nseconds: {:.1}\n",
        start.elapsed().as_secs_f64()
    );
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}
