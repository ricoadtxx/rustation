//! Runs the pipeline as child processes, one flight at a time.

use crate::project::{Flight, Project, State, UNFINISHED, check_flight};
use crate::yaml::FileError;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const REPORT_LINES: usize = 100;
const ERROR_LINES: usize = 20;
const LINE_CHARS: usize = 500;

/// Called from worker threads whenever there is something new to show.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What to run for one flight.
pub struct Job {
    /// Arguments of each pipeline command, run in order.
    pub steps: Vec<Vec<OsString>>,
    /// (written by the steps, final name): renamed only when every step succeeded.
    pub outputs: Vec<(PathBuf, PathBuf)>,
}

impl Job {
    /// `process` into a temporary name; the final name is one that does not exist yet.
    pub fn new(flight: &Flight, output: &Path) -> Self {
        let name = &flight.name;
        let mut last = output.join(format!("{name}.laz"));
        let mut k = 1;
        while last.exists() {
            k += 1;
            last = output.join(format!("{name}_{k}.laz"));
        }
        let temp = output.join(format!("{UNFINISHED}{name}.laz"));
        let step = vec![
            "process".into(),
            flight.folder.clone().into(),
            "-o".into(),
            temp.clone().into(),
        ];
        Self {
            steps: vec![step],
            outputs: vec![(temp, last)],
        }
    }
}

/// The pipeline command: the `rustation` binary with no console window of its own.
pub fn command(cli: &Path, rtklib: &str, args: &[OsString]) -> Command {
    let mut cmd = Command::new(cli);
    cmd.args(args);
    if !rtklib.is_empty() {
        cmd.env("RUSTATION_RTKLIB", rtklib);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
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

/// One child process, watched by a thread. Dropping it kills the child and waits for it.
struct Runner {
    cancel: Arc<AtomicBool>,
    messages: Receiver<Message>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Runner {
    fn start(mut cmd: Command, wake: Wake) -> std::io::Result<Self> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, messages) = channel();
        let flag = cancel.clone();
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let thread = std::thread::spawn(move || {
            // Both pipes are drained all the time, so the child never blocks on a full one.
            let out = std::thread::spawn(move || {
                let mut report = Vec::new();
                if let Some(out) = out {
                    lines(out, |l| {
                        if l.contains(": ") && report.len() < REPORT_LINES {
                            report.push(l);
                        }
                    });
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
                        let _ = child.kill();
                        break child.wait();
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(30)),
                    Err(e) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(e);
                    }
                }
            };
            // shortcut: a grandchild (RTKLIB, for `sbet` in 7b) would outlive the kill and hold
            // the pipes open; 7b needs a job object or process group before adding those steps.
            let report = out.join().unwrap_or_default();
            let mut error = err.and_then(|t| t.join().ok()).unwrap_or_default();
            let success = matches!(&status, Ok(s) if s.success());
            if !success && error.is_empty() {
                error.push(match status {
                    Ok(s) => s.to_string(),
                    Err(e) => e.to_string(),
                });
            }
            let _ = send.send(Message::Exit(Exit {
                success,
                cancelled,
                report,
                error,
            }));
            wake();
        });
        Ok(Self {
            cancel,
            messages,
            thread: Some(thread),
        })
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.cancel();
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
}

impl Batch {
    pub fn new(project: &mut Project, spawn: Spawner, wake: Wake) -> Self {
        for f in &mut project.flights {
            f.issues = check_flight(&f.folder);
        }
        let queue: VecDeque<usize> = (0..project.flights.len())
            .filter(|&i| {
                let f = &project.flights[i];
                f.state != State::Done && f.issues.is_empty()
            })
            .collect();
        Self {
            spawn,
            wake,
            total: queue.len(),
            queue,
            active: None,
            started: Instant::now(),
            current: 0,
            progress: None,
        }
    }

    /// (number of the running flight from 1, flights in this batch).
    pub fn position(&self) -> (usize, usize) {
        (self.current, self.total)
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
                }
            }
        }
        if let Some(e) = exit
            && let Some((mut c, _)) = self.active.take()
        {
            c.report.extend(e.report);
            c.report.truncate(REPORT_LINES);
            c.step += 1;
            saved = if e.cancelled {
                end(project, &c, State::Cancelled, Vec::new())
            } else if !e.success {
                end(project, &c, State::Failed, e.error)
            } else if c.step < c.job.steps.len() {
                self.start_step(project, c)
            } else {
                match publish(&c.job) {
                    Ok(names) => {
                        c.report.extend(names);
                        end(project, &c, State::Done, Vec::new())
                    }
                    Err(e) => {
                        // The cloud is complete: keep it under its temporary name.
                        c.job.outputs.clear();
                        end(project, &c, State::Failed, vec![e])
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

    fn start_flight(&mut self, project: &mut Project, i: usize) -> Result<(), FileError> {
        let c = Current {
            flight: i,
            job: Job::new(&project.flights[i], &project.output),
            step: 0,
            report: Vec::new(),
        };
        let flight = &mut project.flights[i];
        flight.state = State::Running;
        flight.report.clear();
        flight.error.clear();
        let saved = project.save();
        let prepared = std::fs::create_dir_all(&project.output)
            // A leftover of a crashed run is ours to remove.
            .and_then(|()| c.job.outputs.iter().try_for_each(|(temp, _)| remove(temp)));
        saved.and(match prepared {
            Ok(()) => self.start_step(project, c),
            Err(e) => end(project, &c, State::Failed, vec![e.to_string()]),
        })
    }

    fn start_step(&mut self, project: &mut Project, c: Current) -> Result<(), FileError> {
        self.progress = None;
        match Runner::start((self.spawn)(&c.job.steps[c.step]), self.wake.clone()) {
            Ok(runner) => {
                self.active = Some((c, runner));
                Ok(())
            }
            Err(e) => end(project, &c, State::Failed, vec![e.to_string()]),
        }
    }
}

fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Records how a flight ended; unfinished outputs are removed.
fn end(
    project: &mut Project,
    c: &Current,
    state: State,
    error: Vec<String>,
) -> Result<(), FileError> {
    if state != State::Done {
        for (temp, _) in &c.job.outputs {
            let _ = remove(temp);
        }
    }
    let f = &mut project.flights[c.flight];
    f.state = state;
    f.report = c.report.clone();
    f.error = error;
    project.save()
}

/// Gives the finished outputs their final names, never over an existing file.
fn publish(job: &Job) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for (temp, last) in &job.outputs {
        if last.exists() {
            return Err(format!("{}: already exists", last.display()));
        }
        std::fs::rename(temp, last).map_err(|e| format!("{}: {e}", temp.display()))?;
        let name = last.file_name().unwrap_or_default().to_string_lossy();
        names.push(format!("output: {name}"));
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        std::fs::write(&out, &mode).unwrap();
        let (mut o, mut e) = (std::io::stdout(), std::io::stderr());
        writeln!(o).unwrap();
        match mode.as_str() {
            "ok" => {
                writeln!(e, "progress: 40").unwrap();
                writeln!(o, "points_written: 7").unwrap();
            }
            "fail" => {
                writeln!(e, "error: broken input").unwrap();
                std::process::exit(1);
            }
            "noisy" => {
                for i in 0..20_000 {
                    writeln!(o, "key{i}: {}", "x".repeat(100)).unwrap();
                    writeln!(e, "noise {i} {}", "y".repeat(100)).unwrap();
                }
                std::process::exit(1);
            }
            _ => {
                writeln!(e, "progress: 12.5").unwrap();
                let beat = out.with_extension("beat");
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
                .env(OUT, args.last().unwrap());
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

    #[test]
    fn success_renames_and_never_overwrites() {
        let mut p = setup("ok", 2);
        std::fs::create_dir_all(&p.output).unwrap();
        std::fs::write(p.output.join("f0.laz"), "earlier").unwrap();
        let batch = run(&mut p, "ok");
        assert_eq!(batch.position(), (2, 2));
        assert_eq!(files(&p.output), ["f0.laz", "f0_2.laz", "f1.laz"]);
        assert_eq!(
            std::fs::read_to_string(p.output.join("f0.laz")).unwrap(),
            "earlier"
        );
        assert!(p.flights.iter().all(|f| f.state == State::Done));
        assert_eq!(
            p.flights[0].report,
            ["points_written: 7", "output: f0_2.laz"]
        );
        // Finished flights are skipped.
        assert_eq!(run(&mut p, "ok").position(), (0, 0));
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
        assert_eq!(f.report.len(), REPORT_LINES);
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

    fn running(tag: &str) -> (Project, Batch, PathBuf) {
        let mut p = setup(tag, 2);
        let mut batch = Batch::new(&mut p, spawner("sleep"), Arc::new(|| {}));
        let beat = p.output.join(format!("{UNFINISHED}f0.beat"));
        until(&mut batch, &mut p, |b| {
            b.progress() == Some(12.5) && beat.exists()
        });
        assert_eq!(p.flights[0].state, State::Running);
        (p, batch, beat)
    }

    #[test]
    fn cancel_kills_the_child_and_leaves_no_output() {
        let (mut p, mut batch, beat) = running("cancel");
        batch.cancel();
        until(&mut batch, &mut p, Batch::is_finished);
        assert_dead(&beat);
        assert_eq!(p.flights[0].state, State::Cancelled);
        assert_eq!(p.flights[1].state, State::NotStarted);
        assert!(!files(&p.output).iter().any(|f| f.ends_with(".laz")));
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

    #[test]
    fn dropping_the_batch_kills_the_child() {
        let (p, batch, beat) = running("drop");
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
        std::fs::write(p.output.join("f0.laz"), "other").unwrap();
        until(&mut batch, &mut p, Batch::is_finished);
        assert_eq!(p.flights[0].state, State::Failed);
        assert_eq!(files(&p.output), ["_unfinished_f0.laz", "f0.laz"]);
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
    fn command_building() {
        let mut p = setup("command", 1);
        p.output = p.dir.join("out put é");
        let job = Job::new(&p.flights[0], &p.output);
        let temp = p.output.join("_unfinished_f0.laz");
        assert_eq!(job.outputs, [(temp.clone(), p.output.join("f0.laz"))]);
        let cmd = command(Path::new("rustation"), "tools dir", &job.steps[0]);
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args,
            [
                "process".as_ref(),
                p.flights[0].folder.as_os_str(),
                "-o".as_ref(),
                temp.as_os_str()
            ]
        );
        let env: Vec<_> = cmd.get_envs().collect();
        assert_eq!(
            env,
            [("RUSTATION_RTKLIB".as_ref(), Some("tools dir".as_ref()))]
        );
        let plain = command(Path::new("rustation"), "", &[]);
        assert_eq!(plain.get_envs().count(), 0);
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
}
