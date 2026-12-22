//! Background loading.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use super::cloud::{Info, Vertex, load_points};

/// A running load. Dropping it cancels the worker.
pub struct Load<T> {
    result: Receiver<Result<(Info, T), String>>,
    cancel: Arc<AtomicBool>,
    permille: Arc<AtomicU32>,
}

impl<T: Send + 'static> Load<T> {
    /// `upload` turns the vertices into what the widget draws, on the worker thread.
    /// `wake` asks the UI for a new frame.
    pub fn start(
        path: PathBuf,
        max_points: usize,
        wake: impl Fn() + Send + 'static,
        upload: impl FnOnce(&[Vertex]) -> T + Send + 'static,
    ) -> Self {
        let (sender, result) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let permille = Arc::new(AtomicU32::new(0));
        let (stop, shared) = (cancel.clone(), permille.clone());
        std::thread::spawn(move || {
            let loaded = load_points(&path, max_points, &stop, &mut |p| {
                shared.store(p, Ordering::Relaxed);
                wake();
            });
            if !stop.load(Ordering::Relaxed) {
                let _ = sender.send(
                    loaded
                        .map(|(info, vertices)| (info, upload(&vertices)))
                        .map_err(|e| e.to_string()),
                );
            }
            wake();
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

    /// `None` while running. An error with an empty message means the worker died.
    pub fn poll(&self) -> Option<Result<(Info, T), String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(String::new())),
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

    fn wait<T: Send + 'static>(load: &Load<T>) -> Result<(Info, T), String> {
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
        let load = Load::start(path.clone(), 10, || (), |v| v.len());
        let (info, uploaded) = wait(&load).unwrap();
        assert_eq!((uploaded, info.shown, info.total), (10, 10, 100));
        assert_eq!(load.progress(), 1.0);
        std::fs::remove_file(&path).unwrap();
        let missing = Load::start(path, 10, || (), |v| v.len());
        assert!(!wait(&missing).unwrap_err().is_empty());
    }

    #[test]
    fn dropping_cancels_before_the_upload() {
        let path = file("cancel");
        // The worker stops in its first wake-up until the load has been dropped.
        let (release, gate) = channel::<()>();
        let (done, finished) = channel::<()>();
        let load = Load::start(
            path.clone(),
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
