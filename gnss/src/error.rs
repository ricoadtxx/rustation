use std::fmt;
use std::io;
use std::path::PathBuf;

use rustation_parse::sbg::SbgError;

/// Failure in the GNSS pipeline. Messages never carry positions or file content.
#[derive(Debug)]
pub enum GnssError {
    /// RTKLIB tool not found in the searched folder.
    NotFound {
        /// Folder searched.
        dir: PathBuf,
        /// Tool file name that is missing.
        tool: String,
    },
    /// The process could not be started.
    Spawn {
        /// Tool name.
        tool: &'static str,
        /// OS error.
        source: io::Error,
    },
    /// Waiting for the process failed.
    Wait {
        /// Tool name.
        tool: &'static str,
        /// OS error.
        source: io::Error,
    },
    /// The process ran past its time limit and was killed.
    Timeout {
        /// Tool name.
        tool: &'static str,
        /// The limit, seconds.
        secs: u64,
    },
    /// The tool ran but its output is missing or unusable (the exit code is not trusted).
    NoOutput {
        /// Tool name.
        tool: &'static str,
        /// What is wrong.
        reason: String,
    },
    /// A file operation failed.
    Io {
        /// File.
        path: PathBuf,
        /// OS error.
        source: io::Error,
    },
    /// Writing to the output stream failed.
    Stream(io::Error),
    /// The `.sbg` stream could not be read.
    Sbg(SbgError),
    /// A RINEX file is malformed.
    Rinex {
        /// File.
        path: PathBuf,
        /// What is wrong.
        reason: &'static str,
    },
    /// A `.pos` line is malformed. Only the line number is given, never the content.
    Pos {
        /// 1-based line number.
        line: usize,
        /// What is wrong.
        reason: &'static str,
    },
    /// A `$SAT` line of the status file is malformed. Only the line number is given.
    Status {
        /// 1-based line number.
        line: usize,
        /// What is wrong.
        reason: &'static str,
    },
    /// A configuration value is out of range.
    BadConfig(&'static str),
}

impl fmt::Display for GnssError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound { dir, tool } => {
                write!(f, "RTKLIB tool {tool} not found in {}", dir.display())
            }
            Self::Spawn { tool, source } => write!(f, "cannot start {tool}: {source}"),
            Self::Wait { tool, source } => write!(f, "waiting for {tool} failed: {source}"),
            Self::Timeout { tool, secs } => write!(f, "{tool} killed after {secs} s timeout"),
            Self::NoOutput { tool, reason } => write!(f, "{tool} gave no usable output: {reason}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Stream(source) => write!(f, "write error: {source}"),
            Self::Sbg(e) => write!(f, "sbg: {e}"),
            Self::Rinex { path, reason } => write!(f, "{}: RINEX {reason}", path.display()),
            Self::Pos { line, reason } => write!(f, ".pos line {line}: {reason}"),
            Self::Status { line, reason } => write!(f, ".stat line {line}: {reason}"),
            Self::BadConfig(reason) => write!(f, "bad PPK config: {reason}"),
        }
    }
}

impl std::error::Error for GnssError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn { source, .. } | Self::Wait { source, .. } | Self::Io { source, .. } => {
                Some(source)
            }
            Self::Stream(source) => Some(source),
            Self::Sbg(e) => Some(e),
            _ => None,
        }
    }
}
