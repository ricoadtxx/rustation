//! Strip adjustment over several flights, step by step, on synthetic flights: level passes over
//! flat ground, the second flight's trajectory 0.2 m too high.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use rustation_geo::Utm;
use rustation_geo::wgs84::Geodetic;
use rustation_parse::sbg::crc16;

const LAT_DEG: f64 = -6.5;
const LON_DEG: f64 = 110.25;
const GROUND_M: f64 = 100.0;
const HEIGHT_M: f64 = 20.0;
const SPEED_MPS: f64 = 5.0;
/// Length of a pass and of the turn after it, seconds.
const PASS_S: f64 = 30.0;
const TURN_S: f64 = 8.0;
const PASS_SPACING_M: f64 = 10.0;
/// Calibration value that must never appear.
const SENTINEL: &str = "12.3456789";
/// Metres per degree at this latitude, near enough for a synthetic flight.
const M_PER_DEG: f64 = 111_000.0;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustation"))
        .args(args)
        .output()
        .expect("run rustation")
}

fn ok(args: &[&str]) -> String {
    let out = run(args);
    let (so, se) = (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    assert!(out.status.success(), "{args:?}: {se}");
    assert!(!so.contains("12.345") && !se.contains("12.345"));
    // flight names, counts and dz only: no position
    assert!(!so.contains("110.2") && !so.contains("-6.5"));
    so
}

fn arg(p: &Path) -> &str {
    p.to_str().expect("utf-8 path")
}

fn frame(msg: u8, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![0xFF, 0x5A, msg, 0];
    f.extend((payload.len() as u16).to_le_bytes());
    f.extend(payload);
    let crc = crc16(&f[2..]);
    f.extend(crc.to_le_bytes());
    f.push(0x33);
    f
}

/// North, east (m) and yaw (rad) at `t`: north, a turn to the east, south.
fn path(t: f64) -> (f64, f64, f64) {
    let length = PASS_S * SPEED_MPS;
    if t <= PASS_S {
        (t * SPEED_MPS, 0.0, 0.0)
    } else if t < PASS_S + TURN_S {
        let a = std::f64::consts::PI * (t - PASS_S) / TURN_S;
        let r = PASS_SPACING_M / 2.0;
        (length + r * a.sin(), r * (1.0 - a.cos()), a)
    } else {
        let d = (t - PASS_S - TURN_S) * SPEED_MPS;
        (length - d, PASS_SPACING_M, std::f64::consts::PI)
    }
}

fn position(north: f64, east: f64) -> (f64, f64) {
    let lat = LAT_DEG + north / M_PER_DEG;
    let lon = LON_DEG + east / (M_PER_DEG * LAT_DEG.to_radians().cos());
    (lat, lon)
}

/// UTC time of day fields on 2026-12-19 at `us` after midnight.
fn hms(us: u64) -> (u8, u8, u8, u32) {
    let s = us / 1_000_000;
    (
        (s / 3600) as u8,
        (s / 60 % 60) as u8,
        (s % 60) as u8,
        (us % 1_000_000) as u32,
    )
}

/// One UTC tie per second and EKF_NAV / EKF_EULER at 50 Hz.
fn sbg(east_m: f64, height_error_m: f64) -> Vec<u8> {
    let end = 2.0 * PASS_S + TURN_S;
    let mut d = Vec::new();
    for k in 0..=(end * 50.0) as u32 {
        let us = 20_000 * k;
        if k % 50 == 0 {
            let (h, m, s, _) = hms(u64::from(us));
            let mut p = us.to_le_bytes().to_vec();
            p.extend(0x00a7u16.to_le_bytes());
            p.extend(2026u16.to_le_bytes());
            p.extend([12, 19, h, m, s]);
            p.extend(0u32.to_le_bytes());
            // Saturday, GPST = UTC + 18 s
            p.extend(((6 * 86_400 + 18) * 1000 + us / 1000).to_le_bytes());
            p.extend([0u8; 12]);
            d.extend(frame(2, &p));
        }
        let (north, east, yaw) = path(f64::from(us) / 1e6);
        let (lat, lon) = position(north, east + east_m);
        let mut p = us.to_le_bytes().to_vec();
        p.extend([0u8; 24]);
        p.extend(lat.to_le_bytes());
        p.extend(lon.to_le_bytes());
        p.extend((GROUND_M + HEIGHT_M + height_error_m).to_le_bytes());
        p.extend([0u8; 16]);
        p.extend(4u32.to_le_bytes());
        d.extend(frame(8, &p));
        let mut p = us.to_le_bytes().to_vec();
        for v in [0.0, 0.0, yaw as f32] {
            p.extend(v.to_le_bytes());
        }
        p.extend([0u8; 12]);
        p.extend(4u32.to_le_bytes());
        d.extend(frame(6, &p));
    }
    d
}

/// Channel elevation, millidegrees: a few metres along track.
fn elevation_mdeg(channel: usize) -> i32 {
    (channel as i32 - 16) * 500
}

/// 50 packets a second, the blocks sweeping 40 degrees to each side of straight down (azimuth 180
/// in the sensor frame of the nominal axis map).
fn hesai() -> Vec<u8> {
    let mut d = vec![0u8; 389];
    for c in 0..32 {
        d[133 + c * 8..137 + c * 8].copy_from_slice(&elevation_mdeg(c).to_le_bytes());
    }
    let end = 2.0 * PASS_S + TURN_S;
    let mut n = 0u32;
    for k in 0..(end * 50.0) as u64 {
        let mut p = vec![0u8; 820];
        p[..4].copy_from_slice(&[0xEE, 0xFF, 6, 1]);
        p[6..8].copy_from_slice(&[32, 6]);
        p[9..12].copy_from_slice(&[5, 3, 1]);
        for b in 0..6 {
            let o = 12 + b * 130;
            n += 1;
            let azimuth = 140.0 + (f64::from(n) * 7.31) % 80.0;
            p[o..o + 2].copy_from_slice(&((azimuth * 100.0) as u16).to_le_bytes());
            for c in 0..32 {
                let elevation = (f64::from(elevation_mdeg(c)) / 1000.0).to_radians();
                let off_nadir = (azimuth - 180.0).to_radians();
                let range = HEIGHT_M / (elevation.cos() * off_nadir.cos());
                let at = o + 2 + c * 4;
                p[at..at + 2].copy_from_slice(&((range / 0.005).round() as u16).to_le_bytes());
                p[at + 2] = 50;
            }
        }
        p[802] = 0x37;
        let (h, m, s, us) = hms(20_000 * k + 5_000);
        p[805..811].copy_from_slice(&[126, 12, 19, h, m, s]);
        p[811..815].copy_from_slice(&us.to_le_bytes());
        p[816..820].copy_from_slice(&(k as u32).to_le_bytes());
        d.extend(p);
    }
    d
}

fn profile(boresight: &str) -> String {
    let beam = format!("boresights: [{boresight}, 0.0, 0.0]\n      lever-arms: [0.0, 0.0, 0.0]\n");
    let mut s = format!(
        "name: n\nserial-number: SECRETSERIAL\ncalibration:\n  selected: mounting-parameters-per-beam\n  \
         mounting-parameters:\n    boresights: [{SENTINEL}, 0.0, 0.0]\n    lever-arms: [0.0, 0.0, 0.0]\n  \
         mounting-parameters-per-beam:\n"
    );
    for k in 0..32 {
        s.push_str(&format!("    {k}:\n      {beam}"));
    }
    s
}

fn flight(dir: &Path, stem: &str, east_m: f64, height_error_m: f64) -> PathBuf {
    let f = dir.join(stem);
    fs::create_dir_all(f.join("calibration/LiDAR")).unwrap();
    fs::write(f.join(format!("{stem}.sbg")), sbg(east_m, height_error_m)).unwrap();
    fs::write(f.join(format!("{stem}.hesai")), hesai()).unwrap();
    fs::write(f.join("calibration/LiDAR/a.profile"), profile("0.0")).unwrap();
    f
}

/// Two GCPs on the ground in the overlap of the flights.
fn gcp_file(dir: &Path) -> PathBuf {
    let mut text = "ID X Y Z\n".to_string();
    let utm = Utm::for_geodetic(&Geodetic {
        lat_rad: LAT_DEG.to_radians(),
        lon_rad: LON_DEG.to_radians(),
        h_m: 0.0,
    });
    for (k, north) in [40.0, 100.0].into_iter().enumerate() {
        let (lat, lon) = position(north, 12.0);
        let p = utm.forward(&Geodetic {
            lat_rad: lat.to_radians(),
            lon_rad: lon.to_radians(),
            h_m: GROUND_M,
        });
        text.push_str(&format!(
            "G{k} {} {} {GROUND_M}\n",
            p.easting_m, p.northing_m
        ));
    }
    let path = dir.join("gcp.txt");
    fs::write(&path, text).unwrap();
    path
}

fn value(stdout: &str, key: &str) -> f64 {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no {key} in {stdout}"))
}

#[test]
fn several_flights_are_adjusted_step_by_step() {
    let dir = std::env::temp_dir().join(format!("rustation-cli-joint-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let work = dir.join("work");
    let out = dir.join("out");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&out).unwrap();
    let flights = [
        ("Site A", flight(&dir, "Site A", 0.0, 0.0)),
        ("Site_B", flight(&dir, "Site_B", 15.0, 0.2)),
        // far from both: a group of its own
        ("Site_C", flight(&dir, "Site_C", 500.0, 0.0)),
    ];
    let gcp = gcp_file(&dir);
    let ties = |stem: &str| work.join(format!("{stem}.ties"));
    let after = |stem: &str| work.join(format!("{stem}.after.ties"));
    let adjust = |stem: &str| work.join(format!("{stem}_adjust.txt"));

    for (stem, f) in &flights {
        let so = ok(&[
            "process",
            arg(f),
            "--ties",
            arg(&ties(stem)),
            "--gcp",
            arg(&gcp),
            "--color",
            "--remove-outliers",
        ]);
        println!("{so}");
        assert!(so.ends_with("ties: written\n"), "{so}");
        assert!(value(&so, "points_written") > 1000.0 && value(&so, "lines") == 2.0);
    }
    assert!(fs::read_dir(&out).unwrap().next().is_none());

    let so = ok(&["adjust", arg(&work)]);
    println!("{so}");
    assert!(
        so.starts_with("flights: 3\ngroups: 2\ngroup 1: Site A, Site_B\n"),
        "{so}"
    );
    assert!(so.contains("group 2: Site_C\n"));
    let text = fs::read_to_string(adjust("Site A")).unwrap();
    assert!(text.contains("\ngroup 1\nsolve ") && text.ends_with("\nwith Site_B\n"));

    let cloud = |stem: &str| out.join(format!("{stem}.las"));
    for (stem, f) in &flights {
        let so = ok(&[
            "process",
            arg(f),
            "-o",
            arg(&cloud(stem)),
            "--apply-adjust",
            arg(&adjust(stem)),
            "--before",
            arg(&ties(stem)),
            "--ties",
            arg(&after(stem)),
            "--gcp",
            arg(&gcp),
        ]);
        println!("{so}");
        assert!(so.contains("adjust: solved\n") && so.contains("strip_before_pairs: "));
        let n = if *stem == "Site_C" { 1.0 } else { 2.0 };
        assert!(value(&so, "adjust_flights") == n && value(&so, "adjust_lines") == 2.0);
        assert!(out.join(format!("{stem}_strip_report.pdf")).is_file());
        assert_eq!(
            fs::read(out.join(format!("{stem}_adjust.txt"))).unwrap(),
            fs::read(adjust(stem)).unwrap()
        );
    }
    let pdf = String::from_utf8_lossy(&fs::read(out.join("Site A_strip_report.pdf")).unwrap())
        .into_owned();
    assert!(pdf.contains("solved together with the flights Site_B."));
    assert!(!pdf.contains("12.345") && !pdf.contains("SECRETSERIAL"));

    // Without `--before` the same file is applied as before, to the same points.
    let applied = out.join("applied.las");
    let (stem, f) = &flights[1];
    let so = ok(&[
        "process",
        arg(f),
        "-o",
        arg(&applied),
        "--apply-adjust",
        arg(&adjust(stem)),
        "--strips",
    ]);
    assert!(so.contains("adjust: applied\n") && !so.contains("adjust_"));
    assert!(fs::read(&applied).unwrap() == fs::read(cloud(stem)).unwrap());

    let so = ok(&["adjust-report", arg(&work), "--name", "Project"]);
    println!("{so}");
    assert_eq!(so, "report: Project_strip_report.pdf\n");
    let report = fs::read(work.join("Project_strip_report.pdf")).unwrap();
    ok(&["adjust-report", arg(&work), "--name", "Project"]);
    assert!(report == fs::read(work.join("Project_strip_report.pdf")).unwrap());
    let report = String::from_utf8_lossy(&report);
    for want in ["(Site A)", "(Site_B)", "(F1 - F2)", "(F2 strip 2)"] {
        assert!(report.contains(want), "{want}");
    }
    assert!(!report.contains("(Site_C)") && !report.contains("12.345"));

    // A missing file of one flight: no report for its group, no failure.
    fs::remove_file(after("Site_B")).unwrap();
    let so = ok(&["adjust-report", arg(&work), "--name", "Project"]);
    assert_eq!(so, "group 1: no report: files of Site_B are missing\n");
    assert!(!work.join("Project_strip_report.pdf").exists());

    // So are the corrections of another flight, and other cut points.
    let steps = |adjusted: &str, more: &[&str]| {
        let (stem, f) = &flights[0];
        let (o, a, b, g) = (cloud(stem), adjust(adjusted), ties(stem), arg(&gcp));
        let mut args = vec!["process", arg(f), "-o", arg(&o), "--apply-adjust", arg(&a)];
        args.extend(["--before", arg(&b), "--gcp", g]);
        args.extend(more);
        let res = run(&args);
        assert_eq!(res.status.code(), Some(1));
        String::from_utf8_lossy(&res.stderr).into_owned()
    };
    assert!(steps("Site_B", &[]).contains("another ties file"));
    assert!(steps("Site A", &["--scan-angle", "30"]).contains("scan angle"));

    // Step files of another run are refused before the output is touched.
    let before = fs::read(cloud("Site A")).unwrap();
    let res = run(&[
        "process",
        arg(&flights[0].1),
        "-o",
        arg(&cloud("Site A")),
        "--apply-adjust",
        arg(&adjust("Site A")),
        "--before",
        arg(&ties("Site A")),
        "--ties",
        arg(&after("Site A")),
    ]);
    assert_eq!(res.status.code(), Some(1), "without the GCP file");
    assert!(before == fs::read(cloud("Site A")).unwrap());

    // The same steps with the other method.
    let so = ok(&["adjust", arg(&work), "--method", "precise"]);
    assert!(so.contains("adjust_method: precise\n"), "{so}");
    let text = fs::read_to_string(adjust("Site A")).unwrap();
    assert!(text.contains("method precise\n") && text.contains("\nnodes 1 "));
    for (stem, f) in &flights[..2] {
        let so = ok(&[
            "process",
            arg(f),
            "-o",
            arg(&cloud(stem)),
            "--apply-adjust",
            arg(&adjust(stem)),
            "--before",
            arg(&ties(stem)),
            "--ties",
            arg(&after(stem)),
            "--gcp",
            arg(&gcp),
        ]);
        assert!(so.contains("adjust_method: precise\n"), "{so}");
    }
    ok(&["adjust-report", arg(&work), "--name", "Project"]);
    let report = fs::read(work.join("Project_strip_report.pdf")).unwrap();
    assert!(String::from_utf8_lossy(&report).contains("(Precise)"));
    // and one flight on its own
    let single = out.join("single.las");
    let flight = arg(&flights[0].1);
    for (more, method) in [
        (&[][..], "robust"),
        (&["--method", "precise"][..], "precise"),
    ] {
        let mut args = vec!["process", flight, "-o", arg(&single), "--adjust"];
        args.extend(more);
        let so = ok(&args);
        assert!(so.contains(&format!("adjust_method: {method}\n")), "{so}");
        let text = fs::read_to_string(out.join("single_adjust.txt")).unwrap();
        assert_eq!(text.contains("method precise\n"), method == "precise");
    }

    // A damaged step file stops `adjust` with an error.
    fs::write(ties("Site_C"), &fs::read(ties("Site_C")).unwrap()[..100]).unwrap();
    let res = run(&["adjust", arg(&work)]);
    assert_eq!(res.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&res.stderr).contains("cut, damaged"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn step_usage_errors_exit_2() {
    let cases: &[&[&str]] = &[
        &["process", "d", "--ties", "t.ties", "--adjust"],
        &["process", "d", "--ties", "t.ties", "--apply-adjust", "a"],
        &["process", "d", "--ties", "t.ties", "--view", "v.las"],
        &["process", "d", "--ties", "t.ties", "--before", "b"],
        &["process", "d", "--ties", "t.ties", "--ties", "u.ties"],
        &["process", "d", "-o", "o.las", "--ties", "t.ties"],
        &["process", "d", "-o", "o.las", "--before", "b"],
        &[
            "process",
            "d",
            "-o",
            "o.las",
            "--apply-adjust",
            "a",
            "--before",
            "t.ties",
            "--ties",
            "t.ties",
        ],
        &["process", "d", "--ties", "cloud.laz"],
        &["adjust"],
        &["adjust", "a", "b"],
        &["adjust-report", "d"],
        &["adjust-report", "d", "--name", ".."],
        &["adjust-report", "d", "--name", "a/b"],
        &["adjust-report", "d", "--name", ""],
    ];
    for args in cases {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
    }
}
