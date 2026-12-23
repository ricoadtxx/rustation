//! Runs the pipeline as child processes, one flight at a time.

use crate::options::{self, Field, Values};
use crate::project::{
    CUT, Flight, OUTPUT, Project, State, UNFINISHED, check_flight, cut, view_name,
};
use crate::station::same_file;
use crate::yaml::FileError;
use std::collections::{BTreeMap, VecDeque};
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

/// Called from worker threads whenever there is something new to show.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What to run for one flight. The steps write into `temp`, a folder of this run alone, which is
/// renamed to `last` only when every step succeeded.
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
}

/// `<folder>/_unfinished_<name>_<pid>-<n>` and the first free `<folder>/<stem>[_k]`.
fn run_folders(folder: &Path, stem: &str, name: &str) -> (PathBuf, PathBuf) {
    static RUNS: AtomicU32 = AtomicU32::new(0);
    let temp = folder.join(format!(
        "{UNFINISHED}{name}_{}-{}",
        std::process::id(),
        RUNS.fetch_add(1, Ordering::Relaxed)
    ));
    let mut last = folder.join(stem);
    let mut k = 1;
    while last.exists() {
        k += 1;
        last = folder.join(format!("{stem}_{k}"));
    }
    (temp, last)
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
        refuse(&values)?;
        let name = &flight.name;
        let (temp, last) = run_folders(output, name, name);
        let file = |ext: &str| temp.join(format!("{name}{ext}")).into_os_string();
        let mut steps = Vec::new();
        let mut process = command_line("process", flight, file(".laz"));
        if let Some(args) = options::sbet_args(&values) {
            let mut sbet = command_line("sbet", flight, file(".sbet"));
            sbet.extend(args);
            sbet.push("--progress".into());
            steps.push(sbet);
            process.extend(["--trajectory".into(), file(".sbet")]);
        }
        process.extend(options::process_args(&values));
        process.extend(["--view".into(), temp.join(view_name(name)).into()]);
        let lines = flight.lines.clone().map(|rows| {
            let path = temp.join(format!("{name}_lines.txt"));
            process.extend(["--lines".into(), path.clone().into()]);
            (path, rows)
        });
        let overrides = options::override_yaml(&values).map(|yaml| {
            let path = temp.join(format!("{name}_overrides.yaml"));
            process.extend(["--overrides".into(), path.clone().into()]);
            (path, yaml)
        });
        process.push("--progress".into());
        steps.push(process);
        Ok(Self {
            steps,
            temp,
            last,
            values,
            lines,
            overrides,
            created: false,
            sbet: None,
        })
    }

    /// `rustation sbet` alone, into `folder` or, when that exists, `folder_2` and so on. `values`
    /// are the base station as an own trajectory.
    pub fn sbet(flight: &Flight, folder: &Path, values: Values) -> Result<Self, String> {
        refuse(&values)?;
        let args = options::sbet_args(&values).ok_or("settings: not an own trajectory")?;
        let (Some(parent), Some(stem)) = (folder.parent(), folder.file_name()) else {
            return Err(format!("{}: not an output folder", folder.display()));
        };
        let name = &flight.name;
        let (temp, last) = run_folders(parent, &stem.to_string_lossy(), name);
        let file = format!("{name}.sbet");
        let mut step = command_line("sbet", flight, temp.join(&file).into_os_string());
        step.extend(args);
        step.push("--progress".into());
        Ok(Self {
            steps: vec![step],
            sbet: Some(last.join(file)),
            temp,
            last,
            values,
            lines: None,
            overrides: None,
            created: false,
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

    /// Gives the finished folder its final name, never over an existing one.
    fn publish(&self) -> Result<String, String> {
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

/// How the SBET run of one flight ended: the file, or the error lines.
pub type SbetOutcome = (String, Result<PathBuf, Vec<String>>);

/// What an SBET run makes: one base station for every queued flight, each into its own folder.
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
    queue: VecDeque<usize>,
    active: Option<(Current, Runner)>,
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
        Self::of(Self::waiting(project).into(), spawn, wake)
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

    /// Flight `i` again, also when done: a new result beside the old one.
    pub fn again(project: &mut Project, i: usize, spawn: Spawner, wake: Wake) -> Self {
        let mut queue = VecDeque::new();
        if let Some(f) = project.flights.get_mut(i) {
            f.issues = check_flight(&f.folder);
            if f.issues.is_empty() {
                queue.push_back(i);
            }
        }
        Self::of(queue, spawn, wake)
    }

    /// An SBET for each of `flights`, made from the base station `values` into its folder. On
    /// success the flight uses the file.
    pub fn sbet(
        flights: Vec<(usize, PathBuf)>,
        values: Values,
        spawn: Spawner,
        wake: Wake,
    ) -> Self {
        let queue = flights.iter().map(|f| f.0).collect();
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
        self.queue.retain(|i| !flights.contains(i));
        self.total = self.queue.len();
        self
    }

    fn of(queue: VecDeque<usize>, spawn: Spawner, wake: Wake) -> Self {
        Self {
            spawn,
            wake,
            total: queue.len(),
            queue,
            active: None,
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
        self.active
            .as_ref()
            .map_or((0, 0), |(c, _)| (c.step + 1, c.job.steps.len()))
    }

    /// Cancel was asked for and the child is not gone yet.
    pub fn cancelling(&self) -> bool {
        self.cancelling && self.active.is_some()
    }

    pub fn flight(&self) -> Option<usize> {
        self.active.as_ref().map(|(c, _)| c.flight)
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
            && let Some((mut c, _)) = self.active.take()
        {
            saved = if let Some((state, error)) = c.ending.take() {
                let left = (!e.success).then(|| format!("{NOT_DELETED}{}", c.job.temp.display()));
                self.end(project, &c, state, error, left)
            } else {
                c.report.extend(e.report);
                c.step += 1;
                // a cancel can arrive just after a step ended by itself; the next one must not start
                let stop = self.cancelling && c.step < c.job.steps.len();
                if e.cancelled || (e.success && stop) {
                    self.abandon(project, c, State::Cancelled, Vec::new())
                } else if !e.success {
                    self.abandon(project, c, State::Failed, e.error)
                } else if c.step < c.job.steps.len() {
                    self.start_step(project, c)
                } else {
                    match c.job.publish() {
                        Ok(name) => {
                            if c.job.sbet.is_none() {
                                c.report.push(name);
                                let f = &mut project.flights[c.flight];
                                f.used = c.job.values.clone();
                                f.used_lines = c.job.lines.as_ref().map(|l| l.1.clone());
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
            };
        }
        while self.active.is_none()
            && let Some(i) = self.queue.pop_front()
        {
            self.current += 1;
            saved = saved.and(self.start_flight(project, i));
        }
        saved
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
        self.active = Some((c, runner));
        Ok(())
    }

    fn start_step(&mut self, project: &mut Project, c: Current) -> Result<(), FileError> {
        self.progress = None;
        match Runner::start((self.spawn)(&c.job.steps[c.step]), self.wake.clone()) {
            Ok(runner) => {
                self.active = Some((c, runner));
                Ok(())
            }
            Err(e) => self.abandon(project, c, State::Failed, vec![e.to_string()]),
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

    /// Not a test: the fake pipeline, when the test binary is re-invoked with `MODE` set.
    #[test]
    fn fake_child() {
        let Ok(mode) = std::env::var(MODE) else {
            return;
        };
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
        let targets = flights
            .iter()
            .map(|&i| (i, p.dir.join("sbet").join(&p.flights[i].name)))
            .collect();
        Batch::sbet(targets, base(), spawner(mode), Arc::new(|| {}))
    }

    #[test]
    fn an_sbet_run_is_one_sbet_command() {
        let p = setup("sbet-args", 1);
        let folder = p.dir.join("sbet").join("f0");
        let job = Job::sbet(&p.flights[0], &folder, base()).unwrap();
        assert_eq!(job.steps.len(), 1);
        let mut wanted = command_line("sbet", &p.flights[0], job.temp.join("f0.sbet").into());
        wanted.extend(["--base-llh".into(), "-1.5,100.5,10".into()]);
        wanted.push("--progress".into());
        assert_eq!(job.steps[0], wanted);
        assert_eq!(job.temp.parent(), folder.parent());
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
            let sbet = p.dir.join("sbet").join(expected).join("f0.sbet");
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
        // only the flights asked for
        assert!(p.flights[1].trajectory.is_none());
        assert_eq!(Project::open(&p.dir).unwrap().flights, p.flights);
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
        assert_eq!(files(&p.output.join("f0_2")), ["f0.laz", "f0.sbet"]);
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
        assert_eq!(batch.queue, [1]);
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
}
