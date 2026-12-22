//! Past flights: finds flight folders below the data folders, on a thread of its own.

use crate::job::Wake;
use crate::probe::WakeOnDrop;
use crate::project::{check_flight, path_key};
use rustation_parse::sbg::{FrameReader, Message, decode};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Folders examined below a data folder; the data folder itself is level 0.
pub const MAX_DEPTH: usize = 3;
/// Most folders one scan examines, over all data folders.
pub const MAX_VISITED: usize = 5000;
/// Most of a `.sbg` read for the date: the clock needs some minutes of GNSS before its first
/// usable UTC log, and a whole file is too much.
const SBG_DATE_BYTES: u64 = 8 << 20;

/// UTC date and time of a flight; orders by time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// What one flight folder holds. Nothing in here is sensitive.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub folder: PathBuf,
    /// [`path_key`] of `folder`, to look it up in [`membership`].
    pub key: PathBuf,
    pub name: String,
    pub date: Option<Stamp>,
    /// Size of the `.sbg`, `.hesai` and `.ys`.
    pub bytes: u64,
    pub sbet: bool,
    pub las: bool,
}

/// The time of the first UTC log of a `.sbg` stream that the clock may be tied to, within the
/// first `SBG_DATE_BYTES`.
pub fn sbg_date(stream: impl Read) -> Option<Stamp> {
    let mut frames = FrameReader::new(stream.take(SBG_DATE_BYTES));
    while let Ok(Some(frame)) = frames.next_frame() {
        if let Ok(Message::UtcTime(t)) = decode(&frame)
            && t.is_time_reference()
        {
            return Some(Stamp {
                year: t.year,
                month: t.month,
                day: t.day,
                hour: t.hour,
                minute: t.minute,
            });
        }
    }
    None
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn entry(folder: &Path) -> Entry {
    let mut found = Entry {
        folder: folder.to_owned(),
        key: path_key(folder),
        name: folder
            .file_name()
            .unwrap_or(folder.as_os_str())
            .to_string_lossy()
            .into_owned(),
        date: None,
        bytes: 0,
        sbet: false,
        las: false,
    };
    for path in std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
    {
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match extension(&path).as_str() {
            "sbg" => {
                found.bytes += meta.len();
                found.date = std::fs::File::open(&path)
                    .ok()
                    .and_then(|f| sbg_date(BufReader::new(f)));
            }
            "hesai" | "ys" => found.bytes += meta.len(),
            "sbet" => found.sbet = true,
            "out" => found.sbet |= name.starts_with("sbet_"),
            "las" | "laz" => found.las = true,
            _ => {}
        }
    }
    found
}

/// Gives every flight folder below `roots` to `found`; `true` if `max_visited` stopped it.
/// Links and junctions are not followed, flight folders not entered, unreadable folders skipped.
fn walk(
    roots: &[PathBuf],
    max_visited: usize,
    cancel: &AtomicBool,
    found: &mut dyn FnMut(Entry),
) -> bool {
    let mut seen = HashSet::new();
    // breadth first: a folder below two data folders is first reached at its smaller depth
    let mut open: VecDeque<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((folder, depth)) = open.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        // data folders may lie inside one another
        if !seen.insert(path_key(&folder)) {
            continue;
        }
        if seen.len() > max_visited {
            return true;
        }
        if check_flight(&folder).is_empty() {
            found(entry(&folder));
            continue;
        }
        if depth == MAX_DEPTH {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        // `file_type` does not follow: a link or junction is not a directory here
        let below = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
        open.extend(below.map(|e| (e.path(), depth + 1)));
    }
    false
}

enum News {
    Flight(Entry),
    Done { capped: bool },
}

/// A scan under way or finished, with what it has found. Dropping it stops the thread.
pub struct Scan {
    news: Receiver<News>,
    cancel: Arc<AtomicBool>,
    /// Newest first; flights without a date last.
    pub flights: Vec<Entry>,
    pub running: bool,
    pub capped: bool,
}

impl Scan {
    pub fn start(roots: &[String], wake: Wake) -> Self {
        let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (send, news) = channel();
        std::thread::spawn(move || {
            let wake = WakeOnDrop(wake);
            let send = send;
            let capped = walk(&roots, MAX_VISITED, &stop, &mut |e| {
                // the receiver is gone when the scan was dropped
                let _ = send.send(News::Flight(e));
                (wake.0)();
            });
            let _ = send.send(News::Done { capped });
        });
        Self {
            news,
            cancel,
            flights: Vec::new(),
            running: true,
            capped: false,
        }
    }

    /// Takes what has arrived; never waits.
    pub fn poll(&mut self) {
        loop {
            match self.news.try_recv() {
                Ok(News::Flight(e)) => insert(&mut self.flights, e),
                Ok(News::Done { capped }) => {
                    self.running = false;
                    self.capped = capped;
                }
                // also a thread that died without saying it was done
                Err(TryRecvError::Disconnected) => {
                    self.running = false;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn insert(list: &mut Vec<Entry>, e: Entry) {
    let order = |a: &Entry, b: &Entry| {
        b.date
            .cmp(&a.date)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.folder.cmp(&b.folder))
    };
    let at = list.partition_point(|o| order(o, &e).is_lt());
    list.insert(at, e);
}

/// The names of the projects, given as (name, flight folders), by the [`path_key`] of each
/// folder they hold.
pub fn membership<'a>(
    projects: impl Iterator<Item = (&'a str, &'a [PathBuf])>,
) -> BTreeMap<PathBuf, Vec<String>> {
    let mut map: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for (name, folders) in projects {
        for folder in folders {
            map.entry(path_key(folder))
                .or_default()
                .push(name.to_owned());
        }
    }
    map
}

/// The entry of a project in the "add to project" menu: the folder tells equal names apart.
pub fn target_label<'a>(name: &str, dir: &str, mut names: impl Iterator<Item = &'a str>) -> String {
    let same = |n: &str| n == name;
    if names.by_ref().filter(|n| same(n)).count() > 1 {
        format!("{name} ({dir})")
    } else {
        name.to_owned()
    }
}

/// Whether the row of `e` passes the search: name, path or project, ignoring case.
pub fn matches(e: &Entry, projects: &[String], search: &str) -> bool {
    let search = search.trim().to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&search);
    has(&e.name) || has(&e.folder.to_string_lossy()) || projects.iter().any(|p| has(p))
}

/// The checked folders in the order of the list.
pub fn checked_folders(list: &[Entry], checked: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    list.iter()
        .filter(|e| checked.contains(&e.folder))
        .map(|e| e.folder.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::temp;
    use rustation_parse::sbg::{MSG_UTC_TIME, crc16};
    use std::time::{Duration, Instant};

    /// A synthetic UTC_TIME frame; `status` 166 is a usable time reference.
    fn utc(status: u16, year: u16) -> Vec<u8> {
        let mut p = 5u32.to_le_bytes().to_vec();
        p.extend(status.to_le_bytes());
        p.extend(year.to_le_bytes());
        p.extend([12, 19, 2, 37, 8]);
        p.resize(33, 0);
        let mut body = vec![MSG_UTC_TIME, 0, 33, 0];
        body.extend(p);
        let mut frame = vec![0xFF, 0x5A];
        frame.extend(&body);
        frame.extend(crc16(&body).to_le_bytes());
        frame.push(0x33);
        frame
    }

    fn flight(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        for ext in ["sbg", "hesai", "ys"] {
            std::fs::write(dir.join(format!("a.{ext}")), "1234").unwrap();
        }
    }

    fn found(roots: &[PathBuf], max: usize) -> (Vec<String>, bool) {
        let mut names = Vec::new();
        let capped = walk(roots, max, &AtomicBool::new(false), &mut |e| {
            names.push(e.name);
        });
        names.sort();
        (names, capped)
    }

    #[test]
    fn date_is_the_first_usable_utc_log() {
        let mut stream = utc(0, 2000);
        stream.extend(utc(166, 2026));
        let date = sbg_date(&stream[..]).unwrap();
        assert_eq!(
            (date.year, date.month, date.day, date.hour, date.minute),
            (2026, 12, 19, 2, 37)
        );
        assert_eq!(sbg_date(&utc(0, 2000)[..]), None);
        assert_eq!(sbg_date(&b"not sbg"[..]), None);
    }

    #[test]
    fn a_scan_whose_thread_died_stops_running() {
        let (send, news) = channel();
        let mut scan = Scan {
            news,
            cancel: Arc::default(),
            flights: Vec::new(),
            running: true,
            capped: false,
        };
        scan.poll();
        assert!(scan.running);
        drop(send);
        scan.poll();
        assert!(!scan.running);
    }

    #[test]
    fn finds_flights_to_the_depth_and_not_inside_flights() {
        let root = temp("flights-walk");
        flight(&root.join("top"));
        flight(&root.join("top").join("inside"));
        flight(&root.join("a").join("b").join("deep"));
        flight(&root.join("a").join("b").join("c").join("too-deep"));
        std::fs::create_dir_all(root.join("empty")).unwrap();
        let roots = [root.clone(), root.join("a"), root.join("none")];
        // "too-deep" is 4 levels below the first root but 3 below the second
        let (names, capped) = found(&roots, MAX_VISITED);
        assert_eq!(names, ["deep", "too-deep", "top"]);
        assert!(!capped);
        assert_eq!(found(&roots[..1], MAX_VISITED).0, ["deep", "top"]);
        assert_eq!(found(&roots[..1], 1), (vec![], true));
        let mut n = 0;
        walk(&roots, MAX_VISITED, &AtomicBool::new(true), &mut |_| n += 1);
        assert_eq!(n, 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn links_are_not_followed() {
        let root = temp("flights-link");
        flight(&root.join("out").join("flight"));
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        #[cfg(windows)]
        let linked = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(data.join("link"))
            .arg(root.join("out"))
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(root.join("out"), data.join("link")).is_ok();
        assert!(linked);
        assert_eq!(
            found(std::slice::from_ref(&data), MAX_VISITED).0,
            Vec::<String>::new()
        );
        // the link only, not its target
        #[cfg(windows)]
        std::fs::remove_dir(data.join("link")).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_reports_contents_and_rows_filter_and_sort() {
        let root = temp("flights-scan");
        for name in ["old", "new", "none"] {
            flight(&root.join(name));
        }
        std::fs::write(root.join("old").join("a.sbg"), utc(166, 2025)).unwrap();
        std::fs::write(root.join("new").join("a.sbg"), utc(166, 2026)).unwrap();
        std::fs::write(root.join("new").join("sbet_a.out"), "").unwrap();
        std::fs::write(root.join("new").join("a.LAZ"), "").unwrap();
        std::fs::write(root.join("old").join("smrmsg_a.out"), "").unwrap();
        let mut scan = Scan::start(&[root.display().to_string()], Arc::new(|| {}));
        let start = Instant::now();
        while scan.running && start.elapsed() < Duration::from_secs(30) {
            scan.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        let names: Vec<&str> = scan.flights.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["new", "old", "none"]);
        let [new, old, none] = &scan.flights[..] else {
            panic!("three flights");
        };
        assert!(new.sbet && new.las && !old.sbet && !old.las);
        assert_eq!(none.date, None);
        assert_eq!(none.bytes, 12);

        let in_a = [new.folder.clone()];
        // a trailing separator is the same folder
        let in_b = [old.folder.join(""), new.folder.clone()];
        let map = membership([("Block A", &in_a[..]), ("Block B", &in_b[..])].into_iter());
        assert_eq!(map[&new.key], ["Block A", "Block B"]);
        assert_eq!(map[&old.key], ["Block B"]);
        assert!(!map.contains_key(&none.key));
        if cfg!(windows) {
            let upper = PathBuf::from(new.folder.to_string_lossy().to_uppercase());
            assert_eq!(path_key(&upper), new.key);
        }
        let in_one = ["Block A".to_owned()];
        assert!(matches(new, &[], " NEW "));
        assert!(matches(new, &in_one, "block a"));
        assert!(matches(new, &[], "flights-scan"));
        // not "old": the temporary folder of macOS is in /var/folders
        assert!(!matches(new, &in_one, "block b"));
        let names = || ["A", "B", "A"].into_iter();
        assert_eq!(target_label("A", "D:/x", names()), "A (D:/x)");
        assert_eq!(target_label("B", "D:/y", names()), "B");

        let checked = BTreeSet::from([none.folder.clone(), new.folder.clone()]);
        assert_eq!(
            checked_folders(&scan.flights, &checked),
            [new.folder.clone(), none.folder.clone()]
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
