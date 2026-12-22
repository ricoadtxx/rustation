//! `rustation process --color` on parts of two opposite survey lines of the real sample flights.
//! Skipped when `RUSTATION_DATA` is unset. Only counts and correlations are printed.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::Command;

use rustation_geo::{survey_lines, trajectory_from_sbg};
use rustation_testdata::{data_file, data_file_with_ext};

/// LAS 1.4 record lengths, and the fields read here.
const PDRF6_LEN: usize = 30;
const PDRF7_LEN: usize = 36;
/// Ground block whose mean is removed before correlating, millimetres (LAS scale).
const BLOCK_MM: i32 = 3000;
/// Seconds of each line on either side of the turn.
const LINE_PART_S: f64 = 10.0;

fn process(flight: &Path, out: &Path, window: &[String], extra: &[&str]) -> (String, Vec<i64>) {
    let o = Command::new(env!("CARGO_BIN_EXE_rustation"))
        .arg("process")
        .arg(flight)
        .arg("-o")
        .arg(out)
        .args(window)
        .args(extra)
        .output()
        .expect("run rustation");
    assert!(o.status.success(), "process exited with {:?}", o.status);
    let progress = String::from_utf8(o.stderr)
        .expect("utf-8 stderr")
        .lines()
        .map(|l| {
            l.strip_prefix("progress: ")
                .and_then(|v| v.parse().ok())
                .expect("only progress lines on stderr")
        })
        .collect();
    (String::from_utf8(o.stdout).expect("utf-8 output"), progress)
}

fn count(stdout: &str, key: &str) -> u64 {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("summary lacks {key}"))
}

/// Point records of an uncompressed LAS 1.4 file.
fn records(path: &Path, len: usize) -> Vec<Vec<u8>> {
    let b = fs::read(path).expect("read las");
    let at = u32::from_le_bytes(b[96..100].try_into().expect("4 bytes")) as usize;
    assert_eq!(
        usize::from(u16::from_le_bytes([b[105], b[106]])),
        len,
        "record length"
    );
    let n = u64::from_le_bytes(b[247..255].try_into().expect("8 bytes")) as usize;
    b[at..at + n * len]
        .chunks_exact(len)
        .map(<[u8]>::to_vec)
        .collect()
}

/// Correlation of photo luminance and lidar intensity of the coloured points, after removing the
/// mean of each ground block from both.
fn correlation(points: &[Vec<u8>]) -> f64 {
    let u16_at = |p: &[u8], i: usize| f64::from(u16::from_le_bytes([p[i], p[i + 1]]));
    let i32_at = |p: &[u8], i: usize| i32::from_le_bytes(p[i..i + 4].try_into().expect("4 bytes"));
    let mut blocks: HashMap<(i32, i32), Vec<(f64, f64)>> = HashMap::new();
    for p in points {
        let [r, g, b] = [30, 32, 34].map(|i| u16_at(p, i));
        if r + g + b == 0.0 {
            continue;
        }
        let key = (
            i32_at(p, 0).div_euclid(BLOCK_MM),
            i32_at(p, 4).div_euclid(BLOCK_MM),
        );
        blocks
            .entry(key)
            .or_default()
            .push((0.299 * r + 0.587 * g + 0.114 * b, u16_at(p, 12)));
    }
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    let mut keys: Vec<_> = blocks.keys().copied().collect();
    keys.sort_unstable();
    for k in keys {
        let v = &blocks[&k];
        let n = v.len() as f64;
        let mx = v.iter().map(|p| p.0).sum::<f64>() / n;
        let my = v.iter().map(|p| p.1).sum::<f64>() / n;
        for (x, y) in v {
            xy += (x - mx) * (y - my);
            xx += (x - mx) * (x - mx);
            yy += (y - my) * (y - my);
        }
    }
    xy / (xx * yy).sqrt()
}

fn flight(sample: &str, stem: &str) {
    let Some(sbg) = data_file(&format!("{sample}/{stem}.sbg")) else {
        println!("skip {sample}: data not available");
        return;
    };
    if data_file_with_ext("calibration/LiDAR", "profile").is_none()
        || data_file_with_ext("calibration/Camera", "camera").is_none()
    {
        println!("skip {sample}: calibration not available");
        return;
    }
    let dir = sbg.parent().expect("flight folder");
    let calib = dir.parent().expect("data folder").join("calibration");
    let (lidar, camera) = (calib.join("LiDAR"), calib.join("Camera"));

    // the end of one line, the turn and the start of the next, in the middle of the flight
    let (traj, _) = trajectory_from_sbg(BufReader::new(File::open(&sbg).expect("open sbg")))
        .expect("trajectory");
    let lines = survey_lines(&traj);
    let k = lines.len() / 2;
    let since_start = |t: rustation_time::GpsTime| (t.as_ns() - traj.span().0.as_ns()) as f64 / 1e9;
    let window: Vec<String> = [
        "--from".into(),
        (since_start(lines[k - 1].t1) - LINE_PART_S).to_string(),
        "--to".into(),
        (since_start(lines[k].t0) + LINE_PART_S).to_string(),
        "--calib".into(),
        lidar.to_str().expect("utf-8 path").into(),
    ]
    .into();
    let camera = camera.to_str().expect("utf-8 path");

    let tmp: PathBuf =
        std::env::temp_dir().join(format!("rustation-color-{sample}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create scratch dir");

    let plain_path = tmp.join("plain.las");
    let (plain_out, quiet) = process(dir, &plain_path, &window, &[]);
    assert!(quiet.is_empty());
    assert!(!plain_out.contains("photos"));

    let color = |name: &str, latency: &[&str]| {
        let path = tmp.join(name);
        let mut extra = vec!["--color", "--progress", "--camera-calib", camera];
        extra.extend(latency);
        let (out, progress) = process(dir, &path, &window, &extra);
        assert!(progress.windows(2).all(|w| w[0] < w[1]), "monotonic");
        assert_eq!(progress.last(), Some(&100));
        (out, records(&path, PDRF7_LEN))
    };
    let (out, points) = color("color.las", &[]);
    let written = count(&out, "points_written");
    assert_eq!(points.len() as u64, written);
    assert_eq!(written, count(&plain_out, "points_written"));
    let colored = count(&out, "points_colored");
    assert_eq!(colored + count(&out, "points_uncolored"), written);
    let black = points.iter().filter(|p| p[30..36] == [0; 6]).count() as u64;
    assert!(black >= count(&out, "points_uncolored") && colored > 0);
    let (photos, used) = (count(&out, "photos"), count(&out, "photos_used"));
    assert!(used > 0 && used + count(&out, "photos_without_pose") <= photos);
    assert!(out.contains("camera_calibration: user"));

    // colour changes the format only: coordinates, intensity and the rest are those without it
    let plain = records(&plain_path, PDRF6_LEN);
    assert!(
        plain
            .iter()
            .zip(&points)
            .all(|(a, b)| a[..] == b[..PDRF6_LEN])
    );

    let best = correlation(&points);
    let early = correlation(&color("early.las", &["--photo-latency", "-0.05"]).1);
    let late = correlation(&color("late.las", &["--photo-latency", "0.55"]).1);
    println!(
        "{sample}: points={written} colored={colored} photos={photos} used={used} \
         correlation default={best:.4} early={early:.4} late={late:.4}"
    );
    assert!(best > 2.0 * early.max(late) && best > early.max(late) + 0.005);
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418");
}

#[test]
fn sample2() {
    flight("sample2", "YS-20261219-023708");
}

/// Position in millimetres of a point record.
fn mm(r: &[u8]) -> [f64; 3] {
    [0, 4, 8].map(|i| f64::from(i32::from_le_bytes(r[i..i + 4].try_into().expect("4 bytes"))))
}

/// Typed LiDAR and camera calibration replaces the flight's and changes what it should, and only
/// that; the thread count changes nothing.
#[test]
fn user_calibration_replaces_the_flight_values() {
    let Some(sbg) = data_file("sample1/YS-20261126-084418.sbg") else {
        println!("skip: data not available");
        return;
    };
    let dir = sbg.parent().expect("flight folder");
    let calib = dir.parent().expect("data folder").join("calibration");
    let (traj, _) = trajectory_from_sbg(BufReader::new(File::open(&sbg).expect("open sbg")))
        .expect("trajectory");
    let lines = survey_lines(&traj);
    let start = lines[lines.len() / 2].t0.as_ns() - traj.span().0.as_ns();
    let from = start as f64 / 1e9 + LINE_PART_S;

    let tmp = std::env::temp_dir().join(format!("rustation-overrides-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create scratch dir");
    let lidar = |z: u8| {
        format!(
            "lidar:\n  calibration:\n    selected: mounting-parameters\n    mounting-parameters:\n      \
             boresights: [0, 0, 0]\n      lever-arms: [0, 0, {z}]\n"
        )
    };
    let camera = "camera:\n  cameras:\n    0:\n      mounting-parameters:\n        \
                  boresights: [0, 0, 90]\n";
    let run = |name: &str, yaml: &str, threads: &str| {
        let (out, over) = (
            tmp.join(name).with_extension("las"),
            tmp.join(name).with_extension("yaml"),
        );
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustation"));
        cmd.env("RAYON_NUM_THREADS", threads)
            .arg("process")
            .arg(dir)
            .arg("-o")
            .arg(&out)
            .args([
                "--from",
                &from.to_string(),
                "--to",
                &(from + 1.0).to_string(),
            ])
            .arg("--calib")
            .arg(calib.join("LiDAR"))
            .arg("--color")
            .arg("--camera-calib")
            .arg(calib.join("Camera"));
        if !yaml.is_empty() {
            fs::write(&over, yaml).expect("write overrides");
            cmd.arg("--overrides").arg(&over);
        }
        let o = cmd.output().expect("run rustation");
        assert!(o.status.success(), "{name} exited with {:?}", o.status);
        let summary = String::from_utf8(o.stdout).expect("utf-8 output");
        let applied = summary.contains("overrides: applied");
        assert_eq!(applied, !yaml.is_empty(), "{name}: the summary records it");
        records(&out, PDRF7_LEN)
    };
    let flight = run("flight", "", "3");
    assert!(!flight.is_empty());
    assert!(flight == run("threads", "", "16"), "thread count");

    // the lever arms differ by 1 m, so every point moves by 1 m (UTM scale and rounding aside)
    let (a, b) = (
        run("lidar0", &lidar(0), "16"),
        run("lidar1", &lidar(1), "16"),
    );
    assert!(a.len() == flight.len() && a.len() == b.len());
    let wrong = a.iter().zip(&b).filter(|(a, b)| {
        let (a, b) = (mm(a), mm(b));
        let moved = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
        (moved - 1000.0).abs() > 3.0
    });
    assert_eq!(wrong.count(), 0);

    // the camera turned by 90 degrees: same points, other colours
    let turned = run("camera", camera, "16");
    let same = |range: std::ops::Range<usize>| {
        let equal = |(a, b): &(&Vec<u8>, &Vec<u8>)| a[range.clone()] == b[range.clone()];
        flight.iter().zip(&turned).filter(equal).count()
    };
    assert_eq!(same(0..PDRF6_LEN), flight.len());
    assert!(same(PDRF6_LEN..PDRF7_LEN) < flight.len() / 2);
    let _ = fs::remove_dir_all(&tmp);
}
