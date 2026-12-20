//! `rustation` command line. See `SPEC.md`.

use std::process::ExitCode;

// shortcut: plain English literals until the UI-language ADR (AGENTS.md §4) picks a text mechanism.
const USAGE: &str = "usage: rustation [--version | --help]";

fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("--version" | "-V") => {
            println!("rustation {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unknown argument: {other}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
