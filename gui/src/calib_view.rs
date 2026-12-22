//! Read-only view of the calibration files in a folder, read on a thread of its own.
//!
//! The values are for the screen only: no type here implements `Debug`, errors hold key paths
//! or an I/O reason, and file names are masked because they hold the serial number.

use crate::job::Wake;
use crate::options::{self, Field};
use crate::probe::WakeOnDrop;
use crate::project::Project;
use rustation_parse::calib::{CameraCalibration, LidarCalibration};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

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

/// The folder of the calibration that the settings of a project point to.
pub struct InEffect<'a> {
    pub folder: PathBuf,
    /// The flight it is the folder for; `None` for a folder typed for the whole project.
    pub flight: Option<&'a str>,
    /// `false` for the camera when photos are not the colour source.
    pub used: bool,
}

/// The folder the pipeline would take the calibration of `kind` from. Without a flight it is the
/// project's settings, where an empty field stands for each flight's own folder: the first one is
/// shown.
pub fn project_folder(
    project: &Project,
    flight: Option<usize>,
    kind: Kind,
) -> Option<InEffect<'_>> {
    let flight = flight.filter(|&i| i < project.flights.len());
    let mut values = flight.map_or_else(
        || options::canonical(&project.options),
        |i| project.effective(i),
    );
    let used = kind == Kind::Lidar || options::get(&values, Field::ColorSource) == "photos";
    if !used {
        // the typed camera folder is dropped with the source: take it from what was typed
        let own = flight.and_then(|i| project.flights[i].color.as_ref());
        let mut raw = own
            .filter(|o| o.on)
            .map_or(&project.options, |o| &o.values)
            .clone();
        raw.insert(Field::ColorSource, "photos".into());
        values = options::canonical(&raw);
    }
    let (field, default) = match kind {
        Kind::Lidar => (Field::CalibFolder, "LiDAR"),
        Kind::Camera => (Field::CameraFolder, "Camera"),
    };
    let typed = options::get(&values, field);
    if !typed.is_empty() {
        let folder = PathBuf::from(typed);
        let flight = flight.map(|i| project.flights[i].name.as_str());
        return folder.is_absolute().then_some(InEffect {
            folder,
            flight,
            used,
        });
    }
    let of = project.flights.get(flight.unwrap_or(0))?;
    Some(InEffect {
        folder: of.folder.join("calibration").join(default),
        flight: Some(of.name.as_str()),
        used,
    })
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
    /// A folder chosen to look at; stored nowhere.
    pub browsed: Option<PathBuf>,
    /// Which of the files is shown.
    pub selected: usize,
    asked: Option<PathBuf>,
    reading: Option<Receiver<Result<Vec<File>, String>>>,
    found: Option<Listing>,
}

/// The files of a folder, or why it cannot be listed; `None` if the reading thread died.
pub type Listing = Result<Vec<File>, Option<String>>;

impl Page {
    /// Reads the folder again the next time it is asked for.
    pub fn reload(&mut self) {
        self.asked = None;
    }

    fn receive(&mut self) {
        let Some(reading) = &self.reading else {
            return;
        };
        let found = match reading.try_recv() {
            Ok(read) => read.map_err(Some),
            Err(TryRecvError::Disconnected) => Err(None),
            Err(TryRecvError::Empty) => return,
        };
        self.reading = None;
        self.found = Some(found);
    }

    /// The files of `folder` and which of them is shown, `None` while they are being read.
    /// Another folder than last time starts a read and shows its first file; this itself never
    /// touches the file system.
    pub fn files(
        &mut self,
        kind: Kind,
        folder: &Path,
        wake: impl FnOnce() -> Wake,
    ) -> Option<(&Listing, &mut usize)> {
        if self.asked.as_deref() != Some(folder) {
            let (send, receive) = channel();
            let (path, wake) = (folder.to_owned(), wake());
            std::thread::spawn(move || {
                let _wake = WakeOnDrop(wake);
                let send = send;
                // the receiver is gone when another folder was asked for
                let _ = send.send(read(kind, &path));
            });
            self.asked = Some(folder.to_owned());
            self.reading = Some(receive);
            self.found = None;
            self.selected = 0;
        }
        self.receive();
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
        assert_eq!(
            mask_path(r"D:\2026\unit 123456\calibration\LiDAR"),
            r"D:\2026\unit ****56\calibration\LiDAR"
        );
        assert_eq!(mask_path("/a/block 2026/cal"), "/a/block 2026/cal");
        assert_eq!(mask_path("/u123456/a/b/c"), "/u123456/a/b/c");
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
        std::fs::write(dir.join("empty").join("b.profile"), profile()).unwrap();
        assert_eq!(wait(&mut page, &dir.join("empty")), 0);
        page.reload();
        assert_eq!(wait(&mut page, &dir.join("empty")), 1);
        // a reader that died leaves an error, not an endless wait
        let (send, receive) = channel::<Result<Vec<File>, String>>();
        page.reading = Some(receive);
        drop(send);
        page.receive();
        assert!(matches!(page.found, Some(Err(None))));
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
            project_folder(p, flight, kind).map(|e| (e.folder, e.flight.map(str::to_owned)))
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
        // the camera folder typed for photos is still shown when they are not the source
        let used = |p: &Project| project_folder(p, None, Kind::Camera).map(|e| e.used);
        let cam = root.join("cam").display().to_string();
        p.options.insert(Field::CameraFolder, cam);
        assert_eq!(used(&p), Some(false));
        assert_eq!(of(&p, None, Kind::Camera), Some((root.join("cam"), None)));
        p.options.insert(Field::ColorSource, "photos".into());
        assert_eq!(used(&p), Some(true));
        assert_eq!(of(&p, None, Kind::Camera), Some((root.join("cam"), None)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn values_are_shown_in_degrees_and_metres() {
        assert_eq!(degrees(std::f64::consts::FRAC_PI_2), "90.000000");
        assert_eq!(metres(-0.12345), "-0.1235");
    }
}
