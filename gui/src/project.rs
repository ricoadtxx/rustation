//! A project: a folder with `rustation-project.yaml`.

use crate::yaml::{self, FileError};
use std::path::{Path, PathBuf};
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;

pub const FILE_NAME: &str = "rustation-project.yaml";
/// Prefix of an output that is still being written.
pub const UNFINISHED: &str = "_unfinished_";
const VERSION: i64 = 1;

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

/// Why a flight folder cannot be processed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    Unreadable,
    Missing(&'static str),
    Multiple(&'static str),
}

/// Exactly one `.sbg`, `.hesai` and `.ys` in the root of the folder.
pub fn check_flight(folder: &Path) -> Vec<Issue> {
    const KINDS: [&str; 3] = ["sbg", "hesai", "ys"];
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
    /// Not saved: what [`check_flight`] found last.
    pub issues: Vec<Issue>,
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
    pub name: String,
    pub output: PathBuf,
    pub flights: Vec<Flight>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.starts_with(UNFINISHED)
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
        let file = dir.join(FILE_NAME);
        if !dir.is_absolute() {
            return Err(yaml::error(dir, "the folder must be a full path"));
        }
        if dir.to_str().is_none() {
            return Err(yaml::error(dir, "the path is not valid Unicode"));
        }
        if file.exists() {
            return Err(yaml::error(&file, "a project already exists here"));
        }
        let project = Self {
            dir: dir.to_owned(),
            name: name.to_owned(),
            output: dir.join("output"),
            flights: Vec::new(),
        };
        project.save()?;
        Ok(project)
    }

    /// Loads the project in `dir`; a flight left "running" becomes "interrupted".
    pub fn open(dir: &Path) -> Result<Self, FileError> {
        let file = dir.join(FILE_NAME);
        if !dir.is_absolute() {
            return Err(yaml::error(dir, "the folder must be a full path"));
        }
        let h = yaml::read(&file)?;
        let bad = |what: &str| yaml::error(&file, format!("{what}: missing or wrong type"));
        if yaml::get(&h, "version").and_then(Yaml::as_i64) != Some(VERSION) {
            return Err(yaml::error(&file, "unsupported project version"));
        }
        let text = |h: &Hash, k: &str| yaml::get(h, k).and_then(Yaml::as_str).map(str::to_owned);
        let name = text(&h, "name").ok_or_else(|| bad("name"))?;
        let output = PathBuf::from(text(&h, "output").ok_or_else(|| bad("output"))?);
        if !output.is_absolute() {
            return Err(yaml::error(&file, "output: not a full path"));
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
            flights.push(Flight {
                name,
                state: if state == State::Running {
                    State::Interrupted
                } else {
                    state
                },
                report: yaml::string_list(f, "report").ok_or_else(|| bad("flights.report"))?,
                error: yaml::string_list(f, "error").ok_or_else(|| bad("flights.error"))?,
                issues: check_flight(&folder),
                folder,
            });
        }
        Ok(Self {
            dir: dir.to_owned(),
            name,
            output,
            flights,
        })
    }

    pub fn save(&self) -> Result<(), FileError> {
        let path = |p: &Path| yaml::string(&p.to_string_lossy());
        let flights = self.flights.iter().map(|f| {
            let mut h = Hash::new();
            yaml::put(&mut h, "name", yaml::string(&f.name));
            yaml::put(&mut h, "folder", path(&f.folder));
            yaml::put(&mut h, "state", yaml::string(f.state.code()));
            yaml::put(&mut h, "report", yaml::strings(&f.report));
            yaml::put(&mut h, "error", yaml::strings(&f.error));
            Yaml::Hash(h)
        });
        let mut h = Hash::new();
        yaml::put(&mut h, "version", Yaml::Integer(VERSION));
        yaml::put(&mut h, "name", yaml::string(&self.name));
        yaml::put(&mut h, "output", path(&self.output));
        yaml::put(&mut h, "flights", Yaml::Array(flights.collect()));
        yaml::write(&self.dir.join(FILE_NAME), h)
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
        let base = folder
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.trim_start_matches('_'))
            .filter(|n| valid_name(n))
            .unwrap_or("flight");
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
            issues: check_flight(folder),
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
        p.flights[1].state = State::Failed;
        p.flights[1].error = vec![r#"error: C:\x\y "z": no"#.into(), "true".into(), "".into()];
        p.save().unwrap();
        assert_eq!(Project::open(&dir).unwrap(), p);
        assert!(Project::create(&dir, "again").is_err());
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
        let file = root.join(FILE_NAME);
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
            "version: 2\n".into(),
            head.clone(),
            format!("{head}flights: 3\n"),
            format!("{head}flights: [3]\n"),
            format!("{head}flights: []\n---\nb: 2\n"),
            "version: 1\nname: p\noutput: rel\nflights: []\n".into(),
            flight("../evil", "done"),
            flight("a\\b", "done"),
            flight("..", "done"),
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
}
