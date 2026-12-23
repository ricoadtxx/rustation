//! A project: a folder with one project file, `<name>.rstn` (older: `rustation-project.yaml`).

use crate::edits::{self, Edit};
use crate::options::{self, Field, Group, Values};
use crate::strip_report;
use crate::yaml::{self, Content, FileError, Reason};
use std::path::{Path, PathBuf};
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;

/// The extension of a project file.
pub const EXTENSION: &str = "rstn";
/// The project file of earlier versions: still read, never written or removed.
pub const OLD_FILE_NAME: &str = "rustation-project.yaml";
/// Most `.rstn` files of one folder that are read to find the project.
const MAX_CANDIDATES: usize = 32;
/// Prefix of an output that is still being written.
pub const UNFINISHED: &str = "_unfinished_";
/// 2 added the processing options, colour included; 1 (without them) is still read.
const VERSION: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    NotStarted,
    Running,
    Done,
    Failed,
    Cancelled,
    /// Was running when the application stopped.
    Interrupted,
}

impl State {
    const ALL: [(Self, &'static str); 6] = [
        (Self::NotStarted, "not_started"),
        (Self::Running, "running"),
        (Self::Done, "done"),
        (Self::Failed, "failed"),
        (Self::Cancelled, "cancelled"),
        (Self::Interrupted, "interrupted"),
    ];

    fn code(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("", |p| p.1)
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, c)| *c == code).map(|p| p.0)
    }
}

/// Report line that stands where lines were cut.
pub const CUT: &str = "report_cut";
/// Report line that names the folder of a finished result.
pub const OUTPUT: &str = "output: ";

/// The view copy in a result folder, `<name>_view.las`.
pub(crate) fn view_name(flight: &str) -> String {
    format!("{flight}_view.las")
}

/// The first and last lines within the limits, with [`CUT`] where the middle was. The end of a
/// report holds the GCP and strip numbers, so the last line always stays.
pub(crate) fn cut(lines: &[String], max_lines: usize, max_bytes: usize) -> Vec<String> {
    let size = |l: &[String]| l.iter().map(String::len).sum::<usize>();
    if lines.len() <= max_lines && size(lines) <= max_bytes {
        return lines.to_vec();
    }
    let mut used = 0;
    let mut fits = |l: &&String| {
        used += l.len();
        used <= max_bytes / 2
    };
    let head = lines
        .iter()
        .take(max_lines / 2)
        .take_while(|l| fits(l))
        .count();
    let mut used = 0;
    let tail = lines[head..]
        .iter()
        .rev()
        .take(max_lines - max_lines / 2)
        .take_while(|l| {
            used += l.len();
            used <= max_bytes / 2
        })
        .count()
        .max(1)
        .min(lines.len() - head);
    let mut out = lines[..head].to_vec();
    out.push(CUT.to_owned());
    out.extend_from_slice(&lines[lines.len() - tail..]);
    out
}

/// Settings of one group that a flight may use instead of the project's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    /// Switched off keeps the values for later.
    pub on: bool,
    pub values: Values,
}

/// Why a flight folder cannot be processed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    Unreadable,
    Missing(&'static str),
    Multiple(&'static str),
}

/// The files that make a flight.
const KINDS: [&str; 3] = ["sbg", "hesai", "ys"];

/// What dropped paths stand for: a flight file means the folder it is in. Each folder once.
pub fn dropped_folders(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    for path in paths {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let flight_file = KINDS.iter().any(|k| ext.eq_ignore_ascii_case(k)) && path.is_file();
        let folder = match path.parent() {
            Some(parent) if flight_file => parent.to_owned(),
            _ => path,
        };
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// A path as compared between lists, without the file system: by components, and ignoring case
/// on Windows.
pub fn path_key(path: &Path) -> PathBuf {
    let path: PathBuf = path.components().collect();
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path
    }
}

/// The path given on the command line (a double click in Explorer), made absolute.
pub fn start_path(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<PathBuf> {
    let mut arg = args.nth(1).filter(|a| !a.is_empty())?;
    // Windows reads `"C:\folder\"` as `C:\folder"`; no file name holds a quote there
    if cfg!(windows)
        && let Some(cut) = arg.to_str().and_then(|a| a.strip_suffix('"'))
    {
        arg = format!("{cut}\\").into();
    }
    let arg = PathBuf::from(arg);
    let full = std::path::absolute(&arg).unwrap_or(arg);
    // without a trailing separator, as the recent projects compare text
    Some(full.components().collect())
}

/// A folder name made from a project name; empty if nothing is left of it.
pub fn safe_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_start().trim_end_matches([' ', '.']);
    // Windows reserves these also with an extension ("nul.txt")
    let stem = trimmed.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|p| {
        upper
            .strip_prefix(p)
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
    });
    if numbered || ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str()) {
        let (head, tail) = trimmed.split_at(stem.len());
        format!("{head}_{tail}")
    } else {
        trimmed.to_owned()
    }
}

/// `Documents/RUSTATION` in the user's home; empty if the home is unknown.
pub fn default_location() -> String {
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(home)
        .filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join("Documents").join("RUSTATION"))
        .and_then(|p| p.into_os_string().into_string().ok())
        .unwrap_or_default()
}

/// Exactly one `.sbg`, `.hesai` and `.ys` in the root of the folder.
pub fn check_flight(folder: &Path) -> Vec<Issue> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return vec![Issue::Unreadable];
    };
    let mut count = [0u32; 3];
    for path in entries.flatten().map(|e| e.path()) {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if let Some(i) = KINDS.iter().position(|k| ext.eq_ignore_ascii_case(k))
            && path.is_file()
        {
            count[i] += 1;
        }
    }
    KINDS
        .iter()
        .zip(count)
        .filter_map(|(&kind, n)| match n {
            0 => Some(Issue::Missing(kind)),
            1 => None,
            _ => Some(Issue::Multiple(kind)),
        })
        .collect()
}

#[derive(Debug, PartialEq)]
pub struct Flight {
    /// Unique in the project; the stem of its output file.
    pub name: String,
    pub folder: PathBuf,
    pub state: State,
    /// `key: value` lines printed by the pipeline.
    pub report: Vec<String>,
    /// Error text of the last failed run.
    pub error: Vec<String>,
    /// Trajectory settings of this flight instead of the project's.
    pub trajectory: Option<Own>,
    /// Calibration settings of this flight instead of the project's.
    pub calib: Option<Own>,
    /// Colour settings of this flight instead of the project's.
    pub color: Option<Own>,
    /// The options the last finished result was made with.
    pub used: Values,
    /// The output folder that holds that result, which the project's may no longer be.
    pub made_in: Option<PathBuf>,
    /// Not saved: what [`check_flight`] found last.
    pub issues: Vec<Issue>,
    /// What the user changed about the segments of the trajectory.
    pub edits: Vec<Edit>,
    /// The `--lines` rows the last finished result was made from; `None` if it had none.
    pub used_lines: Option<Vec<String>>,
    /// The flights the last finished result was adjusted together with, itself included; empty
    /// for a flight on its own.
    pub used_with: Vec<String>,
    /// Not saved: the rows of the next run. `None` lets the pipeline detect the lines.
    pub lines: Option<Vec<String>>,
}

impl Flight {
    /// The CRS of the report: the zone the result is in.
    pub fn epsg(&self) -> Option<u32> {
        let line = self.report.iter().rev();
        line.filter_map(|l| l.strip_prefix("crs: EPSG:"))
            .find_map(|n| n.parse().ok())
    }

    /// The folder name of a finished result that the current state is not about: a later run
    /// failed, was cancelled or still runs.
    pub fn earlier_result(&self) -> Option<&str> {
        (self.state != State::Done)
            .then(|| self.report.iter().find_map(|l| l.strip_prefix(OUTPUT)))
            .flatten()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddError {
    NotAbsolute,
    NotFolder,
    NotUnicode,
    Duplicate,
}

#[derive(Debug, PartialEq)]
pub struct Project {
    pub dir: PathBuf,
    /// The `.rstn` file in `dir` that [`Project::save`] writes.
    pub file: PathBuf,
    pub name: String,
    pub output: PathBuf,
    pub options: Values,
    pub flights: Vec<Flight>,
    /// Name of the flight last looked at; only for the view.
    pub selected: Option<String>,
    /// Not saved: set by [`Project::save`] when it had to write another file than before.
    pub moved: Option<PathBuf>,
}

/// The indices with the same GCP list as `i`, if there are two or more. `None` does not take
/// part; different GCP lists cannot be solved together.
fn partition(gcp: &[Option<String>], i: usize) -> Vec<usize> {
    let Some(Some(own)) = gcp.get(i) else {
        return Vec::new();
    };
    let same: Vec<usize> = (0..gcp.len())
        .filter(|&j| gcp[j].as_ref() == Some(own))
        .collect();
    if same.len() < 2 { Vec::new() } else { same }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !is_unfinished(name)
}

/// Starts with [`UNFINISHED`] in any case (Windows file names ignore case).
fn is_unfinished(name: &str) -> bool {
    name.get(..UNFINISHED.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(UNFINISHED))
}

fn has_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// Whether `path` is by its name a project file, ours or not.
pub fn is_project_file_name(path: &Path) -> bool {
    has_extension(path) || path.file_name().is_some_and(|n| n == OLD_FILE_NAME)
}

/// The project name, if the document is a project of ours; the types are checked when opening.
fn own_keys(doc: &Yaml) -> Option<String> {
    let h = doc.as_hash()?;
    ["version", "output", "flights"]
        .iter()
        .all(|k| yaml::get(h, k).is_some())
        .then_some(())?;
    let name = yaml::get(h, "name")?;
    Some(name.as_str().unwrap_or_default().to_owned())
}

/// `Ok(None)` for a file of someone else; `Err` when that cannot be told.
fn own_name(file: &Path) -> Result<Option<String>, FileError> {
    match yaml::inspect(file)? {
        Content::Doc(doc) => Ok(own_keys(&doc)),
        Content::Foreign => Ok(None),
        Content::Damaged(e) => Err(e),
    }
}

/// The project file of the folder `dir`: of its `.rstn` files that are ours, the one named after
/// the folder, else one named after its own project, else the first by name. Without any, the
/// file of earlier versions; beside that file, only a `.rstn` of the same project name counts.
///
/// A file that cannot be read may be the project: it is an error when it is named after the
/// folder, or when no file named after the folder or its project is found.
pub fn find(dir: &Path) -> Result<Option<PathBuf>, FileError> {
    let lower =
        |s: Option<&std::ffi::OsStr>| s.unwrap_or_default().to_string_lossy().to_lowercase();
    let folder = lower(dir.file_name());
    let entries = std::fs::read_dir(dir).map_err(|e| yaml::error(dir, e))?;
    let old = Some(dir.join(OLD_FILE_NAME)).filter(|f| f.is_file());
    let (old_name, mut unreadable) = match old.as_deref().map(own_name) {
        Some(Ok(name)) => (name, None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| has_extension(p) && !p.is_dir())
        .collect();
    files.sort_by_key(|p| {
        (
            lower(p.file_stem()) != folder,
            lower(p.file_name()),
            p.clone(),
        )
    });
    let mut first = None;
    for file in files.into_iter().take(MAX_CANDIDATES) {
        let stem = lower(file.file_stem());
        let name = match own_name(&file) {
            Ok(Some(name)) => name,
            Ok(None) => continue,
            Err(e) if stem == folder => return Err(e),
            Err(e) => {
                unreadable.get_or_insert(e);
                continue;
            }
        };
        if old_name.as_ref().is_some_and(|old| *old != name) {
            continue;
        }
        if stem == folder || stem == safe_name(&name).to_lowercase() {
            return Ok(Some(file));
        }
        first.get_or_insert(file);
    }
    match unreadable {
        Some(e) => Err(e),
        None => Ok(first.or(old)),
    }
}

/// A name for a new project file in `dir` that no file has yet.
fn new_file(dir: &Path, name: &str) -> PathBuf {
    let folder = dir.file_name().unwrap_or_default().to_string_lossy();
    let stem = [safe_name(name), safe_name(&folder)]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| "project".to_owned());
    let mut file = dir.join(format!("{stem}.{EXTENSION}"));
    let mut k = 1;
    while file.exists() {
        k += 1;
        file = dir.join(format!("{stem}-{k}.{EXTENSION}"));
    }
    file
}

/// The project file that `path`, a project folder or a project file, stands for. The old file
/// gives way to a `.rstn` of the same project.
fn locate(path: &Path) -> Result<PathBuf, FileError> {
    if !path.is_absolute() {
        return Err(yaml::fail(path, Reason::NotFullPath));
    }
    let dir = if path.is_file() {
        if !is_project_file_name(path) {
            return Err(yaml::fail(path, Reason::NoProject));
        }
        if has_extension(path) {
            return Ok(path.to_owned());
        }
        // an old file that cannot be read is not replaced by another
        own_name(path)?;
        path.parent().unwrap_or(path)
    } else {
        path
    };
    find(dir)?.ok_or_else(|| yaml::fail(dir, Reason::NoProject))
}

/// Name, flight folders and project file of the project at `path` (folder or file), for its card
/// and the past flights. It reads no flight folder. A flight without a folder gives an empty path.
pub fn summary(path: &Path) -> Result<(String, Vec<PathBuf>, PathBuf), FileError> {
    let file = locate(path)?;
    let h = yaml::read(&file)?;
    let bad = |what: &str| yaml::fail(&file, Reason::BadKey(what.to_owned()));
    let name = yaml::get(&h, "name")
        .and_then(Yaml::as_str)
        .ok_or_else(|| bad("name"))?;
    let flights = yaml::get(&h, "flights")
        .and_then(Yaml::as_vec)
        .ok_or_else(|| bad("flights"))?;
    let folder = |f: &Yaml| {
        let folder = f.as_hash().and_then(|f| yaml::get(f, "folder"));
        PathBuf::from(folder.and_then(Yaml::as_str).unwrap_or_default())
    };
    let folders = flights.iter().map(folder).collect();
    Ok((name.to_owned(), folders, file))
}

/// The name of `folder` as a flight name; none for the root of a drive.
fn base_name(folder: &Path) -> Option<&str> {
    folder
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.trim_start_matches('_'))
        .filter(|n| valid_name(n))
}

/// Folders of runs that never finished, or could not be renamed, in the output folder. They are
/// shown to the user, never removed.
pub fn leftovers(output: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(output) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_unfinished(n))
        .collect();
    names.sort();
    names
}

/// A missing key is `None`; anything but a mapping of known options to strings is an error.
fn read_values(h: &Hash, key: &str) -> Result<Option<Values>, ()> {
    let Some(map) = yaml::get(h, key) else {
        return Ok(None);
    };
    map.as_hash()
        .ok_or(())?
        .iter()
        .map(|(k, v)| {
            let k = k.as_str().ok_or(())?;
            let field = *Field::ALL.iter().find(|f| f.key() == k).ok_or(())?;
            Ok((field, v.as_str().ok_or(())?.to_owned()))
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

fn values_yaml(v: &Values) -> Yaml {
    let mut h = Hash::new();
    for (field, value) in v {
        yaml::put(&mut h, field.key(), yaml::string(value));
    }
    Yaml::Hash(h)
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

impl Project {
    /// A new project in `dir` (created if needed). Refuses a folder that already holds one.
    pub fn create(dir: &Path, name: &str) -> Result<Self, FileError> {
        if !dir.is_absolute() {
            return Err(yaml::fail(dir, Reason::NotFullPath));
        }
        if dir.to_str().is_none() {
            return Err(yaml::fail(dir, Reason::NotUnicode));
        }
        // a folder that does not exist yet holds nothing
        if !matches!(dir.try_exists(), Ok(false))
            && let Some(file) = find(dir)?
        {
            return Err(yaml::fail(&file, Reason::ProjectExists));
        }
        let mut project = Self {
            moved: None,
            dir: dir.to_owned(),
            file: new_file(dir, name),
            name: name.to_owned(),
            output: dir.join("output"),
            options: Values::new(),
            flights: Vec::new(),
            selected: None,
        };
        project.save()?;
        Ok(project)
    }

    /// Loads the project at `path`, a project folder or file; a flight left "running" becomes
    /// "interrupted".
    pub fn open(path: &Path) -> Result<Self, FileError> {
        let file = locate(path)?;
        let dir = file.parent().unwrap_or(path);
        let h = yaml::read(&file)?;
        let bad = |what: &str| yaml::fail(&file, Reason::BadKey(what.to_owned()));
        if !matches!(
            yaml::get(&h, "version").and_then(Yaml::as_i64),
            Some(1..=VERSION)
        ) {
            return Err(yaml::fail(&file, Reason::ProjectVersion));
        }
        let text = |h: &Hash, k: &str| yaml::get(h, k).and_then(Yaml::as_str).map(str::to_owned);
        let name = text(&h, "name").ok_or_else(|| bad("name"))?;
        let output = PathBuf::from(text(&h, "output").ok_or_else(|| bad("output"))?);
        if !output.is_absolute() {
            return Err(bad("output"));
        }
        let list = yaml::get(&h, "flights")
            .and_then(Yaml::as_vec)
            .ok_or_else(|| bad("flights"))?;
        let mut flights: Vec<Flight> = Vec::new();
        for item in list {
            let f = item.as_hash().ok_or_else(|| bad("flights"))?;
            let name = text(f, "name").ok_or_else(|| bad("flights.name"))?;
            // The name becomes a file name in the output folder: nothing may escape it.
            if !valid_name(&name)
                || flights
                    .iter()
                    .any(|o| o.name.to_lowercase() == name.to_lowercase())
            {
                return Err(bad("flights.name"));
            }
            let folder = PathBuf::from(text(f, "folder").ok_or_else(|| bad("flights.folder"))?);
            if !folder.is_absolute() {
                return Err(bad("flights.folder"));
            }
            let state = text(f, "state")
                .and_then(|s| State::from_code(&s))
                .ok_or_else(|| bad("flights.state"))?;
            let values =
                |key: &str| read_values(f, key).map_err(|()| bad(&format!("flights.{key}")));
            // without the flag (as first written) the settings are on
            let own = |key: &str| -> Result<Option<Own>, FileError> {
                let on = match yaml::get(f, &format!("{key}_on")) {
                    None => true,
                    Some(v) => v
                        .as_bool()
                        .ok_or_else(|| bad(&format!("flights.{key}_on")))?,
                };
                Ok(values(key)?.map(|values| Own { on, values }))
            };
            let (trajectory, calib, color) = (own("trajectory")?, own("calib")?, own("color")?);
            let used = values("used")?.unwrap_or_default();
            let made_in = text(f, "made_in").map(PathBuf::from);
            if made_in.as_ref().is_some_and(|d| !d.is_absolute()) {
                return Err(bad("flights.made_in"));
            }
            flights.push(Flight {
                trajectory,
                calib,
                color,
                used,
                made_in,
                name,
                state: if state == State::Running {
                    State::Interrupted
                } else {
                    state
                },
                report: yaml::string_list(f, "report").ok_or_else(|| bad("flights.report"))?,
                error: yaml::string_list(f, "error").ok_or_else(|| bad("flights.error"))?,
                issues: check_flight(&folder),
                edits: match yaml::get(f, "edits") {
                    None => Vec::new(),
                    Some(list) => edits::from_yaml(list).ok_or_else(|| bad("flights.edits"))?,
                },
                used_lines: match yaml::get(f, "used_lines") {
                    None => None,
                    Some(_) => Some(
                        yaml::string_list(f, "used_lines")
                            .ok_or_else(|| bad("flights.used_lines"))?,
                    ),
                },
                used_with: match yaml::get(f, "used_with") {
                    None => Vec::new(),
                    Some(_) => {
                        yaml::string_list(f, "used_with").ok_or_else(|| bad("flights.used_with"))?
                    }
                },
                lines: None,
                folder,
            });
        }
        Ok(Self {
            dir: dir.to_owned(),
            // an old file is left as it is: saving writes a `.rstn` beside it
            file: if has_extension(&file) {
                file.clone()
            } else {
                new_file(dir, &name)
            },
            name,
            output,
            options: read_values(&h, "options")
                .map_err(|()| bad("options"))?
                .unwrap_or_default(),
            flights,
            selected: text(&h, "selected"),
            moved: None,
        })
    }

    /// What the recent projects keep: the folder, or the file when the folder stands for another.
    pub fn recent_entry(&self) -> &Path {
        match find(&self.dir) {
            Ok(Some(f)) if path_key(&f) == path_key(&self.file) => &self.dir,
            // an old project that is not saved yet has no file of its own
            _ if self.file.exists() => &self.file,
            _ => &self.dir,
        }
    }

    /// Writes the project. Reports are cut as far as needed for the file to stay storable. A file
    /// that is no longer a project of ours is kept: the project goes to a free name beside it,
    /// which [`Project::moved`] then holds.
    pub fn save(&mut self) -> Result<(), FileError> {
        let exists = self.file.try_exists();
        let elsewhere = exists.map_err(|e| yaml::error(&self.file, e))?
            && !matches!(yaml::inspect(&self.file)?, Content::Doc(d) if own_keys(&d).is_some());
        let file = if elsewhere {
            new_file(&self.dir, &self.name)
        } else {
            self.file.clone()
        };
        let mut budget = usize::MAX;
        loop {
            match yaml::write(&file, self.to_yaml(budget)) {
                Err(e) if e.reason == Reason::NotStorable && budget > 0 => {
                    budget = if budget == usize::MAX {
                        1 << 20
                    } else {
                        budget / 2
                    };
                }
                done => {
                    done?;
                    if elsewhere {
                        self.moved = Some(file.clone());
                        self.file = file;
                    }
                    return Ok(());
                }
            }
        }
    }

    /// `budget`: most bytes of each report and error list.
    fn to_yaml(&self, budget: usize) -> Hash {
        let list = |l: &[String]| yaml::strings(&cut(l, usize::MAX, budget));
        let path = |p: &Path| yaml::string(&p.to_string_lossy());
        let flights = self.flights.iter().map(|f| {
            let mut h = Hash::new();
            yaml::put(&mut h, "name", yaml::string(&f.name));
            yaml::put(&mut h, "folder", path(&f.folder));
            yaml::put(&mut h, "state", yaml::string(f.state.code()));
            yaml::put(&mut h, "report", list(&f.report));
            yaml::put(&mut h, "error", list(&f.error));
            for (key, v) in [
                ("trajectory", &f.trajectory),
                ("calib", &f.calib),
                ("color", &f.color),
            ] {
                if let Some(own) = v {
                    yaml::put(&mut h, key, values_yaml(&own.values));
                    if !own.on {
                        yaml::put(&mut h, &format!("{key}_on"), Yaml::Boolean(false));
                    }
                }
            }
            yaml::put(&mut h, "used", values_yaml(&f.used));
            if let Some(dir) = &f.made_in {
                yaml::put(&mut h, "made_in", path(dir));
            }
            if !f.edits.is_empty() {
                yaml::put(&mut h, "edits", edits::to_yaml(&f.edits));
            }
            if let Some(rows) = &f.used_lines {
                yaml::put(&mut h, "used_lines", yaml::strings(rows));
            }
            if !f.used_with.is_empty() {
                yaml::put(&mut h, "used_with", yaml::strings(&f.used_with));
            }
            Yaml::Hash(h)
        });
        let mut h = Hash::new();
        yaml::put(&mut h, "version", Yaml::Integer(VERSION));
        yaml::put(&mut h, "name", yaml::string(&self.name));
        yaml::put(&mut h, "output", path(&self.output));
        yaml::put(&mut h, "options", values_yaml(&self.options));
        yaml::put(&mut h, "flights", Yaml::Array(flights.collect()));
        if let Some(name) = &self.selected {
            yaml::put(&mut h, "selected", yaml::string(name));
        }
        h
    }

    /// The names of the flights whose folders are named like that of flight `i`, itself included;
    /// empty when it is the only one.
    pub fn same_named(&self, i: usize) -> Vec<&str> {
        let base = |f: &Flight| base_name(&f.folder).map(str::to_lowercase);
        let Some(name) = self.flights.get(i).and_then(base) else {
            return Vec::new();
        };
        let same: Vec<&str> = (self.flights.iter())
            .filter(|f| base(f).as_ref() == Some(&name))
            .map(|f| f.name.as_str())
            .collect();
        if same.len() > 1 { same } else { Vec::new() }
    }

    /// The project's name as the combined strip report takes it.
    pub fn report_name(&self) -> String {
        let name = safe_name(&self.name);
        if name.is_empty() {
            "project".to_owned()
        } else {
            name
        }
    }

    /// Whether flight `i` has that name, so that the combined report needs another.
    pub fn named_like_report(&self, i: usize) -> bool {
        let name = self.report_name().to_lowercase();
        let flight = self.flights.get(i);
        flight.is_some_and(|f| f.name.to_lowercase() == name)
    }

    /// The `.laz` of the last finished result of flight `i`. Never one in an unfinished folder;
    /// whether it is still there is for the reader to find out.
    pub fn result_file(&self, i: usize) -> Option<PathBuf> {
        let f = self.flights.get(i)?;
        let folder = f.report.iter().rev().find_map(|l| l.strip_prefix(OUTPUT))?;
        // the report comes from a file: only a plain folder name of the output folder
        let output = f.made_in.as_ref().unwrap_or(&self.output);
        valid_name(folder).then(|| output.join(folder).join(format!("{}.laz", f.name)))
    }

    /// The UTM zone of the 3D view, and the flights whose results it shows: the selected one
    /// first, then those of its zone in project order. The zone is that of the selected flight's
    /// report, else `track_epsg` (its track's), else that of the first result. A selected result
    /// of unknown zone is shown alone.
    pub fn drawn_flights(
        &self,
        selected: usize,
        track_epsg: Option<u32>,
    ) -> (Option<u32>, Vec<usize>) {
        let Some(flight) = self.flights.get(selected) else {
            return (None, Vec::new());
        };
        let own = self.result_file(selected).is_some();
        let zone = flight.epsg().or(track_epsg);
        if own && flight.epsg().is_none() {
            return (zone, vec![selected]);
        }
        let results = || {
            let flights = self.flights.iter().enumerate();
            flights.filter(|&(i, _)| self.result_file(i).is_some())
        };
        let zone = zone.or_else(|| results().find_map(|(_, f)| f.epsg()));
        let others = results()
            .filter(|&(i, f)| i != selected && zone.is_some() && f.epsg() == zone)
            .map(|(i, _)| i);
        let drawn = own.then_some(selected).into_iter().chain(others);
        (zone, drawn.collect())
    }

    /// The thinned copy of that result which `process` writes for the 3D view, and the number of
    /// points of the whole cloud. `None` when the report does not give the number; the file
    /// itself may be missing (results of earlier versions).
    pub fn view_file(&self, i: usize) -> Option<(PathBuf, u64)> {
        let f = self.flights.get(i)?;
        let total = strip_report::value(&f.report, "points_written")?;
        let file = self.result_file(i)?;
        Some((file.with_file_name(view_name(&f.name)), total.parse().ok()?))
    }

    /// Whether flight `i` has a published result made with a solved strip adjustment; a failed
    /// run can leave such a report without one.
    pub fn has_strip_result(&self, i: usize) -> bool {
        let report = self.flights.get(i).map(|f| f.report.as_slice());
        report.is_some_and(strip_report::has_result) && self.result_file(i).is_some()
    }

    /// The options that processing flight `i` would use now, canonical.
    pub fn effective(&self, i: usize) -> Values {
        let Some(f) = self.flights.get(i) else {
            return Values::new();
        };
        let mut all = self.options.clone();
        for (group, own) in [
            (Group::Trajectory, &f.trajectory),
            (Group::Calibration, &f.calib),
            (Group::Color, &f.color),
        ] {
            if let Some(own) = own.as_ref().filter(|o| o.on) {
                all.retain(|k, _| k.group() != group);
                let own = own.values.iter().filter(|(k, _)| k.group() == group);
                all.extend(own.map(|(k, v)| (*k, v.clone())));
            }
        }
        let mut all = options::canonical(&all);
        // written out, so that a result records it: results from before lack it
        if options::removes_outliers(&all) {
            all.insert(Field::RemoveOutliers, "yes".into());
        }
        all
    }

    /// Whether a run of flight `i` uses strip adjustment.
    pub fn adjusts(&self, i: usize) -> bool {
        options::get(&self.effective(i), Field::Adjust) == "yes"
    }

    /// The flights whose strips are adjusted together with those of flight `i`, itself included;
    /// empty when it runs on its own. From what is known of the folders, without reading them.
    pub fn joint(&self, i: usize) -> Vec<usize> {
        self.joint_with(i, false, &[])
    }

    /// [`Project::joint`] with the flights whose folder has a problem too.
    pub fn joint_all(&self, i: usize) -> Vec<usize> {
        let all: Vec<_> = self.flights.iter().map(|f| f.name.clone()).collect();
        self.joint_with(i, false, &all)
    }

    /// [`Project::joint`] as it would be with strip adjustment switched on.
    pub fn joint_on(&self, i: usize) -> Vec<usize> {
        self.joint_with(i, true, &[])
    }

    /// Flights named in `known` take part also when their folder cannot be read now.
    fn joint_with(&self, i: usize, on: bool, known: &[String]) -> Vec<usize> {
        let gcp: Vec<Option<String>> = (0..self.flights.len())
            .map(|j| {
                let values = self.effective(j);
                let f = &self.flights[j];
                let takes_part = (f.issues.is_empty() || known.contains(&f.name))
                    && (on || options::get(&values, Field::Adjust) == "yes");
                takes_part.then(|| options::get(&values, Field::Gcp).to_owned())
            })
            .collect();
        partition(&gcp, i)
    }

    /// A finished flight whose result was made with other options, or adjusted together with
    /// other flights than it would be now.
    pub fn outdated(&self, i: usize) -> bool {
        self.flights.get(i).is_some_and(|f| {
            let mut used = options::canonical(&f.used);
            used.entry(Field::RemoveOutliers)
                .or_insert_with(|| "no".into());
            let with = || {
                let joint = self.joint_with(i, false, &f.used_with);
                joint.into_iter().map(|j| &self.flights[j].name)
            };
            f.state == State::Done
                && (used != self.effective(i) || (self.adjusts(i) && !with().eq(&f.used_with)))
        })
    }

    /// The trajectory values kept for flight `i`: its own, else the project's.
    fn trajectory_values(&self, i: usize) -> Values {
        let own = self.flights.get(i).and_then(|f| f.trajectory.as_ref());
        let values = own.map_or(&self.options, |o| &o.values);
        let same = values
            .iter()
            .filter(|(f, _)| f.group() == Group::Trajectory);
        same.map(|(f, v)| (*f, v.clone())).collect()
    }

    /// What the SBET wizard of flight `i` starts with: the base station in use (the flight's own
    /// settings, or the project's while those are off), else one the wizard kept, else the
    /// project's; always as an own trajectory.
    pub fn sbet_prefill(&self, i: usize) -> Values {
        let mut values = self.trajectory_values(i);
        let own = self.flights.get(i).and_then(|f| f.trajectory.as_ref());
        let project_in_use = !own.is_some_and(|o| o.on)
            && options::get(&self.options, Field::Source) == "own"
            && self.options.contains_key(&Field::Lat);
        if project_in_use || !values.contains_key(&Field::Lat) {
            values = self.options.clone();
            values.retain(|f, _| f.group() == Group::Trajectory);
        }
        values.remove(&Field::SbetFile);
        values.insert(Field::Source, "own".to_owned());
        values
    }

    /// Keeps the base station typed for flight `i` without changing which trajectory it uses. A
    /// flight that uses a base station already is left alone: only a made SBET replaces it.
    pub fn keep_base(&mut self, i: usize, base: &Values) {
        if options::get(&self.effective(i), Field::Source) == "own" {
            return;
        }
        let Some(f) = self.flights.get_mut(i) else {
            return;
        };
        let own = f.trajectory.get_or_insert_with(Own::default);
        let mut values = base.clone();
        for field in [Field::Source, Field::SbetFile] {
            match own.values.get(&field) {
                Some(v) => values.insert(field, v.clone()),
                None => values.remove(&field),
            };
        }
        own.values = values;
    }

    /// Flight `i` uses the SBET file from now on, as its own setting; `base` stays with it.
    pub fn use_sbet(&mut self, i: usize, base: Option<&Values>, sbet: &Path) {
        let mut values = base.cloned().unwrap_or_else(|| self.trajectory_values(i));
        values.insert(Field::Source, "file".to_owned());
        values.insert(Field::SbetFile, sbet.to_string_lossy().into_owned());
        if let Some(f) = self.flights.get_mut(i) {
            f.trajectory = Some(Own { on: true, values });
        }
    }

    /// Flight `i` uses the `.sbg` trajectory, also when the project's setting says otherwise.
    pub fn use_sbg(&mut self, i: usize) {
        let mut values = self.trajectory_values(i);
        values.remove(&Field::Source);
        values.remove(&Field::SbetFile);
        if let Some(f) = self.flights.get_mut(i) {
            f.trajectory = Some(Own { on: true, values });
        }
    }

    /// Adds a flight folder, also one with [`Issue`]s. Does not save.
    pub fn add_flight(&mut self, folder: &Path) -> Result<(), AddError> {
        if !folder.is_absolute() {
            return Err(AddError::NotAbsolute);
        }
        if folder.to_str().is_none() {
            return Err(AddError::NotUnicode);
        }
        if !folder.is_dir() {
            return Err(AddError::NotFolder);
        }
        if self.flights.iter().any(|f| same_folder(&f.folder, folder)) {
            return Err(AddError::Duplicate);
        }
        let base = base_name(folder).unwrap_or("flight");
        let taken = |n: &str| {
            self.flights
                .iter()
                .any(|f| f.name.to_lowercase() == n.to_lowercase())
        };
        let mut name = base.to_owned();
        let mut k = 1;
        while taken(&name) {
            k += 1;
            name = format!("{base}_{k}");
        }
        self.flights.push(Flight {
            name,
            folder: folder.to_owned(),
            state: State::NotStarted,
            report: Vec::new(),
            error: Vec::new(),
            trajectory: None,
            calib: None,
            color: None,
            used: Values::new(),
            made_in: None,
            issues: check_flight(folder),
            edits: Vec::new(),
            used_lines: None,
            used_with: Vec::new(),
            lines: None,
        });
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh folder per test, under the system temp folder.
    pub(crate) fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustation-gui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn confusing_names_are_found_while_they_last() {
        let root = temp("confusing");
        let mut p = Project::create(&root.join("proyek 1"), "proyek 1").unwrap();
        for name in ["YS-0001", "YS-0002"] {
            p.add_flight(&flight(&root.join("h1"), name)).unwrap();
        }
        let clear = |p: &Project| {
            (0..p.flights.len()).all(|i| p.same_named(i).is_empty() && !p.named_like_report(i))
        };
        assert!(clear(&p));
        p.add_flight(&flight(&root.join("h2"), "ys-0001")).unwrap();
        assert_eq!(p.same_named(0), ["YS-0001", "ys-0001_2"]);
        assert_eq!(p.same_named(2), p.same_named(0));
        assert!(p.same_named(1).is_empty());
        p.flights.remove(0);
        assert!(clear(&p));
        // the roots of two drives have no name to change
        for f in &mut p.flights {
            f.folder = PathBuf::from("/");
        }
        assert!(clear(&p));
        p.name = "Ys-0002".to_owned();
        assert!(p.named_like_report(0) && !p.named_like_report(1));
        p.name = "proyek 1".to_owned();
        assert!(clear(&p));
    }

    #[test]
    fn project_names_become_folder_names() {
        for (typed, folder) in [
            ("Block A", "Block A"),
            (" a<b>c:d\"e/f\\g|h?i*j\tk ", "a_b_c_d_e_f_g_h_i_j_k"),
            ("name. . ", "name"),
            ("..", ""),
            ("   ", ""),
            ("CON", "CON_"),
            ("nul.txt", "nul_.txt"),
            ("Com7", "Com7_"),
            ("COM0", "COM0"),
            ("Console", "Console"),
            ("Survei é", "Survei é"),
        ] {
            assert_eq!(safe_name(typed), folder, "{typed:?}");
        }
    }

    #[test]
    fn dropped_flight_files_stand_for_their_folder() {
        let root = temp("dropped");
        let dir = flight(&root, "f");
        let other = root.join("notes.txt");
        std::fs::write(&other, "").unwrap();
        let files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        let dropped = [files, vec![dir.clone(), other.clone()]].concat();
        assert_eq!(dropped_folders(dropped), [dir, other]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_view_holds_the_results_of_one_zone_with_the_selected_one_first() {
        let root = temp("drawn");
        let mut p = Project::create(&root.join("p"), "p").unwrap();
        for name in ["a", "b", "c", "d", "e"] {
            p.add_flight(&flight(&root, name)).unwrap();
        }
        let done = |crs: Option<u32>| {
            let crs = crs.map(|c| format!("crs: EPSG:{c}"));
            crs.into_iter()
                .chain([format!("{OUTPUT}run")])
                .collect::<Vec<_>>()
        };
        // two zones, one result of unknown zone, one flight without a result
        p.flights[0].report = done(Some(32_601));
        p.flights[1].report = done(Some(32_602));
        p.flights[2].report = done(Some(32_601));
        p.flights[3].report = done(None);
        assert_eq!(p.drawn_flights(2, None), (Some(32_601), vec![2, 0]));
        assert_eq!(p.drawn_flights(1, Some(32_601)), (Some(32_602), vec![1]));
        assert_eq!(p.drawn_flights(3, Some(32_601)), (Some(32_601), vec![3]));
        assert_eq!(p.drawn_flights(3, None), (None, vec![3]));
        // no result of its own: the zone of its track, else of the first result
        assert_eq!(p.drawn_flights(4, Some(32_602)), (Some(32_602), vec![1]));
        assert_eq!(p.drawn_flights(4, None), (Some(32_601), vec![0, 2]));
        assert_eq!(p.drawn_flights(9, None), (None, vec![]));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_project_is_saved_as_rstn_named_after_it() {
        let root = temp("rstn");
        let p = Project::create(&root.join("a"), "Blok é: #1").unwrap();
        assert_eq!(p.file, root.join("a").join("Blok é_ #1.rstn"));
        assert_eq!(Project::open(&p.file).unwrap(), p);
        assert_eq!(Project::open(&p.dir).unwrap(), p);
        assert_eq!(p.recent_entry(), p.dir);
        assert!(Project::create(&p.dir, "other").is_err());
        let empty = Project::create(&root.join("b"), "..").unwrap();
        assert_eq!(empty.file, root.join("b").join("b.rstn"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_old_file_opens_and_stays_as_it_was() {
        let root = temp("oldfile");
        let dir = root.join("Block A");
        let written = Project::create(&dir, "Block A").unwrap();
        let old = dir.join(OLD_FILE_NAME);
        std::fs::rename(&written.file, &old).unwrap();
        let bytes = std::fs::read(&old).unwrap();
        assert!(Project::create(&dir, "again").is_err());
        let mut p = Project::open(&dir).unwrap();
        assert_eq!(Project::open(&old).unwrap(), p);
        assert!(!p.file.exists(), "opening writes nothing");
        assert_eq!(p.recent_entry(), dir);
        p.selected = Some("changed".into());
        p.save().unwrap();
        p.save().unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), bytes);
        // both present: the `.rstn` wins, also when the old file is picked
        assert_eq!(Project::open(&dir).unwrap().selected, p.selected);
        assert_eq!(Project::open(&old).unwrap().selected, p.selected);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_foreign_rstn_is_neither_a_project_nor_overwritten() {
        let root = temp("foreign");
        let dir = root.join("Block A");
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("Block A.rstn");
        let text = "Title\n=====\n\nSomeone else's text: *not* YAML.\n";
        std::fs::write(&doc, text).unwrap();
        assert_eq!(find(&dir).unwrap(), None);
        for path in [&dir, &doc] {
            assert!(Project::open(path).is_err());
        }
        let p = Project::create(&dir, "Block A").unwrap();
        assert_eq!(p.file, dir.join("Block A-2.rstn"));
        assert_eq!(Project::open(&dir).unwrap(), p);
        // the same when an old project moves to the new file
        std::fs::rename(&p.file, dir.join(OLD_FILE_NAME)).unwrap();
        let moved = Project::open(&dir).unwrap();
        assert_eq!(moved.file, p.file);
        // a file that took the name meanwhile
        let mut moved = moved;
        std::fs::write(&moved.file, text).unwrap();
        moved.save().unwrap();
        assert_eq!(moved.moved, Some(dir.join("Block A-3.rstn")));
        assert_eq!(std::fs::read_to_string(&doc).unwrap(), text);
        assert_eq!(std::fs::read_to_string(&p.file).unwrap(), text);
        assert_eq!(Project::open(&dir).unwrap().file, moved.file);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_passed_over() {
        let root = temp("unreadable");
        let dir = root.join("Block A");
        let p = Project::create(&dir, "Block A").unwrap();
        let old = dir.join(OLD_FILE_NAME);
        std::fs::copy(&p.file, &old).unwrap();
        for bad in ["version: 2\nname: [", "", "\0\0\0"] {
            std::fs::write(&p.file, bad).unwrap();
            assert!(find(&dir).is_err(), "{bad:?}");
            assert!(Project::open(&dir).is_err(), "{bad:?}");
            assert!(Project::open(&old).is_err(), "{bad:?}");
            let refused = Project::create(&dir, "new").unwrap_err().reason;
            assert!(matches!(refused, Reason::Other(_)), "{refused:?}");
        }
        // without the old file it is no "no project" either
        std::fs::remove_file(&old).unwrap();
        assert!(matches!(
            Project::open(&dir).unwrap_err().reason,
            Reason::Other(_)
        ));
        // a damaged file under another name does not block the project of the folder
        std::fs::remove_file(&p.file).unwrap();
        let mut p = Project::create(&dir, "Block A").unwrap();
        let other = dir.join("notes.rstn");
        std::fs::write(&other, "version: [").unwrap();
        assert_eq!(find(&dir).unwrap(), Some(p.file.clone()));
        // the open project's own file got damaged: saved beside it
        let first = p.file.clone();
        std::fs::write(&first, "version: [").unwrap();
        p.save().unwrap();
        assert_eq!(p.moved.as_deref(), Some(p.file.as_path()));
        assert_ne!(p.file, first);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "version: [");
        assert_eq!(p.recent_entry(), p.file);
        assert_eq!(Project::open(&p.file).unwrap().name, "Block A");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_project_file_gives_the_system_error() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = temp("locked");
        let mut p = Project::create(&root.join("a"), "a").unwrap();
        std::fs::copy(&p.file, p.dir.join(OLD_FILE_NAME)).unwrap();
        let mut options = std::fs::OpenOptions::new();
        let held = options.read(true).share_mode(0).open(&p.file).unwrap();
        assert!(Project::open(&p.dir).is_err());
        assert!(matches!(p.save().unwrap_err().reason, Reason::Other(_)));
        assert_eq!(p.moved, None);
        drop(held);
        p.save().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn another_project_does_not_hide_the_old_file() {
        let root = temp("hidden");
        let dir = root.join("Block A");
        let other = Project::create(&dir, "Block A").unwrap();
        let elsewhere = Project::create(&root.join("b"), "old one").unwrap();
        let old = dir.join(OLD_FILE_NAME);
        std::fs::copy(&elsewhere.file, &old).unwrap();
        assert_eq!(find(&dir).unwrap(), Some(old.clone()));
        for path in [&dir, &old] {
            assert_eq!(Project::open(path).unwrap().name, "old one");
        }
        // the other one still opens by its file, and is remembered as that file
        assert_eq!(
            Project::open(&other.file).unwrap().recent_entry(),
            other.file
        );
        let mut p = Project::open(&old).unwrap();
        p.save().unwrap();
        assert_eq!(p.file, dir.join("old one.rstn"));
        assert_eq!(find(&dir).unwrap(), Some(p.file.clone()));
        assert_eq!(Project::open(&dir).unwrap(), p);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn several_project_files_and_the_exact_one() {
        let root = temp("several");
        let dir = root.join("Block A");
        let p = Project::create(&dir, "Block A").unwrap();
        let other = dir.join("AAA copy.RSTN");
        std::fs::copy(&p.file, &other).unwrap();
        assert_eq!(find(&dir).unwrap(), Some(p.file.clone()));
        let exact = Project::open(&other).unwrap();
        assert_eq!(exact.file, other);
        // the folder stands for another file, so the recent projects keep this one
        assert_eq!(exact.recent_entry(), other);
        assert_eq!(summary(&other).unwrap().2, other);
        std::fs::remove_file(&p.file).unwrap();
        assert_eq!(find(&dir).unwrap(), Some(other.clone()));
        let yaml = dir.join("notes.yaml");
        std::fs::copy(&other, &yaml).unwrap();
        assert_eq!(Project::open(&yaml).unwrap_err().reason, Reason::NoProject);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_argument_at_start_is_made_absolute() {
        let args = |a: &[&str]| start_path(a.iter().map(Into::into));
        assert_eq!(args(&["gui.exe"]), None);
        assert_eq!(args(&["gui.exe", ""]), None);
        let here = std::env::current_dir().unwrap();
        let name = "a folder é/Blok.rstn";
        assert_eq!(args(&["gui.exe", name, "x"]), Some(here.join(name)));
        let full = here.join(name);
        assert_eq!(args(&["gui.exe", full.to_str().unwrap()]), Some(full));
        // what Windows makes of a quoted folder that ends in a backslash
        #[cfg(windows)]
        for (typed, path) in [(r#"C:\a b\c""#, r"C:\a b\c"), (r#"C:""#, r"C:\")] {
            assert_eq!(args(&["gui.exe", typed]), Some(path.into()));
        }
    }

    /// A folder that passes [`check_flight`].
    pub(crate) fn flight(parent: &Path, name: &str) -> PathBuf {
        let dir = parent.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["a.sbg", "a.HESAI", "a.ys"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        dir
    }

    #[test]
    fn round_trip_with_spaces_and_non_ascii_names() {
        let root = temp("roundtrip");
        let dir = root.join("Proyek Ünïcode 測量");
        let mut p = Project::create(&dir, "nama: \"aneh\" #1\n'baris'").unwrap();
        p.add_flight(&flight(&root, "terbang satu é")).unwrap();
        p.add_flight(&flight(&root.join("lain"), "terbang satu é"))
            .unwrap();
        assert_eq!(p.flights[1].name, "terbang satu é_2");
        p.flights[0].state = State::Done;
        p.flights[0].report = vec!["points_written: 10".into(), "crs: EPSG:1".into()];
        p.flights[0].made_in = Some(root.join("hasil é"));
        p.flights[1].state = State::Failed;
        p.flights[1].error = vec![r#"error: C:\x\y "z": no"#.into(), "true".into(), "".into()];
        p.flights[0].edits = vec![Edit {
            at: rustation_time::GpsTime::from_ns(1_450_000_000_123_456_789),
            kind: None,
            start: None,
            end: None,
            skip: true,
            ranged: false,
        }];
        p.flights[0].used_lines = Some(vec!["1.000000001 2.000000000".into()]);
        p.options.insert(Field::Source, "own".into());
        p.options.insert(Field::BaseName, "BM_01".into());
        p.save().unwrap();
        assert_eq!(Project::open(&dir).unwrap(), p);
        p.flights[0].report = vec!["adjust: solved".into()];
        assert!(!p.has_strip_result(0));
        p.flights[0].report.push("output: f".into());
        assert!(p.has_strip_result(0));
        assert!(Project::create(&dir, "again").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn options_are_stored_and_version_1_still_opens() {
        let root = temp("options");
        let abs = root.to_string_lossy().replace('\\', "/");
        std::fs::write(
            root.join(OLD_FILE_NAME),
            format!("version: 1\nname: p\noutput: '{abs}'\nflights:\n- name: f\n  folder: '{abs}'\n  state: done\n"),
        )
        .unwrap();
        let mut p = Project::open(&root).unwrap();
        assert!(p.options.is_empty() && p.flights[0].used.is_empty());
        // made before outliers were removed: to be processed again, and opening writes nothing
        assert!(p.outdated(0));
        assert!(!root.join("p.rstn").exists());
        options::set_remove_outliers(&mut p.options, false);
        assert!(!p.outdated(0));
        assert!(options::process_args(&p.effective(0)).is_empty());
        options::set_remove_outliers(&mut p.options, true);
        assert_eq!(
            options::process_args(&p.effective(0)),
            ["--remove-outliers"]
        );
        p.flights[0].used = p.effective(0);
        assert!(!p.outdated(0));
        options::set_remove_outliers(&mut p.options, false);
        assert!(p.outdated(0));
        options::set_remove_outliers(&mut p.options, true);

        // a field without effect does not make the result old
        p.options.insert(Field::Lat, "1".into());
        assert!(!p.outdated(0));
        p.options.insert(Field::ScanAngle, "30".into());
        assert!(p.outdated(0));
        p.flights[0].used = p.effective(0);
        assert!(!p.outdated(0));

        // the flight's own settings replace the whole group, and only that group
        p.options.insert(Field::Source, "own".into());
        let own = |values| Some(Own { on: true, values });
        p.flights[0].trajectory = own(Values::new());
        p.flights[0].calib = own(Values::from([(Field::CalibFolder, "c \"x\" #".into())]));
        assert_eq!(
            p.effective(0),
            Values::from([
                (Field::CalibFolder, "c \"x\" #".into()),
                (Field::ScanAngle, "30".into()),
                (Field::RemoveOutliers, "yes".into())
            ])
        );
        p.save().unwrap();
        let q = Project::open(&root).unwrap();
        assert_eq!(q.options, p.options);
        assert_eq!(q.flights, p.flights);

        let text = std::fs::read_to_string(&p.file).unwrap();
        for bad in ["\"nonsense\": \"x\"", "\"scan_angle_deg\": [1]"] {
            let changed = text.replacen("\"scan_angle_deg\": \"30\"", bad, 1);
            assert_ne!(changed, text);
            std::fs::write(&p.file, changed).unwrap();
            assert!(Project::open(&root).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn back_to_the_sbg_trajectory_over_a_project_wide_setting() {
        let root = temp("back-to-sbg");
        let mut p = Project::create(&root, "p").unwrap();
        p.add_flight(&flight(&root, "a")).unwrap();
        p.add_flight(&flight(&root, "b")).unwrap();
        for source in ["own", "file"] {
            p.options = Values::from([
                (Field::Source, source.into()),
                (Field::Lat, "1".into()),
                (Field::SbetFile, "s".into()),
            ]);
            p.flights[0].trajectory = None;
            p.use_sbg(0);
            assert_eq!(options::get(&p.effective(0), Field::Source), "", "{source}");
            assert_eq!(options::get(&p.effective(1), Field::Source), source);
            assert_eq!(options::get(&p.sbet_prefill(0), Field::Lat), "1");
        }
        // keeping a base station does not change the choice
        let base = Values::from([(Field::Source, "own".into()), (Field::Lat, "2".into())]);
        for i in [0, 1] {
            let before = p.effective(i);
            p.keep_base(i, &base);
            assert_eq!(p.effective(i), before);
            assert_eq!(options::get(&p.sbet_prefill(i), Field::Lat), "2");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_base_station_in_use_is_offered_and_not_replaced_before_success() {
        let root = temp("base-in-use");
        let mut p = Project::create(&root, "p").unwrap();
        p.add_flight(&flight(&root, "a")).unwrap();
        let station =
            |lat: &str| Values::from([(Field::Source, "own".into()), (Field::Lat, lat.into())]);
        // the flight's own settings are off and the project's base station is in use
        p.flights[0].trajectory = Some(Own {
            on: false,
            values: station("1"),
        });
        p.options = station("2");
        assert_eq!(options::get(&p.sbet_prefill(0), Field::Lat), "2");
        for on in [false, true] {
            if let Some(own) = &mut p.flights[0].trajectory {
                own.on = on;
            }
            let before = p.effective(0);
            p.keep_base(0, &station("3"));
            assert_eq!(p.effective(0), before, "{on}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn colour_settings_are_stored_per_project_and_flight() {
        let root = temp("colour");
        let mut p = Project::create(&root, "p").unwrap();
        for name in ["a", "b"] {
            p.add_flight(&flight(&root, name)).unwrap();
        }
        // a project from before the colour settings keeps its results current
        p.flights[0].state = State::Done;
        p.flights[0].used = p.effective(0);
        p.save().unwrap();
        assert!(!Project::open(&root).unwrap().outdated(0));

        p.options.insert(Field::ColorSource, "ortho".into());
        p.options.insert(Field::OrthoFile, "C:/Peta é/o.tif".into());
        assert!(p.outdated(0));
        p.flights[0].used = p.effective(0);
        p.flights[1].color = Some(Own {
            on: true,
            values: Values::from([(Field::ColorSource, "photos".into())]),
        });
        assert_eq!(
            p.effective(1),
            Values::from([
                (Field::RemoveOutliers, "yes".into()),
                (Field::ColorSource, "photos".into())
            ])
        );
        p.save().unwrap();
        let q = Project::open(&root).unwrap();
        assert_eq!((&q.options, &q.flights), (&p.options, &p.flights));
        p.flights[1].color.as_mut().unwrap().on = false;
        assert_eq!(p.effective(1), p.effective(0));
        p.save().unwrap();
        assert_eq!(Project::open(&root).unwrap().flights, p.flights);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn settings_switched_off_are_kept() {
        let root = temp("off");
        let abs = root.to_string_lossy().replace('\\', "/");
        // version 2 as first written: no flag means on
        std::fs::write(
            root.join(OLD_FILE_NAME),
            format!("version: 2\nname: p\noutput: '{abs}'\nflights:\n- name: f\n  folder: '{abs}'\n  state: done\n  calib: {{scan_angle_deg: '1', calib_folder: c}}\n"),
        )
        .unwrap();
        let mut p = Project::open(&root).unwrap();
        assert!(p.flights[0].calib.as_ref().is_some_and(|o| o.on));
        assert_eq!(p.effective(0).get(&Field::CalibFolder).unwrap(), "c");
        p.flights[0].calib.as_mut().unwrap().on = false;
        assert_eq!(
            p.effective(0),
            Values::from([(Field::RemoveOutliers, "yes".into())])
        );
        p.save().unwrap();
        let q = Project::open(&root).unwrap();
        assert_eq!(q.flights, p.flights);
        assert_eq!(q.flights[0].calib.as_ref().unwrap().values.len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn long_reports_are_cut_and_never_make_the_project_unsavable() {
        let lines: Vec<String> = (0..10).map(|i| format!("k{i}: v")).collect();
        assert_eq!(cut(&lines, 10, 1000), lines);
        assert_eq!(
            cut(&lines, 4, 1000),
            ["k0: v", "k1: v", CUT, "k8: v", "k9: v"]
        );
        assert_eq!(cut(&lines, 10, 0), [CUT, "k9: v"]);

        let root = temp("big");
        let mut p = Project::create(&root, "p").unwrap();
        for i in 0..20 {
            p.add_flight(&flight(&root, &format!("f{i}"))).unwrap();
            p.flights[i].report = (0..2000)
                .map(|k| format!("k{k}: {}", "é".repeat(200)))
                .collect();
        }
        p.save().unwrap();
        let q = Project::open(&root).unwrap();
        for f in &q.flights {
            assert!(f.report.contains(&CUT.to_owned()));
            assert!(f.report.last().unwrap().starts_with("k1999: "));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn running_becomes_interrupted_on_open() {
        let root = temp("interrupted");
        let mut p = Project::create(&root, "p").unwrap();
        p.add_flight(&flight(&root, "f")).unwrap();
        p.flights[0].state = State::Running;
        p.save().unwrap();
        let q = Project::open(&root).unwrap();
        assert_eq!(q.flights[0].state, State::Interrupted);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn flight_problems_and_refused_folders() {
        let root = temp("import");
        let mut p = Project::create(&root, "p").unwrap();
        let f = flight(&root, "f");
        std::fs::write(f.join("b.sbg"), "").unwrap();
        std::fs::remove_file(f.join("a.ys")).unwrap();
        p.add_flight(&f).unwrap();
        assert_eq!(
            p.flights[0].issues,
            [Issue::Multiple("sbg"), Issue::Missing("ys")]
        );
        assert_eq!(p.add_flight(&f.join(".")), Err(AddError::Duplicate));
        assert_eq!(p.add_flight(&root.join("none")), Err(AddError::NotFolder));
        assert_eq!(
            p.add_flight(Path::new("relative")),
            Err(AddError::NotAbsolute)
        );
        assert_eq!(check_flight(&root.join("none")), [Issue::Unreadable]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_files_are_errors() {
        let root = temp("malformed");
        let file = root.join(OLD_FILE_NAME);
        let abs = root.to_string_lossy().replace('\\', "/");
        let head = format!("version: 1\nname: p\noutput: '{abs}'\n");
        let flight = |name: &str, state: &str| {
            format!("{head}flights:\n- name: '{name}'\n  folder: '{abs}'\n  state: {state}\n")
        };
        std::fs::write(&file, flight("ok", "done")).unwrap();
        assert!(Project::open(&root).is_ok());
        let deep = "[".repeat(100_000);
        let bad = [
            String::new(),
            "[".into(),
            "just text".into(),
            "a: &x [1]\nb: *x\n".into(),
            deep,
            "version: 3\n".into(),
            head.clone(),
            format!("{head}flights: 3\n"),
            format!("{head}flights: [3]\n"),
            format!("{head}flights: []\n---\nb: 2\n"),
            "version: 1\nname: p\noutput: rel\nflights: []\n".into(),
            flight("../evil", "done"),
            flight("a\\b", "done"),
            flight("..", "done"),
            flight("_UnFinished_x", "done"),
            flight("ok", "finished"),
            format!("{}  report: [1]\n", flight("ok", "done")),
        ];
        for src in bad {
            std::fs::write(&file, &src).unwrap();
            let head: String = src.chars().take(60).collect();
            assert!(Project::open(&root).is_err(), "{head}");
        }
        std::fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
        assert!(Project::open(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn different_gcp_lists_are_solved_apart() {
        let gcp = |s: &str| Some(s.to_owned());
        let lists = [gcp("a"), gcp("b"), gcp("a"), None, gcp("c")];
        assert_eq!(partition(&lists, 0), [0, 2]);
        assert_eq!(partition(&lists, 2), [0, 2]);
        for alone in [1, 3, 4, 9] {
            assert!(partition(&lists, alone).is_empty());
        }
    }

    #[test]
    fn another_set_of_flights_makes_an_adjusted_result_old() {
        let root = temp("joint-outdated");
        let mut p = Project::create(&root, "p").unwrap();
        options::set_adjust(&mut p.options, true);
        p.add_flight(&flight(&root, "a")).unwrap();
        p.flights[0].state = State::Done;
        p.flights[0].used = p.effective(0);
        assert!(!p.outdated(0));
        p.save().unwrap();
        // a file without the key, as from earlier versions
        assert!(
            Project::open(&root).unwrap().flights[0]
                .used_with
                .is_empty()
        );
        p.add_flight(&flight(&root, "b")).unwrap();
        assert_eq!(p.joint(0), [0, 1]);
        assert!(p.outdated(0));
        p.flights[0].used_with = vec!["a".into(), "b".into()];
        assert!(!p.outdated(0));
        p.save().unwrap();
        assert_eq!(Project::open(&root).unwrap(), p);
        // a drive that is not there now changes no result
        std::fs::remove_dir_all(root.join("b")).unwrap();
        let away = Project::open(&root).unwrap();
        assert!(!away.flights[1].issues.is_empty() && !away.outdated(0));
        p.flights.remove(1);
        assert!(p.outdated(0));
        std::fs::remove_dir_all(root).unwrap();
    }
}
