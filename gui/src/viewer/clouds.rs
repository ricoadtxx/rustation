//! Which clouds to draw, load, keep and drop. No GPU and no thread: the cloud `C` and the running
//! load `L` are parameters.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::load::Failure;

/// A result to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// The flight folder, which names the cloud.
    pub flight: PathBuf,
    pub path: PathBuf,
    /// A thinned copy to read in its place, and the number of points of `path`.
    pub view: Option<(PathBuf, u64)>,
}

struct Entry<C> {
    wanted: Wanted,
    /// What is on screen: it may be older than `wanted` while its successor loads.
    cloud: Option<C>,
    error: Option<Failure>,
    /// The point limit the cloud was read with; `None`: to be read.
    read: Option<usize>,
}

impl<C> Entry<C> {
    /// A failure is not tried again until something else about it changes, or on request.
    fn due(&self, share: usize) -> bool {
        self.error.is_none() && self.read != Some(share)
    }
}

pub(super) struct Clouds<C, L> {
    /// In the order to load them.
    entries: Vec<Entry<C>>,
    /// The point limit of each cloud.
    share: usize,
    /// One at a time, which bounds the memory.
    running: Option<(PathBuf, L)>,
    /// When the loads under way began, and how many of them are over.
    batch: Option<(Instant, usize)>,
    /// The highest progress told of this batch: a flight added to it must not set it back.
    reached: Cell<f32>,
}

impl<C, L> Default for Clouds<C, L> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            share: 0,
            running: None,
            batch: None,
            reached: Cell::new(0.0),
        }
    }
}

impl<C, L> Clouds<C, L> {
    /// Takes over the clouds to draw, which share `max_points`. Changes nothing when called again
    /// with the same.
    pub fn set(&mut self, wanted: Vec<Wanted>, max_points: usize) {
        let share = (max_points / wanted.len().max(1)).max(1);
        if share != self.share {
            self.share = share;
            self.running = None;
        }
        let mut old = std::mem::take(&mut self.entries);
        for wanted in wanted {
            let found = old.iter().position(|e| e.wanted.flight == wanted.flight);
            let mut entry = match found {
                Some(i) => old.swap_remove(i),
                None => Entry {
                    wanted: wanted.clone(),
                    cloud: None,
                    error: None,
                    read: None,
                },
            };
            if entry.wanted != wanted {
                self.cancel(&wanted.flight);
                entry.wanted = wanted;
                entry.error = None;
                entry.read = None;
            }
            self.entries.push(entry);
        }
        for gone in old {
            self.cancel(&gone.wanted.flight);
        }
    }

    fn cancel(&mut self, flight: &Path) {
        if self.running.as_ref().is_some_and(|r| r.0 == flight) {
            self.running = None;
        }
    }

    fn entry_mut(&mut self, flight: &Path) -> Option<&mut Entry<C>> {
        self.entries.iter_mut().find(|e| e.wanted.flight == flight)
    }

    /// Starts the next load if none runs. `true` when this begins a batch.
    pub fn start_next(&mut self, start: impl FnOnce(&Wanted, usize) -> L) -> bool {
        if self.running.is_some() {
            return false;
        }
        let share = self.share;
        let Some(next) = self.entries.iter().find(|e| e.due(share)) else {
            self.batch = None;
            return false;
        };
        let load = start(&next.wanted, share);
        self.running = Some((next.wanted.flight.clone(), load));
        let begins = self.batch.is_none();
        if begins {
            self.batch = Some((Instant::now(), 0));
            self.reached.set(0.0);
        }
        begins
    }

    pub fn running(&self) -> Option<&L> {
        self.running.as_ref().map(|r| &r.1)
    }

    /// Takes the result of the running load; returns its flight.
    pub fn finish(&mut self, result: Result<C, Failure>) -> Option<PathBuf> {
        let (flight, _) = self.running.take()?;
        if let Some(batch) = &mut self.batch {
            batch.1 += 1;
        }
        let share = self.share;
        if let Some(entry) = self.entry_mut(&flight) {
            match result {
                Ok(cloud) => {
                    entry.cloud = Some(cloud);
                    entry.read = Some(share);
                }
                Err(e) => {
                    // the cloud kept during the load is not this result
                    entry.cloud = None;
                    entry.error = Some(e);
                }
            }
        }
        Some(flight)
    }

    /// Reads `flight` again, also when its path stays the same; its cloud stays until then.
    pub fn reread(&mut self, flight: &Path) {
        self.cancel(flight);
        if let Some(entry) = self.entry_mut(flight) {
            entry.error = None;
            entry.read = None;
        }
    }

    /// Reads `flight` again if it failed.
    pub fn retry(&mut self, flight: &Path) {
        if self.error(flight).is_some() {
            self.reread(flight);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.running = None;
        self.batch = None;
    }

    pub fn cloud(&self, flight: &Path) -> Option<&C> {
        let entry = self.entries.iter().find(|e| e.wanted.flight == flight);
        entry.and_then(|e| e.cloud.as_ref())
    }

    pub fn error(&self, flight: &Path) -> Option<&Failure> {
        let entry = self.entries.iter().find(|e| e.wanted.flight == flight);
        entry.and_then(|e| e.error.as_ref())
    }

    /// The clouds there are, by flight folder.
    pub fn loaded(&self) -> impl Iterator<Item = (&Path, &C)> {
        let entries = self.entries.iter();
        entries.filter_map(|e| Some((e.wanted.flight.as_path(), e.cloud.as_ref()?)))
    }

    /// When the batch began, and how far all of it is (`0..=1`); `current` tells that of the
    /// running load. `None` without one.
    pub fn progress(&self, current: impl FnOnce(&L) -> f32) -> Option<(Instant, f32)> {
        let (started, over) = self.batch?;
        let due = self.entries.iter().filter(|e| e.due(self.share)).count();
        let current = self.running().map_or(0.0, current);
        let fraction = (over as f32 + current) / (over + due).max(1) as f32;
        let fraction = fraction.min(1.0).max(self.reached.get());
        self.reached.set(fraction);
        Some((started, fraction))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cloud is the number of the load that made it.
    #[derive(Default)]
    struct Fake {
        clouds: Clouds<u32, u32>,
        /// Flight and point limit of every load started.
        started: Vec<(String, usize)>,
    }

    impl Fake {
        fn frame(&mut self, wanted: &[&str]) {
            let wanted = wanted.iter().map(|name| Wanted {
                flight: PathBuf::from(name),
                path: PathBuf::from(format!("{name}.laz")),
                view: None,
            });
            self.clouds.set(wanted.collect(), 100);
            self.next();
        }

        fn next(&mut self) {
            let started = &mut self.started;
            self.clouds.start_next(|wanted, share| {
                started.push((wanted.flight.display().to_string(), share));
                started.len() as u32
            });
        }

        fn done(&mut self) {
            let load = *self.clouds.running().unwrap();
            self.clouds.finish(Ok(load));
            self.next();
        }

        fn fail(&mut self) {
            self.clouds.finish(Err(Failure::Missing));
            self.next();
        }

        fn cloud(&self, name: &str) -> Option<u32> {
            self.clouds.cloud(Path::new(name)).copied()
        }

        fn take(&mut self) -> Vec<(String, usize)> {
            std::mem::take(&mut self.started)
        }
    }

    fn starts(list: &[(&str, usize)]) -> Vec<(String, usize)> {
        list.iter().map(|&(n, s)| (n.to_owned(), s)).collect()
    }

    #[test]
    fn loads_one_at_a_time_in_order_and_not_again() {
        let mut f = Fake::default();
        f.frame(&["a", "b"]);
        f.frame(&["a", "b"]);
        assert_eq!(f.take(), starts(&[("a", 50)]));
        f.done();
        f.done();
        f.frame(&["a", "b"]);
        // selecting the other one only changes the order
        f.frame(&["b", "a"]);
        assert_eq!(f.take(), starts(&[("b", 50)]));
        assert!(f.clouds.running().is_none());
    }

    #[test]
    fn a_new_share_reads_again_and_keeps_the_old_cloud() {
        let mut f = Fake::default();
        f.frame(&["a"]);
        f.done();
        let old = f.cloud("a");
        f.take();
        f.frame(&["a", "b"]);
        assert_eq!((f.take(), f.cloud("a")), (starts(&[("a", 50)]), old));
        // a cloud no longer wanted is dropped, and its share goes back
        f.done();
        f.done();
        f.take();
        f.frame(&["b"]);
        assert_eq!((f.cloud("a"), f.take()), (None, starts(&[("b", 100)])));
    }

    #[test]
    fn a_failure_is_read_again_only_on_request() {
        let mut f = Fake::default();
        f.frame(&["a", "b"]);
        f.fail();
        f.done();
        f.take();
        f.frame(&["a", "b"]);
        f.frame(&["a", "b", "c"]);
        f.done();
        f.done();
        assert_eq!(f.take(), starts(&[("b", 33), ("c", 33)]));
        assert_eq!(f.clouds.error(Path::new("a")), Some(&Failure::Missing));
        f.clouds.retry(Path::new("b"));
        f.clouds.retry(Path::new("a"));
        f.frame(&["a", "b", "c"]);
        assert_eq!(f.take(), starts(&[("a", 33)]));
    }

    #[test]
    fn a_run_again_is_read_again_and_a_dropped_one_cancelled() {
        let mut f = Fake::default();
        f.frame(&["a", "b"]);
        f.done();
        f.done();
        f.take();
        let old = f.cloud("b");
        f.clouds.reread(Path::new("b"));
        f.frame(&["a", "b"]);
        assert_eq!((f.take(), f.cloud("b")), (starts(&[("b", 50)]), old));
        // run again while it loads: the load starts over
        f.clouds.reread(Path::new("b"));
        f.frame(&["a", "b"]);
        assert_eq!(f.take(), starts(&[("b", 50)]));
        // same count, so only "b" makes way
        f.frame(&["a", "c"]);
        assert_eq!(f.take(), starts(&[("c", 50)]));
        f.done();
        assert_eq!((f.cloud("b"), f.cloud("c")), (None, Some(1)));
    }

    #[test]
    fn progress_is_of_the_whole_batch_and_never_goes_back() {
        let mut f = Fake::default();
        f.frame(&["a", "b"]);
        let progress = |f: &Fake, of_load| f.clouds.progress(|_| of_load).map(|p| p.1);
        assert_eq!(progress(&f, 0.5), Some(0.25));
        f.done();
        assert_eq!(progress(&f, 0.0), Some(0.5));
        // a third flight joins: smaller shares, everything is read again
        f.frame(&["a", "b", "c"]);
        assert_eq!(progress(&f, 0.0), Some(0.5));
        f.done();
        f.done();
        f.done();
        assert_eq!(progress(&f, 0.0), None);
    }
}
