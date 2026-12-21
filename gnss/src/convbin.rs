use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::GnssError;
use crate::rinex::obs_span;
use crate::rtklib::{Rtklib, Tool, native};

/// RINEX files written by `convbin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rinex {
    /// Observation file (RINEX 3.04).
    pub obs: PathBuf,
    /// Navigation file (RINEX 3.04, mixed).
    pub nav: PathBuf,
}

fn no_output(reason: impl Into<String>) -> GnssError {
    GnssError::NoOutput {
        tool: Tool::Convbin.name(),
        reason: reason.into(),
    }
}

fn non_empty(path: &Path, what: &str) -> Result<(), GnssError> {
    match fs::metadata(path) {
        Ok(m) if m.len() > 0 => Ok(()),
        Ok(_) => Err(no_output(format!("{what} file is empty"))),
        Err(_) => Err(no_output(format!("{what} file was not written"))),
    }
}

/// Convert a UBX stream to RINEX 3.04 in `out_dir` (`rover.obs`, `rover.nav`). Success is judged
/// from the files, not the exit code: both exist and are non-empty, and the observation file has a
/// complete header and at least one epoch.
pub fn convbin(
    rtklib: &Rtklib,
    ubx: &Path,
    out_dir: &Path,
    timeout: Duration,
) -> Result<Rinex, GnssError> {
    let (ubx, out_dir) = (native(ubx), native(out_dir));
    let (ubx, out_dir) = (&*ubx, &*out_dir);
    fs::create_dir_all(out_dir).map_err(|source| GnssError::Io {
        path: out_dir.to_path_buf(),
        source,
    })?;
    let rinex = Rinex {
        obs: out_dir.join("rover.obs"),
        nav: out_dir.join("rover.nav"),
    };
    // a stale file from an earlier run must not pass as new output
    for p in [&rinex.obs, &rinex.nav] {
        if p.exists() {
            fs::remove_file(p).map_err(|source| GnssError::Io {
                path: p.clone(),
                source,
            })?;
        }
    }
    let mut args: Vec<&std::ffi::OsStr> = ["-r", "ubx", "-v", "3.04", "-od", "-os", "-o"]
        .iter()
        .map(std::ffi::OsStr::new)
        .collect();
    args.extend([
        rinex.obs.as_os_str(),
        "-n".as_ref(),
        rinex.nav.as_os_str(),
        ubx.as_os_str(),
    ]);
    rtklib.run(Tool::Convbin, args, timeout)?;
    non_empty(&rinex.obs, "observation")?;
    non_empty(&rinex.nav, "navigation")?;
    obs_span(&rinex.obs).map_err(|e| no_output(e.to_string()))?;
    Ok(rinex)
}
