//! Looks at the file system on a thread of its own, so a dead network path never blocks drawing.
//! The window keeps what was found and draws from that.

use crate::job::{STRIP_FOLDER, Wake};
use crate::options::{self, Field, Problem, Values};
use crate::project::{Issue, Project, check_flight, leftovers, summary};
use crate::station::{self, Looks};
use crate::yaml::FileError;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::SystemTime;

/// Runs the wake-up when a worker ends, also by panic. Make it a local of the worker before the
/// sender, so the channel is closed when the UI looks.
pub(crate) struct WakeOnDrop(pub Wake);

impl Drop for WakeOnDrop {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// What is wrong, if anything, with each path that was looked at.
pub type Files = BTreeMap<(Field, String), Option<Problem>>;

pub struct Found {
    pub files: Files,
    /// [`leftovers`] of the output folder.
    pub leftovers: Vec<String>,
    /// Number of files in the result folder, by flight folder.
    pub results: BTreeMap<PathBuf, usize>,
    pub looks: Looks,
    /// [`check_flight`] of each flight folder.
    pub issues: BTreeMap<PathBuf, Vec<Issue>>,
}

/// Looks at every path of the project's and the flights' settings, at the output folder, and at
/// what the trajectory settings are checked against ([`station::look`], which reuses `previous`
/// for files that did not change).
pub fn spawn(project: &Project, rtklib: &str, previous: &Looks, wake: Wake) -> Receiver<Found> {
    let own = project.flights.iter().flat_map(|f| {
        [&f.trajectory, &f.calib, &f.color]
            .into_iter()
            .flatten()
            .map(|o| &o.values)
    });
    let effective: Vec<Values> = (0..project.flights.len())
        .map(|i| project.effective(i))
        .collect();
    let defaults = project
        .flights
        .iter()
        .zip(&effective)
        .flat_map(|(f, v)| options::default_paths(v, &f.folder));
    let paths: Vec<(Field, String)> = std::iter::once(&project.options)
        .chain(own)
        .chain(&effective)
        .flat_map(|v| options::paths(v).map(|(f, s)| (f, s.to_owned())))
        .chain(defaults)
        .collect();
    let output = project.output.clone();
    let dir = project.dir.clone();
    let result_folders: Vec<(PathBuf, PathBuf)> = project
        .flights
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let file = project.result_file(i)?;
            Some((f.folder.clone(), file.parent()?.to_owned()))
        })
        .collect();
    let flights: Vec<(PathBuf, Values)> = project
        .flights
        .iter()
        .zip(&effective)
        .map(|(f, v)| (f.folder.clone(), v.clone()))
        .collect();
    let outputs: Vec<Option<PathBuf>> = (0..project.flights.len())
        .map(|i| project.result_file(i))
        .collect();
    let (rtklib, previous) = (rtklib.to_owned(), previous.clone());
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut files = Files::new();
        for (field, path) in paths {
            files
                .entry((field, path))
                .or_insert_with_key(|(f, p)| options::check_path(*f, p));
        }
        let results = result_folders
            .into_iter()
            .filter_map(|(flight, dir)| {
                let entries = std::fs::read_dir(dir).ok()?;
                // the view copy is not a result of its own
                let files = entries.flatten().filter(|e| {
                    let name = e.file_name();
                    e.path().is_file() && !name.to_string_lossy().ends_with("_view.las")
                });
                Some((flight, files.count()))
            })
            .collect();
        let issues = (flights.iter().map(|(f, _)| (f.clone(), check_flight(f)))).collect();
        // the receiver is gone when a newer look replaced this one
        let _ = send.send(Found {
            files,
            leftovers: leftovers(&output)
                .into_iter()
                .chain(["sbet", STRIP_FOLDER].into_iter().flat_map(|sub| {
                    let names = leftovers(&dir.join(sub)).into_iter();
                    names.map(move |n| format!("{sub}/{n}"))
                }))
                .collect(),
            looks: station::look(&flights, &outputs, &rtklib, &previous),
            results,
            issues,
        });
        wake();
    });
    receive
}

/// What the card of a readable recent project shows.
pub struct Summary {
    pub name: String,
    /// The folder of each flight.
    pub flights: Vec<PathBuf>,
    /// When the project file was last written.
    pub changed: Option<SystemTime>,
}

/// A recent project, or why it cannot be read.
pub type Card = Result<Summary, FileError>;

/// Reads each recent project on a thread of its own, so one dead drive does not hold up the
/// cards of the others.
pub fn recent(dirs: &[String], wake: Wake) -> Receiver<(String, Card)> {
    let (send, receive) = channel();
    for dir in dirs {
        let (send, wake, dir) = (send.clone(), wake.clone(), dir.clone());
        std::thread::spawn(move || {
            let path = Path::new(&dir);
            let card = summary(path).map(|(name, flights, file)| Summary {
                name,
                flights,
                changed: std::fs::metadata(file).and_then(|m| m.modified()).ok(),
            });
            let _ = send.send((dir, card));
            wake();
        });
    }
    receive
}

/// The path problems of one option set; `None` while one of its paths has not been looked at.
pub fn problems(v: &Values, files: &Files) -> Option<Vec<(Field, Problem)>> {
    options::paths(v)
        .map(|(f, s)| files.get(&(f, s.to_owned())).map(|p| p.map(|why| (f, why))))
        .collect::<Option<Vec<_>>>()
        .map(|found| found.into_iter().flatten().collect())
}

/// [`problems`], and those of the flight's own folders that stand in for empty fields.
pub fn flight_problems(v: &Values, flight: &Path, files: &Files) -> Option<Vec<(Field, Problem)>> {
    let mut all = problems(v, files)?;
    for (field, path) in options::default_paths(v, flight) {
        if files.get(&(field, path))?.is_some() {
            let why = if field == Field::PhotoFolder {
                Problem::NoPhotos
            } else {
                Problem::NoCameraCalib
            };
            all.push((field, why));
        }
    }
    Some(all)
}

/// Whether the typed photo folder of flight `i` is also another flight's: photos belong to one
/// flight. Compares the typed paths only, without the file system.
pub fn shared_photos(project: &Project, i: usize) -> bool {
    let folder = |i| {
        let v = project.effective(i);
        let typed = options::get(&v, Field::PhotoFolder);
        let typed = if cfg!(windows) {
            typed.to_lowercase()
        } else {
            typed.to_owned()
        };
        // canonical values hold the field only when it has an effect
        (!typed.is_empty()).then(|| PathBuf::from(typed))
    };
    folder(i).is_some_and(|mine| {
        (0..project.flights.len()).any(|o| o != i && folder(o).as_ref() == Some(&mine))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::temp;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn recent_cards_and_result_files() {
        let root = temp("recent");
        let mut p = Project::create(&root.join("a"), "Block A").unwrap();
        std::fs::create_dir_all(root.join("flight")).unwrap();
        p.add_flight(&root.join("flight")).unwrap();
        p.save().unwrap();
        let dirs = [root.join("a"), root.join("none")].map(|d| d.display().to_string());
        let cards: BTreeMap<String, Card> = recent(&dirs, Arc::new(|| {})).iter().collect();
        let card = cards[&dirs[0]].as_ref().unwrap();
        assert_eq!(
            (card.name.as_str(), &card.flights),
            ("Block A", &vec![root.join("flight")])
        );
        assert!(card.changed.is_some());
        assert!(cards[&dirs[1]].is_err());

        assert_eq!(p.result_file(0), None);
        assert_eq!(p.result_file(1), None);
        p.flights[0].report = vec!["output: flight".into(), "output: flight_2".into()];
        let laz = p.output.join("flight_2").join("flight.laz");
        // no point count in the report: the view copy cannot be shown with the right total
        assert_eq!(p.view_file(0), None);
        p.flights[0].report.insert(0, "points_written: 12".into());
        assert_eq!(
            p.view_file(0),
            Some((laz.with_file_name("flight_view.las"), 12))
        );
        assert_eq!(p.result_file(0), Some(laz));
        for bad in ["_unfinished_flight_1-0", "..", r"..\x", "a/b", ""] {
            p.flights[0].report = vec![format!("output: {bad}")];
            assert_eq!(p.result_file(0), None, "{bad}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_flight_without_photos_or_camera_calibration_is_named() {
        let root = temp("probe-colour");
        let mut p = Project::create(&root, "p").unwrap();
        let flight = root.join("flight é");
        std::fs::create_dir_all(&flight).unwrap();
        p.add_flight(&flight).unwrap();
        p.options.insert(Field::ColorSource, "photos".into());
        let v = p.effective(0);
        let look = |p: &Project| {
            spawn(p, "", &Looks::default(), Arc::new(|| {}))
                .recv_timeout(Duration::from_secs(30))
                .unwrap()
                .files
        };
        assert_eq!(flight_problems(&v, &flight, &Files::new()), None);
        assert_eq!(
            flight_problems(&v, &flight, &look(&p)),
            Some(vec![
                (Field::PhotoFolder, Problem::NoPhotos),
                (Field::CameraFolder, Problem::NoCameraCalib)
            ])
        );
        std::fs::create_dir_all(flight.join("EmbeddedCameraPhotos")).unwrap();
        // the folder alone holds no photos
        assert_eq!(
            flight_problems(&v, &flight, &look(&p)).map(|p| p.len()),
            Some(2)
        );
        std::fs::write(flight.join("EmbeddedCameraPhotos").join("a.jpg"), "").unwrap();
        let calib = flight.join("calibration").join("Camera");
        std::fs::create_dir_all(&calib).unwrap();
        std::fs::write(calib.join("a.camera"), "").unwrap();
        assert_eq!(flight_problems(&v, &flight, &look(&p)), Some(vec![]));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_photo_folder_for_two_flights_is_refused() {
        let root = temp("shared-photos");
        let mut p = Project::create(&root, "p").unwrap();
        for name in ["a", "b"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            p.add_flight(&root.join(name)).unwrap();
        }
        // default folders are each flight's own
        p.options.insert(Field::ColorSource, "photos".into());
        assert!(!shared_photos(&p, 0));
        p.options.insert(Field::PhotoFolder, "C:/foto".into());
        assert!(shared_photos(&p, 0) && shared_photos(&p, 1));
        let own = |list: &[(Field, &str)]| {
            Some(crate::project::Own {
                on: true,
                values: list.iter().map(|&(f, s)| (f, s.to_owned())).collect(),
            })
        };
        let photos = (Field::ColorSource, "photos");
        p.flights[1].color = own(&[photos, (Field::PhotoFolder, " \"C:/foto/\" ")]);
        assert!(shared_photos(&p, 0));
        p.flights[1].color = own(&[photos, (Field::PhotoFolder, "C:/lain")]);
        assert!(!shared_photos(&p, 0) && !shared_photos(&p, 1));
        // the other flight does not use photos
        p.flights[1].color = own(&[(Field::PhotoFolder, "C:/foto")]);
        assert!(!shared_photos(&p, 0) && !shared_photos(&p, 1));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn paths_are_looked_at_off_the_caller() {
        let root = temp("probe");
        let mut p = Project::create(&root, "p").unwrap();
        std::fs::create_dir_all(p.output.join("_unfinished_x")).unwrap();
        let strips = root.join(STRIP_FOLDER);
        std::fs::create_dir_all(&strips).unwrap();
        std::fs::write(strips.join("_unfinished_copy"), "x").unwrap();
        let gcp = root.join("g.txt");
        std::fs::write(&gcp, "ID X Y Z\n1 2 3 4\n").unwrap();
        let gcp = gcp.to_str().unwrap().to_owned();
        p.options.insert(Field::Gcp, gcp.clone());
        p.options
            .insert(Field::CalibFolder, root.join("none").display().to_string());
        assert_eq!(problems(&p.options, &Files::new()), None);

        let found = spawn(&p, "", &Looks::default(), Arc::new(|| {}))
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        assert_eq!(
            found.leftovers,
            ["_unfinished_x", "strip_adjustment/_unfinished_copy"]
        );
        assert_eq!(found.files.get(&(Field::Gcp, gcp)), Some(&None));
        assert_eq!(
            problems(&p.options, &found.files),
            Some(vec![(Field::CalibFolder, Problem::NotFolder)])
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
