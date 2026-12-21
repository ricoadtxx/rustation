use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::error::GnssError;

/// Environment variable naming the folder that holds `convbin` and `rnx2rtkp`.
pub const DIR_ENV: &str = "RUSTATION_RTKLIB";

const POLL: Duration = Duration::from_millis(20);

/// The two RTKLIB-EX command line tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// RINEX converter.
    Convbin,
    /// Post-processing positioning.
    Rnx2rtkp,
}

impl Tool {
    /// Program name without suffix.
    pub fn name(self) -> &'static str {
        match self {
            Self::Convbin => "convbin",
            Self::Rnx2rtkp => "rnx2rtkp",
        }
    }

    fn file(self) -> String {
        format!("{}{}", self.name(), std::env::consts::EXE_SUFFIX)
    }
}

/// A folder with the RTKLIB-EX binaries.
#[derive(Debug, Clone)]
pub struct Rtklib {
    dir: PathBuf,
}

impl Rtklib {
    /// Use `dir`; it must hold both tools.
    pub fn at(dir: impl Into<PathBuf>) -> Result<Self, GnssError> {
        let dir = dir.into();
        for tool in [Tool::Convbin, Tool::Rnx2rtkp] {
            if !dir.join(tool.file()).is_file() {
                return Err(GnssError::NotFound {
                    dir,
                    tool: tool.file(),
                });
            }
        }
        Ok(Self { dir })
    }

    /// Folder from `RUSTATION_RTKLIB`, else `rtklib/` beside the running executable.
    /// A set but wrong variable is an error; there is no fallback then.
    pub fn locate() -> Result<Self, GnssError> {
        if let Some(dir) = std::env::var_os(DIR_ENV) {
            return Self::at(PathBuf::from(dir));
        }
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| p.join("rtklib")))
            .unwrap_or_else(|| PathBuf::from("rtklib"));
        Self::at(beside)
    }

    /// Run a tool with a time limit; the output pipes are captured. The exit code is
    /// returned as is, but callers must judge success from the output files (ADR-002).
    pub fn run<I, S>(&self, tool: Tool, args: I, timeout: Duration) -> Result<Output, GnssError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = Command::new(self.dir.join(tool.file()));
        cmd.args(args);
        run_command(cmd, tool.name(), timeout)
    }

    /// Folder in use.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// Path with native separators only. RTKLIB on Windows misreads a path that mixes `\\` and `/`
/// (seen: "no position in rinex header" for a base file given as `dir\\sub/file`).
pub(crate) fn native(p: &Path) -> PathBuf {
    p.components().collect()
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = pipe {
            // a read error just ends the capture; the exit status still decides
            let _ = p.read_to_end(&mut buf);
        }
        buf
    })
}

/// Run `cmd` with piped output, drained on threads so a full pipe cannot block the child.
pub(crate) fn run_command(
    mut cmd: Command,
    tool: &'static str,
    timeout: Duration,
) -> Result<Output, GnssError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|source| GnssError::Spawn { tool, source })?;
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out.join();
                let _ = err.join();
                return Err(GnssError::Timeout {
                    tool,
                    secs: timeout.as_secs(),
                });
            }
            Ok(None) => thread::sleep(POLL),
            Err(source) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out.join();
                let _ = err.join();
                return Err(GnssError::Wait { tool, source });
            }
        }
    };
    Ok(Output {
        status,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bogus_env_dir_is_not_found() {
        let r = Rtklib::at("this-folder-does-not-exist");
        assert!(matches!(r, Err(GnssError::NotFound { .. })));
    }

    #[test]
    fn timeout_kills_the_process() {
        let mut cmd = Command::new("cargo");
        cmd.arg("--version");
        let sleeper = if cfg!(windows) {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-Command", "Start-Sleep 20"]);
            c
        } else {
            let mut c = Command::new("sleep");
            c.arg("20");
            c
        };
        let t = Instant::now();
        let r = run_command(sleeper, "sleeper", Duration::from_millis(300));
        assert!(matches!(
            r,
            Err(GnssError::Timeout {
                tool: "sleeper",
                ..
            })
        ));
        assert!(t.elapsed() < Duration::from_secs(15));
        // a quick command still returns its output
        let out = run_command(cmd, "cargo", Duration::from_secs(60)).unwrap();
        assert!(out.status.success() && !out.stdout.is_empty());
    }
}
