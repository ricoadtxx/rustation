//! `rustation process` on a 10 s window of the real sample flights. Skipped when `RUSTATION_DATA`
//! is unset. Only counts are printed; positions and calibration file names never are.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use rustation_testdata::{data_file, data_file_with_ext};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustation-process-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn process(flight: &Path, calib: &Path, out: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustation"))
        .arg("process")
        .arg(flight)
        .arg("-o")
        .arg(out)
        .arg("--calib")
        .arg(calib)
        .args(["--from", "600", "--to", "610"])
        .args(extra)
        .output()
        .expect("run rustation")
}

/// Value of a `key: value` stdout line.
fn count(stdout: &str, key: &str) -> u64 {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("summary lacks {key}"))
}

fn flight(sample: &str, stem: &str) {
    let Some(hesai) = data_file(&format!("{sample}/{stem}.hesai")) else {
        println!("skip {sample}: data not available");
        return;
    };
    let Some(profile) = data_file_with_ext("calibration/LiDAR", "profile") else {
        println!("skip {sample}: calibration not available");
        return;
    };
    let dir = hesai.parent().expect("flight folder");
    let calib = profile.parent().expect("calibration folder");
    let tmp = scratch(sample);
    let (a, b) = (tmp.join("a.laz"), tmp.join("b.laz"));

    let t = std::time::Instant::now();
    let out = process(dir, calib, &a, &[]);
    let secs = t.elapsed().as_secs_f64();
    assert!(out.status.success(), "process exited with {:?}", out.status);
    let so = String::from_utf8(out.stdout).expect("utf-8 output");
    let written = count(&so, "points_written");
    assert!(written > 0);
    assert_eq!(
        count(&so, "returns"),
        written
            + count(&so, "outside_trajectory")
            + count(&so, "scan_angle_dropped")
            + count(&so, "outside_window")
    );
    assert_eq!(count(&so, "scan_angle_dropped"), 0);
    assert!(so.contains("crs: EPSG:32"));
    assert!(so.contains("calibration: user\noverrides: none\nadjust: none\n"));
    for l in so.lines() {
        let key = l.split(':').next().unwrap_or_default();
        assert!(
            [
                "trajectory",
                "calibration",
                "overrides",
                "adjust",
                "lines",
                "lines_source",
                "packets",
                "packets_bad_utc",
                "returns",
                "outside_window",
                "scan_angle_dropped",
                "outside_trajectory",
                "points_written",
                "crs",
                "seconds"
            ]
            .contains(&key),
            "unexpected summary key"
        );
    }

    let bytes = fs::read(&a).expect("read laz");
    assert_eq!(&bytes[..4], b"LASF");
    let header_count = u64::from_le_bytes(bytes[247..255].try_into().expect("8 bytes"));
    assert_eq!(header_count, written);

    // determinism: a second run is byte-identical
    // the file itself gives the same bytes as the folder that holds it
    let out = process(dir, &profile, &b, &[]);
    assert!(out.status.success());
    assert_eq!(bytes, fs::read(&b).expect("read second laz"));

    // isolated points: counted on their own line, the rest is written as before
    assert!(!so.contains("outliers_removed"));
    let out = process(dir, calib, &b, &["--remove-outliers"]);
    assert!(out.status.success());
    let clean = String::from_utf8(out.stdout).expect("utf-8 output");
    let removed = count(&clean, "outliers_removed");
    assert_eq!(count(&clean, "points_written") + removed, written);
    assert!(removed * 100 < written, "1% or more removed");
    assert!(clean.contains(&format!("outliers_removed: {removed}\npoints_written: ")));
    println!("{sample}: outliers_removed={removed}");

    // the view copy changes nothing else; here the window is small enough to be copied whole
    let view = tmp.join("v.laz");
    let out = process(
        dir,
        calib,
        &b,
        &["--view", view.to_str().expect("utf-8 path")],
    );
    assert!(out.status.success());
    let with_view = String::from_utf8(out.stdout).expect("utf-8 output");
    assert_eq!(bytes, fs::read(&b).expect("read laz"));
    assert_eq!(count(&with_view, "view_points"), written.min(5_000_000));
    assert!(with_view.contains(&format!("points_written: {written}\nview_points: ")));
    if written <= 5_000_000 {
        // the same file but for the header bounds, which follow the stored coordinates
        let mut a = bytes.clone();
        let mut v = fs::read(&view).expect("read view");
        a[179..227].fill(0);
        v[179..227].fill(0);
        assert_eq!(a, v, "view differs from the cloud");
    }

    // a narrow scan-angle window keeps fewer points
    let out = process(dir, calib, &b, &["--scan-angle", "30"]);
    assert!(out.status.success());
    let so30 = String::from_utf8(out.stdout).expect("utf-8 output");
    let w30 = count(&so30, "points_written");
    assert!(w30 < written && count(&so30, "scan_angle_dropped") > 0);
    assert_eq!(count(&so30, "returns"), count(&so, "returns"));

    println!(
        "{sample}: packets={} returns={} points={written} outside_trajectory={} outside_window={} points_at_30deg={w30} first_run_s={secs:.1}",
        count(&so, "packets"),
        count(&so, "returns"),
        count(&so, "outside_trajectory"),
        count(&so, "outside_window"),
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418");
}

#[test]
fn sample6() {
    flight("sample6", "YS-20261219-023708");
}
