//! Looks at the file system on a thread of its own, so a dead network path never blocks drawing.
//! The window keeps what was found and draws from that.

use crate::job::Wake;
use crate::options::{self, Field, Problem, Values};
use crate::project::{Project, leftovers};
use std::collections::BTreeMap;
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
