//! GCP check of the full chain on sample1 with our SBET trajectory, over the whole flight. Needs
//! `RUSTATION_DATA` (skip, or failure with `RUSTATION_REQUIRE_DATA=1`) and RTKLIB. Only residual
//! lines (counts, dz) are printed; GCP coordinates and file names never are.
//! Ignored by default (about 45 min in release: SBET, a two-pass `process --adjust`, one `--apply-adjust` pass). Run with
//! `cargo test -p rustation-cli --release --test gcp_data -- --ignored`.
//! Thresholds (5c, with `--adjust`): the adjusted GCP and strip RMSE are at most `VENDOR_FACTOR`
//! times the vendor's final RMSE (MANIFEST), and the strip RMSE falls. Before 5c, 2026-12-22:
//! GCP mean -0.219 m, RMSE 0.221 m (vendor initial 0.185 m); strip RMSE 0.142 m.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rustation_testdata::{data_file, data_file_with_ext};

/// Our adjusted GCP and strip RMSE may be at most this many times the vendor's final ones.
const VENDOR_FACTOR: f64 = 1.5;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustation-gcp-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// `--base-llh` text from `koordinat_base.txt` and whether the height is orthometric. Never printed.
fn official_base_llh(file: &Path) -> (String, bool) {
    let text = fs::read_to_string(file).expect("read koordinat_base");
    let v: Vec<&str> = text
        .lines()
        .map(|l| l.rsplit('\t').next().expect("field").trim())
        .collect();
    assert_eq!(v.len(), 3, "koordinat_base has 3 lines");
    let label = text.lines().nth(2).expect("height line").to_lowercase();
    (v.join(","), label.contains("orthometric"))
}

fn value(stdout: &str, key: &str) -> f64 {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("summary lacks {key}"))
}

/// Vendor final RMSE from the MANIFEST line containing `marker`, "... RMSE a → b" (decimal comma):
/// the value after the arrow that follows the first "RMSE ".
fn vendor_final_rmse(marker: &str) -> f64 {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/MANIFEST.md");
    let text = fs::read_to_string(path).expect("read data/MANIFEST.md");
    let line = text
        .lines()
        .find(|l| l.contains(marker))
        .expect("MANIFEST line");
    let rest = line.split("RMSE ").nth(1).expect("RMSE value");
    let after = rest.split('→').nth(1).expect("arrow");
    after
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .collect::<String>()
        .replace(',', ".")
        .parse()
        .expect("number")
}

fn run_process(
    flight: &Path,
    calib: &Path,
    out: &Path,
    gcp: &Path,
    sbet: &Path,
    mode: &[&str],
) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustation"));
    cmd.arg("process")
        .arg(flight)
        .arg("-o")
        .arg(out)
        .arg("--calib")
        .arg(calib)
        .arg("--gcp")
        .arg(gcp)
        .arg("--trajectory")
        .arg(sbet)
        .arg("--strips")
        .args(mode);
    let t = std::time::Instant::now();
    let res = cmd.output().expect("run rustation");
    let secs = t.elapsed().as_secs_f64();
    assert!(res.status.success(), "process exited with {:?}", res.status);
    let so = String::from_utf8(res.stdout).expect("utf-8 output");
    println!("process: wall_s={secs:.1}");
    for l in so.lines().filter(|l| {
        ["gcp", "lines:", "trajectory:", "strip", "adjust"]
            .iter()
            .any(|p| l.starts_with(p))
    }) {
        println!("{l}");
    }
    so
}

#[test]
#[ignore = "about 45 min; run with --ignored"]
fn sample1_gcp_residuals() {
    let Some(sbg) = data_file("sample1/YS-20261126-084418.sbg") else {
        println!("skip sample1: data not available");
        return;
    };
    let Some(gcp) = data_file("sample1/GCP ELLIPSOID.txt") else {
        println!("skip sample1: gcp not available");
        return;
    };
    let Some(profile) = data_file_with_ext("calibration/LiDAR", "profile") else {
        println!("skip sample1: calibration not available");
        return;
    };
    if rustation_gnss::Rtklib::locate().is_err() {
        assert!(
            !std::env::var("RUSTATION_REQUIRE_RTKLIB").is_ok_and(|v| v == "1"),
            "RTKLIB required but not found"
        );
        println!("skip sample1: RTKLIB not available");
        return;
    }
    let flight = sbg.parent().expect("flight folder");
    let calib = profile.parent().expect("calibration folder");
    let tmp = scratch("sample1");
    let sbet = tmp.join("traj.sbet");
    let (llh, orthometric) =
        official_base_llh(&data_file("sample1/koordinat_base.txt").expect("koordinat_base.txt"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustation"));
    cmd.arg("sbet")
        .arg(flight)
        .arg("-o")
        .arg(&sbet)
        .arg("--base-llh")
        .arg(llh);
    if orthometric {
        cmd.args(["--base-height", "orthometric", "--geoid-n", "sbg"]);
    }
    let res = cmd.output().expect("run rustation");
    assert!(res.status.success(), "sbet exited with {:?}", res.status);

    let so = run_process(
        flight,
        calib,
        &tmp.join("a.laz"),
        &gcp,
        &sbet,
        &["--adjust"],
    );
    let pdf = fs::read(tmp.join("a_strip_report.pdf")).expect("report");
    assert!(pdf.starts_with(b"%PDF-"));
    let report = String::from_utf8_lossy(&pdf);
    assert!(report.contains("RMSE"));
    assert!(!tmp.join("a_report.html").exists());
    // Leak guard: no correction names in the report.
    assert!(!report.contains("delta") && !report.contains("a_m"));
    let saved = tmp.join("a_adjust.txt");
    let applied = run_process(
        flight,
        calib,
        &tmp.join("b.laz"),
        &gcp,
        &sbet,
        &["--apply-adjust", saved.to_str().expect("utf-8 path")],
    );
    for key in ["strip_rmse_dz_m", "gcp_rmse_dz_m"] {
        let (x, y) = (value(&so, key), value(&applied, key));
        assert!(
            (x - y).abs() <= 0.002,
            "{key}: adjust {x:.3} vs applied {y:.3}"
        );
    }
    assert!(value(&so, "gcp_used") >= 1.0);
    let (rmse, vendor) = (
        value(&so, "gcp_rmse_dz_m"),
        vendor_final_rmse("Misadjustment GCP global"),
    );
    println!("vendor final GCP RMSE (MANIFEST): {vendor:.3}");
    assert!(
        rmse <= VENDOR_FACTOR * vendor,
        "GCP RMSE {rmse:.3} above {VENDOR_FACTOR} x vendor {vendor:.3}"
    );
    let (before, after, vendor) = (
        value(&so, "strip_before_rmse_dz_m"),
        value(&so, "strip_rmse_dz_m"),
        vendor_final_rmse("Misadjustment antar-strip global"),
    );
    println!("vendor final strip RMSE (MANIFEST): {vendor:.3}");
    assert!(
        after < before,
        "strip RMSE did not fall: {before:.3} -> {after:.3}"
    );
    assert!(
        after <= VENDOR_FACTOR * vendor,
        "strip RMSE {after:.3} above {VENDOR_FACTOR} x vendor {vendor:.3}"
    );
    let _ = fs::remove_dir_all(&tmp);
}
