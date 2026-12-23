use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustation_time::GpsTime;

use crate::error::GnssError;
use crate::rinex::parse_stamp;

/// Environment variable naming the folder that holds `convbin` and `rnx2rtkp`.
pub const DIR_ENV: &str = "RUSTATION_RTKLIB";

const POLL: Duration = Duration::from_millis(20);
/// `rnx2rtkp` writes this and the epoch it is at to stderr, again and again.
const MARK: &[u8] = b"processing : ";
const STAMP_LEN: usize = "2026/12/19 02:38:51".len();
/// No epoch printed yet.
const NO_EPOCH: i64 = i64::MIN;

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
        self.run_polled(tool, args, timeout, &mut |_| {})
    }

    /// [`Self::run`] that calls `on_poll` while the tool runs, with the latest epoch it printed.
    pub(crate) fn run_polled<I, S>(
        &self,
        tool: Tool,
        args: I,
        timeout: Duration,
        on_poll: &mut dyn FnMut(Option<GpsTime>),
    ) -> Result<Output, GnssError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = Command::new(self.dir.join(tool.file()));
        cmd.args(args);
        run_command(cmd, tool.name(), timeout, on_poll)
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

/// The latest complete `processing : <epoch>` of `text`; anything else is ignored.
fn latest_epoch(text: &[u8]) -> Option<GpsTime> {
    text.windows(MARK.len())
        .enumerate()
        .rev()
        .filter(|(_, w)| *w == MARK)
        .find_map(|(i, _)| parse_stamp(text.get(i + MARK.len()..)?.get(..STAMP_LEN)?))
}

/// Appends a read to the capture and stores the latest epoch, also one split over two reads.
fn take(buf: &mut Vec<u8>, read: &[u8], latest: &AtomicI64) {
    let from = buf.len().saturating_sub(MARK.len() + STAMP_LEN);
    buf.extend_from_slice(read);
    if let Some(t) = buf.get(from..).and_then(latest_epoch) {
        latest.store(t.as_ns(), Ordering::Relaxed);
    }
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>, latest: Arc<AtomicI64>) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = pipe {
            let mut chunk = [0; 4096];
            loop {
                match p.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => take(&mut buf, chunk.get(..n).unwrap_or_default(), &latest),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    // a read error just ends the capture; the exit status still decides
                    Err(_) => break,
                }
            }
        }
        buf
    })
}

/// Run `cmd` with piped output, drained on threads so a full pipe cannot block the child.
pub(crate) fn run_command(
    mut cmd: Command,
    tool: &'static str,
    timeout: Duration,
    on_poll: &mut dyn FnMut(Option<GpsTime>),
) -> Result<Output, GnssError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|source| GnssError::Spawn { tool, source })?;
    let latest = Arc::new(AtomicI64::new(NO_EPOCH));
    let out = drain(child.stdout.take(), Arc::new(AtomicI64::new(NO_EPOCH)));
    let err = drain(child.stderr.take(), Arc::clone(&latest));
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
            Ok(None) => {
                let ns = latest.load(Ordering::Relaxed);
                on_poll((ns != NO_EPOCH).then(|| GpsTime::from_ns(ns)));
                thread::sleep(POLL);
            }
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
    fn epochs_are_read_from_split_and_broken_output() {
        let at = |s: &[u8]| parse_stamp(s).unwrap().as_ns();
        let latest = AtomicI64::new(NO_EPOCH);
        let mut buf = Vec::new();
        take(
            &mut buf,
            b"reading...\r processing : 2026/13/99 xx Q=1\r",
            &latest,
        );
        assert_eq!(latest.load(Ordering::Relaxed), NO_EPOCH);
        take(&mut buf, b"processing : 2026/12/19 02:38:5", &latest);
        assert_eq!(latest.load(Ordering::Relaxed), NO_EPOCH);
        take(&mut buf, b"1 Q=1\rprocessing : 20", &latest);
        assert_eq!(latest.load(Ordering::Relaxed), at(b"2026/12/19 02:38:51"));
        take(&mut buf, b"26/12/19 02:38:52 Q=1\r\xff\xfe", &latest);
        assert_eq!(latest.load(Ordering::Relaxed), at(b"2026/12/19 02:38:52"));
        assert_eq!(
            at(b"2026/12/19 02:38:52") - at(b"2026/12/19 02:38:51"),
            1_000_000_000
        );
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
        let r = run_command(sleeper, "sleeper", Duration::from_millis(300), &mut |_| {});
        assert!(matches!(
            r,
            Err(GnssError::Timeout {
                tool: "sleeper",
                ..
            })
        ));
        assert!(t.elapsed() < Duration::from_secs(15));
        // a quick command still returns its output
        let out = run_command(cmd, "cargo", Duration::from_secs(60), &mut |_| {}).unwrap();
        assert!(out.status.success() && !out.stdout.is_empty());
    }
}
