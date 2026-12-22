//! Looks at the file system on a thread of its own, so a dead network path never blocks drawing.
//! The window keeps what was found and draws from that.

use crate::job::Wake;
use crate::options::{self, Field, Problem, Values};
use crate::project::{Project, leftovers, summary};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

/// What is wrong, if anything, with each path that was looked at.
pub type Files = BTreeMap<(Field, String), Option<Problem>>;

pub struct Found {
    pub files: Files,
    /// [`leftovers`] of the output folder.
    pub leftovers: Vec<String>,
}

/// Looks at every path of the project's and the flights' settings, and at the output folder.
pub fn spawn(project: &Project, wake: Wake) -> Receiver<Found> {
    let own = project.flights.iter().flat_map(|f| {
        [&f.trajectory, &f.calib]
            .into_iter()
            .flatten()
            .map(|o| &o.values)
    });
    let effective: Vec<Values> = (0..project.flights.len())
        .map(|i| project.effective(i))
        .collect();
    let paths: Vec<(Field, String)> = std::iter::once(&project.options)
        .chain(own)
        .chain(&effective)
        .flat_map(|v| options::paths(v).map(|(f, s)| (f, s.to_owned())))
        .collect();
    let output = project.output.clone();
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut files = Files::new();
        for (field, path) in paths {
            files
                .entry((field, path))
                .or_insert_with_key(|(f, p)| options::check_path(*f, p));
        }
        // the receiver is gone when a newer look replaced this one
        let _ = send.send(Found {
            files,
            leftovers: leftovers(&output),
        });
        wake();
    });
    receive
}

/// What the card of a recent project shows; `None` if the project cannot be read.
pub type Card = Option<(String, usize)>;

/// Reads each recent project on a thread of its own, so one dead drive does not hold up the
/// cards of the others.
pub fn recent(dirs: &[String], wake: Wake) -> Receiver<(String, Card)> {
    let (send, receive) = channel();
    for dir in dirs {
        let (send, wake, dir) = (send.clone(), wake.clone(), dir.clone());
        std::thread::spawn(move || {
            let card = summary(Path::new(&dir)).ok();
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
        assert_eq!(cards[&dirs[0]], Some(("Block A".to_owned(), 1)));
        assert_eq!(cards[&dirs[1]], None);

        assert_eq!(p.result_file(0), None);
        assert_eq!(p.result_file(1), None);
        p.flights[0].report = vec!["output: flight".into(), "output: flight_2".into()];
        let laz = p.output.join("flight_2").join("flight.laz");
        assert_eq!(p.result_file(0), Some(laz));
        for bad in ["_unfinished_flight_1-0", "..", r"..\x", "a/b", ""] {
            p.flights[0].report = vec![format!("output: {bad}")];
            assert_eq!(p.result_file(0), None, "{bad}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn paths_are_looked_at_off_the_caller() {
        let root = temp("probe");
        let mut p = Project::create(&root, "p").unwrap();
        std::fs::create_dir_all(p.output.join("_unfinished_x")).unwrap();
        let gcp = root.join("g.txt");
        std::fs::write(&gcp, "ID X Y Z\n1 2 3 4\n").unwrap();
        let gcp = gcp.to_str().unwrap().to_owned();
        p.options.insert(Field::Gcp, gcp.clone());
        p.options
            .insert(Field::CalibFolder, root.join("none").display().to_string());
        assert_eq!(problems(&p.options, &Files::new()), None);

        let found = spawn(&p, Arc::new(|| {}))
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        assert_eq!(found.leftovers, ["_unfinished_x"]);
        assert_eq!(found.files.get(&(Field::Gcp, gcp)), Some(&None));
        assert_eq!(
            problems(&p.options, &found.files),
            Some(vec![(Field::CalibFolder, Problem::NotFolder)])
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
