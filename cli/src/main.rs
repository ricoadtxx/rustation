//! `rustation` command line. See `SPEC.md`.

mod adjust_file;
mod convert;
mod info;
mod joint;
mod lines_file;
mod pdf;
mod ppk;
mod process;
mod report;
mod satellite_report;
mod sbet;
mod sbet_report;
mod ties_file;

use std::process::ExitCode;

// shortcut: plain English literals until the UI-language ADR (AGENTS.md §4) picks a text mechanism.
const USAGE: &str = "usage: rustation [--version | --help]\n       rustation info <file|folder> [--overrides <yaml>]\n       rustation process <flight_dir> -o <out.laz|out.las> [--calib <lidar_dir|file.profile>] [--zone <1..60><N|S>]\n                         [--overrides <yaml>] [--scan-angle <deg>] [--from <s> --to <s> | --lines <file>]\n                         [--trajectory <file.sbet>] [--gcp <file>] [--strips] [--adjust [--method robust|precise] | --apply-adjust <file>]\n                         [--before <file.ties>] [--ties <file.ties>]\n                         [--color [--photos <dir>] [--camera-calib <dir|file.camera>] [--photo-latency <s>] | --ortho <file.tif>]\n                         [--remove-outliers] [--view <out.laz|out.las>] [--progress]\n       rustation process <flight_dir> --ties <file.ties> [the options of process without -o]\n       rustation adjust <work_dir> [--method robust|precise]\n       rustation adjust-report <work_dir> --name <project>\n       rustation ppk <flight_dir> -o <out.pos> --base-llh <lat,lon,h_ellipsoid>\n                     [--base-obs <file>] [--snr-mask <dB-Hz>|off]\n                     [--base-ant-h <metres>|header] [--base-height ellipsoid|orthometric --geoid-n <metres>|sbg]
       rustation sbet <flight_dir> -o <out.sbet> --base-llh <lat,lon,h_ellipsoid>
                      [same base and PPK options as ppk] [--base-name <text>] [--progress]\n       rustation convert <in.las|in.laz> -o <out.las|out.laz> [--overwrite] [--progress]\n       rustation merge <in> <in>... -o <out.las|out.laz> [--overwrite] [--progress]";

/// Why a command failed; decides the exit code.
pub enum CliError {
    /// Wrong command line (exit code 2).
    Usage(String),
    /// Reading or parsing failed (exit code 1).
    Failure(String),
}

fn main() -> ExitCode {
    // args() panics on non-Unicode arguments (possible in Windows paths); reject them instead.
    let args: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect();
    let Ok(args) = args else {
        eprintln!("arguments must be valid Unicode\n{USAGE}");
        return ExitCode::from(2);
    };
    let result = match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("rustation {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some("info") => info::run(&args[1..]),
        Some("process") => process::run(&args[1..]),
        Some("adjust") => joint::run(&args[1..]),
        Some("adjust-report") => joint::run_report(&args[1..]),
        Some("ppk") => ppk::run(&args[1..]),
        Some("sbet") => sbet::run(&args[1..]),
        Some("convert") => convert::run(&args[1..]),
        Some("merge") => convert::run_merge(&args[1..]),
        Some(other) => Err(CliError::Usage(format!("unknown argument: {other}"))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(m)) => {
            eprintln!("{m}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(CliError::Failure(m)) => {
            eprintln!("error: {m}");
            ExitCode::from(1)
        }
    }
}
