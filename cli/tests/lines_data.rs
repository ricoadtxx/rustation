//! `process --lines` on two short pieces of real survey lines, compared with `--from`/`--to` runs over
//! the same intervals. Skipped when the data is unset. Only counts are printed.

use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::process::{Command, Output};

use rustation_geo::{survey_lines, trajectory_from_sbg};
use rustation_testdata::{data_file, data_file_with_ext};

const NS_PER_S: i64 = 1_000_000_000;
const PIECE_S: i64 = 3;

fn process(flight: &Path, calib: &Path, out: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustation"))
        .arg("process")
        .arg(flight)
        .arg("-o")
        .arg(out)
        .arg("--calib")
        .arg(calib)
        .args(extra)
        .output()
        .expect("run rustation")
}

/// Point records of an uncompressed LAS 1.4 PDRF 6 file.
fn records(path: &Path) -> Vec<Vec<u8>> {
    let b = fs::read(path).expect("read las");
    let start = u32::from_le_bytes(b[96..100].try_into().expect("4 bytes")) as usize;
    let count = u64::from_le_bytes(b[247..255].try_into().expect("8 bytes")) as usize;
    let out: Vec<Vec<u8>> = b[start..]
        .as_chunks::<30>()
        .0
        .iter()
        .take(count)
        .map(|r| r.to_vec())
        .collect();
    assert_eq!(out.len(), count);
    out
}

fn source_id(r: &[u8]) -> u16 {
    u16::from_le_bytes([r[20], r[21]])
}

/// LAS GPS time: adjusted standard GPS time, seconds.
fn gps_time(r: &[u8]) -> f64 {
    f64::from_le_bytes(r[22..30].try_into().expect("8 bytes"))
}

fn seconds(ns: i64) -> String {
    format!("{}.{:09}", ns / NS_PER_S, ns % NS_PER_S)
}

#[test]
fn manual_lines_match_time_windows() {
    let (Some(hesai), Some(sbg), Some(profile)) = (
        data_file("sample1/YS-20261126-084418.hesai"),
        data_file("sample1/YS-20261126-084418.sbg"),
        data_file_with_ext("calibration/LiDAR", "profile"),
    ) else {
        println!("skip: data not available");
        return;
    };
    let dir = hesai.parent().expect("flight folder");
    let calib = profile.parent().expect("calibration folder");
    let tmp = std::env::temp_dir().join(format!("rustation-lines-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create scratch dir");

    let (traj, _) = trajectory_from_sbg(BufReader::new(fs::File::open(sbg).expect("open sbg")))
        .expect("trajectory");
    let t0 = traj.span().0.as_ns();
    let lines = survey_lines(&traj);
    assert!(lines.len() >= 2);
    // whole seconds from the trajectory start, so that --from/--to gives the same nanoseconds
    let pieces: Vec<(i64, i64)> = lines[..2]
        .iter()
        .map(|l| {
            let from = (l.t0.as_ns() - t0) / NS_PER_S + 5;
            (from, from + PIECE_S)
        })
        .collect();
    let at = |s: i64| t0 + s * NS_PER_S;
    let file = tmp.join("lines.txt");
    let text: String = pieces
        .iter()
        .map(|&(f, t)| format!("{} {}\n", seconds(at(f)), seconds(at(t))))
        .collect();
    fs::write(&file, format!("# two pieces\n{text}")).expect("write lines");

    let manual = tmp.join("manual.las");
    let out = process(
        dir,
        calib,
        &manual,
        &["--lines", file.to_str().expect("utf-8 path")],
    );
    assert!(out.status.success(), "process exited with {:?}", out.status);
    let so = String::from_utf8(out.stdout).expect("utf-8 output");
    assert!(so.contains("\nlines: 2\nlines_source: file\n"));
    let got = records(&manual);

    let mut want = Vec::new();
    for (i, &(from, to)) in pieces.iter().enumerate() {
        let las = tmp.join("window.las");
        let out = process(
            dir,
            calib,
            &las,
            &["--from", &from.to_string(), "--to", &to.to_string()],
        );
        assert!(out.status.success(), "process exited with {:?}", out.status);
        let window = records(&las);
        assert!(!window.is_empty());
        let id = u16::try_from(i + 1).expect("line id");
        // LAS time rounds to about 0.1 us
        let adjusted = |s| (at(s) - 1_000_000_000 * NS_PER_S) as f64 / NS_PER_S as f64;
        let of_line: Vec<&Vec<u8>> = got.iter().filter(|r| source_id(r) == id).collect();
        assert_eq!(of_line.len(), window.len());
        assert!(
            of_line
                .iter()
                .all(|r| { (adjusted(from)..=adjusted(to)).contains(&gps_time(r)) })
        );
        want.extend(window);
    }
    // same records in the same order, apart from the line number
    assert_eq!(got.len(), want.len());
    assert!(
        got.iter()
            .zip(&want)
            .all(|(a, b)| a[..20] == b[..20] && a[22..] == b[22..])
    );
    println!("manual lines: points={}", got.len());
    let _ = fs::remove_dir_all(&tmp);
}
