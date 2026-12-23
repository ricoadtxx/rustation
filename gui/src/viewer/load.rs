//! Background loading.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use super::cloud::{Info, Vertex, load_points};

/// Runs the wake-up when the worker ends, also by panic.
pub(crate) struct WakeOnDrop<F: Fn()>(pub(crate) F);

impl<F: Fn()> Drop for WakeOnDrop<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// The worker died without a result.
    Stopped,
    /// There is no such file (any more).
    Missing,
    /// The reader's message.
    Read(String),
}

/// A running load. Dropping it cancels the worker.
pub struct Load<T> {
    result: Receiver<Result<(Info, T), Failure>>,
    cancel: Arc<AtomicBool>,
    permille: Arc<AtomicU32>,
}

impl<T: Send + 'static> Load<T> {
    /// `upload` turns the vertices into what the widget draws, on the worker thread.
    /// `wake` asks the UI for a new frame.
    pub fn start(
        path: PathBuf,
        view: Option<(PathBuf, u64)>,
        max_points: usize,
        wake: impl Fn() + Send + 'static,
        upload: impl FnOnce(&[Vertex]) -> T + Send + 'static,
    ) -> Self {
        let (sender, result) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let permille = Arc::new(AtomicU32::new(0));
        let (stop, shared) = (cancel.clone(), permille.clone());
        std::thread::spawn(move || {
            // Locals drop in reverse order: the sender first, so the last wake-up sees
            // the channel closed.
            let wake = WakeOnDrop(wake);
            let sender = sender;
            let loaded = if matches!(path.try_exists(), Ok(false)) {
                Err(Failure::Missing)
            } else {
                let mut progress = |p| {
                    shared.store(p, Ordering::Relaxed);
                    (wake.0)();
                };
                // the thinned copy first; the whole cloud when there is none or it is unreadable
                let thinned = view.and_then(|(view, total)| {
                    let (mut info, points) =
                        load_points(&view, max_points, &stop, &mut progress).ok()?;
                    info.total = total;
                    Some((info, points))
                });
                match thinned {
                    Some(loaded) => Ok(loaded),
                    None => load_points(&path, max_points, &stop, &mut progress)
                        .map_err(|e| Failure::Read(e.to_string())),
                }
            };
            if !stop.load(Ordering::Relaxed) {
                let _ = sender.send(loaded.map(|(info, vertices)| (info, upload(&vertices))));
            }
        });
        Self {
            result,
            cancel,
            permille,
        }
    }

    /// 0..=1.
    pub fn progress(&self) -> f32 {
        self.permille.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// `None` while running.
    pub fn poll(&self) -> Option<Result<(Info, T), Failure>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Failure::Stopped)),
        }
    }
}

impl<T> Drop for Load<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};

    use rustation_lasio::{Options, Point, Writer};
    use rustation_time::GpsTime;

    use std::path::Path;

    use super::*;

    fn file(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "rustation-viewer-{}-{name}.las",
            std::process::id()
        ));
        let options = Options {
            color: false,
            offset_m: [0.0; 3],
            wkt: "LOCAL_CS[\"synthetic\"]".to_owned(),
            creation_date: (2026, 1),
        };
        let mut writer = Writer::create(&path, options).unwrap();
        for i in 0..100 {
            let point = Point {
                x: f64::from(i),
                y: 0.0,
                z: 0.0,
                gps_time: GpsTime::from_ns(1_000_000_000_000_000_000),
                intensity: 1,
                return_number: 1,
                number_of_returns: 1,
                scan_angle_rad: 0.0,
                point_source_id: 1,
                rgb: None,
            };
            writer.write(&point).unwrap();
        }
        writer.finish().unwrap();
        path
    }

    fn wait<T: Send + 'static>(load: &Load<T>) -> Result<(Info, T), Failure> {
        let start = Instant::now();
        loop {
            if let Some(result) = load.poll() {
                return result;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn loads_in_the_background_and_reports_errors() {
        let path = file("ok");
        let load = Load::start(path.clone(), None, 10, || (), |v| v.len());
        let (info, uploaded) = wait(&load).unwrap();
        assert_eq!((uploaded, info.shown, info.total), (10, 10, 100));
        assert_eq!(load.progress(), 1.0);
        std::fs::remove_file(&path).unwrap();
        let missing = Load::start(path, None, 10, || (), |v| v.len());
        assert_eq!(wait(&missing).unwrap_err(), Failure::Missing);
        let path = file("corrupt");
        std::fs::write(&path, "not a point cloud").unwrap();
        let corrupt = Load::start(path.clone(), None, 10, || (), |v| v.len());
        let error = wait(&corrupt).unwrap_err();
        assert!(
            matches!(&error, Failure::Read(m) if !m.is_empty()),
            "{error:?}"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_view_copy_is_shown_with_the_total_of_the_whole_cloud() {
        let (full, view) = (file("full"), file("view"));
        let shown = |view: &Path| {
            let load = Load::start(
                full.clone(),
                Some((view.to_path_buf(), 12_345)),
                50,
                || (),
                |v| v.len(),
            );
            wait(&load).map(|(info, n)| (info.shown, info.total, n))
        };
        // both hold 100 points, so the total tells which file was read
        assert_eq!(shown(&view), Ok((50, 12_345, 50)));
        std::fs::write(&view, "not a point cloud").unwrap();
        assert_eq!(shown(&view), Ok((50, 100, 50)));
        std::fs::remove_file(&view).unwrap();
        assert_eq!(shown(&view), Ok((50, 100, 50)));
        // a view copy does not stand in for a result that is gone
        let view = file("left");
        std::fs::remove_file(&full).unwrap();
        assert_eq!(shown(&view), Err(Failure::Missing));
        std::fs::remove_file(view).unwrap();
    }

    #[test]
    fn a_panicking_upload_still_wakes_the_ui() {
        let path = file("panic");
        let (woke, wakes) = channel();
        let load: Load<()> = Load::start(
            path.clone(),
            None,
            10,
            move || {
                let _ = woke.send(());
            },
            |_| panic!("upload failed"),
        );
        // Poll only when woken, as the UI does.
        let result = loop {
            wakes
                .recv_timeout(Duration::from_secs(30))
                .expect("no wake-up after the worker died");
            if let Some(result) = load.poll() {
                break result;
            }
        };
        assert!(matches!(result, Err(Failure::Stopped)));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn dropping_cancels_before_the_upload() {
        let path = file("cancel");
        // The worker stops in its first wake-up until the load has been dropped.
        let (release, gate) = channel::<()>();
        let (done, finished) = channel::<()>();
        let load = Load::start(
            path.clone(),
            None,
            10,
            move || {
                let _keep = &done;
                let _ = gate.recv_timeout(Duration::from_secs(30));
            },
            |_| unreachable!("upload after cancel"),
        );
        let result: &Load<()> = &load;
        assert!(result.poll().is_none());
        drop(load);
        drop(release);
        // The sender goes away when the worker returns.
        assert_eq!(
            finished.recv_timeout(Duration::from_secs(30)),
            Err(RecvTimeoutError::Disconnected)
        );
        std::fs::remove_file(path).unwrap();
    }
}
