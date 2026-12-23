//! `rustation info` on the real sample flights. Skipped when `RUSTATION_DATA` is unset.
//! Only counts are printed; calibration file names (they hold the scanner serial) are never shown.

use std::process::Command;

use rustation_parse::hesai::{HEADER_LEN, PACKET_LEN};
use rustation_testdata::{data_file, data_file_with_ext};

fn info(arg: &std::path::Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_rustation"))
        .arg("info")
        .arg(arg)
        .output()
        .expect("run rustation");
    assert!(out.status.success(), "info exited with {:?}", out.status);
    String::from_utf8(out.stdout).expect("utf-8 output")
}

fn folder(sample: &str, stem: &str) {
    let Some(hesai) = data_file(&format!("{sample}/{stem}.hesai")) else {
        println!("skip {sample}: data not available");
        return;
    };
    let dir = hesai.parent().expect("flight folder").to_path_buf();
    let packets = (std::fs::metadata(&hesai).expect("hesai metadata").len() - HEADER_LEN as u64)
        / PACKET_LEN as u64;
    let out = info(&dir);
    assert!(
        out.contains(&format!("packets: {packets}\n")),
        "hesai packet count differs from the file size"
    );
    assert!(out.contains("bad_packets: 0\n"));
    assert!(out.contains("clock: ok\n"));
    assert!(out.contains("leap: 18\n"), "leap seconds not 18");
    assert!(out.contains("lever_arm: present\n"));
    assert!(out.contains("imu_first_gpst: week "));
    println!(
        "{sample}: packets={packets}, output lines={}",
        out.lines().count()
    );
}

#[test]
fn sample1() {
    folder("sample1", "YS-20261126-084418");
}

#[test]
fn sample2() {
    folder("sample2", "YS-20261219-023708");
}

/// Calibration is shared by both flights in `calibration/`.
#[test]
fn calibration_files_hide_names_and_values() {
    for (dir, ext, key) in [
        ("calibration/LiDAR", "profile", "lidar_beams: 32\n"),
        ("calibration/Camera", "camera", "cameras: "),
    ] {
        let Some(path) = data_file_with_ext(dir, ext) else {
            println!("skip {ext}: data not available");
            continue;
        };
        let stem = path
            .file_stem()
            .expect("file stem")
            .to_string_lossy()
            .into_owned();
        let out = info(&path);
        assert!(out.contains(key), "calibration summary missing");
        assert!(!out.contains(&stem), "output holds a calibration file name");
    }
}
