//! `rustation ppk` on the sample flights. Needs `RUSTATION_DATA` (skipped without it, failure with
//! `RUSTATION_REQUIRE_DATA=1`) and RTKLIB (`RUSTATION_RTKLIB`; `RUSTATION_REQUIRE_RTKLIB=1` makes a
//! missing one a failure). The base position is read from the base RINEX header, passed to the binary,
//! and never printed. Only counts and percentages are printed.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use rustation_geo::Vec3;
use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_gnss::{Rtklib, obs_span};
use rustation_testdata::data_file;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustation-ppk-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// `--base-llh` text from the `APPROX POSITION XYZ` line of a RINEX header. Never printed.
fn base_llh(obs: &std::path::Path) -> String {
    let text = fs::read_to_string(obs).expect("read base obs");
    let line = text
        .lines()
        .take_while(|l| !l.contains("END OF HEADER"))
        .find(|l| l.contains("APPROX POSITION XYZ"))
        .expect("header has a position");
    let v: Vec<f64> = line[..60]
        .split_whitespace()
        .map(|s| s.parse().expect("number"))
        .collect();
    let g = ecef_to_geodetic(&Vec3::new(v[0], v[1], v[2]));
    format!(
        "{:.9},{:.9},{:.4}",
        g.lat_rad.to_degrees(),
        g.lon_rad.to_degrees(),
        g.h_m
    )
}

fn value(stdout: &str, key: &str) -> f64 {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("summary lacks {key}"))
}

fn flight(sample: &str, sbg: &str, base_obs: &str) {
    let (Some(sbg), Some(base)) = (
        data_file(&format!("{sample}/{sbg}")),
        data_file(&format!("{sample}/{base_obs}")),
    ) else {
        println!("skip {sample}: data not available");
        return;
    };
    match Rtklib::locate() {
        Ok(_) => {}
        Err(e) => {
            assert!(
                !std::env::var("RUSTATION_REQUIRE_RTKLIB").is_ok_and(|v| v == "1"),
                "RTKLIB required but not found: {e}"
            );
            println!("skip {sample}: RTKLIB not available");
            return;
        }
    }
    let dir = sbg.parent().expect("flight folder");
    let tmp = scratch(sample);
    let out_pos = tmp.join("sol.pos");

    let res = Command::new(env!("CARGO_BIN_EXE_rustation"))
        .arg("ppk")
        .arg(dir)
        .arg("-o")
        .arg(&out_pos)
        .arg("--base-llh")
        .arg(base_llh(&base))
        .output()
        .expect("run rustation");
    assert!(res.status.success(), "ppk exited with {:?}", res.status);
    let so = String::from_utf8(res.stdout).expect("utf-8 output");

    let work = tmp.join("sol_ppk");
    for f in [
        "rover.ubx",
        "rover.obs",
        "rover.nav",
        "solution.pos",
        "solution.pos.conf",
    ] {
        assert!(work.join(f).is_file(), "missing intermediate file {f}");
    }
    assert!(out_pos.is_file());
    let rover_epochs = obs_span(&work.join("rover.obs")).expect("rover obs").epochs;
    assert_eq!(value(&so, "epochs") as usize, rover_epochs);
    let lines = value(&so, "lines") as usize;
    assert!(lines > 0);
    assert_eq!(so.lines().filter(|l| l.starts_with("line ")).count(), lines);
    for l in so.lines() {
        let key = l.split([':', ' ']).next().unwrap_or_default();
        assert!(
            [
                "epochs",
                "fix_pct",
                "float_pct",
                "single_pct",
                "lines",
                "line",
                "lines_fix_pct",
                "seconds"
            ]
            .contains(&key),
            "unexpected summary key"
        );
    }

    println!(
        "{sample}: epochs={rover_epochs} fix_pct={:.2} float_pct={:.2} single_pct={:.2} lines={lines} lines_fix_pct={:.2} seconds={:.1}",
        value(&so, "fix_pct"),
        value(&so, "float_pct"),
        value(&so, "single_pct"),
        value(&so, "lines_fix_pct"),
        value(&so, "seconds"),
    );
    for l in so.lines().filter(|l| l.starts_with("line ")) {
        println!("{sample}: {l}");
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418.sbg", "0174330b.26o");
}

#[test]
fn sample2() {
    flight("sample2", "YS-20261219-023708.sbg", "BM1_3531.26O");
}
