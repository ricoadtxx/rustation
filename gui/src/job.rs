//! Runs the pipeline as child processes, one flight at a time.

use crate::options::{self, Field, Values};
use crate::project::{
    CUT, Flight, OUTPUT, Project, State, UNFINISHED, check_flight, cut, view_name,
};
use crate::station::same_file;
use crate::strip_report;
use crate::yaml::FileError;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Far above a real run; beyond it the middle is cut.
const REPORT_LINES: usize = 2000;
/// Tries to delete a run folder, [`REMOVE_WAIT`] apart: a scanner or a dying process can hold a
/// file for a moment.
const REMOVE_TRIES: u32 = 20;
const REMOVE_WAIT: Duration = Duration::from_millis(100);
const ERROR_LINES: usize = 20;
const LINE_CHARS: usize = 500;
/// Report line of a complete result that could not be renamed; the path follows.
pub const KEPT: &str = "kept_in: ";
/// Report line of an unfinished run folder that could not be deleted; the path follows.
pub const NOT_DELETED: &str = "not_deleted: ";
/// Report line that names the combined strip report of the flights solved together.
pub const JOINT_REPORT: &str = "joint_report: ";
/// Report line that says why there is no combined report.
pub const JOINT_FAILED: &str = "joint_report_failed: ";
/// Report line that names the strip report of the flight, moved to [`STRIP_FOLDER`].
pub const STRIP_REPORT: &str = "strip_report: ";
/// The folder of the project that holds the strip reports and corrections.
pub const STRIP_FOLDER: &str = "strip_adjustment";
/// What `sbet` writes, after the stem of its output. The SBET comes first.
const SBET_ENDS: [&str; 5] = [
    ".sbet",
    "_sbet_report.pdf",
    "_sbet_report.html",
    "_smrmsg.out",
    "_ppk",
];
/// The files of a result that move to [`STRIP_FOLDER`].
const STRIP_ENDS: [&str; 2] = ["_strip_report.pdf", "_adjust.txt"];

/// Called from worker threads whenever there is something new to show.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What to run for one flight. The steps write into `temp`, a folder of this run alone, which is
/// renamed to `last` only when every step succeeded. For an SBET run its content moves into the
/// folder `last` instead.
pub struct Job {
    /// Arguments of each pipeline command, run in order.
    pub steps: Vec<Vec<OsString>>,
    pub temp: PathBuf,
    pub last: PathBuf,
    /// The options the result is made with.
    values: Values,
    /// The `--lines` file, written into `temp` before the first step, and its rows.
    lines: Option<(PathBuf, Vec<String>)>,
    /// Typed calibration values, written into `temp` before the first step.
    overrides: Option<(PathBuf, String)>,
    /// `temp` was created by this job, so it may be removed by it.
    created: bool,
    /// Set for a run that only makes an SBET: the file it gives. The flight's state, report and
    /// result are then left alone.
    sbet: Option<PathBuf>,
    /// Set while the steps only collect for a joint adjustment: the step that follows it.
    apply: Option<Vec<OsString>>,
}

/// A folder name of this run alone.
fn unfinished(folder: &Path, name: &str) -> PathBuf {
    static RUNS: AtomicU32 = AtomicU32::new(0);
    folder.join(format!(
        "{UNFINISHED}{name}_{}-{}",
        std::process::id(),
        RUNS.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The first of `base`, `base_2`... for which `folder` holds no `<stem><end>`.
fn free_stem(folder: &Path, base: &str, ends: &[&str]) -> String {
    let mut stem = base.to_owned();
    let mut k = 1;
    while ends
        .iter()
        .any(|end| folder.join(format!("{stem}{end}")).exists())
    {
        k += 1;
        stem = format!("{base}_{k}");
    }
    stem
}

/// Moves a file to a free name, which may be on another drive.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to).or_else(|_| copy_away(from, to))
}

/// [`move_file`] by a copy, which gets its name only when it is complete.
fn copy_away(from: &Path, to: &Path) -> std::io::Result<()> {
    let part = unfinished(to.parent().unwrap_or(to), "copy");
    std::fs::copy(from, &part)
        .and_then(|_| std::fs::rename(&part, to))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?;
    // the copy is complete: an original that stays does no harm
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// Moves every entry of `temp` into `folder`, the SBET last so that its presence means complete.
/// All or nothing, and never over an entry that is there.
fn move_into(temp: &Path, folder: &Path) -> Result<(), String> {
    let at = |p: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", p.display());
    let mut names = std::fs::read_dir(temp)
        .and_then(|entries| {
            entries
                .map(|e| Ok(e?.file_name()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .map_err(|e| at(temp, &e))?;
    names.sort_by_key(|n| Path::new(n).extension().is_some_and(|e| e == "sbet"));
    for name in &names {
        let to = folder.join(name);
        if to.symlink_metadata().is_ok() {
            return Err(at(&to, &"already exists"));
        }
    }
    for (done, name) in names.iter().enumerate() {
        let to = folder.join(name);
        if let Err(e) = std::fs::rename(temp.join(name), &to) {
            for name in &names[..done] {
                let _ = std::fs::rename(folder.join(name), temp.join(name));
            }
            return Err(at(&to, &e));
        }
    }
    let _ = std::fs::remove_dir(temp);
    Ok(())
}

/// Moves the strip report and corrections of the published `result` of flight `name` to the
/// project's strip folder. Gives the new place of the report. When a move fails they all stay.
fn file_strips(project: &Path, name: &str, result: &Path) -> Option<PathBuf> {
    let here: Vec<&str> = STRIP_ENDS
        .into_iter()
        .filter(|end| result.join(format!("{name}{end}")).is_file())
        .collect();
    let folder = project.join(STRIP_FOLDER);
    if here.is_empty() || std::fs::create_dir_all(&folder).is_err() {
        return None;
    }
    let stem = free_stem(&folder, result.file_name()?.to_str()?, &STRIP_ENDS);
    let paths = |end: &str| {
        let from = result.join(format!("{name}{end}"));
        (from, folder.join(format!("{stem}{end}")))
    };
    for (done, end) in here.iter().enumerate() {
        let (from, to) = paths(end);
        if move_file(&from, &to).is_err() {
            for end in &here[..done] {
                let (from, to) = paths(end);
                let _ = move_file(&to, &from);
            }
            return None;
        }
    }
    let report = paths(STRIP_ENDS[0]).1;
    here.contains(&STRIP_ENDS[0]).then_some(report)
}

/// The report a `strip_report:` or `joint_report:` line names: the file of that name in the
/// strip folder of this project, which may have been moved, renamed or copied since.
pub fn stored_report(project: &Path, line: &str) -> PathBuf {
    let path = PathBuf::from(line);
    // only a line that named a strip folder: an older one must not find another run's file
    let strips = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|d| d == STRIP_FOLDER);
    let here = path
        .file_name()
        .map(|n| project.join(STRIP_FOLDER).join(n))
        .filter(|p| strips && p.is_file());
    here.unwrap_or(path)
}

/// The name of each flight's files in the work folder: unique ignoring case, and never one that
/// `adjust` would take for an "after" file.
fn stems<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut taken = BTreeSet::new();
    names
        .map(|name| {
            let mut base = name.to_owned();
            if base.to_lowercase().ends_with(".after") {
                base.push_str("_1");
            }
            let mut stem = base.clone();
            let mut k = 1;
            while !taken.insert(stem.to_lowercase()) {
                k += 1;
                stem = format!("{base}_{k}");
            }
            stem
        })
        .collect()
}

fn refuse(values: &Values) -> Result<(), String> {
    match options::check(values).first() {
        Some((field, problem)) => Err(format!("settings: {}: {problem:?}", field.key())),
        None => Ok(()),
    }
}

/// The arguments of one pipeline command up to its output.
fn command_line(verb: &str, flight: &Flight, out: OsString) -> Vec<OsString> {
    vec![verb.into(), flight.folder.clone().into(), "-o".into(), out]
}

impl Job {
    /// `values` are the flight's effective options; an error if they do not pass the check.
    pub fn new(flight: &Flight, output: &Path, values: Values) -> Result<Self, String> {
        Self::build(flight, output, values, None)
    }

    /// The steps of a member of a joint adjustment: they collect into `work`; [`Job::apply`]
    /// holds the step that writes the cloud once `adjust` has run there.
    fn member(
        flight: &Flight,
        output: &Path,
        values: Values,
        work: &Path,
        stem: &str,
    ) -> Result<Self, String> {
        Self::build(flight, output, values, Some((work, stem)))
    }

    fn build(
        flight: &Flight,
        output: &Path,
        values: Values,
        joint: Option<(&Path, &str)>,
    ) -> Result<Self, String> {
        refuse(&values)?;
        let name = &flight.name;
        let temp = unfinished(output, name);
        let last = output.join(free_stem(output, name, &[""]));
        let file = |ext: &str| temp.join(format!("{name}{ext}")).into_os_string();
        let mut steps = Vec::new();
        let mut options = Vec::new();
        if let Some(args) = options::sbet_args(&values) {
            let mut sbet = command_line("sbet", flight, file(".sbet"));
            sbet.extend(args);
            sbet.push("--progress".into());
            steps.push(sbet);
            options.extend(["--trajectory".into(), file(".sbet")]);
        }
        let mut own = values.clone();
        if joint.is_some() {
            // the joint steps take the place of the flight's own adjustment
            own.remove(&Field::Adjust);
        }
        options.extend(options::process_args(&own));
        let view: [OsString; 2] = ["--view".into(), temp.join(view_name(name)).into()];
        let mut tail: Vec<OsString> = Vec::new();
        let lines = flight.lines.clone().map(|rows| {
            let path = temp.join(format!("{name}_lines.txt"));
            tail.extend(["--lines".into(), path.clone().into()]);
            (path, rows)
        });
        let overrides = options::override_yaml(&values).map(|yaml| {
            let path = temp.join(format!("{name}_overrides.yaml"));
            tail.extend(["--overrides".into(), path.clone().into()]);
            (path, yaml)
        });
        tail.push("--progress".into());
        let mut process = command_line("process", flight, file(".laz"));
        let apply = match joint {
            None => {
                process.extend(options);
                process.extend(view);
                process.extend(tail);
                steps.push(process);
                None
            }
            Some((work, stem)) => {
                let at = |end: &str| work.join(format!("{stem}{end}")).into_os_string();
                let mut collect = vec!["process".into(), flight.folder.clone().into()];
                collect.extend(["--ties".into(), at(".ties")]);
                collect.extend(options.iter().chain(&tail).cloned());
                steps.push(collect);
                process.extend(["--apply-adjust".into(), at("_adjust.txt")]);
                process.extend(["--before".into(), at(".ties")]);
                process.extend(["--ties".into(), at(".after.ties")]);
                process.extend(options);
                process.extend(view);
                process.extend(tail);
                Some(process)
            }
        };
        Ok(Self {
            steps,
            temp,
            last,
            values,
            lines,
            overrides,
            created: false,
            sbet: None,
            apply,
        })
    }

    /// `rustation sbet` alone, its files into `folder`, named like the flight or, when one of
    /// them is there, `<name>_2` and so on. `values` are the base station as an own trajectory.
    pub fn sbet(flight: &Flight, folder: &Path, values: Values) -> Result<Self, String> {
        refuse(&values)?;
        let args = options::sbet_args(&values).ok_or("settings: not an own trajectory")?;
        let name = &flight.name;
        let temp = unfinished(folder, name);
        let file = format!("{}.sbet", free_stem(folder, name, &SBET_ENDS));
        let mut step = command_line("sbet", flight, temp.join(&file).into_os_string());
        step.extend(args);
        step.push("--progress".into());
        Ok(Self {
            steps: vec![step],
            sbet: Some(folder.join(file)),
            temp,
            last: folder.to_owned(),
            values,
            lines: None,
            overrides: None,
            created: false,
            apply: None,
        })
    }

    fn prepare(&mut self) -> std::io::Result<()> {
        if let Some(output) = self.temp.parent() {
            std::fs::create_dir_all(output)?;
        }
        // an existing folder is someone else's: an error, not ours to use or remove
        std::fs::create_dir(&self.temp)?;
        self.created = true;
        if let Some((path, rows)) = &self.lines {
            let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
            std::fs::write(path, text)?;
        }
        if let Some((path, yaml)) = &self.overrides {
            std::fs::write(path, yaml)?;
        }
        Ok(())
    }

    /// Gives the finished folder its final name, never over an existing one; an SBET run moves
    /// its files instead. Gives the report line of the result.
    fn publish(&self) -> Result<String, String> {
        if self.sbet.is_some() {
            return move_into(&self.temp, &self.last).map(|()| String::new());
        }
        let at = |p: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", p.display());
        if self.last.exists() {
            return Err(at(&self.last, &"already exists"));
        }
        std::fs::rename(&self.temp, &self.last).map_err(|e| at(&self.temp, &e))?;
        let name = self.last.file_name().unwrap_or_default().to_string_lossy();
        Ok(format!("{OUTPUT}{name}"))
    }
}

fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Kills the child and everything it started (`sbet` runs the RTKLIB programs).
fn kill_tree(child: &mut Child) {
    let id = child.id();
    let mut cmd;
    if cfg!(windows) {
        cmd = Command::new("taskkill");
        cmd.args(["/PID", &id.to_string(), "/T", "/F"]);
    } else {
        // the child leads its own process group (`Runner::start`)
        cmd = Command::new("kill");
        cmd.args(["-s", "KILL", "--", &format!("-{id}")]);
    }
    no_window(&mut cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // once more if it failed; `child.kill` below still ends the child itself
    let _ = (0..2).any(|_| cmd.status().is_ok_and(|s| s.success()));
    let _ = child.kill();
}

/// Deletes a run folder, trying for a short while. It can block: not for the UI thread.
fn remove_folder(dir: &Path) -> bool {
    for attempt in 1..=REMOVE_TRIES {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => return true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
            Err(_) if attempt < REMOVE_TRIES => std::thread::sleep(REMOVE_WAIT),
            Err(_) => {}
        }
    }
    false
}

/// The pipeline command: the `rustation` binary with no console window of its own.
pub fn command(cli: &Path, rtklib: &str, args: &[OsString]) -> Command {
    let mut cmd = Command::new(cli);
    cmd.args(args);
    if !rtklib.is_empty() {
        cmd.env("RUSTATION_RTKLIB", rtklib);
    }
    no_window(&mut cmd);
    cmd
}

/// The `rustation` binary beside the running executable.
pub fn cli_beside_exe() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.with_file_name(format!("rustation{}", std::env::consts::EXE_SUFFIX)))
}

/// `progress: <0..100>` on stderr.
fn progress_of(line: &str) -> Option<f32> {
    line.strip_prefix("progress:")?
        .trim()
        .parse()
        .ok()
        .filter(|p| (0.0..=100.0).contains(p))
}

enum Message {
    Progress(f32),
    Exit(Exit),
    /// The end of an export item.
    Ended(Outcome),
}

struct Exit {
    success: bool,
    cancelled: bool,
    report: Vec<String>,
    error: Vec<String>,
}

fn lines(pipe: impl Read, mut each: impl FnMut(String)) {
    let mut reader = BufReader::new(pipe);
    let mut buf = Vec::new();
    while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
        let line = String::from_utf8_lossy(&buf);
        each(line.trim_end().chars().take(LINE_CHARS).collect());
        buf.clear();
    }
}

/// Waits for a child, reading its pipes, and kills it when `flag` is set.
fn watch(mut child: Child, flag: &AtomicBool, send: &Sender<Message>, wake: &Wake) -> Exit {
    let (out, err) = (child.stdout.take(), child.stderr.take());
    // Both pipes are drained all the time, so the child never blocks on a full one.
    let out = std::thread::spawn(move || {
        let mut report = Vec::new();
        let mut dropped = false;
        if let Some(out) = out {
            lines(out, |l| {
                if l.contains(": ") {
                    report.push(l);
                    if report.len() > REPORT_LINES {
                        report.remove(REPORT_LINES / 2);
                        dropped = true;
                    }
                }
            });
        }
        if dropped {
            report.insert(REPORT_LINES / 2, CUT.to_owned());
        }
        report
    });
    let err = err.map(|err| {
        let (send, wake): (Sender<Message>, Wake) = (send.clone(), wake.clone());
        std::thread::spawn(move || {
            let mut tail = VecDeque::new();
            lines(err, |l| match progress_of(&l) {
                Some(p) => {
                    let _ = send.send(Message::Progress(p));
                    wake();
                }
                None => {
                    tail.push_back(l);
                    if tail.len() > ERROR_LINES {
                        tail.pop_front();
                    }
                }
            });
            Vec::from(tail)
        })
    });
    let mut cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if flag.load(Ordering::Relaxed) => {
                cancelled = true;
                kill_tree(&mut child);
                break child.wait();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => {
                kill_tree(&mut child);
                let _ = child.wait();
                break Err(e);
            }
        }
    };
    let report = out.join().unwrap_or_default();
    let mut error = err.and_then(|t| t.join().ok()).unwrap_or_default();
    let success = matches!(&status, Ok(s) if s.success());
    if !success && error.is_empty() {
        error.push(match status {
            Ok(s) => s.to_string(),
            Err(e) => e.to_string(),
        });
    }
    Exit {
        success,
        cancelled,
        report,
        error,
    }
}

/// One child process, watched by a thread. Dropping it kills the child and waits for it.
struct Runner {
    cancel: Arc<AtomicBool>,
    messages: Receiver<Message>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Set by the thread when it starts to act, or by [`Runner::abandon`] to stop it from that.
    claimed: Arc<AtomicBool>,
}

fn pipe(cmd: &mut Command) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
}

impl Runner {
    fn start(mut cmd: Command, wake: Wake) -> std::io::Result<Self> {
        pipe(&mut cmd);
        let child = cmd.spawn()?;
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, messages) = channel();
        let flag = cancel.clone();
        let thread = std::thread::spawn(move || {
            let exit = watch(child, &flag, &send, &wake);
            let _ = send.send(Message::Exit(exit));
            wake();
        });
        Ok(Self {
            cancel,
            messages,
            thread: Some(thread),
            claimed: Arc::new(AtomicBool::new(true)),
        })
    }

    /// One export item, all of it on the thread: a dead network drive may hang `prepare`, which
    /// [`Runner::abandon`] then leaves behind.
    fn export(
        mut cmd: Command,
        sources: Vec<PathBuf>,
        target: PathBuf,
        prepare: Prepare,
        wake: Wake,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let claimed = Arc::new(AtomicBool::new(false));
        let (send, messages) = channel();
        let (flag, claim) = (cancel.clone(), claimed.clone());
        let thread = std::thread::spawn(move || {
            let ready = prepare(&sources, &target);
            if claim.swap(true, Ordering::SeqCst) {
                return;
            }
            let outcome = match ready {
                Err(outcome) => outcome,
                Ok(()) if flag.load(Ordering::Relaxed) => Outcome::Cancelled,
                Ok(()) => {
                    pipe(&mut cmd);
                    match cmd.spawn() {
                        Err(e) => Outcome::Failed(e.to_string()),
                        Ok(child) => {
                            let id = child.id();
                            let exit = watch(child, &flag, &send, &wake);
                            if exit.cancelled {
                                let _ = std::fs::remove_file(part_file(&target, id));
                                Outcome::Cancelled
                            } else if exit.success {
                                let size = std::fs::metadata(&target).map_or(0, |m| m.len());
                                Outcome::Done(size)
                            } else {
                                Outcome::Failed(exit.error.join("\n"))
                            }
                        }
                    }
                }
            };
            let _ = send.send(Message::Ended(outcome));
            wake();
        });
        Self {
            cancel,
            messages,
            thread: Some(thread),
            claimed,
        }
    }

    /// Gives up a thread that has not started to act: it then does nothing, and is not waited for.
    fn abandon(&mut self) -> bool {
        let abandoned = !self.claimed.swap(true, Ordering::SeqCst);
        if abandoned {
            self.thread = None;
        }
        abandoned
    }

    /// Deletes a run folder; `success` tells whether it is gone.
    fn remove(dir: PathBuf, wake: Wake) -> Self {
        let (send, messages) = channel();
        let thread = std::thread::spawn(move || {
            let _ = send.send(Message::Exit(Exit {
                success: remove_folder(&dir),
                cancelled: false,
                report: Vec::new(),
                error: Vec::new(),
            }));
            wake();
        });
        Self {
            cancel: Arc::default(),
            messages,
            thread: Some(thread),
            claimed: Arc::new(AtomicBool::new(true)),
        }
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.cancel();
        self.abandon();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The flight being processed.
struct Current {
    flight: usize,
    job: Job,
    step: usize,
    report: Vec<String>,
    /// Set while the run folder is being deleted: how the flight ends then.
    ending: Option<(State, Vec<String>)>,
}

/// One thing a batch does, in order.
#[derive(Debug, PartialEq)]
enum Task {
    /// A flight, or the whole joint run it belongs to.
    Flight(usize),
    Collect(usize),
    Solve,
    Apply(usize),
    /// Ends a member that has collected without a result.
    Drop(usize, State, Vec<String>),
    Report,
    /// Removes the work folder.
    Clean,
}

/// Flights whose strips are adjusted together.
struct Joint {
    /// Holds the ties and adjust files, which hold positions: removed at the end.
    work: PathBuf,
    /// `--name` of the combined report, and the start of its file name.
    name: String,
    /// Flights of the batch before these.
    base: usize,
    members: Vec<Member>,
    /// The names `adjust` was given.
    with: Vec<String>,
    /// The stems of each group `adjust` made, comma separated.
    /// shortcut: a line is cut at [`LINE_CHARS`], so past about 25 flights in one group some get no
    /// link to the combined report; print one flight per line when projects grow that large.
    groups: Vec<String>,
    /// Members with a published result.
    published: Vec<usize>,
}

struct Member {
    flight: usize,
    stem: String,
    /// Set between collecting and applying.
    parked: Option<Current>,
}

impl Joint {
    fn member(&mut self, flight: usize) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.flight == flight)
    }

    /// The group `adjust` put the flight in, if it has other flights too: its number.
    fn shared_group(&self, flight: usize) -> Option<usize> {
        let member = self.members.iter().find(|m| m.flight == flight)?;
        let stem = format!(", {}, ", member.stem);
        let at = |g: &String| {
            let g = format!(", {g}, ");
            g.contains(&stem) && g.len() > stem.len()
        };
        self.groups.iter().position(at).map(|k| k + 1)
    }
}

/// What the running child, or folder removal, belongs to.
enum Active {
    Flight(Box<Current>),
    Solve,
    Report,
    Clean(PathBuf, Vec<usize>),
}

/// What a joint run is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Collect,
    Adjust,
    Write,
    Report,
    Clean,
}

/// How the SBET run of one flight ended: the file, or the error lines.
pub type SbetOutcome = (String, Result<PathBuf, Vec<String>>);

/// What an SBET run makes: one base station for every queued flight, and the folder of each.
struct SbetPlan {
    values: Values,
    /// By project flight index, in place of the base file of `values`.
    base_files: BTreeMap<usize, String>,
    folders: BTreeMap<usize, PathBuf>,
}

/// Builds the command for one step of a job.
pub type Spawner = Box<dyn Fn(&[OsString]) -> Command>;

/// "Process all": every flight that is not done and has no [`check_flight`] problem, in order.
/// The flight list must not change while a batch exists.
pub struct Batch {
    spawn: Spawner,
    wake: Wake,
    queue: VecDeque<Task>,
    active: Option<(Active, Runner)>,
    joint: Option<Joint>,
    started: Instant,
    total: usize,
    current: usize,
    progress: Option<f32>,
    cancelling: bool,
    sbet: Option<SbetPlan>,
    outcomes: Vec<SbetOutcome>,
}

impl Batch {
    pub fn new(project: &mut Project, spawn: Spawner, wake: Wake) -> Self {
        for f in &mut project.flights {
            f.issues = check_flight(&f.folder);
        }
        let flights = Self::with_joint(project, &Self::waiting(project));
        Self::of(flights, spawn, wake)
    }

    /// `wanted` and every flight that is adjusted together with one of them, in project order.
    pub fn with_joint(project: &Project, wanted: &[usize]) -> Vec<usize> {
        let mut all: BTreeSet<usize> = wanted.iter().copied().collect();
        all.extend(wanted.iter().flat_map(|&i| project.joint(i)));
        all.into_iter().collect()
    }

    /// The flights "process all" would run.
    pub fn waiting(project: &Project) -> Vec<usize> {
        (0..project.flights.len())
            .filter(|&i| {
                let f = &project.flights[i];
                f.state != State::Done && check_flight(&f.folder).is_empty()
            })
            .collect()
    }

    /// Flight `i` again, also when done: a new result beside the old one. The flights adjusted
    /// together with it run again too, as their corrections change.
    pub fn again(project: &mut Project, i: usize, spawn: Spawner, wake: Wake) -> Self {
        for f in &mut project.flights {
            f.issues = check_flight(&f.folder);
        }
        let usable = project.flights.get(i).is_some_and(|f| f.issues.is_empty());
        let wanted: &[usize] = if usable { &[i] } else { &[] };
        Self::of(Self::with_joint(project, wanted), spawn, wake)
    }

    /// An SBET for each of `flights`, made from the base station `values` into its folder. On
    /// success the flight uses the file.
    pub fn sbet(
        flights: Vec<(usize, PathBuf)>,
        values: Values,
        spawn: Spawner,
        wake: Wake,
    ) -> Self {
        let queue: Vec<usize> = flights.iter().map(|f| f.0).collect();
        let mut batch = Self::of(queue, spawn, wake);
        batch.sbet = Some(SbetPlan {
            values,
            base_files: BTreeMap::new(),
            folders: flights.into_iter().collect(),
        });
        batch
    }

    /// The flights of an SBET run that take a base file of their own instead of the run's.
    pub fn with_base_files(mut self, files: BTreeMap<usize, String>) -> Self {
        if let Some(plan) = &mut self.sbet {
            plan.base_files = files;
        }
        self
    }

    /// Whether this run makes SBETs and nothing else.
    pub fn is_sbet(&self) -> bool {
        self.sbet.is_some()
    }

    /// The flights of an SBET run that have ended; a cancelled one is not among them.
    pub fn take_outcomes(&mut self) -> Vec<SbetOutcome> {
        std::mem::take(&mut self.outcomes)
    }

    /// Leaves `flights` out of the run, before it starts.
    pub fn without(mut self, flights: &[usize]) -> Self {
        self.queue
            .retain(|t| !matches!(t, Task::Flight(i) if flights.contains(i)));
        self.total = self.queue.len();
        self
    }

    /// Exactly `flights`, in this order: the caller has chosen them, joint ones included.
    pub fn of(flights: Vec<usize>, spawn: Spawner, wake: Wake) -> Self {
        let queue: VecDeque<Task> = flights.into_iter().map(Task::Flight).collect();
        Self {
            spawn,
            wake,
            total: queue.len(),
            queue,
            active: None,
            joint: None,
            started: Instant::now(),
            current: 0,
            progress: None,
            cancelling: false,
            sbet: None,
            outcomes: Vec::new(),
        }
    }

    /// (number of the running flight from 1, flights in this batch).
    pub fn position(&self) -> (usize, usize) {
        (self.current, self.total)
    }

    /// (number of the running step from 1, steps of this flight).
    pub fn step(&self) -> (usize, usize) {
        match &self.active {
            Some((Active::Flight(c), _)) => (c.step + 1, c.job.steps.len()),
            _ => (0, 0),
        }
    }

    /// What a joint run is doing; `None` for a flight on its own.
    pub fn phase(&self) -> Option<Phase> {
        let active = &self.active.as_ref()?.0;
        // the joint run is over once its work folder is being removed
        if self.joint.is_none() && !matches!(active, Active::Clean(..)) {
            return None;
        }
        Some(match active {
            Active::Flight(c) if c.job.apply.is_some() => Phase::Collect,
            Active::Flight(_) => Phase::Write,
            Active::Solve => Phase::Adjust,
            Active::Report => Phase::Report,
            Active::Clean(..) => Phase::Clean,
        })
    }

    /// Cancel was asked for and the child is not gone yet.
    pub fn cancelling(&self) -> bool {
        self.cancelling && self.active.is_some()
    }

    pub fn flight(&self) -> Option<usize> {
        match &self.active {
            Some((Active::Flight(c), _)) => Some(c.flight),
            _ => None,
        }
    }

    /// Percent of the running flight, if the pipeline reports it.
    pub fn progress(&self) -> Option<f32> {
        self.progress
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn is_finished(&self) -> bool {
        self.active.is_none() && self.queue.is_empty()
    }

    /// Kills the running child and drops the rest; [`Batch::tick`] reports when it is gone.
    pub fn cancel(&mut self) {
        self.queue.clear();
        self.cancelling = true;
        if let Some(joint) = &self.joint {
            let parked = joint.members.iter().filter(|m| m.parked.is_some());
            self.queue
                .extend(parked.map(|m| Task::Drop(m.flight, State::Cancelled, Vec::new())));
            self.queue.push_back(Task::Clean);
        }
        if let Some((_, runner)) = &self.active {
            runner.cancel();
        }
    }

    /// Takes in what happened and starts the next step. Never waits for a child.
    /// The error is a failure to save the project; the batch goes on.
    pub fn tick(&mut self, project: &mut Project) -> Result<(), FileError> {
        let mut saved = Ok(());
        let mut exit = None;
        if let Some((_, runner)) = &self.active {
            for message in runner.messages.try_iter() {
                match message {
                    Message::Progress(p) => self.progress = Some(p),
                    Message::Exit(e) => exit = Some(e),
                    Message::Ended(_) => {}
                }
            }
        }
        if let Some(e) = exit
            && let Some((active, _)) = self.active.take()
        {
            saved = match active {
                Active::Flight(c) => self.flight_exit(project, *c, e),
                Active::Solve => {
                    self.solved(&e);
                    Ok(())
                }
                Active::Report => self.reported(project, e),
                Active::Clean(work, flights) if !e.success => {
                    let note = format!("{NOT_DELETED}{}", work.display());
                    for i in flights {
                        project.flights[i].report.push(note.clone());
                    }
                    project.save()
                }
                Active::Clean(..) => Ok(()),
            };
        }
        while self.active.is_none()
            && let Some(task) = self.queue.pop_front()
        {
            saved = saved.and(self.start_task(project, task));
        }
        saved
    }

    fn flight_exit(
        &mut self,
        project: &mut Project,
        mut c: Current,
        e: Exit,
    ) -> Result<(), FileError> {
        if let Some((state, error)) = c.ending.take() {
            let left = (!e.success).then(|| format!("{NOT_DELETED}{}", c.job.temp.display()));
            return self.end(project, &c, state, error, left);
        }
        let collect = c.job.apply.is_some();
        // the collecting step's lines are not part of the result's report
        if !(collect && c.step + 1 == c.job.steps.len()) {
            c.report.extend(e.report);
        }
        c.step += 1;
        // a cancel can arrive just after a step ended by itself; the next one must not start
        let stop = self.cancelling && (collect || c.step < c.job.steps.len());
        if e.cancelled || (e.success && stop) {
            self.abandon(project, c, State::Cancelled, Vec::new())
        } else if !e.success {
            self.abandon(project, c, State::Failed, e.error)
        } else if c.step < c.job.steps.len() {
            self.start_step(project, c)
        } else if collect {
            if let Some(m) = self.joint.as_mut().and_then(|j| j.member(c.flight)) {
                m.parked = Some(c);
            }
            Ok(())
        } else {
            match c.job.publish() {
                Ok(name) => {
                    if c.job.sbet.is_none() {
                        c.report.push(name);
                        let flight = &project.flights[c.flight].name;
                        if let Some(pdf) = file_strips(&project.dir, flight, &c.job.last) {
                            c.report.push(format!("{STRIP_REPORT}{}", pdf.display()));
                        }
                        let f = &mut project.flights[c.flight];
                        f.used = c.job.values.clone();
                        f.used_lines = c.job.lines.as_ref().map(|l| l.1.clone());
                        f.used_with = match &mut self.joint {
                            Some(joint) => {
                                joint.published.push(c.flight);
                                if joint.with.len() > 1 {
                                    joint.with.clone()
                                } else {
                                    Vec::new()
                                }
                            }
                            None => Vec::new(),
                        };
                    }
                    self.end(project, &c, State::Done, Vec::new(), None)
                }
                // The result is complete: it stays under its temporary name.
                Err(e) => {
                    let kept = format!("{KEPT}{}", c.job.temp.display());
                    self.end(project, &c, State::Failed, vec![e], Some(kept))
                }
            }
        }
    }

    fn start_task(&mut self, project: &mut Project, task: Task) -> Result<(), FileError> {
        match task {
            Task::Flight(i) => self.next_flight(project, i),
            Task::Collect(i) => {
                let Some(joint) = &self.joint else {
                    return Ok(());
                };
                let Some(at) = joint.members.iter().position(|m| m.flight == i) else {
                    return Ok(());
                };
                self.current = joint.base + at + 1;
                let job = Job::member(
                    &project.flights[i],
                    &project.output,
                    project.effective(i),
                    &joint.work,
                    &joint.members[at].stem,
                );
                self.start_job(project, i, job)
            }
            Task::Solve => {
                self.solve(project);
                Ok(())
            }
            Task::Apply(i) => {
                let Some(joint) = &mut self.joint else {
                    return Ok(());
                };
                let Some(at) = joint.members.iter().position(|m| m.flight == i) else {
                    return Ok(());
                };
                let Some(mut c) = joint.members[at].parked.take() else {
                    return Ok(());
                };
                self.current = joint.base + at + 1;
                // chosen again: a member published since then may have taken the name
                let name = &project.flights[i].name;
                c.job.last = project.output.join(free_stem(&project.output, name, &[""]));
                c.job.steps = c.job.apply.take().into_iter().collect();
                c.step = 0;
                self.start_step(project, c)
            }
            Task::Drop(i, state, error) => {
                let parked = self.joint.as_mut().and_then(|j| j.member(i)?.parked.take());
                match parked {
                    Some(c) => self.abandon(project, c, state, error),
                    None => Ok(()),
                }
            }
            Task::Report => {
                self.report(project);
                Ok(())
            }
            Task::Clean => {
                if let Some(joint) = self.joint.take() {
                    // cancelled before the combined report, or too few members were published
                    let said = |i: usize| {
                        let mut lines = project.flights[i].report.iter();
                        lines.any(|l| l.starts_with(JOINT_REPORT) || l.starts_with(JOINT_FAILED))
                    };
                    let silent = joint.published.iter().copied().filter(|&i| !said(i));
                    let silent: Vec<usize> = silent.collect();
                    no_report(project, &joint, &silent, "");
                    let saved = project.save();
                    self.current = joint.base + joint.members.len();
                    self.progress = None;
                    let flights = joint.members.iter().map(|m| m.flight).collect();
                    let runner = Runner::remove(joint.work.clone(), self.wake.clone());
                    self.active = Some((Active::Clean(joint.work, flights), runner));
                    return saved;
                }
                Ok(())
            }
        }
    }

    /// Flight `i` on its own, or the joint run of those it is adjusted with that are still queued.
    fn next_flight(&mut self, project: &mut Project, i: usize) -> Result<(), FileError> {
        let mut flights = Vec::new();
        if self.sbet.is_none() {
            flights = project.joint(i);
            flights.retain(|&j| j == i || self.queue.contains(&Task::Flight(j)));
        }
        if flights.len() < 2 {
            self.current += 1;
            return self.start_flight(project, i);
        }
        self.queue
            .retain(|t| !matches!(t, Task::Flight(j) if flights.contains(j)));
        let work = unfinished(&project.output, "adjust");
        let made =
            std::fs::create_dir_all(&project.output).and_then(|()| std::fs::create_dir(&work));
        if let Err(e) = made {
            self.current += flights.len();
            let error = format!("{}: {e}", work.display());
            for j in flights {
                let f = &mut project.flights[j];
                f.state = State::Failed;
                f.error = vec![error.clone()];
            }
            return project.save();
        }
        let tasks: Vec<Task> = (flights.iter().map(|&j| Task::Collect(j)))
            .chain([Task::Solve])
            .chain(flights.iter().map(|&j| Task::Apply(j)))
            .chain([Task::Report, Task::Clean])
            .collect();
        for task in tasks.into_iter().rev() {
            self.queue.push_front(task);
        }
        let stems = stems(flights.iter().map(|&j| project.flights[j].name.as_str()));
        self.joint = Some(Joint {
            work,
            name: project.report_name(),
            base: self.current,
            members: (flights.into_iter().zip(stems))
                .map(|(flight, stem)| Member {
                    flight,
                    stem,
                    parked: None,
                })
                .collect(),
            with: Vec::new(),
            groups: Vec::new(),
            published: Vec::new(),
        });
        Ok(())
    }

    fn solve(&mut self, project: &Project) {
        let Some(joint) = &mut self.joint else {
            return;
        };
        let parked = joint.members.iter().filter(|m| m.parked.is_some());
        joint.with = parked
            .map(|m| project.flights[m.flight].name.clone())
            .collect();
        if joint.with.is_empty() {
            return;
        }
        let mut args: Vec<OsString> = vec!["adjust".into(), joint.work.clone().into()];
        // one choice for the project, so every member holds the same
        let mut parked = joint.members.iter().filter_map(|m| m.parked.as_ref());
        if parked
            .next()
            .is_some_and(|current| options::precise(&current.job.values))
        {
            args.extend(["--method".into(), "precise".into()]);
        }
        self.progress = None;
        match Runner::start((self.spawn)(&args), self.wake.clone()) {
            Ok(runner) => self.active = Some((Active::Solve, runner)),
            Err(e) => self.drop_members(vec![e.to_string()]),
        }
    }

    /// Takes what `adjust` said: members it did not adjust end here.
    fn solved(&mut self, e: &Exit) {
        let Some(joint) = &mut self.joint else {
            return;
        };
        if self.cancelling {
            return;
        }
        let groups = e.report.iter().filter(|l| l.starts_with("group "));
        joint.groups = groups
            .filter_map(|l| Some(l.split_once(": ")?.1.to_owned()))
            .collect();
        let mut failed = Vec::new();
        for m in &joint.members {
            let key = format!("flight {}: not adjusted", m.stem);
            match strip_report::value(&e.report, &key) {
                Some(why) => failed.push((m.flight, vec![why.to_owned()])),
                None if !e.success => failed.push((m.flight, e.error.clone())),
                None => {}
            }
        }
        for (flight, error) in failed {
            self.queue
                .push_front(Task::Drop(flight, State::Failed, error));
        }
    }

    /// Ends every member that waits to be applied.
    fn drop_members(&mut self, error: Vec<String>) {
        for m in self.joint.iter().flat_map(|j| &j.members) {
            self.queue
                .push_front(Task::Drop(m.flight, State::Failed, error.clone()));
        }
    }

    fn report(&mut self, project: &mut Project) {
        let Some(joint) = &self.joint else {
            return;
        };
        if joint.published.len() < 2 {
            return;
        }
        let args = [
            "adjust-report".into(),
            joint.work.clone().into(),
            "--name".into(),
            joint.name.clone().into(),
        ];
        self.progress = None;
        match Runner::start((self.spawn)(&args), self.wake.clone()) {
            Ok(runner) => self.active = Some((Active::Report, runner)),
            Err(e) => no_report(project, joint, &joint.published, &e.to_string()),
        }
    }

    /// Moves the combined reports out of the work folder and names them in each member's report.
    /// A failure is only noted: the flights are done.
    fn reported(&mut self, project: &mut Project, e: Exit) -> Result<(), FileError> {
        let Some(joint) = &self.joint else {
            return Ok(());
        };
        if e.cancelled {
            return Ok(());
        }
        if !e.success {
            let why = e.error.join(" ");
            no_report(project, joint, &joint.published, &why);
            return project.save();
        }
        let made: Vec<&str> = e
            .report
            .iter()
            .filter_map(|l| Path::new(l.strip_prefix("report: ")?).file_name()?.to_str())
            .filter(|n| n.ends_with(".pdf"))
            .collect();
        let mut moved = BTreeMap::new();
        let mut why = String::new();
        if !made.is_empty() {
            let folder = project.dir.join(STRIP_FOLDER);
            match std::fs::create_dir_all(&folder) {
                Ok(()) => {
                    // a flight of the project's name has a strip report of that name
                    let mut base = joint.name.clone();
                    if (0..project.flights.len()).any(|i| project.named_like_report(i)) {
                        base.push_str("_combined");
                    }
                    let made: Vec<(&str, &str)> = made
                        .iter()
                        .filter_map(|&n| Some((n, n.strip_prefix(&joint.name)?)))
                        .collect();
                    let ends: Vec<&str> = made.iter().map(|m| m.1).collect();
                    let stem = free_stem(&folder, &base, &ends);
                    for (name, end) in made {
                        let to = folder.join(format!("{stem}{end}"));
                        match move_file(&joint.work.join(name), &to) {
                            Ok(()) => {
                                moved.insert(name.to_owned(), to);
                            }
                            Err(e) => why = format!("{}: {e}", to.display()),
                        }
                    }
                }
                Err(e) => why = format!("{}: {e}", folder.display()),
            }
        }
        let mut missing = Vec::new();
        for &i in &joint.published {
            let Some(k) = joint.shared_group(i) else {
                continue;
            };
            let name = &joint.name;
            // the file without a number may be of another group, when this one has no report
            let none = format!("group {k}: no report");
            let file = if e.report.iter().any(|l| l.starts_with(&none)) {
                None
            } else {
                moved
                    .get(&format!("{name}_strip_report_{k}.pdf"))
                    .or_else(|| moved.get(&format!("{name}_strip_report.pdf")))
            };
            match file {
                Some(file) => project.flights[i]
                    .report
                    .push(format!("{JOINT_REPORT}{}", file.display())),
                None => missing.push(i),
            }
        }
        no_report(project, joint, &missing, &why);
        project.save()
    }

    /// Records how a flight ended.
    fn end(
        &mut self,
        project: &mut Project,
        c: &Current,
        state: State,
        error: Vec<String>,
        note: Option<String>,
    ) -> Result<(), FileError> {
        let Some(sbet) = &c.job.sbet else {
            return end(project, c, state, error, note);
        };
        let name = project.flights[c.flight].name.clone();
        if state == State::Done {
            project.use_sbet(c.flight, Some(&c.job.values), sbet);
            self.outcomes.push((name, Ok(sbet.clone())));
            return project.save();
        }
        let mut error = error;
        error.extend(note);
        if !error.is_empty() {
            self.outcomes.push((name, Err(error)));
        }
        Ok(())
    }

    /// Runs the job, or records why there is none.
    fn start_sbet(&mut self, project: &mut Project, i: usize) -> Result<(), FileError> {
        let flight = &project.flights[i];
        let job = self.sbet.as_ref().and_then(|p| {
            let folder = p.folders.get(&i)?;
            let mut values = p.values.clone();
            if let Some(file) = p.base_files.get(&i) {
                values.insert(Field::BaseObs, file.clone());
            }
            // only passed on: stored, the wizard would later take it as typed, for every flight
            Some(Job::sbet(flight, folder, values).map(|job| Job {
                values: p.values.clone(),
                ..job
            }))
        });
        match job {
            Some(Ok(job)) => self.run(project, i, job),
            Some(Err(e)) => {
                self.outcomes.push((flight.name.clone(), Err(vec![e])));
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Makes the run folder and starts the first step.
    fn run(&mut self, project: &mut Project, i: usize, mut job: Job) -> Result<(), FileError> {
        let prepared = job.prepare();
        let failed = prepared
            .err()
            .map(|e| format!("{}: {e}", job.temp.display()));
        let c = Current {
            flight: i,
            job,
            step: 0,
            report: Vec::new(),
            ending: None,
        };
        match failed {
            None => self.start_step(project, c),
            Some(e) => self.abandon(project, c, State::Failed, vec![e]),
        }
    }

    fn start_flight(&mut self, project: &mut Project, i: usize) -> Result<(), FileError> {
        if self.sbet.is_some() {
            return self.start_sbet(project, i);
        }
        let job = Job::new(&project.flights[i], &project.output, project.effective(i));
        self.start_job(project, i, job)
    }

    /// Marks flight `i` as running and starts its job, or records why there is none.
    fn start_job(
        &mut self,
        project: &mut Project,
        i: usize,
        job: Result<Job, String>,
    ) -> Result<(), FileError> {
        let flight = &mut project.flights[i];
        flight.state = State::Running;
        // the report stays until the new result is published
        flight.error.clear();
        let saved = project.save();
        let started = match job {
            Ok(job) => self.run(project, i, job),
            Err(e) => {
                let f = &mut project.flights[i];
                f.state = State::Failed;
                f.error = vec![e];
                project.save()
            }
        };
        saved.and(started)
    }

    /// Ends a flight without a result: its run folder is deleted first, off this thread.
    fn abandon(
        &mut self,
        project: &mut Project,
        mut c: Current,
        state: State,
        error: Vec<String>,
    ) -> Result<(), FileError> {
        if !c.job.created {
            return self.end(project, &c, state, error, None);
        }
        c.ending = Some((state, error));
        let runner = Runner::remove(c.job.temp.clone(), self.wake.clone());
        self.active = Some((Active::Flight(Box::new(c)), runner));
        Ok(())
    }

    fn start_step(&mut self, project: &mut Project, c: Current) -> Result<(), FileError> {
        self.progress = None;
        match Runner::start((self.spawn)(&c.job.steps[c.step]), self.wake.clone()) {
            Ok(runner) => {
                self.active = Some((Active::Flight(Box::new(c)), runner));
                Ok(())
            }
            Err(e) => self.abandon(project, c, State::Failed, vec![e.to_string()]),
        }
    }
}

/// Says in the report of each of `flights` that there is no combined report.
fn no_report(project: &mut Project, joint: &Joint, flights: &[usize], why: &str) {
    for &i in flights {
        if joint.shared_group(i).is_some() {
            project.flights[i]
                .report
                .push(format!("{JOINT_FAILED}{why}"));
        }
    }
}

/// Records how a flight ended. Without a new result, the report of an earlier one stays.
fn end(
    project: &mut Project,
    c: &Current,
    state: State,
    error: Vec<String>,
    note: Option<String>,
) -> Result<(), FileError> {
    let f = &mut project.flights[c.flight];
    let earlier = state != State::Done && f.report.iter().any(|l| l.starts_with(OUTPUT));
    if earlier {
        f.report
            .retain(|l| !l.starts_with(KEPT) && !l.starts_with(NOT_DELETED));
    } else {
        f.report = cut(&c.report, REPORT_LINES, usize::MAX);
    }
    f.report.extend(note);
    if state == State::Done {
        f.made_in = c.job.temp.parent().map(Path::to_owned);
    }
    f.state = state;
    f.error = error;
    project.save()
}

/// One file to write from results.
pub struct ExportItem {
    /// The flight, or the merged file, for the list of outcomes.
    pub name: String,
    /// One result is converted, several are merged in this order.
    pub sources: Vec<PathBuf>,
    pub target: PathBuf,
}

/// How one [`ExportItem`] ended.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Size of the written file, bytes.
    Done(u64),
    Failed(String),
    /// The target is the result itself.
    SameFile,
    Cancelled,
}

/// `rustation convert` or `merge` for one item after another. It only reads the results: the project
/// is not touched.
pub struct Export {
    spawn: Spawner,
    wake: Wake,
    overwrite: bool,
    queue: VecDeque<ExportItem>,
    active: Option<(ExportItem, Runner)>,
    /// (flight, how it ended), in order.
    pub results: Vec<(String, Outcome)>,
    total: usize,
    progress: Option<f32>,
    cancelling: bool,
    prepare: Prepare,
}

/// What an export item does before its child starts; an error is how the item ends.
type Prepare = fn(&[PathBuf], &Path) -> Result<(), Outcome>;

fn prepare(sources: &[PathBuf], target: &Path) -> Result<(), Outcome> {
    if sources.iter().any(|source| same_file(source, target)) {
        return Err(Outcome::SameFile);
    }
    target
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .map_err(|e| Outcome::Failed(e.to_string()))
}

/// The file `convert` and `merge` write before they rename it, named after their own process.
fn part_file(target: &Path, id: u32) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp-{id}"));
    target.with_file_name(name)
}

impl Export {
    pub fn new(items: Vec<ExportItem>, overwrite: bool, spawn: Spawner, wake: Wake) -> Self {
        Self {
            spawn,
            wake,
            overwrite,
            total: items.len(),
            queue: items.into(),
            active: None,
            results: Vec::new(),
            progress: None,
            cancelling: false,
            prepare,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.active.is_none() && self.queue.is_empty()
    }

    /// (number of the running item from 1, items).
    pub fn position(&self) -> (usize, usize) {
        (self.results.len() + 1, self.total)
    }

    pub fn name(&self) -> Option<&str> {
        self.active.as_ref().map(|(i, _)| i.name.as_str())
    }

    pub fn progress(&self) -> Option<f32> {
        self.progress
    }

    pub fn cancelling(&self) -> bool {
        self.cancelling && self.active.is_some()
    }

    /// Kills the running child and drops the rest; [`Export::tick`] reports when it is gone. An
    /// item whose child has not started ends at once, also when the file system hangs.
    pub fn cancel(&mut self) {
        self.queue.clear();
        self.cancelling = true;
        if let Some((item, mut runner)) = self.active.take() {
            if runner.abandon() {
                self.results.push((item.name, Outcome::Cancelled));
            } else {
                runner.cancel();
                self.active = Some((item, runner));
            }
        }
    }

    /// Takes in what happened and starts the next item. Never waits and never touches the file
    /// system.
    pub fn tick(&mut self) {
        let mut ended = None;
        if let Some((_, runner)) = &self.active {
            for message in runner.messages.try_iter() {
                match message {
                    Message::Progress(p) => self.progress = Some(p),
                    Message::Ended(outcome) => ended = Some(outcome),
                    Message::Exit(_) => {}
                }
            }
        }
        if let Some(outcome) = ended
            && let Some((item, _)) = self.active.take()
        {
            self.results.push((item.name, outcome));
        }
        if self.active.is_none()
            && let Some(item) = self.queue.pop_front()
        {
            self.start(item);
        }
    }

    fn start(&mut self, item: ExportItem) {
        self.progress = None;
        let command = if item.sources.len() > 1 {
            "merge"
        } else {
            "convert"
        };
        let mut args: Vec<OsString> = vec![command.into()];
        args.extend(item.sources.iter().map(OsString::from));
        args.extend(["-o".into(), item.target.clone().into(), "--progress".into()]);
        if self.overwrite {
            args.push("--overwrite".into());
        }
        let runner = Runner::export(
            (self.spawn)(&args),
            item.sources.clone(),
            item.target.clone(),
            self.prepare,
            self.wake.clone(),
        );
        self.active = Some((item, runner));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Field;
    use crate::project::leftovers;
    use crate::project::tests::{flight, temp};
    use std::io::Write;

    const MODE: &str = "RUSTATION_FAKE";
    const OUT: &str = "RUSTATION_FAKE_OUT";
    const ARGS: &str = "RUSTATION_FAKE_ARGS";

    /// What `sbet` writes beside `out`.
    fn fake_companions(out: &Path) {
        let stem = out.file_stem().unwrap().to_str().unwrap();
        let beside = |end: &str| out.with_file_name(format!("{stem}{end}"));
        for end in ["_sbet_report.pdf", "_smrmsg.out"] {
            std::fs::write(beside(end), "x").unwrap();
        }
        std::fs::create_dir(beside("_ppk")).unwrap();
        std::fs::write(beside("_ppk").join("solution.pos"), "x").unwrap();
    }

    /// The fake pipeline of a joint run: each command writes and prints what the real one does.
    fn fake_joint(mode: &str) -> ! {
        let args = std::env::var(ARGS).unwrap();
        let args: Vec<&str> = args.split('\n').collect();
        let after = |flag: &str| {
            let at = args.iter().position(|a| *a == flag);
            at.map(|i| PathBuf::from(args[i + 1]))
        };
        let write = |path: PathBuf| std::fs::write(path, "x").unwrap();
        let (mut o, mut e) = (std::io::stdout(), std::io::stderr());
        writeln!(o).unwrap();
        let second = args.get(1).is_some_and(|f| f.ends_with("f1"));
        let mut hang = || {
            writeln!(e, "progress: 12.5").unwrap();
            std::thread::sleep(Duration::from_secs(60));
        };
        let fail = || -> ! {
            eprintln!("error: broken");
            std::process::exit(1);
        };
        match (args[0], after("-o")) {
            ("sbet", Some(out)) => {
                fake_companions(&out);
                write(out);
            }
            ("process", None) => {
                if second && mode == "joint-collect-fail" {
                    fail();
                }
                if second && mode == "joint-collect-sleep" {
                    hang();
                }
                write(after("--ties").unwrap());
                writeln!(o, "collected: 1").unwrap();
            }
            ("process", Some(out)) => {
                if second && mode == "joint-apply-sleep" {
                    hang();
                }
                if second && mode == "joint-two-groups" {
                    fail();
                }
                if args.contains(&"--adjust") || after("--apply-adjust").is_some() {
                    let stem = out.file_stem().unwrap().to_str().unwrap().to_owned();
                    for end in STRIP_ENDS {
                        write(out.with_file_name(format!("{stem}{end}")));
                    }
                }
                write(out);
                if let Some(ties) = after("--ties") {
                    write(ties);
                }
                writeln!(o, "adjust: solved\nadjust_flights: 3").unwrap();
            }
            ("adjust", _) => {
                if mode == "joint-adjust-fail" {
                    fail();
                }
                let work = Path::new(args[1]);
                let mut stems: Vec<String> = files(work)
                    .iter()
                    .filter(|f| !f.ends_with(".after.ties"))
                    .filter_map(|f| f.strip_suffix(".ties").map(str::to_owned))
                    .collect();
                if mode == "joint-unadjusted" {
                    stems.retain(|s| s != "f1");
                    writeln!(o, "group 2: f1\nflight f1: not adjusted: no overlap").unwrap();
                }
                if mode == "joint-two-groups" {
                    writeln!(o, "group 1: f0, f1\ngroup 2: f2, f3").unwrap();
                } else {
                    writeln!(o, "group 1: {}", stems.join(", ")).unwrap();
                }
                for stem in stems {
                    write(work.join(format!("{stem}_adjust.txt")));
                }
            }
            ("adjust-report", _) => {
                if mode == "joint-report-fail" {
                    fail();
                }
                let file = format!("{}_strip_report.pdf", args[3]);
                write(Path::new(args[1]).join(&file));
                if mode == "joint-two-groups" {
                    writeln!(o, "group 1: no report: files of f1 are missing").unwrap();
                }
                writeln!(o, "report: {file}").unwrap();
            }
            _ => fail(),
        }
        std::process::exit(0);
    }

    /// Not a test: the fake pipeline, when the test binary is re-invoked with `MODE` set.
    #[test]
    fn fake_child() {
        let Ok(mode) = std::env::var(MODE) else {
            return;
        };
        if mode.starts_with("joint") {
            fake_joint(&mode);
        }
        let out = PathBuf::from(std::env::var_os(OUT).unwrap());
        // "tree": a child that starts its own child and waits for it, as `sbet` does RTKLIB.
        if mode == "tree" {
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["job::tests::fake_child", "--exact", "--nocapture", "-q"])
                .env(MODE, "sleep")
                .status()
                .unwrap();
            std::process::exit(status.code().unwrap_or(1));
        }
        std::fs::write(&out, &mode).unwrap();
        let (mut o, mut e) = (std::io::stdout(), std::io::stderr());
        writeln!(o).unwrap();
        match mode.as_str() {
            "ok" => {
                if out.extension().is_some_and(|e| e == "sbet") {
                    fake_companions(&out);
                }
                writeln!(e, "progress: 40").unwrap();
                writeln!(o, "points_written: 7").unwrap();
            }
            "fail" => {
                writeln!(e, "progress: 40").unwrap();
                writeln!(e, "error: broken input").unwrap();
                std::process::exit(1);
            }
            "long" => {
                for i in 0..5000 {
                    writeln!(o, "key{i}: 1").unwrap();
                }
            }
            "noisy" => {
                for i in 0..20_000 {
                    writeln!(o, "key{i}: {}", "x".repeat(100)).unwrap();
                    writeln!(e, "noise {i} {}", "y".repeat(100)).unwrap();
                }
                std::process::exit(1);
            }
            // `convert` cut short: it leaves the file it was writing
            "part" => {
                std::fs::remove_file(&out).unwrap();
                std::fs::write(part_file(&out, std::process::id()), "half").unwrap();
                writeln!(e, "progress: 10").unwrap();
                std::thread::sleep(Duration::from_secs(60));
            }
            _ => {
                writeln!(e, "progress: 12.5").unwrap();
                // in the project folder: the run folder is removed on cancel
                let project = out.ancestors().nth(3).unwrap();
                let beat = project.join("f0.beat");
                for i in 0..3000 {
                    std::fs::write(&beat, i.to_string()).unwrap();
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        std::process::exit(0);
    }

    fn spawner(mode: &'static str) -> Spawner {
        Box::new(move |args| {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["job::tests::fake_child", "--exact", "--nocapture", "-q"])
                .env(MODE, mode)
                .env(OUT, &args[args.iter().position(|a| a == "-o").unwrap() + 1]);
            cmd
        })
    }

    fn setup(tag: &str, flights: usize) -> Project {
        let root = temp(tag);
        let mut p = Project::create(&root, "p").unwrap();
        for i in 0..flights {
            p.add_flight(&flight(&root, &format!("f{i}"))).unwrap();
        }
        p
    }

    fn until(batch: &mut Batch, p: &mut Project, done: impl Fn(&Batch) -> bool) {
        let t = Instant::now();
        loop {
            batch.tick(p).unwrap();
            if done(batch) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "batch hangs");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn run(p: &mut Project, mode: &'static str) -> Batch {
        let mut batch = Batch::new(p, spawner(mode), Arc::new(|| {}));
        until(&mut batch, p, Batch::is_finished);
        batch
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    fn base() -> Values {
        Values::from([
            (Field::Source, "own".to_owned()),
            (Field::Lat, "-1.5".to_owned()),
            (Field::Lon, "100.5".to_owned()),
            (Field::Height, "10".to_owned()),
        ])
    }

    fn sbet_batch(p: &Project, flights: &[usize], mode: &'static str) -> Batch {
        let targets = flights.iter().map(|&i| (i, p.dir.join("sbet"))).collect();
        Batch::sbet(targets, base(), spawner(mode), Arc::new(|| {}))
    }

    #[test]
    fn an_sbet_run_is_one_sbet_command() {
        let p = setup("sbet-args", 1);
        let folder = p.dir.join("sbet");
        let job = Job::sbet(&p.flights[0], &folder, base()).unwrap();
        assert_eq!(job.steps.len(), 1);
        let mut wanted = command_line("sbet", &p.flights[0], job.temp.join("f0.sbet").into());
        wanted.extend(["--base-llh".into(), "-1.5,100.5,10".into()]);
        wanted.push("--progress".into());
        assert_eq!(job.steps[0], wanted);
        assert_eq!(job.temp.parent(), Some(folder.as_path()));
        assert_eq!(job.last, folder);
        assert!(Job::sbet(&p.flights[0], &folder, Values::new()).is_err());
    }

    #[test]
    fn a_finished_sbet_is_used_and_never_overwrites() {
        let mut p = setup("sbet-ok", 2);
        p.flights[0].state = State::Done;
        p.flights[0].report = vec!["output: f0".to_owned()];
        for expected in ["f0", "f0_2"] {
            let mut batch = sbet_batch(&p, &[0], "ok");
            until(&mut batch, &mut p, Batch::is_finished);
            let sbet = p.dir.join("sbet").join(format!("{expected}.sbet"));
            assert!(sbet.is_file());
            assert_eq!(batch.take_outcomes(), [("f0".to_owned(), Ok(sbet.clone()))]);
            let used = p.effective(0);
            assert_eq!(options::get(&used, Field::Source), "file");
            assert_eq!(options::get(&used, Field::SbetFile), sbet.to_str().unwrap());
            assert_eq!(options::get(&p.sbet_prefill(0), Field::Lat), "-1.5");
            assert_eq!(p.flights[0].state, State::Done);
            assert_eq!(p.flights[0].report, ["output: f0"]);
            assert!(p.outdated(0));
        }
        // every file directly in the folder, each run under its own stem
        let made = |stem: &str| SBET_ENDS.map(|end| format!("{stem}{end}"));
        let mut want = [made("f0"), made("f0_2")].concat();
        want.retain(|n| !n.ends_with(".html"));
        want.sort();
        assert_eq!(files(&p.dir.join("sbet")), want);
        assert!(p.dir.join("sbet/f0_2_ppk/solution.pos").is_file());
        // only the flights asked for
        assert!(p.flights[1].trajectory.is_none());
        assert_eq!(Project::open(&p.dir).unwrap().flights, p.flights);
    }

    #[test]
    fn a_taken_name_of_any_sbet_file_moves_the_stem_on() {
        let p = setup("sbet-taken", 1);
        let folder = p.dir.join("sbet");
        std::fs::create_dir_all(folder.join("f0_ppk")).unwrap();
        std::fs::write(folder.join("f0_2_sbet_report.html"), "old").unwrap();
        std::fs::write(folder.join("f0_3_smrmsg.out"), "old").unwrap();
        let job = Job::sbet(&p.flights[0], &folder, base()).unwrap();
        assert_eq!(job.sbet, Some(folder.join("f0_4.sbet")));
    }

    #[test]
    fn an_sbet_publish_never_overwrites_and_leaves_nothing_half_done() {
        let mut p = setup("sbet-publish", 1);
        let folder = p.dir.join("sbet");
        let mut batch = sbet_batch(&p, &[0], "ok");
        batch.tick(&mut p).unwrap();
        // a name is taken while the child runs
        std::fs::write(folder.join("f0_smrmsg.out"), "other").unwrap();
        until(&mut batch, &mut p, Batch::is_finished);
        let kept = folder.join(leftovers(&folder).remove(0));
        let error = batch.take_outcomes().remove(0).1.unwrap_err();
        assert_eq!(error[1], format!("{KEPT}{}", kept.display()));
        assert_eq!(files(&folder).len(), 2);
        assert_eq!(files(&kept).len(), 4);
        let other = std::fs::read_to_string(folder.join("f0_smrmsg.out"));
        assert_eq!(other.unwrap(), "other");
    }

    /// A file that is open without sharing cannot be renamed: the moves before it are undone.
    #[cfg(windows)]
    #[test]
    fn a_move_that_fails_halfway_is_undone() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = temp("sbet-undo");
        let from = root.join("temp");
        std::fs::create_dir_all(&from).unwrap();
        for name in ["f_smrmsg.out", "f.sbet"] {
            std::fs::write(from.join(name), "x").unwrap();
        }
        let held = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .open(from.join("f.sbet"))
            .unwrap();
        assert!(move_into(&from, &root).is_err());
        assert_eq!(files(&from), ["f.sbet", "f_smrmsg.out"]);
        assert_eq!(files(&root), ["temp"]);
        drop(held);
        move_into(&from, &root).unwrap();
        assert_eq!(files(&root), ["f.sbet", "f_smrmsg.out"]);
    }

    #[test]
    fn a_base_file_given_to_a_flight_is_not_stored() {
        let mut p = setup("sbet-base-file", 2);
        let file = p.dir.join("base.26o").to_str().unwrap().to_owned();
        let files = BTreeMap::from([(1, file)]);
        let mut batch = sbet_batch(&p, &[0, 1], "ok").with_base_files(files);
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(options::get(&p.sbet_prefill(0), Field::BaseObs), "");
        assert!(batch.outcomes.iter().all(|o| o.1.is_ok()));
        assert_eq!(options::get(&p.sbet_prefill(1), Field::BaseObs), "");
    }

    #[test]
    fn a_failed_or_cancelled_sbet_changes_nothing() {
        let mut p = setup("sbet-fail", 2);
        p.flights[0].state = State::Done;
        p.flights[0].error = vec!["old".to_owned()];
        p.save().unwrap();
        let before = Project::open(&p.dir).unwrap().flights;
        let mut batch = sbet_batch(&p, &[0, 1], "fail");
        until(&mut batch, &mut p, Batch::is_finished);
        let outcomes = batch.take_outcomes();
        assert_eq!(outcomes.len(), 2);
        assert_eq!(outcomes[0].1, Err(vec!["error: broken input".to_owned()]));
        assert_eq!(p.flights, before);
        assert!(files(&p.dir.join("sbet")).is_empty());

        let mut batch = sbet_batch(&p, &[0, 1], "sleep");
        until(&mut batch, &mut p, |b| b.progress().is_some());
        batch.cancel();
        until(&mut batch, &mut p, Batch::is_finished);
        assert!(batch.take_outcomes().is_empty());
        assert_eq!(p.flights, before);
        assert!(files(&p.dir.join("sbet")).is_empty());
    }

    #[test]
    fn success_renames_and_never_overwrites() {
        let mut p = setup("ok", 2);
        std::fs::create_dir_all(p.output.join("f0")).unwrap();
        std::fs::write(p.output.join("f0/f0.laz"), "earlier").unwrap();
        let batch = run(&mut p, "ok");
        assert_eq!(batch.position(), (2, 2));
        assert_eq!(files(&p.output), ["f0", "f0_2", "f1"]);
        assert_eq!(files(&p.output.join("f0_2")), ["f0.laz"]);
        assert_eq!(
            std::fs::read_to_string(p.output.join("f0/f0.laz")).unwrap(),
            "earlier"
        );
        assert!(p.flights.iter().all(|f| f.state == State::Done));
        assert_eq!(p.flights[0].report, ["points_written: 7", "output: f0_2"]);
        // Finished flights are skipped.
        assert_eq!(run(&mut p, "ok").position(), (0, 0));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    fn own_trajectory(p: &mut Project) {
        for (f, v) in [
            (Field::Source, "own"),
            (Field::Lat, "1"),
            (Field::Lon, "2"),
            (Field::Height, "3"),
        ] {
            p.options.insert(f, v.to_owned());
        }
    }

    #[test]
    fn changed_options_make_a_new_result_beside_the_old_one() {
        let mut p = setup("again", 1);
        run(&mut p, "ok");
        assert!(!p.outdated(0));
        own_trajectory(&mut p);
        assert!(p.outdated(0));
        let mut batch = Batch::again(&mut p, 0, spawner("ok"), Arc::new(|| {}));
        until(&mut batch, &mut p, Batch::is_finished);
        assert!(!p.outdated(0));
        assert_eq!(files(&p.output), ["f0", "f0_2"]);
        assert_eq!(
            files(&p.output.join("f0_2")),
            [
                "f0.laz",
                "f0.sbet",
                "f0_ppk",
                "f0_sbet_report.pdf",
                "f0_smrmsg.out"
            ]
        );
        assert_eq!(
            p.flights[0].report,
            ["points_written: 7", "points_written: 7", "output: f0_2"]
        );
        // a failed rerun leaves the old results and what they were made with
        let used = p.flights[0].used.clone();
        p.options.insert(Field::Height, "4".into());
        let mut batch = Batch::again(&mut p, 0, spawner("fail"), Arc::new(|| {}));
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(p.flights[0].used, used);
        assert_eq!(files(&p.output), ["f0", "f0_2"]);
        // another output folder does not lose the result
        let laz = p.output.join("f0_2").join("f0.laz");
        p.output = p.dir.join("elsewhere");
        assert_eq!(p.result_file(0), Some(laz));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn cancel_right_after_a_step_does_not_start_the_next() {
        let mut p = setup("cancel-between", 1);
        own_trajectory(&mut p);
        let mut batch = Batch::new(&mut p, spawner("ok"), Arc::new(|| {}));
        batch.tick(&mut p).unwrap();
        let t = Instant::now();
        while !batch
            .active
            .as_ref()
            .unwrap()
            .1
            .thread
            .as_ref()
            .unwrap()
            .is_finished()
        {
            assert!(t.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
        batch.cancel();
        // the run folder is deleted off this thread, so it takes more ticks
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(p.flights[0].state, State::Cancelled);
        assert!(files(&p.output).is_empty());
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn chosen_lines_are_written_passed_and_remembered() {
        let mut p = setup("lines", 1);
        let rows = vec!["1.000000001 2.000000000".to_owned()];
        p.flights[0].lines = Some(rows.clone());
        let job = Job::new(&p.flights[0], &p.output, p.effective(0)).unwrap();
        let args = &job.steps[0];
        let at = args.iter().position(|a| a == "--lines").unwrap();
        assert_eq!(args[at + 1], job.temp.join("f0_lines.txt"));
        run(&mut p, "ok");
        assert_eq!(p.flights[0].used_lines.as_ref(), Some(&rows));
        let file = p.output.join("f0").join("f0_lines.txt");
        assert_eq!(
            std::fs::read_to_string(file).unwrap(),
            "1.000000001 2.000000000\n"
        );
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn a_blocked_flight_does_not_stop_the_others() {
        let mut p = setup("blocked", 2);
        let spawn: Spawner = Box::new(|_| unreachable!("nothing is run"));
        let batch = Batch::new(&mut p, spawn, Arc::new(|| {})).without(&[0]);
        assert_eq!(batch.queue, [Task::Flight(1)]);
        assert_eq!(batch.total, 1);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn a_long_report_keeps_its_end_and_says_that_it_was_cut() {
        let mut p = setup("long", 1);
        run(&mut p, "long");
        let report = &p.flights[0].report;
        assert_eq!(report[0], "key0: 1");
        assert!(report.contains(&CUT.to_owned()));
        assert_eq!(report[report.len() - 2..], ["key4999: 1", "output: f0"]);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn a_rerun_without_result_keeps_the_earlier_report() {
        for mode in ["fail", "sleep"] {
            let mut p = setup(&format!("earlier-{mode}"), 1);
            run(&mut p, "ok");
            let first = p.flights[0].report.clone();
            assert_eq!(p.flights[0].earlier_result(), None);
            let mut batch = Batch::again(&mut p, 0, spawner(mode), Arc::new(|| {}));
            batch.tick(&mut p).unwrap();
            // also what a crash during the rerun would leave on disk
            assert_eq!(Project::open(&p.dir).unwrap().flights[0].report, first);
            if mode == "sleep" {
                batch.cancel();
            }
            until(&mut batch, &mut p, Batch::is_finished);
            assert_eq!(p.flights[0].report, first);
            assert!(!p.flights[0].error.is_empty() || p.flights[0].state == State::Cancelled);
            assert_eq!(p.flights[0].earlier_result(), Some("f0"));
            std::fs::remove_dir_all(&p.dir).unwrap();
        }
    }

    /// A file that is held open without delete sharing keeps its folder.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_cannot_be_deleted_is_reported() {
        use std::os::windows::fs::OpenOptionsExt;
        let mut p = setup("held", 1);
        let mut batch = Batch::new(&mut p, spawner("sleep"), Arc::new(|| {}));
        let beat = p.dir.join("f0.beat");
        until(&mut batch, &mut p, |_| beat.exists());
        let temp = p.output.join(leftovers(&p.output).remove(0));
        let held = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .share_mode(0)
            .open(temp.join("held"))
            .unwrap();
        batch.cancel();
        let t = Instant::now();
        batch.tick(&mut p).unwrap();
        assert!(t.elapsed() < Duration::from_secs(1), "tick waits");
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(p.flights[0].state, State::Cancelled);
        assert_eq!(
            p.flights[0].report,
            [format!("{NOT_DELETED}{}", temp.display())]
        );
        drop(held);
        assert!(remove_folder(&temp));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn invalid_options_fail_the_flight_without_output() {
        let mut p = setup("invalid", 1);
        p.options.insert(Field::ScanAngle, "999".into());
        run(&mut p, "ok");
        assert_eq!(p.flights[0].state, State::Failed);
        assert!(p.flights[0].error[0].starts_with("settings: scan_angle_deg"));
        assert!(!p.output.join("f0").exists());
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn a_run_only_touches_its_own_folder() {
        let mut p = setup("own-folder", 1);
        let other = p.output.join("_unfinished_f0");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("f0.laz"), "x").unwrap();
        for mode in ["fail", "ok"] {
            run(&mut p, mode);
        }
        assert_eq!(files(&p.output), ["_unfinished_f0", "f0"]);
        assert_eq!(files(&other), ["f0.laz"]);
        assert_eq!(leftovers(&p.output), ["_unfinished_f0"]);

        let job = |p: &Project| Job::new(&p.flights[0], &p.output, Values::new()).unwrap();
        let (mut a, b) = (job(&p), job(&p));
        assert_ne!(a.temp, b.temp);
        // a clash is an error, and the folder that was there is not ours to delete
        std::fs::create_dir(&a.temp).unwrap();
        assert!(a.prepare().is_err());
        assert!(!a.created);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn failure_keeps_the_error_and_no_output_and_resumes() {
        let mut p = setup("fail", 3);
        p.flights[0].state = State::Done;
        std::fs::remove_file(p.flights[2].folder.join("a.ys")).unwrap();
        assert_eq!(run(&mut p, "fail").position(), (1, 1));
        assert_eq!(p.flights[1].state, State::Failed);
        assert_eq!(p.flights[1].error, ["error: broken input"]);
        assert_eq!(p.flights[2].state, State::NotStarted);
        assert_eq!(files(&p.output), [""; 0]);
        assert_eq!(Project::open(&p.dir).unwrap().flights[1], p.flights[1]);
        run(&mut p, "ok");
        assert_eq!(p.flights[1].state, State::Done);
        assert!(p.flights[1].error.is_empty());
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn large_output_on_both_pipes() {
        let mut p = setup("noisy", 1);
        run(&mut p, "noisy");
        let f = &p.flights[0];
        // head, marker, tail
        assert_eq!(f.report.len(), REPORT_LINES + 1);
        assert_eq!(f.error.len(), ERROR_LINES);
        assert!(f.error[ERROR_LINES - 1].starts_with("noise 19999"));
        assert!(Project::open(&p.dir).is_ok());
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    /// The heartbeat of the sleeping child stops only when its process is gone.
    fn assert_dead(beat: &Path) {
        let before = std::fs::read_to_string(beat).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(std::fs::read_to_string(beat).unwrap(), before);
    }

    fn running(tag: &str, mode: &'static str) -> (Project, Batch, PathBuf) {
        let mut p = setup(tag, 2);
        let mut batch = Batch::new(&mut p, spawner(mode), Arc::new(|| {}));
        let beat = p.dir.join("f0.beat");
        until(&mut batch, &mut p, |b| {
            b.progress() == Some(12.5) && beat.exists()
        });
        assert_eq!(p.flights[0].state, State::Running);
        (p, batch, beat)
    }

    #[test]
    fn cancel_kills_the_child_and_leaves_no_output() {
        let (mut p, mut batch, beat) = running("cancel", "sleep");
        assert!(!batch.cancelling());
        batch.cancel();
        assert!(batch.cancelling());
        until(&mut batch, &mut p, Batch::is_finished);
        assert!(!batch.cancelling());
        assert_dead(&beat);
        assert_eq!(p.flights[0].state, State::Cancelled);
        assert_eq!(p.flights[1].state, State::NotStarted);
        assert_eq!(files(&p.output), [""; 0]);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn cancel_kills_the_grandchild_too() {
        let (mut p, mut batch, beat) = running("tree", "tree");
        let t = Instant::now();
        batch.cancel();
        until(&mut batch, &mut p, Batch::is_finished);
        // a living grandchild would hold the pipes until it ends by itself, after 30 s
        assert!(t.elapsed() < Duration::from_secs(10));
        assert_dead(&beat);
        assert_eq!(p.flights[0].state, State::Cancelled);
        assert_eq!(files(&p.output), [""; 0]);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn dropping_the_batch_kills_the_child() {
        let (p, batch, beat) = running("drop", "sleep");
        drop(batch);
        assert_dead(&beat);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn finished_output_survives_a_failed_rename() {
        let mut p = setup("rename", 1);
        let mut batch = Batch::new(&mut p, spawner("ok"), Arc::new(|| {}));
        batch.tick(&mut p).unwrap();
        // The final name is taken while the child runs.
        std::fs::write(p.output.join("f0"), "other").unwrap();
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(p.flights[0].state, State::Failed);
        let kept = leftovers(&p.output).remove(0);
        let kept = p.output.join(kept);
        assert_eq!(
            p.flights[0].report.last().unwrap(),
            &format!("{KEPT}{}", kept.display())
        );
        // the next run keeps that complete result
        run(&mut p, "ok");
        assert_eq!(files(&kept), ["f0.laz"]);
        assert_eq!(p.flights[0].state, State::Done);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn missing_binary_fails_the_flight() {
        let mut p = setup("missing", 2);
        let spawn: Spawner = Box::new(|args| command(Path::new("no-such-rustation"), "", args));
        let mut batch = Batch::new(&mut p, spawn, Arc::new(|| {}));
        until(&mut batch, &mut p, Batch::is_finished);
        assert!(p.flights.iter().all(|f| f.state == State::Failed));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn command_line_of_each_colour_source() {
        let p = setup("colour-command", 1);
        let folder = p.flights[0].folder.as_os_str();
        let dir = |name: &str| p.dir.join(name).to_str().unwrap().to_owned();
        let [photos, calib, map] = ["Foto Udara é", "kalib 測", "peta 1.tif"].map(dir);
        let values = |list: &[(Field, &str)]| -> Values {
            list.iter().map(|&(f, s)| (f, s.to_owned())).collect()
        };
        for (values, extra) in [
            (Values::new(), vec![]),
            (values(&[(Field::ColorSource, "photos")]), vec!["--color"]),
            (
                values(&[
                    (Field::ColorSource, "photos"),
                    (Field::PhotoFolder, &photos),
                    (Field::CameraFolder, &calib),
                    (Field::PhotoLatency, "0.3"),
                ]),
                vec![
                    "--color",
                    "--photos",
                    &photos,
                    "--camera-calib",
                    &calib,
                    "--photo-latency",
                    "0.3",
                ],
            ),
            (
                values(&[(Field::ColorSource, "ortho"), (Field::OrthoFile, &map)]),
                vec!["--ortho", &map],
            ),
        ] {
            let job = Job::new(&p.flights[0], &p.output, values).unwrap();
            let laz = job.temp.join("f0.laz");
            let cmd = command(Path::new("rustation"), "", &job.steps[0]);
            let mut want = vec!["process".as_ref(), folder, "-o".as_ref(), laz.as_os_str()];
            want.extend(extra.iter().map(std::ffi::OsStr::new));
            let view = job.temp.join("f0_view.las");
            want.extend(["--view".as_ref(), view.as_os_str()]);
            want.push("--progress".as_ref());
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), want);
        }
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn command_building() {
        let mut p = setup("command", 1);
        p.output = p.dir.join("out put é");
        let folder = p.flights[0].folder.clone();
        let job = Job::new(&p.flights[0], &p.output, Values::new()).unwrap();
        let temp = job.temp.file_name().unwrap().to_str().unwrap();
        assert!(temp.starts_with("_unfinished_f0_"), "{temp}");
        assert_eq!(job.last, p.output.join("f0"));
        let laz = job.temp.join("f0.laz");
        assert_eq!(job.steps.len(), 1);
        let cmd = command(Path::new("rustation"), "tools dir", &job.steps[0]);
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args,
            [
                "process".as_ref(),
                folder.as_os_str(),
                "-o".as_ref(),
                laz.as_os_str(),
                "--view".as_ref(),
                job.temp.join("f0_view.las").as_os_str(),
                "--progress".as_ref()
            ]
        );
        let env: Vec<_> = cmd.get_envs().collect();
        assert_eq!(
            env,
            [("RUSTATION_RTKLIB".as_ref(), Some("tools dir".as_ref()))]
        );
        let plain = command(Path::new("rustation"), "", &[]);
        assert_eq!(plain.get_envs().count(), 0);

        own_trajectory(&mut p);
        p.options.insert(Field::Override, "typed".into());
        for (i, f) in options::VECTORS[..2].iter().flat_map(|v| v.0).enumerate() {
            p.options.insert(f, format!("0.{i}5"));
        }
        p.options.insert(Field::Adjust, "yes".into());
        let mut job = Job::new(&p.flights[0], &p.output, p.effective(0)).unwrap();
        let [laz, sbet, yaml, view] = [".laz", ".sbet", "_overrides.yaml", "_view.las"]
            .map(|x| job.temp.join(format!("f0{x}")));
        let want = |list: &[&std::ffi::OsStr]| {
            list.iter()
                .map(|&a| a.to_owned())
                .collect::<Vec<OsString>>()
        };
        assert_eq!(
            job.steps,
            [
                want(&[
                    "sbet".as_ref(),
                    folder.as_ref(),
                    "-o".as_ref(),
                    sbet.as_ref(),
                    "--base-llh".as_ref(),
                    "1,2,3".as_ref(),
                    "--progress".as_ref(),
                ]),
                want(&[
                    "process".as_ref(),
                    folder.as_ref(),
                    "-o".as_ref(),
                    laz.as_ref(),
                    "--trajectory".as_ref(),
                    sbet.as_ref(),
                    "--adjust".as_ref(),
                    "--remove-outliers".as_ref(),
                    "--view".as_ref(),
                    view.as_ref(),
                    "--overrides".as_ref(),
                    yaml.as_ref(),
                    "--progress".as_ref(),
                ]),
            ]
        );
        job.prepare().unwrap();
        assert!(
            std::fs::read_to_string(&yaml)
                .unwrap()
                .contains("boresights: [0.05, 0.15, 0.25]")
        );
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn progress_lines() {
        for (line, want) in [
            ("progress: 0", Some(0.0)),
            ("progress: 100", Some(100.0)),
            ("progress:42.5", Some(42.5)),
            ("progress: 101", None),
            ("progress: -1", None),
            ("progress: NaN", None),
            ("progress: x", None),
            ("error: progress: 3", None),
        ] {
            assert_eq!(progress_of(line), want, "{line}");
        }
    }

    fn export(root: &Path, mode: &'static str, names: &[&str]) -> Export {
        let items = names
            .iter()
            .map(|n| ExportItem {
                name: (*n).to_owned(),
                sources: vec![root.join(format!("{n}.laz"))],
                target: root.join("out").join(format!("{n}.las")),
            })
            .collect();
        Export::new(items, false, spawner(mode), Arc::new(|| {}))
    }

    fn drive(export: &mut Export, done: impl Fn(&Export) -> bool) {
        let t = Instant::now();
        loop {
            export.tick();
            if done(export) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "export hangs");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn export_reports_each_flight() {
        let root = temp("export");
        let mut e = export(&root, "ok", &["a", "b"]);
        drive(&mut e, Export::is_finished);
        assert_eq!(
            e.results,
            [
                ("a".to_owned(), Outcome::Done(2)),
                ("b".into(), Outcome::Done(2))
            ]
        );
        let mut e = export(&root, "fail", &["a"]);
        drive(&mut e, Export::is_finished);
        assert!(matches!(&e.results[0].1, Outcome::Failed(t) if t.contains("broken input")));
        // the result itself is never a target
        let mut e = export(&root, "ok", &["a"]);
        e.queue[0].target = e.queue[0].sources[0].clone();
        drive(&mut e, Export::is_finished);
        assert_eq!(e.results[0].1, Outcome::SameFile);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn several_sources_are_merged() {
        let root = temp("export-merge");
        let items = |target: &str| {
            vec![ExportItem {
                name: "m".into(),
                sources: vec![root.join("a.laz"), root.join("b.laz")],
                target: root.join(target),
            }]
        };
        let seen: Arc<std::sync::Mutex<Vec<OsString>>> = Arc::default();
        let (log, fake) = (seen.clone(), spawner("ok"));
        let spawn: Spawner = Box::new(move |args| {
            log.lock().unwrap().extend(args.iter().cloned());
            fake(args)
        });
        let mut e = Export::new(items("out/m.las"), true, spawn, Arc::new(|| {}));
        drive(&mut e, Export::is_finished);
        assert_eq!(e.results, [("m".to_owned(), Outcome::Done(2))]);
        let want: [OsString; 7] = [
            "merge".into(),
            root.join("a.laz").into(),
            root.join("b.laz").into(),
            "-o".into(),
            root.join("out/m.las").into(),
            "--progress".into(),
            "--overwrite".into(),
        ];
        assert_eq!(*seen.lock().unwrap(), want);
        // no source is ever a target, not only the first
        let mut e = Export::new(items("b.laz"), true, spawner("ok"), Arc::new(|| {}));
        drive(&mut e, Export::is_finished);
        assert_eq!(e.results[0].1, Outcome::SameFile);
        // a cancelled merge removes its part file
        std::fs::create_dir_all(root.join("part")).unwrap();
        let mut e = Export::new(items("part/m.las"), false, spawner("part"), Arc::new(|| {}));
        drive(&mut e, |e| e.progress().is_some());
        e.cancel();
        drive(&mut e, Export::is_finished);
        assert_eq!(e.results, [("m".to_owned(), Outcome::Cancelled)]);
        assert!(files(&root.join("part")).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancel_does_not_wait_for_a_hanging_file_system() {
        let root = temp("export-hang");
        for by_drop in [false, true] {
            let mut e = export(&root, "ok", &["a"]);
            e.prepare = |_, _| {
                std::thread::sleep(Duration::from_secs(60));
                Ok(())
            };
            e.tick();
            let t = Instant::now();
            if by_drop {
                drop(e);
            } else {
                e.cancel();
                assert!(e.is_finished());
                assert_eq!(e.results, [("a".to_owned(), Outcome::Cancelled)]);
            }
            assert!(t.elapsed() < Duration::from_secs(30));
        }
        assert!(!root.join("out").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_cancelled_export_removes_only_its_own_part_file() {
        let root = temp("export-cancel");
        std::fs::create_dir_all(root.join("out")).unwrap();
        let other = root.join("out").join("a.las.tmp-1");
        std::fs::write(&other, "someone else's").unwrap();
        for by_drop in [false, true] {
            let mut e = export(&root, "part", &["a", "b"]);
            drive(&mut e, |e| e.progress().is_some());
            if by_drop {
                drop(e);
            } else {
                e.cancel();
                drive(&mut e, Export::is_finished);
                assert_eq!(e.results, [("a".to_owned(), Outcome::Cancelled)]);
            }
            assert_eq!(files(&root.join("out")), ["a.las.tmp-1"]);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    type Calls = std::rc::Rc<std::cell::RefCell<Vec<Vec<String>>>>;

    fn joint_spawner(mode: &'static str) -> (Spawner, Calls) {
        let calls = Calls::default();
        let seen = calls.clone();
        let spawn: Spawner = Box::new(move |args| {
            let args: Vec<String> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["job::tests::fake_child", "--exact", "--nocapture", "-q"])
                .env(MODE, mode)
                .env(OUT, "unused")
                .env(ARGS, args.join("\n"));
            seen.borrow_mut().push(args);
            cmd
        });
        (spawn, calls)
    }

    fn joint_setup(tag: &str, flights: usize) -> Project {
        let mut p = setup(tag, flights);
        options::set_adjust(&mut p.options, true);
        p
    }

    fn joint_run(p: &mut Project, mode: &'static str) -> Vec<Vec<String>> {
        let (spawn, calls) = joint_spawner(mode);
        let mut batch = Batch::new(p, spawn, Arc::new(|| {}));
        until(&mut batch, p, Batch::is_finished);
        calls.take()
    }

    fn after<'a>(call: &'a [String], flag: &str) -> Option<&'a str> {
        let at = call.iter().position(|a| a == flag)?;
        call.get(at + 1).map(String::as_str)
    }

    fn verbs(calls: &[Vec<String>]) -> Vec<&str> {
        calls.iter().map(|c| c[0].as_str()).collect()
    }

    fn states(p: &Project) -> Vec<State> {
        p.flights.iter().map(|f| f.state).collect()
    }

    #[test]
    fn the_precise_method_reaches_the_joint_and_the_single_run() {
        let mut p = joint_setup("joint-precise", 2);
        options::set_precise(&mut p.options, true);
        let calls = joint_run(&mut p, "joint");
        assert_eq!(calls[2][0], "adjust");
        assert_eq!(calls[2][2..], ["--method", "precise"]);
        let process = calls.iter().filter(|c| c[0] == "process");
        assert!(
            process
                .into_iter()
                .all(|c| !c.iter().any(|a| a == "--method"))
        );
        assert_eq!(states(&p), [State::Done; 2]);
        assert!(!p.outdated(0));
        options::set_precise(&mut p.options, false);
        assert!(p.outdated(0));

        let mut p = joint_setup("single-precise", 1);
        options::set_precise(&mut p.options, true);
        let calls = joint_run(&mut p, "joint");
        assert_eq!(after(&calls[0], "--method"), Some("precise"));
        assert!(calls[0].iter().any(|a| a == "--adjust"));

        let mut p = joint_setup("joint-robust", 2);
        let calls = joint_run(&mut p, "joint");
        assert_eq!(calls[2].len(), 2);
    }

    #[test]
    fn flights_with_strip_adjustment_are_solved_together() {
        let mut p = joint_setup("joint", 3);
        let calls = joint_run(&mut p, "joint");
        let p3 = ["process"; 3];
        let want = [&p3[..], &["adjust"], &p3, &["adjust-report"]].concat();
        assert_eq!(verbs(&calls), want);
        let work = PathBuf::from(&calls[3][1]);
        let at = |name: &str| work.join(name).display().to_string();
        for (k, call) in calls[..3].iter().enumerate() {
            assert_eq!(
                after(call, "--ties"),
                Some(at(&format!("f{k}.ties")).as_str())
            );
            for flag in ["-o", "--view", "--adjust"] {
                assert!(!call.iter().any(|a| a == flag), "{flag}");
            }
        }
        for (k, call) in calls[4..7].iter().enumerate() {
            let stem = |end: &str| at(&format!("f{k}{end}"));
            assert_eq!(
                after(call, "--apply-adjust"),
                Some(stem("_adjust.txt").as_str())
            );
            assert_eq!(after(call, "--before"), Some(stem(".ties").as_str()));
            assert_eq!(after(call, "--ties"), Some(stem(".after.ties").as_str()));
            assert!(after(call, "-o").is_some() && after(call, "--view").is_some());
            assert!(!call.iter().any(|a| a == "--adjust"));
        }
        assert_eq!(calls[7][2..], ["--name", "p"]);
        assert_eq!(states(&p), [State::Done; 3]);
        assert!(!work.exists());
        assert_eq!(files(&p.output), ["f0", "f1", "f2"]);
        let strips = p.dir.join(STRIP_FOLDER);
        let pdf = strips.join("p_strip_report.pdf");
        assert!(pdf.is_file());
        for i in 0..3 {
            let own = strips.join(format!("f{i}_strip_report.pdf"));
            assert!(own.is_file() && strips.join(format!("f{i}_adjust.txt")).is_file());
            let line = format!("{STRIP_REPORT}{}", own.display());
            assert!(p.flights[i].report.contains(&line));
            assert_eq!(
                files(&p.output.join(format!("f{i}"))),
                [format!("f{i}.laz")]
            );
        }
        for (i, f) in p.flights.iter().enumerate() {
            assert_eq!(f.used_with, ["f0", "f1", "f2"]);
            assert!(
                f.report
                    .contains(&format!("{JOINT_REPORT}{}", pdf.display()))
            );
            assert!(f.report.contains(&format!("output: f{i}")));
            assert!(!f.report.iter().any(|l| l.starts_with("collected")));
            assert!(!p.outdated(i));
        }
        // again: every member, and the earlier combined report stays
        let (spawn, calls) = joint_spawner("joint");
        let mut batch = Batch::again(&mut p, 1, spawn, Arc::new(|| {}));
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(calls.borrow().len(), 8);
        for name in [
            "p_2_strip_report.pdf",
            "f1_2_strip_report.pdf",
            "f1_2_adjust.txt",
        ] {
            assert!(strips.join(name).is_file(), "{name}");
        }
        assert!(pdf.is_file());
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn a_joint_run_makes_only_the_missing_sbet() {
        let mut p = joint_setup("joint-sbet", 2);
        p.options.extend(base());
        let sbet = p.dir.join("made.sbet");
        std::fs::write(&sbet, "x").unwrap();
        p.use_sbet(1, None, &sbet);
        let calls = joint_run(&mut p, "joint");
        assert_eq!(
            verbs(&calls),
            [
                "sbet",
                "process",
                "process",
                "adjust",
                "process",
                "process",
                "adjust-report"
            ]
        );
        let own = after(&calls[0], "-o").unwrap();
        assert_eq!(after(&calls[1], "--trajectory"), Some(own));
        assert_eq!(after(&calls[4], "--trajectory"), Some(own));
        assert_eq!(after(&calls[2], "--trajectory"), sbet.to_str());
        assert_eq!(states(&p), [State::Done; 2]);
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn a_member_that_drops_out_does_not_stop_the_others() {
        use State::{Done, Failed};
        for (mode, why) in [
            ("joint-unadjusted", "no overlap"),
            ("joint-collect-fail", "error: broken"),
        ] {
            let mut p = joint_setup(mode, 3);
            joint_run(&mut p, mode);
            assert_eq!(states(&p), [Done, Failed, Done], "{mode}");
            assert_eq!(p.flights[1].error, [why]);
            assert_eq!(files(&p.output), ["f0", "f2"]);
            assert!(
                p.dir
                    .join(STRIP_FOLDER)
                    .join("p_strip_report.pdf")
                    .is_file()
            );
            // solved without the flight that never gave its data
            assert_eq!(p.outdated(0), mode == "joint-collect-fail");
            std::fs::remove_dir_all(&p.dir).unwrap();
        }
    }

    #[test]
    fn a_failed_adjust_or_report_keeps_no_work_folder() {
        let mut p = joint_setup("joint-adjust-fail", 2);
        joint_run(&mut p, "joint-adjust-fail");
        assert_eq!(states(&p), [State::Failed; 2]);
        assert_eq!(p.flights[0].error, ["error: broken"]);
        assert!(files(&p.output).is_empty());
        std::fs::remove_dir_all(&p.dir).unwrap();

        let mut p = joint_setup("joint-report-fail", 2);
        joint_run(&mut p, "joint-report-fail");
        assert_eq!(states(&p), [State::Done; 2]);
        assert_eq!(files(&p.output), ["f0", "f1"]);
        let note = format!("{JOINT_FAILED}error: broken");
        assert!(p.flights.iter().all(|f| f.report.contains(&note)));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn cancel_during_a_joint_run_leaves_only_what_was_published() {
        use State::{Cancelled, Done, NotStarted};
        for (mode, phase, want, left) in [
            (
                "joint-collect-sleep",
                Phase::Collect,
                [Cancelled, Cancelled, NotStarted],
                &[][..],
            ),
            (
                "joint-apply-sleep",
                Phase::Write,
                [Done, Cancelled, Cancelled],
                &["f0"][..],
            ),
        ] {
            let mut p = joint_setup(mode, 3);
            let (spawn, calls) = joint_spawner(mode);
            let mut batch = Batch::new(&mut p, spawn, Arc::new(|| {}));
            until(&mut batch, &mut p, |b| b.progress() == Some(12.5));
            assert_eq!(batch.phase(), Some(phase));
            assert_eq!((batch.flight(), batch.position()), (Some(1), (2, 3)));
            let made = calls.borrow().len();
            batch.cancel();
            until(&mut batch, &mut p, Batch::is_finished);
            assert_eq!(calls.borrow().len(), made);
            assert_eq!(states(&p), want);
            assert_eq!(files(&p.output), left);
            // done, but without the combined report
            let noted = p.flights[0]
                .report
                .iter()
                .any(|l| l.starts_with(JOINT_FAILED));
            assert_eq!(noted, want[0] == Done);
            std::fs::remove_dir_all(&p.dir).unwrap();
        }
    }

    #[test]
    fn a_flight_is_never_given_the_report_of_another_group() {
        use State::{Done, Failed};
        let mut p = joint_setup("joint-groups", 4);
        joint_run(&mut p, "joint-two-groups");
        assert_eq!(states(&p), [Done, Failed, Done, Done]);
        let has = |i: usize, start: &str| p.flights[i].report.iter().any(|l| l.starts_with(start));
        assert!(has(0, JOINT_FAILED) && !has(0, JOINT_REPORT));
        assert!([2, 3].iter().all(|&i| has(i, JOINT_REPORT)));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn one_flight_alone_adjusts_itself() {
        let mut p = joint_setup("joint-one", 1);
        let job = Job::new(&p.flights[0], &p.output, p.effective(0)).unwrap();
        assert!(job.steps[0].iter().any(|a| a == "--adjust"));
        let calls = joint_run(&mut p, "joint");
        assert_eq!(verbs(&calls), ["process"]);
        assert!(p.flights[0].used_with.is_empty() && !p.outdated(0));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn a_single_run_moves_its_strip_files_and_never_overwrites() {
        let mut p = joint_setup("strips-one", 1);
        let strips = p.dir.join(STRIP_FOLDER);
        joint_run(&mut p, "joint");
        std::fs::write(strips.join("f0_adjust.txt"), "earlier").unwrap();
        let (spawn, _) = joint_spawner("joint");
        let mut batch = Batch::again(&mut p, 0, spawn, Arc::new(|| {}));
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(
            files(&strips),
            [
                "f0_2_adjust.txt",
                "f0_2_strip_report.pdf",
                "f0_adjust.txt",
                "f0_strip_report.pdf"
            ]
        );
        let kept = std::fs::read_to_string(strips.join("f0_adjust.txt"));
        assert_eq!(kept.unwrap(), "earlier");
        let line = strips.join("f0_2_strip_report.pdf");
        let line = format!("{STRIP_REPORT}{}", line.display());
        assert_eq!(p.flights[0].report.last(), Some(&line));
    }

    #[test]
    fn strip_files_that_cannot_move_stay_beside_the_cloud() {
        let mut p = joint_setup("strips-stay", 1);
        std::fs::write(p.dir.join(STRIP_FOLDER), "not a folder").unwrap();
        joint_run(&mut p, "joint");
        assert_eq!(p.flights[0].state, State::Done);
        assert_eq!(
            files(&p.output.join("f0")),
            ["f0.laz", "f0_adjust.txt", "f0_strip_report.pdf"]
        );
        let line = |l: &String| l.starts_with(STRIP_REPORT);
        assert!(!p.flights[0].report.iter().any(line));
    }

    #[test]
    fn a_project_named_like_a_flight_keeps_the_combined_report_apart() {
        let mut p = joint_setup("strips-name", 2);
        p.name = "F1".to_owned();
        joint_run(&mut p, "joint");
        let strips = p.dir.join(STRIP_FOLDER);
        assert!(strips.join("F1_combined_strip_report.pdf").is_file());
    }

    #[test]
    fn a_copy_stands_in_for_a_move_across_drives() {
        let root = temp("copy-away");
        std::fs::create_dir_all(&root).unwrap();
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::write(&a, "report").unwrap();
        copy_away(&a, &b).unwrap();
        assert_eq!(files(&root), ["b"]);
        assert!(copy_away(&a, &b).is_err());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "report");
        assert_eq!(files(&root), ["b"]);
    }

    #[test]
    fn a_report_is_found_again_after_the_project_folder_moved() {
        let root = temp("stored-report");
        let (old, new) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(new.join(STRIP_FOLDER)).unwrap();
        let here = new.join(STRIP_FOLDER).join("f.pdf");
        std::fs::write(&here, "x").unwrap();
        let line = old.join(STRIP_FOLDER).join("f.pdf");
        assert_eq!(stored_report(&new, line.to_str().unwrap()), here);
        // another project now lies at the old place
        std::fs::create_dir_all(old.join(STRIP_FOLDER)).unwrap();
        std::fs::write(&line, "other").unwrap();
        assert_eq!(stored_report(&new, line.to_str().unwrap()), here);
        // an earlier combined report that is gone is not another run's file
        let earlier = old.join("output").join("f.pdf");
        assert_eq!(stored_report(&new, earlier.to_str().unwrap()), earlier);
    }

    #[test]
    fn flights_of_the_same_folder_name_keep_their_own_files() {
        let root = temp("same-name");
        let mut p = Project::create(&root.join("proyek 1"), "proyek 1").unwrap();
        for day in ["h1", "h2"] {
            p.add_flight(&flight(&root.join(day), "YS-0001")).unwrap();
        }
        let mut batch = sbet_batch(&p, &[0, 1], "ok");
        until(&mut batch, &mut p, Batch::is_finished);
        let ends = [".sbet", "_ppk", "_sbet_report.pdf", "_smrmsg.out"];
        let set = |stem: &str| ends.map(|end| format!("{stem}{end}"));
        let mut want = [set("YS-0001"), set("YS-0001_2")].concat();
        want.sort();
        assert_eq!(files(&p.dir.join("sbet")), want);

        // an earlier result of the first flight holds the name of the second
        std::fs::create_dir_all(p.output.join("YS-0001")).unwrap();
        options::set_adjust(&mut p.options, true);
        for f in &mut p.flights {
            f.trajectory = None;
        }
        joint_run(&mut p, "joint");
        assert_eq!(states(&p), [State::Done; 2]);
        assert_eq!(files(&p.output), ["YS-0001", "YS-0001_2", "YS-0001_2_2"]);
        assert_eq!(files(&p.output.join("YS-0001_2")), ["YS-0001.laz"]);
        assert_eq!(files(&p.output.join("YS-0001_2_2")), ["YS-0001_2.laz"]);
        assert_eq!(
            files(&p.dir.join(STRIP_FOLDER)),
            [
                "YS-0001_2_2_adjust.txt",
                "YS-0001_2_2_strip_report.pdf",
                "YS-0001_2_adjust.txt",
                "YS-0001_2_strip_report.pdf",
                "proyek 1_strip_report.pdf"
            ]
        );
    }

    #[test]
    fn hyphens_and_spaces_give_the_plain_layout() {
        let root = temp("layout");
        let mut p = Project::create(&root.join("proyek 1"), "proyek 1").unwrap();
        for name in ["YS-0001", "YS-0002"] {
            p.add_flight(&flight(&root, name)).unwrap();
        }
        let mut batch = sbet_batch(&p, &[0, 1], "ok");
        until(&mut batch, &mut p, Batch::is_finished);
        assert!(p.dir.join("sbet/YS-0001.sbet").is_file());
        assert!(p.dir.join("sbet/YS-0002_sbet_report.pdf").is_file());
        options::set_adjust(&mut p.options, true);
        joint_run(&mut p, "joint");
        assert!(p.output.join("YS-0002/YS-0002.laz").is_file());
        assert_eq!(
            files(&p.dir.join(STRIP_FOLDER)),
            [
                "YS-0001_adjust.txt",
                "YS-0001_strip_report.pdf",
                "YS-0002_adjust.txt",
                "YS-0002_strip_report.pdf",
                "proyek 1_strip_report.pdf"
            ]
        );
    }

    #[test]
    fn work_file_names_never_collide() {
        let names = ["a", "A", "a_2", "x.after"];
        assert_eq!(stems(names.into_iter()), ["a", "A_2", "a_2_2", "x.after_1"]);
    }
}
