//! `rustation sbet` on the sample flights. Needs `RUSTATION_DATA` (skipped without it, failure with
//! `RUSTATION_REQUIRE_DATA=1`) and RTKLIB (`RUSTATION_RTKLIB`; `RUSTATION_REQUIRE_RTKLIB=1` makes a
//! missing one a failure). The base position comes from the official `koordinat_base.txt` (the height
//! label decides ellipsoid or orthometric; orthometric uses `--geoid-n sbg`), is passed to the binary
//! and never printed. Only counts and statistics are printed. For sample1 the figures are printed
//! beside the vendor report values (MANIFEST), without a pass/fail on the vendor values.

use std::fs;
use std::io::BufReader;
use std::path::PathBuf;
use std::process::Command;

use rustation_ins::{SBET_RECORD_BYTES, SMRMSG_RECORD_BYTES, read_sbet};
use rustation_testdata::data_file;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustation-sbet-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// `--base-llh` text from the official `koordinat_base.txt` and whether the height is orthometric.
/// Never printed.
fn official_base_llh(file: &std::path::Path) -> (String, bool) {
    let text = fs::read_to_string(file).expect("read koordinat_base");
    let v: Vec<&str> = text
        .lines()
        .map(|l| l.rsplit('\t').next().expect("field").trim())
        .collect();
    assert_eq!(v.len(), 3, "koordinat_base has 3 lines");
    let label = text.lines().nth(2).expect("height line").to_lowercase();
    assert!(
        label.contains("geodetic") != label.contains("orthometric"),
        "height label names exactly one height type"
    );
    (v.join(","), label.contains("orthometric"))
}

fn value(stdout: &str, key: &str) -> f64 {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("summary lacks {key}"))
}

fn flight(sample: &str, sbg: &str, vendor: bool) {
    let Some(sbg) = data_file(&format!("{sample}/{sbg}")) else {
        println!("skip {sample}: data not available");
        return;
    };
    if rustation_gnss::Rtklib::locate().is_err() {
        assert!(
            !std::env::var("RUSTATION_REQUIRE_RTKLIB").is_ok_and(|v| v == "1"),
            "RTKLIB required but not found"
        );
        println!("skip {sample}: RTKLIB not available");
        return;
    }
    let dir = sbg.parent().expect("flight folder");
    let tmp = scratch(sample);
    let out = tmp.join("traj.sbet");
    let (llh, orthometric) = official_base_llh(
        &data_file(&format!("{sample}/koordinat_base.txt")).expect("koordinat_base.txt"),
    );
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustation"));
    cmd.arg("sbet")
        .arg(dir)
        .arg("-o")
        .arg(&out)
        .arg("--base-llh")
        .arg(&llh);
    if orthometric {
        cmd.args(["--base-height", "orthometric", "--geoid-n", "sbg"]);
    }
    cmd.args(["--base-name", "BM_TEST", "--progress"]);
    let res = cmd.output().expect("run rustation");
    assert!(res.status.success(), "sbet exited with {:?}", res.status);
    let so = String::from_utf8(res.stdout).expect("utf-8 output");
    let percents: Vec<i64> = String::from_utf8_lossy(&res.stderr)
        .lines()
        .filter_map(|l| l.strip_prefix("progress: ")?.parse().ok())
        .collect();
    assert!(
        percents.windows(2).all(|w| w[1] > w[0]) && percents.last() == Some(&100),
        "progress rises to 100"
    );
    // the epochs of RTKLIB were followed: more than the stage ends
    assert!(percents.len() > 30, "progress steps: {}", percents.len());
    println!("{sample}: progress steps={}", percents.len());

    let pdf = fs::read(tmp.join("traj_sbet_report.pdf")).expect("report");
    assert!(pdf.starts_with(b"%PDF-") && pdf.ends_with(b"%%EOF"));
    assert!(pdf.len() < 8_000_000, "report size");
    println!("{sample}: report_bytes={}", pdf.len());
    let report = String::from_utf8_lossy(&pdf);
    assert!(report.contains("(This report contains the base station coordinates. With them, the graphs can reveal where the flight took place.) Tj"));
    assert!(report.contains("(BM_TEST) Tj"));
    // the satellite pages were made from the run's own files
    for title in [
        "Number of satellites, GPS",
        "Rover GNSS quality",
        "GPS 1C",
        "Elevation \\(\\260\\)",
        "Azimuth \\(\\260\\)",
        "Dilution of precision",
        "Base GNSS quality",
    ] {
        let want = format!("({title}) Tj");
        assert!(report.contains(&want), "report lacks {title}");
    }
    assert!(!report.contains("(No data"), "a satellite part is empty");
    // the report holds the base (booleans only: nothing of it may reach the output)
    let part: Vec<f64> = llh
        .split(',')
        .map(|v| v.trim().parse().expect("llh"))
        .collect();
    for (v, plus, minus) in [(part[0], 'N', 'S'), (part[1], 'E', 'W')] {
        let side = if v < 0.0 { minus } else { plus };
        let want = format!("({:.9}\\260 {side}) Tj", v.abs());
        assert!(report.matches(&want).count() == 1, "base coordinate once");
    }
    // the separation table (RMS) agrees with the summary
    for key in [
        "sep_h_rms_m",
        "sep_v_rms_m",
        "sep_roll_pitch_rms_deg",
        "sep_heading_rms_deg",
    ] {
        let want = format!("({:.4}) Tj", value(&so, key));
        assert!(report.contains(&want), "report lacks {key}");
    }
    // and nothing else does: latitude and longitude to 4 decimals (about 11 m), height to 2
    let err = String::from_utf8_lossy(&res.stderr);
    for (k, (v, decimals)) in llh.split(',').zip([4, 4, 2]).enumerate() {
        let v = v.trim().trim_start_matches('-');
        let end = v
            .find('.')
            .map_or(v.len(), |dot| (dot + 1 + decimals).min(v.len()));
        assert!(!so.contains(&v[..end]), "stdout holds base field {k}");
        assert!(!err.contains(&v[..end]), "stderr holds base field {k}");
    }

    let n = value(&so, "sbet_records") as usize;
    let size = fs::metadata(&out).expect("sbet file").len() as usize;
    assert_eq!(size, n * SBET_RECORD_BYTES, "file size = records * 136");
    let smr = tmp.join("traj_smrmsg.out");
    let nsm = value(&so, "smrmsg_records") as usize;
    assert_eq!(
        fs::metadata(&smr).expect("smrmsg file").len() as usize,
        nsm * SMRMSG_RECORD_BYTES
    );
    assert!(nsm > 0);
    let recs = read_sbet(BufReader::new(fs::File::open(&out).expect("open"))).expect("read sbet");
    assert_eq!(recs.len(), n);
    assert!(
        recs.windows(2).all(|w| w[1].sow_s > w[0].sow_s),
        "times increase"
    );
    let tau = std::f64::consts::TAU;
    assert!(
        recs.iter()
            .all(|r| r.lat_rad.abs() <= std::f64::consts::FRAC_PI_2
                && (0.0..tau).contains(&r.heading_rad)
                && r.wander_rad == 0.0),
        "latitude, heading and wander ranges"
    );
    let (a, b) = (recs[0].sow_s, recs[n - 1].sow_s);
    println!(
        "{sample}: sbet_records={n} smrmsg_records={nsm} span_s={:.1}",
        b - a
    );
    for k in [
        "base_antenna_h_m",
        "snr_mask_l1_dbhz",
        "rover_l1_obs",
        "rover_l1_obs_masked",
        "rover_l1_obs_masked_pct",
        "ppk_epochs",
        "ppk_fix_pct",
        "updates_used",
        "updates_rejected",
        "updates_forced",
        "mean_nis",
        "sep_h_rms_m",
        "sep_v_rms_m",
        "sep_roll_pitch_rms_deg",
        "sep_heading_rms_deg",
        "sigma_h_mean_m",
        "sigma_v_mean_m",
        "sigma_roll_mean_deg",
        "sigma_pitch_mean_deg",
        "sigma_heading_mean_deg",
        "seconds",
    ] {
        println!("{sample}: {k}={}", value(&so, k));
    }
    if vendor {
        // vendor report figures are read from data/MANIFEST.md (AGENTS.md §6); comparison only,
        // the separations are not the same quantity (vendor: forward vs backward)
        let v = |label: &str, idx: usize| manifest_value(label, idx);
        let rp = (value(&so, "sigma_roll_mean_deg") + value(&so, "sigma_pitch_mean_deg")) / 2.0;
        for (name, ours, vendor) in [
            (
                "sigma_h_m",
                value(&so, "sigma_h_mean_m"),
                v("Akurasi posisi terestimasi horizontal (m)", 0),
            ),
            (
                "sigma_v_m",
                value(&so, "sigma_v_mean_m"),
                v("Akurasi posisi terestimasi vertikal (m)", 0),
            ),
            (
                "sigma_roll_pitch_deg",
                rp,
                v("Akurasi sikap roll/pitch (°)", 0),
            ),
            (
                "sigma_heading_deg",
                value(&so, "sigma_heading_mean_deg"),
                v("Akurasi heading (°)", 0),
            ),
            (
                "sep_h_rms_m",
                value(&so, "sep_h_rms_m"),
                v("Separasi maju-mundur posisi horizontal (m)", 2),
            ),
            (
                "sep_v_rms_m",
                value(&so, "sep_v_rms_m"),
                v("Separasi posisi vertikal (m)", 2),
            ),
            (
                "sep_roll_pitch_rms_deg",
                value(&so, "sep_roll_pitch_rms_deg"),
                v("Separasi sikap roll/pitch (°)", 2),
            ),
            (
                "sep_heading_rms_deg",
                value(&so, "sep_heading_rms_deg"),
                v("Separasi heading (°)", 2),
            ),
        ] {
            println!("{sample}: vs_vendor {name} ours={ours:.4} vendor={vendor:.4}");
        }
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418.sbg", true);
}

#[test]
fn sample2() {
    flight("sample2", "YS-20261219-023708.sbg", false);
}

/// Value `idx` of the MANIFEST table row `| <label> | a / b / c / d / e |` (decimal comma).
fn manifest_value(label: &str, idx: usize) -> f64 {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/MANIFEST.md");
    let text = fs::read_to_string(path).expect("read data/MANIFEST.md");
    let row = text
        .lines()
        .find(|l| l.starts_with(&format!("| {label} |")))
        .unwrap_or_else(|| panic!("MANIFEST row {label}"));
    let cell = row.split('|').nth(2).expect("value cell");
    cell.split('/')
        .nth(idx)
        .expect("value index")
        .trim()
        .replace('−', "-")
        .replace(',', ".")
        .parse()
        .expect("number")
}
