//! Read-only view of the calibration files in a folder, read on a thread of its own.
//!
//! The values are for the screen only: no type here implements `Debug`, errors hold key paths
//! or an I/O reason, and file names are masked because they hold the serial number.

use crate::job::Wake;
use crate::options::{self, Field};
use crate::project::Project;
use rustation_parse::calib::{CameraCalibration, LidarCalibration};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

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

pub struct File {
    /// The file name, masked.
    pub name: String,
    pub content: Result<Content, String>,
}

/// Which file the pipeline would take from the folder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Use {
    /// The folder holds none: processing is refused.
    None,
    /// Exactly one: this one.
    One,
    /// More than one: the pipeline refuses the folder.
    Ambiguous,
}

/// The pipeline's rule (`find_one` of the CLI): exactly one file with the extension.
pub fn used(files: usize) -> Use {
    match files {
        0 => Use::None,
        1 => Use::One,
        _ => Use::Ambiguous,
    }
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

fn parse(kind: Kind, path: &Path) -> Result<Content, String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    match kind {
        Kind::Lidar => LidarCalibration::from_yaml(&text).map(|c| Content::Lidar(Box::new(c))),
        Kind::Camera => CameraCalibration::from_yaml(&text).map(Content::Camera),
    }
    .map_err(|e| e.to_string())
}

/// The files of `kind` directly in `folder`, by name; an I/O reason if it cannot be listed.
pub fn read(kind: Kind, folder: &Path) -> Result<Vec<File>, String> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let wanted = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(kind.extension()));
        if wanted && path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    paths.truncate(MAX_FILES);
    Ok(paths
        .iter()
        .map(|p| File {
            name: mask(&p.file_name().unwrap_or_default().to_string_lossy()),
            content: parse(kind, p),
        })
        .collect())
}

/// The folder the pipeline would take the calibration of `kind` from, and the name of the flight
/// it is that for. Without a flight it is the project's settings, where an empty field stands for
/// each flight's own folder: the first one is shown.
pub fn project_folder(
    project: &Project,
    flight: Option<usize>,
    kind: Kind,
) -> Option<(PathBuf, Option<&str>)> {
    let flight = flight.filter(|&i| i < project.flights.len());
    let values = flight.map_or_else(
        || options::canonical(&project.options),
        |i| project.effective(i),
    );
    let (field, default) = match kind {
        Kind::Lidar => (Field::CalibFolder, "LiDAR"),
        Kind::Camera => (Field::CameraFolder, "Camera"),
    };
    let typed = options::get(&values, field);
    if !typed.is_empty() {
        let path = PathBuf::from(typed);
        let name = flight.map(|i| project.flights[i].name.as_str());
        return path.is_absolute().then_some((path, name));
    }
    let of = project.flights.get(flight.unwrap_or(0))?;
    Some((
        of.folder.join("calibration").join(default),
        Some(of.name.as_str()),
    ))
}

/// What one page shows.
#[derive(Default)]
pub struct Page {
    /// A folder chosen to look at; stored nowhere.
    pub browsed: Option<PathBuf>,
    /// Which of the files is shown.
    pub selected: usize,
    asked: Option<PathBuf>,
    reading: Option<Receiver<Result<Vec<File>, String>>>,
    found: Option<Result<Vec<File>, String>>,
}

impl Page {
    /// The files of `folder` and which of them is shown, `None` while they are being read.
    /// Another folder than last time starts a read and shows its first file; this itself never
    /// touches the file system.
    pub fn files(
        &mut self,
        kind: Kind,
        folder: &Path,
        wake: impl FnOnce() -> Wake,
    ) -> Option<(&Result<Vec<File>, String>, &mut usize)> {
        if self.asked.as_deref() != Some(folder) {
            let (send, receive) = channel();
            let (path, wake) = (folder.to_owned(), wake());
            std::thread::spawn(move || {
                // the receiver is gone when another folder was asked for
                let _ = send.send(read(kind, &path));
                wake();
            });
            self.asked = Some(folder.to_owned());
            self.reading = Some(receive);
            self.found = None;
            self.selected = 0;
        }
        if let Some(found) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.reading = None;
            self.found = Some(found);
        }
        self.found.as_ref().map(|f| (f, &mut self.selected))
    }
}

/// Degrees of an angle held in radians, as shown.
pub fn degrees(rad: f64) -> String {
    format!("{:.6}", rad.to_degrees())
}

/// Metres, to 0.1 mm.
pub fn metres(m: f64) -> String {
    format!("{m:.4}")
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
    }

    #[test]
    fn the_used_file_follows_the_rule_of_the_pipeline() {
        let dir = temp("calib-view");
        std::fs::create_dir_all(dir.join("folder.profile")).unwrap();
        let count = |kind| read(kind, &dir).map(|f| used(f.len())).unwrap();
        assert_eq!(count(Kind::Lidar), Use::None);
        std::fs::write(dir.join("unit-98765.PROFILE"), profile()).unwrap();
        assert_eq!(count(Kind::Lidar), Use::One);
        assert_eq!(count(Kind::Camera), Use::None);
        let files = read(Kind::Lidar, &dir).unwrap();
        assert_eq!(files[0].name, "unit-***65.PROFILE");
        assert!(matches!(files[0].content, Ok(Content::Lidar(_))));
        std::fs::write(dir.join("z-11111.profile"), "calibration: 77.125\n").unwrap();
        assert_eq!(count(Kind::Lidar), Use::Ambiguous);
        let files = read(Kind::Lidar, &dir).unwrap();
        let Err(error) = &files[1].content else {
            panic!("a bad file is an error");
        };
        // neither the value nor the file name
        assert!(!error.contains("77") && !error.contains("11111"));
        assert!(read(Kind::Lidar, &dir.join("none")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_page_reads_off_the_caller_and_again_for_another_folder() {
        let dir = temp("calib-page");
        std::fs::write(dir.join("a.profile"), profile()).unwrap();
        let mut page = Page::default();
        let start = Instant::now();
        let wait = |page: &mut Page, folder: &Path| loop {
            if let Some((Ok(files), _)) = page.files(Kind::Lidar, folder, || Arc::new(|| {})) {
                return files.len();
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(wait(&mut page, &dir), 1);
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        assert_eq!(wait(&mut page, &dir.join("empty")), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_folder_in_effect_follows_flight_then_project_then_default() {
        let root = temp("calib-folder");
        let mut p = Project::create(&root.join("p"), "p").unwrap();
        assert!(project_folder(&p, None, Kind::Lidar).is_none());
        for name in ["a", "b"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            p.add_flight(&root.join(name)).unwrap();
        }
        let of = |p: &Project, flight, kind| {
            project_folder(p, flight, kind).map(|(f, n)| (f, n.map(str::to_owned)))
        };
        let default =
            |n: &str, k: &str| Some((root.join(n).join("calibration").join(k), Some(n.to_owned())));
        assert_eq!(of(&p, None, Kind::Lidar), default("a", "LiDAR"));
        assert_eq!(of(&p, Some(1), Kind::Camera), default("b", "Camera"));
        let typed = root.join("cal").display().to_string();
        p.options.insert(Field::CalibFolder, typed);
        assert_eq!(of(&p, None, Kind::Lidar), Some((root.join("cal"), None)));
        p.flights[1].calib = Some(crate::project::Own {
            on: true,
            values: Default::default(),
        });
        assert_eq!(of(&p, Some(1), Kind::Lidar), default("b", "LiDAR"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn values_are_shown_in_degrees_and_metres() {
        assert_eq!(degrees(std::f64::consts::FRAC_PI_2), "90.000000");
        assert_eq!(metres(-0.12345), "-0.1235");
    }
}
