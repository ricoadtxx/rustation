//! The calibration files offered in the settings, read on a thread of their own, and which of
//! them processing takes.
//!
//! The values are for the screen only: no type here implements `Debug`, errors hold key paths
//! or an I/O reason, and file names and serial numbers are masked when read.

use crate::job::Wake;
use crate::probe::WakeOnDrop;
use rustation_parse::calib::{CameraCalibration, LidarCalibration};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use yaml_rust2::{Yaml, YamlLoader};

/// `parse` refuses calibration input above this; one byte more shows that a file is larger.
const MAX_BYTES: u64 = 1 << 20;
/// Most files of one folder that are read.
const MAX_FILES: usize = 50;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lidar,
    Camera,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Lidar => "profile",
            Self::Camera => "camera",
        }
    }
}

pub enum Content {
    Lidar(Box<LidarCalibration>),
    Camera(Vec<CameraCalibration>),
}

/// The descriptive strings of a file, which `parse` does not keep; empty when absent. Serial
/// numbers and names are masked here, so the plain ones are never held.
#[derive(Default)]
pub struct Meta {
    pub name: String,
    pub scanner: String,
    pub date: String,
    pub serial: String,
    pub scanner_serial: String,
}

pub struct File {
    /// For the pipeline and the project file, never for the screen.
    pub path: PathBuf,
    /// The file name without its extension, masked.
    pub name: String,
    /// It lies in the flight's own calibration folder.
    pub default: bool,
    pub content: Result<(Content, Meta), String>,
}

/// The file processing takes, as an index of `files`: without a stored path the only file of the
/// flight's own folder, with one the file it names or the only file of the folder it names (the
/// pipeline's rule, `find_one` of the CLI).
pub fn chosen(files: &[File], stored: Option<&Path>) -> Option<usize> {
    let mut found = files.iter().enumerate().filter(|(_, f)| match stored {
        Some(s) => f.path == s || f.path.parent() == Some(s),
        None => f.default,
    });
    match (found.next(), found.next()) {
        (Some((i, _)), None) => Some(i),
        _ => None,
    }
}

/// What the project stores when row `i` is chosen: nothing for the only file of the flight's own
/// folder, so that every flight keeps using its own.
pub fn to_store(files: &[File], i: usize) -> Option<&Path> {
    let file = files.get(i)?;
    let automatic = file.default && files.iter().filter(|f| f.default).count() == 1;
    (!automatic).then_some(file.path.as_path())
}

/// Every run of digits but its last two becomes `*`, so a serial number cannot be read.
pub fn mask(name: &str) -> String {
    let mut chars: Vec<char> = name.chars().collect();
    let mut digits_after = 0;
    for c in chars.iter_mut().rev() {
        if c.is_numeric() {
            if digits_after >= 2 {
                *c = '*';
            }
            digits_after += 1;
        } else {
            digits_after = 0;
        }
    }
    chars.into_iter().collect()
}

fn text_of(y: &Yaml) -> String {
    match y {
        Yaml::String(s) => s.clone(),
        Yaml::Integer(i) => i.to_string(),
        _ => String::new(),
    }
}

/// Only for text `parse` has accepted: it limits the size and refuses YAML aliases.
fn meta(kind: Kind, text: &str) -> Meta {
    let docs = YamlLoader::load_from_str(text).unwrap_or_default();
    let Some(root) = docs.first() else {
        return Meta::default();
    };
    let of = match kind {
        Kind::Lidar => root,
        Kind::Camera => &root["id"],
    };
    Meta {
        name: mask(&text_of(&of["name"])),
        // a scanner type such as "Qube 640" stays readable, a long number in it does not
        scanner: mask_path(&text_of(&of["scanner-type"])),
        date: text_of(&of["calibration-date"]),
        serial: mask(&text_of(&of["serial-number"])),
        scanner_serial: mask(&text_of(&of["scanner-serial-number"])),
    }
}

fn parse(kind: Kind, path: &Path) -> Result<(Content, Meta), String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    let content = match kind {
        Kind::Lidar => LidarCalibration::from_yaml(&text).map(|c| Content::Lidar(Box::new(c))),
        Kind::Camera => CameraCalibration::from_yaml(&text).map(Content::Camera),
    }
    .map_err(|e| e.to_string())?;
    Ok((content, meta(kind, &text)))
}

/// The files of `kind` directly in `folder`, by name; none if it cannot be listed.
fn listed(kind: Kind, folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let wanted = p
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(kind.extension()));
            wanted && p.is_file()
        })
        .collect();
    paths.sort();
    paths.truncate(MAX_FILES);
    paths
}

/// Where the offered files come from.
#[derive(Clone, Default, PartialEq)]
pub struct Sources {
    /// The calibration folder of the flight.
    pub default: Option<PathBuf>,
    /// The stored and the picked paths: files, or folders as older projects store them.
    pub extra: Vec<PathBuf>,
}

/// The files of the sources, each once. A path that is not a folder is kept as a file, so that one
/// that is gone shows why.
pub fn read(kind: Kind, sources: &Sources) -> Vec<File> {
    let mut found: Vec<(PathBuf, bool)> = sources
        .default
        .iter()
        .flat_map(|d| listed(kind, d))
        .map(|p| (p, true))
        .collect();
    for path in &sources.extra {
        let inside = if path.is_dir() {
            listed(kind, path)
        } else {
            vec![path.clone()]
        };
        for p in inside {
            if !found.iter().any(|f| f.0 == p) {
                found.push((p, false));
            }
        }
    }
    found
        .into_iter()
        .map(|(path, default)| File {
            name: mask(&path.file_stem().unwrap_or_default().to_string_lossy()),
            default,
            content: parse(kind, &path),
            path,
        })
        .collect()
}

/// The shown form of a folder path: in its last three parts, one with a run of 5 or more digits
/// (a serial) is masked like a file name.
pub fn mask_path(path: &str) -> String {
    let parts: Vec<&str> = path.split_inclusive(['/', '\\']).collect();
    let kept = parts.len().saturating_sub(3);
    let serial = |p: &str| p.split(|c: char| !c.is_numeric()).any(|run| run.len() >= 5);
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i >= kept && serial(p) {
                mask(p)
            } else {
                (*p).to_owned()
            }
        })
        .collect()
}

/// What one page shows.
#[derive(Default)]
pub struct Page {
    /// Picked in this dialog, and the stored paths: they stay in the list.
    pub extra: Vec<PathBuf>,
    /// The row shown without a project, which stores nothing.
    pub looked: Option<usize>,
    asked: Option<Sources>,
    reading: Option<Receiver<Vec<File>>>,
    /// `Some(None)`: the reading thread died.
    found: Option<Option<Vec<File>>>,
}

impl Page {
    fn receive(&mut self) {
        let Some(reading) = &self.reading else {
            return;
        };
        self.found = Some(match reading.try_recv() {
            Ok(files) => Some(files),
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return,
        });
        self.reading = None;
    }

    /// The list as last read; empty before that.
    pub fn listed(&self) -> &[File] {
        self.found
            .as_ref()
            .and_then(Option::as_deref)
            .unwrap_or_default()
    }

    /// The files of `default` and of [`Page::extra`]; `None` while they are read the first time,
    /// the previous list while they are read again. This itself never touches the file system.
    pub fn files(
        &mut self,
        kind: Kind,
        default: Option<PathBuf>,
        wake: impl FnOnce() -> Wake,
    ) -> Option<Option<&[File]>> {
        let sources = Sources {
            default,
            extra: self.extra.clone(),
        };
        if self.asked.as_ref() != Some(&sources) {
            let (send, receive) = channel();
            let (asked, wake) = (sources.clone(), wake());
            std::thread::spawn(move || {
                let _wake = WakeOnDrop(wake);
                let send = send;
                // the receiver is gone when other files were asked for
                let _ = send.send(read(kind, &asked));
            });
            self.asked = Some(sources);
            self.reading = Some(receive);
        }
        self.receive();
        self.found.as_ref().map(|f| f.as_deref())
    }
}

/// A value as shown: three decimals, a very small one with two significant digits.
pub fn shown(v: f64) -> String {
    let decimals = if v != 0.0 && v.abs() < 0.01 {
        1 - v.abs().log10().floor() as i32
    } else {
        3
    };
    format!("{v:.*}", decimals.max(0) as usize)
}

/// Degrees of an angle held in radians, as shown.
pub fn degrees(rad: f64) -> String {
    shown(rad.to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::temp;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Synthetic values only.
    fn profile() -> String {
        let beam = "boresights: [1, 2, 3]\n      lever-arms: [4, 5, 6]\n";
        let mut text = String::from(
            "calibration:\n  selected: mounting-parameters\n  mounting-parameters:\n    boresights: [1, 2, 3]\n    lever-arms: [4, 5, 6]\n  mounting-parameters-per-beam:\n",
        );
        for i in 0..32 {
            text += &format!("    {i}:\n      {beam}");
        }
        text
    }

    #[test]
    fn serials_are_masked() {
        assert_eq!(mask("Qube-123456.profile"), "Qube-****56.profile");
        assert_eq!(mask("a1_22_333.camera"), "a1_22_*33.camera");
        assert_eq!(mask("SN0007"), "SN**07");
        assert_eq!(mask("é.profile"), "é.profile");
        assert_eq!(
            mask_path(r"D:\2026\unit 123456\calibration\LiDAR"),
            r"D:\2026\unit ****56\calibration\LiDAR"
        );
        assert_eq!(mask_path("/a/block 2026/cal"), "/a/block 2026/cal");
        assert_eq!(mask_path("/u123456/a/b/c"), "/u123456/a/b/c");
    }

    fn of_folder(kind: Kind, default: &Path, extra: &[&Path]) -> Vec<File> {
        let sources = Sources {
            default: Some(default.to_owned()),
            extra: extra.iter().map(|p| p.to_path_buf()).collect(),
        };
        read(kind, &sources)
    }

    #[test]
    fn the_used_file_follows_the_rule_of_the_pipeline() {
        let dir = temp("calib-view");
        std::fs::create_dir_all(dir.join("folder.profile")).unwrap();
        assert!(of_folder(Kind::Lidar, &dir, &[]).is_empty());
        let one = dir.join("unit-98765.PROFILE");
        let text = format!(
            "serial-number: SN-98765\nscanner-type: Qube 640\ncalibration-date: 2026-01-02\n{}",
            profile()
        );
        std::fs::write(&one, text).unwrap();
        let files = of_folder(Kind::Lidar, &dir, &[&one]);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "unit-***65");
        let Ok((Content::Lidar(_), meta)) = &files[0].content else {
            panic!("a good file is read");
        };
        assert_eq!(
            (
                meta.serial.as_str(),
                meta.scanner.as_str(),
                meta.date.as_str()
            ),
            ("SN-***65", "Qube 640", "2026-01-02")
        );
        assert!(of_folder(Kind::Camera, &dir, &[]).is_empty());
        // the only file of the flight is taken without storing it
        assert_eq!(chosen(&files, None), Some(0));
        assert_eq!(to_store(&files, 0), None);
        // a second one: nothing until one is chosen, and then by its path
        let two = dir.join("z-11111.profile");
        std::fs::write(&two, "calibration: 77.125\n").unwrap();
        let files = of_folder(Kind::Lidar, &dir, &[]);
        assert_eq!(chosen(&files, None), None);
        assert_eq!(to_store(&files, 1), Some(two.as_path()));
        assert_eq!(chosen(&files, Some(&two)), Some(1));
        // a stored folder with several files is refused, like by the pipeline
        assert_eq!(chosen(&files, Some(&dir)), None);
        let Err(error) = &files[1].content else {
            panic!("a bad file is an error");
        };
        // neither the value nor the file name
        assert!(!error.contains("77") && !error.contains("11111"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_from_elsewhere_and_old_folders_are_listed() {
        let dir = temp("calib-extra");
        let [own, old] = ["own", "old"].map(|n| dir.join(n));
        for d in [&own, &old] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(own.join("a.profile"), profile()).unwrap();
        std::fs::write(old.join("b.profile"), profile()).unwrap();
        // a stored folder with one file is that file
        let files = of_folder(Kind::Lidar, &own, &[&old]);
        assert_eq!(chosen(&files, Some(&old)), Some(1));
        assert_eq!(to_store(&files, 1), Some(old.join("b.profile").as_path()));
        // back to the flight's own file
        assert_eq!(to_store(&files, 0), None);
        // a stored file that is gone stays in the list with its reason
        let gone = dir.join("gone.profile");
        let files = of_folder(Kind::Lidar, &own, &[&gone]);
        assert_eq!(chosen(&files, Some(&gone)), Some(1));
        assert!(files[1].content.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_page_reads_off_the_caller_and_again_for_another_source() {
        let dir = temp("calib-page");
        std::fs::write(dir.join("a.profile"), profile()).unwrap();
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let mut page = Page::default();
        let start = Instant::now();
        let wait = |page: &mut Page, folder: &Path, len: usize| loop {
            let files = page.files(Kind::Lidar, Some(folder.to_owned()), || Arc::new(|| {}));
            if files.flatten().is_some_and(|f| f.len() == len) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        };
        wait(&mut page, &dir, 1);
        wait(&mut page, &empty, 0);
        page.extra.push(dir.join("a.profile"));
        wait(&mut page, &empty, 1);
        // a reader that died leaves a mark, not an endless wait
        let (send, receive) = channel::<Vec<File>>();
        page.reading = Some(receive);
        drop(send);
        page.receive();
        assert!(matches!(page.found, Some(None)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn values_are_shown_with_three_decimals_or_two_digits() {
        assert_eq!(degrees(std::f64::consts::FRAC_PI_2), "90.000");
        assert_eq!(shown(-0.12345), "-0.123");
        assert_eq!(shown(0.001234), "0.0012");
        assert_eq!(shown(-0.0000056), "-0.0000056");
        assert_eq!(shown(0.0), "0.000");
    }
}
