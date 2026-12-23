use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use rustation_parse::sbg::crc16;

/// Written into every synthetic calibration file; must never reach stdout or stderr.
const SENTINEL: &str = "12.3456789";
const SERIAL_NAME: &str = "SECRETSERIAL_x";

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustation"))
        .args(args)
        .output()
        .expect("run rustation")
}

fn rustation(arg: &str) -> Output {
    run(&[arg])
}

fn text(out: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rustation-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn path_arg(p: &Path) -> &str {
    p.to_str().expect("utf-8 path")
}

fn sbg_frame(msg: u8, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![0xFF, 0x5A, msg, 0];
    f.extend((payload.len() as u16).to_le_bytes());
    f.extend(payload);
    let crc = crc16(&f[2..]);
    f.extend(crc.to_le_bytes());
    f.push(0x33);
    f
}

/// Two IMU_SHORT frames and a garbage byte.
fn sbg_bytes() -> Vec<u8> {
    let imu = |t: u32| {
        let mut p = t.to_le_bytes().to_vec();
        p.extend([0u8; 28]);
        sbg_frame(44, &p)
    };
    let mut d = vec![7];
    d.extend(imu(100));
    d.extend(imu(5100));
    d
}

fn ys_bytes() -> Vec<u8> {
    let mut d = b"YS-FILE\0".to_vec();
    d.extend(1u16.to_le_bytes());
    let mut arm: Vec<u8> = [4.56789f64, 0.5, 0.25]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    arm.extend([0u8; 24]);
    for (tag, value) in [(0x00u8, b"abc".to_vec()), (0x0C, arm)] {
        d.push(0);
        d.push(tag);
        d.extend((value.len() as u16).to_le_bytes());
        d.extend(value);
    }
    d.extend(sbg_bytes());
    d
}

fn profile_yaml() -> String {
    let mut s = format!(
        "name: n\nserial-number: {SERIAL_NAME}\ncalibration:\n  selected: mounting-parameters-per-beam\n  \
         mounting-parameters:\n    boresights: [{SENTINEL}, 2.0, 3.0]\n    lever-arms: [0.1, 0.2, 0.3]\n  \
         mounting-parameters-per-beam:\n"
    );
    for k in 0..32 {
        s.push_str(&format!(
            "    {k}:\n      boresights: [{SENTINEL}, 0.5, -0.25]\n      lever-arms: [0.01, 0.02, 0.3]\n"
        ));
    }
    s
}

fn camera_yaml() -> String {
    format!(
        "cameras:\n  - image-size: {{width: 3280, height: 2464}}\n    intrinsic-parameters:\n      \
         camera-model-type: RadialTangential\n      f: {SENTINEL}\n      px: 1.5\n      py: 2.5\n      s: 0.0\n      \
         a: 1.0\n      k1: -0.1\n      k2: 0.01\n      k3: 0.0\n      t1: 0.001\n      t2: -0.002\n    \
         mounting-parameters:\n      boresights: [90.0, 0.5, -1.0]\n      lever-arms: [0.0, 0.1, -0.2]\n    \
         time-offset: {SENTINEL}\n"
    )
}

/// Flight folder with sbg, ys, and calibration whose file names hold a fake serial.
fn flight_folder(name: &str) -> PathBuf {
    let dir = scratch(name);
    fs::write(dir.join("YS-20260101-000000.sbg"), sbg_bytes()).unwrap();
    fs::write(dir.join("YS-20260101-000000.ys"), ys_bytes()).unwrap();
    let lidar = dir.join("calibration/LiDAR");
    let camera = dir.join("calibration/Camera");
    fs::create_dir_all(&lidar).unwrap();
    fs::create_dir_all(&camera).unwrap();
    fs::write(lidar.join(format!("{SERIAL_NAME}.profile")), profile_yaml()).unwrap();
    fs::write(camera.join(format!("{SERIAL_NAME}.camera")), camera_yaml()).unwrap();
    dir
}

fn assert_no_secrets(out: &Output) {
    let (o, e) = text(out);
    for (what, s) in [("stdout", o), ("stderr", e)] {
        assert!(!s.contains("12.3456"), "{what} holds a calibration value");
        assert!(!s.contains("4.56789"), "{what} holds the lever arm");
        assert!(!s.contains("SECRETSERIAL"), "{what} holds the serial");
    }
}

#[test]
fn version_prints_package_version() {
    let out = rustation("--version");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stdout.trim(),
        format!("rustation {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_argument_fails_with_usage() {
    let out = rustation("--no-such-flag");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage:"));
}

#[test]
fn info_usage_errors_exit_2() {
    let dir = scratch("usage");
    let sbg = dir.join("a.sbg");
    fs::write(&sbg, sbg_bytes()).unwrap();
    let yaml = dir.join("o.yaml");
    fs::write(&yaml, "").unwrap();
    let unknown = dir.join("a.xyz");
    fs::write(&unknown, "x").unwrap();
    let (sbg, yaml, unknown) = (path_arg(&sbg), path_arg(&yaml), path_arg(&unknown));
    let cases: Vec<Vec<&str>> = vec![
        vec!["info"],
        vec!["info", unknown],
        vec!["info", "noextension"],
        vec!["info", sbg, "--overrides", yaml],
        vec!["info", sbg, "--overrides"],
        vec!["info", sbg, sbg],
        vec!["info", sbg, "--bogus"],
        vec!["info", "--overrides", yaml],
    ];
    for args in cases {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2), "args {args:?}");
        assert!(text(&out).1.contains("usage:"));
    }
}

#[test]
fn process_usage_errors_exit_2() {
    let cases: Vec<Vec<&str>> = vec![
        vec!["process", "d"],
        vec!["process", "-o", "o.laz"],
        vec!["process", "d", "-o", "o.laz", "--zone", "61S"],
        vec!["process", "d", "-o", "o.laz", "--zone", "48X"],
        vec!["process", "d", "-o", "o.laz", "--zone", "0N"],
        vec!["process", "d", "-o", "o.laz", "--zone", "N"],
        vec!["process", "d", "-o", "--zone", "48S"],
        vec!["process", "d", "-o", "o.laz", "--from", "5", "--to", "2"],
        vec!["process", "d", "-o", "o.laz", "--from", "-1"],
        vec!["process", "d", "-o", "o.laz", "--to", "nan"],
        vec!["process", "d", "-o", "o.laz", "--scan-angle", "-1"],
        vec!["process", "d", "-o", "o.laz", "--scan-angle", "0"],
        vec!["process", "d", "-o", "o.laz", "--scan-angle", "abc"],
        vec!["process", "d", "-o", "o.laz", "--scan-angle", "200"],
        vec!["process", "d", "-o", "o.laz", "-o", "p.laz"],
        vec!["process", "d", "-o", "o.laz", "--bogus", "1"],
        vec!["process", "d", "-o", "o.laz", "--zone"],
        vec!["process", "d", "-o", "o.laz", "--trajectory"],
        vec!["process", "d", "-o", "o.laz", "--gcp"],
        vec!["process", "d", "-o", "o.laz", "--gcp", "a", "--gcp", "b"],
        vec!["process", "d", "-o", "o.laz", "--strips", "--strips"],
        vec!["process", "d", "-o", "o.laz", "--adjust", "--adjust"],
        vec!["process", "d", "-o", "o.laz", "--method", "precise"],
        vec![
            "process", "d", "-o", "o.laz", "--adjust", "--method", "fine",
        ],
        vec!["process", "d", "-o", "o.laz", "--adjust", "--method"],
        vec![
            "process", "d", "-o", "o.laz", "--adjust", "--method", "robust", "--method", "robust",
        ],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--apply-adjust",
            "a.txt",
            "--method",
            "precise",
        ],
        vec!["adjust", "d", "--method"],
        vec!["adjust", "d", "--method", "fine"],
        vec!["adjust", "--method", "precise"],
        vec!["adjust", "d", "--method", "precise", "--method", "precise"],
        vec![
            "process", "d", "-o", "o.laz", "--view", "v.laz", "--view", "w.laz",
        ],
        vec!["process", "d", "-o", "o.laz", "--view", "v.xyz"],
        vec!["process", "d", "-o", "o.laz", "--view", "o.laz"],
        vec!["process", "d", "-o", "o.laz", "--view"],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--remove-outliers",
            "--remove-outliers",
        ],
        vec!["process", "d", "-o", "o.laz", "--apply-adjust"],
        vec!["process", "d", "-o", "o.laz", "--photos", "p"],
        vec!["process", "d", "-o", "o.laz", "--camera-calib", "c"],
        vec!["process", "d", "-o", "o.laz", "--photo-latency", "0.2"],
        vec!["process", "d", "-o", "o.laz", "--color", "--color"],
        vec!["process", "d", "-o", "o.laz", "--ortho"],
        vec![
            "process", "d", "-o", "o.laz", "--ortho", "a", "--ortho", "b",
        ],
        vec!["process", "d", "-o", "o.laz", "--ortho", "a", "--color"],
        vec!["process", "d", "-o", "o.laz", "--color", "--ortho", "a"],
        vec![
            "process", "d", "-o", "o.laz", "--ortho", "a", "--photos", "p",
        ],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--ortho",
            "a",
            "--camera-calib",
            "c",
        ],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--ortho",
            "a",
            "--photo-latency",
            "0.2",
        ],
        vec!["process", "d", "-o", "o.laz", "--progress", "--progress"],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--color",
            "--photo-latency",
            "5.1",
        ],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--color",
            "--photo-latency",
            "-5.1",
        ],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--color",
            "--photo-latency",
            "nan",
        ],
        vec!["process", "d", "-o", "o.laz", "--color", "--photos"],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--apply-adjust",
            "a",
            "--apply-adjust",
            "b",
        ],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--adjust",
            "--apply-adjust",
            "a",
        ],
        vec![
            "process",
            "d",
            "-o",
            "o.laz",
            "--trajectory",
            "a",
            "--trajectory",
            "b",
        ],
        vec!["process", "d", "e", "-o", "o.laz"],
        vec!["process", "d", "-o", "o.txt"],
        vec!["process", "d", "-o", "o"],
    ];
    for args in cases {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2), "args {args:?}");
        assert!(out.stdout.is_empty());
        assert!(text(&out).1.contains("usage:"));
    }
}

#[test]
fn process_valid_zones_and_options_pass_parsing() {
    // An empty folder fails with exit 1 (no .sbg) only after every option parsed.
    let dir = scratch("process-empty");
    let o = dir.join("o.LAZ");
    let out = run(&[
        "process",
        path_arg(&dir),
        "-o",
        path_arg(&o),
        "--zone",
        "48S",
        "--scan-angle",
        "45.5",
        "--from",
        "0",
        "--to",
        "10",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(text(&out).1.starts_with("error:"));
    assert!(!o.exists());
    let out = run(&[
        "process",
        path_arg(&dir),
        "-o",
        path_arg(&o),
        "--zone",
        "7n",
    ]);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn help_lists_process() {
    let out = rustation("--help");
    assert!(String::from_utf8_lossy(&out.stdout).contains("rustation process"));
}

#[test]
fn help_lists_ppk() {
    let out = rustation("--help");
    assert!(String::from_utf8_lossy(&out.stdout).contains("rustation ppk"));
}

#[test]
fn ppk_usage_errors_exit_2() {
    let ok = ["ppk", "f", "-o", "out.pos", "--base-llh", "1,2,3"];
    // the baseline is accepted by the parser (it then fails on the missing folder, exit 1)
    assert_eq!(run(&ok).status.code(), Some(1));
    let with = |extra: &[&'static str]| -> Vec<&'static str> {
        let mut v = vec!["ppk", "f", "-o", "out.pos", "--base-llh", "1,2,3"];
        v.extend(extra);
        v
    };
    let cases: Vec<Vec<&str>> = vec![
        vec!["ppk", "f", "--base-llh", "1,2,3"],
        vec!["ppk", "f", "-o", "out.pos"],
        vec!["ppk", "f", "-o", "out.pos", "--base-llh", "1,2"],
        vec!["ppk", "f", "-o", "out.pos", "--base-llh", "a,b,c"],
        vec!["ppk", "f", "-o", "out.pos", "--base-llh", "91,0,0"],
        vec!["ppk", "f", "-o", "out.pos", "--base-llh", "0,181,0"],
        vec!["ppk", "f", "-o", "out.pos", "--base-llh", "1,2,3,4"],
        vec!["ppk", "f", "-o", "out.pos", "--base-llh", "1,2,nan"],
        vec!["ppk", "f", "-o", "out.txt", "--base-llh", "1,2,3"],
        vec!["ppk", "-o", "out.pos", "--base-llh", "1,2,3"],
        with(&["--snr-mask", "-5"]),
        with(&["--snr-mask", "abc"]),
        with(&["--snr-mask", "150"]),
        with(&["--snr-mask", "0"]),
        with(&["--snr-mask", "35", "--snr-mask", "40"]),
        with(&["-o", "b.pos"]),
        with(&["--base-llh", "4,5,6"]),
        with(&["--base-obs", "a", "--base-obs", "b"]),
        with(&["--bogus", "x"]),
        with(&["g"]),
        with(&["--base-ant-h", "nan"]),
        with(&["--base-ant-h", "1e9"]),
        with(&["--base-ant-h", "100"]),
        with(&["--base-ant-h", "-100"]),
        with(&["--base-ant-h", "abc"]),
        with(&["--base-ant-h", "2", "--base-ant-h", "3"]),
        with(&["--base-ant-h", "2", "--base-ant-h", "header"]),
        with(&["--base-height", "geoid"]),
        with(&["--base-height", "orthometric"]),
        with(&["--base-height", "ellipsoid", "--geoid-n", "5"]),
        with(&["--geoid-n", "5"]),
        with(&["--base-height", "orthometric", "--geoid-n", "nan"]),
        with(&["--base-height", "orthometric", "--geoid-n", "150"]),
        with(&[
            "--base-height",
            "orthometric",
            "--geoid-n",
            "1",
            "--geoid-n",
            "2",
        ]),
        with(&["--base-height", "ellipsoid", "--base-height", "ellipsoid"]),
        with(&["--geoid-n", "sbg"]),
        with(&["--base-height", "ellipsoid", "--geoid-n", "sbg"]),
        with(&["--base-height", "orthometric", "--geoid-n", "SBG"]),
        with(&[
            "--base-height",
            "orthometric",
            "--geoid-n",
            "sbg",
            "--geoid-n",
            "1",
        ]),
    ];
    for c in cases {
        let out = run(&c);
        assert_eq!(out.status.code(), Some(2), "args {c:?}");
        assert!(out.stdout.is_empty());
    }
    for good in ["35", "off", "12.5"] {
        assert_eq!(run(&with(&["--snr-mask", good])).status.code(), Some(1));
    }
    assert_eq!(
        run(&with(&[
            "--base-height",
            "orthometric",
            "--geoid-n",
            "-30.5"
        ]))
        .status
        .code(),
        Some(1)
    );
    // parses, then fails on the empty folder (no .sbg to read N from)
    let o = run(&with(&["--base-height", "orthometric", "--geoid-n", "sbg"]));
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("sbg"));
    assert_eq!(
        run(&with(&["--base-height", "ellipsoid"])).status.code(),
        Some(1)
    );
    for good in ["header", "2", "-0.5", "0", "99.9"] {
        assert_eq!(run(&with(&["--base-ant-h", good])).status.code(), Some(1));
    }
}

#[test]
fn ppk_header_without_antenna_line_needs_base_ant_h() {
    let dir = flight_folder("ppk-ant");
    let out = dir.join("out.pos");
    fs::write(
        dir.join("b.26o"),
        format!(
            "     3.04           OBSERVATION DATA    M                   RINEX VERSION / TYPE\n{:60}END OF HEADER\n",
            ""
        ),
    )
    .unwrap();
    let res = run(&[
        "ppk",
        path_arg(&dir),
        "-o",
        path_arg(&out),
        "--base-llh",
        "1,2,3",
    ]);
    assert_eq!(res.status.code(), Some(2));
    let (o, e) = text(&res);
    assert!(o.is_empty() && e.contains("--base-ant-h <metres>"));
}

#[test]
fn ppk_malformed_base_llh_does_not_echo_the_value() {
    for v in [
        "12.3456789,xx,1",
        "12.3456789,2",
        "99.3456789,0,0",
        "1,2.3456789,3,4",
    ] {
        let out = run(&["ppk", "f", "-o", "out.pos", "--base-llh", v]);
        assert_eq!(out.status.code(), Some(2));
        let (o, e) = text(&out);
        assert!(e.contains("--base-llh is malformed"));
        assert!(!o.contains("3456789") && !e.contains("3456789"));
    }
}

#[test]
fn ppk_misspelled_base_option_does_not_echo_the_value() {
    for args in [
        vec!["ppk", "f", "-o", "out.pos", "--base-llh=-7.3456789,110,1"],
        vec!["ppk", "f", "-o", "out.pos", "-7.3456789,110,1"],
        vec!["ppk", "f", "-o", "out.pos", "-7.3456789,110,1", "x"],
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2));
        let (o, e) = text(&out);
        assert!(!o.contains("3456789") && !e.contains("3456789"));
    }
}

#[test]
fn ppk_empty_folder_fails_with_nothing_on_stdout() {
    let dir = scratch("ppk-empty");
    let out = dir.join("out.pos");
    let res = run(&[
        "ppk",
        path_arg(&dir),
        "-o",
        path_arg(&out),
        "--base-llh",
        "12.3456789,2,3",
    ]);
    assert_eq!(res.status.code(), Some(1));
    let (o, e) = text(&res);
    assert!(o.is_empty() && e.contains("no *.sbg"));
    assert!(!e.contains("3456789"));
    assert!(!dir.join("out_ppk").exists());
}

#[test]
fn ppk_two_rinex_files_fail_and_base_obs_is_found_case_insensitively() {
    let dir = flight_folder("ppk-obs");
    let out = dir.join("out.pos");
    let args = |extra: &[&'static str]| -> Vec<String> {
        let mut v: Vec<String> = [
            "ppk",
            path_arg(&dir),
            "-o",
            path_arg(&out),
            "--base-llh",
            "1,2,3",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        v.extend(extra.iter().map(|s| s.to_string()));
        v
    };
    let go = |a: &[String]| {
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        run(&a)
    };
    let res = go(&args(&[]));
    assert!(text(&res).1.contains("no RINEX observation file"));
    fs::write(dir.join("b.26O"), "x").unwrap();
    fs::write(dir.join("c.obs"), "x").unwrap();
    let res = go(&args(&[]));
    assert_eq!(res.status.code(), Some(1));
    assert!(text(&res).1.contains("more than one RINEX"));
    assert!(text(&res).0.is_empty());
}

#[test]
fn info_missing_or_corrupt_file_exits_1() {
    let dir = scratch("corrupt");
    let missing = dir.join("missing.sbg");
    let bad_ys = dir.join("bad.ys");
    fs::write(&bad_ys, b"not a ys file").unwrap();
    let bad_profile = dir.join("bad.profile");
    fs::write(&bad_profile, "calibration: [1").unwrap();
    let short_hesai = dir.join("short.hesai");
    fs::write(&short_hesai, [0u8; 10]).unwrap();
    for p in [missing, bad_ys, bad_profile, short_hesai] {
        let out = run(&["info", path_arg(&p)]);
        assert_eq!(out.status.code(), Some(1), "{:?}", p.extension());
        assert!(out.stdout.is_empty());
        assert!(text(&out).1.starts_with("error:"));
    }
}

#[test]
fn info_sbg_file_prints_counts() {
    let dir = scratch("sbg");
    let sbg = dir.join("a.sbg");
    fs::write(&sbg, sbg_bytes()).unwrap();
    let out = run(&["info", path_arg(&sbg)]);
    assert!(out.status.success());
    let (o, _) = text(&out);
    assert!(o.contains("[sbg]"));
    assert!(o.contains("frames: 2\n"));
    assert!(o.contains("skipped_bytes: 1\n"));
    assert!(o.contains("clock: error:"));
    assert!(o.contains("imu_span: none"));
}

#[test]
fn info_ys_file_hides_lever_arm() {
    let dir = scratch("ys");
    let ys = dir.join("a.ys");
    fs::write(&ys, ys_bytes()).unwrap();
    let out = run(&["info", path_arg(&ys)]);
    assert!(out.status.success());
    let (o, _) = text(&out);
    assert!(o.contains("version: 1\n") && o.contains("tags: 2\n"));
    assert!(o.contains("lever_arm: present\n"));
    assert!(o.contains("[ys body]") && o.contains("frames: 2\n"));
    assert_no_secrets(&out);
}

#[test]
fn calibration_files_show_summary_without_values() {
    let dir = scratch("cal");
    let profile = dir.join(format!("{SERIAL_NAME}.profile"));
    fs::write(&profile, profile_yaml()).unwrap();
    let camera = dir.join(format!("{SERIAL_NAME}.camera"));
    fs::write(&camera, camera_yaml()).unwrap();

    let out = run(&["info", path_arg(&profile)]);
    assert!(out.status.success());
    let (o, _) = text(&out);
    assert!(o.contains("lidar_selected: per-beam\n") && o.contains("lidar_beams: 32\n"));
    assert!(o.contains("overrides: none\n"));
    assert_no_secrets(&out);

    let out = run(&["info", path_arg(&camera)]);
    assert!(out.status.success());
    assert!(
        text(&out)
            .0
            .contains("camera_0: 3280x2464 RadialTangential\n")
    );
    assert_no_secrets(&out);

    // a calibration error names a key path, never a value or the file
    let bad = dir.join(format!("{SERIAL_NAME}-bad.profile"));
    fs::write(
        &bad,
        profile_yaml().replace("per-beam\n", "per-beam-typo\n"),
    )
    .unwrap();
    let out = run(&["info", path_arg(&bad)]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out).1.contains("calibration.selected"));
    assert_no_secrets(&out);
}

#[test]
fn folder_with_overrides() {
    let dir = flight_folder("folder");
    let yaml = dir.join("o.yaml");
    fs::write(
        &yaml,
        "lidar:\n  calibration:\n    selected: mounting-parameters\n",
    )
    .unwrap();

    let out = run(&["info", path_arg(&dir)]);
    assert!(out.status.success());
    let (o, _) = text(&out);
    for want in [
        "[sbg]",
        "[hesai]\nfile: missing\n",
        "[ys]",
        "lidar: calibration/LiDAR/*.profile\n",
        "camera: calibration/Camera/*.camera\n",
        "lidar_selected: per-beam\n",
        "overrides: none\n",
    ] {
        assert!(o.contains(want), "missing line {want:?}");
    }
    assert_no_secrets(&out);

    let out = run(&["info", path_arg(&dir), "--overrides", path_arg(&yaml)]);
    assert!(out.status.success());
    let (o, _) = text(&out);
    assert!(o.contains("overrides: applied\n"));
    assert!(o.contains("lidar_selected: global\n"));
    assert_no_secrets(&out);

    // a bad override file is a read/parse error, not usage
    fs::write(&yaml, "lidr: 1\n").unwrap();
    let out = run(&["info", path_arg(&dir), "--overrides", path_arg(&yaml)]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out).1.contains("lidr"));
}

#[test]
fn folder_with_two_files_of_one_kind_fails() {
    let dir = flight_folder("two");
    fs::write(dir.join("other.sbg"), sbg_bytes()).unwrap();
    let out = run(&["info", path_arg(&dir)]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out).1.contains("more than one *.sbg"));
}

#[cfg(windows)]
#[test]
fn non_unicode_argument_is_a_usage_error() {
    use std::os::windows::ffi::OsStringExt;
    let bad = std::ffi::OsString::from_wide(&[0x0061, 0xD800]); // unpaired surrogate
    let out = Command::new(env!("CARGO_BIN_EXE_rustation"))
        .args([std::ffi::OsString::from("info"), bad])
        .output()
        .expect("run rustation");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn help_lists_sbet() {
    let out = rustation("--help");
    assert!(String::from_utf8_lossy(&out.stdout).contains("rustation sbet"));
}

#[test]
fn sbet_usage_errors_exit_2() {
    // the baseline is accepted by the parser (it then fails on the missing folder, exit 1)
    assert_eq!(
        run(&["sbet", "f", "-o", "out.sbet", "--base-llh", "1,2,3"])
            .status
            .code(),
        Some(1)
    );
    let cases: Vec<Vec<&str>> = vec![
        vec!["sbet", "f", "--base-llh", "1,2,3"],
        vec!["sbet", "f", "-o", "out.sbet"],
        vec!["sbet", "f", "-o", "out.pos", "--base-llh", "1,2,3"],
        vec!["sbet", "f", "-o", "out.sbet", "--base-llh", "91,0,0"],
        vec!["sbet", "-o", "out.sbet", "--base-llh", "1,2,3"],
        vec!["sbet", "f", "g", "-o", "out.sbet", "--base-llh", "1,2,3"],
        vec![
            "sbet",
            "f",
            "-o",
            "out.sbet",
            "--base-llh",
            "1,2,3",
            "--geoid-n",
            "5",
        ],
        vec!["sbet", "f", "-o", "out.sbet", "--base-llh=-7.3456789,110,1"],
        vec!["sbet", "f", "-o", "out.sbet", "-7.3456789,110,1", "x"],
    ];
    for args in cases {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
        let (_, e) = text(&out);
        assert!(!e.contains("3456789"), "{args:?}");
    }
}

#[test]
fn convert_usage_progress_and_errors() {
    let dir = scratch("convert");
    let (a, b) = (dir.join("a.las"), dir.join("b.laz"));
    let mut w = rustation_lasio::Writer::create(
        &a,
        rustation_lasio::Options {
            color: false,
            offset_m: [0.0; 3],
            wkt: "LOCAL_CS[\"synthetic\"]".into(),
            creation_date: (2026, 1),
        },
    )
    .expect("create");
    w.write(&rustation_lasio::Point {
        x: 1.0,
        y: 2.0,
        z: 3.0,
        gps_time: rustation_time::GpsTime::from_ns(1_400_000_000_000_000_000),
        intensity: 1,
        return_number: 1,
        number_of_returns: 1,
        scan_angle_rad: 0.0,
        point_source_id: 1,
        rgb: None,
    })
    .expect("write");
    w.finish().expect("finish");
    let (a, b) = (path_arg(&a), path_arg(&b));
    for args in [
        &["convert"][..],
        &["convert", a],
        &["convert", a, "-o", "x.txt"],
        &["convert", a, "-o", b, "--nope"],
    ] {
        assert_eq!(run(args).status.code(), Some(2), "{args:?}");
    }
    let out = run(&["convert", a, "-o", b, "--progress"]);
    let (so, se) = text(&out);
    assert!(out.status.success(), "{se}");
    assert!(so.starts_with("points: 1\nseconds: "), "{so}");
    assert!(
        se.starts_with("progress: 0\n") && se.ends_with("progress: 100\n"),
        "{se}"
    );
    assert_eq!(run(&["convert", a, "-o", b]).status.code(), Some(1));
    assert!(
        run(&["convert", a, "-o", b, "--overwrite"])
            .status
            .success()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn merge_usage_report_and_errors() {
    let dir = scratch("merge");
    let [a, b, out] = ["a.las", "b.las", "m.laz"].map(|n| dir.join(n));
    for path in [&a, &b] {
        let mut w = rustation_lasio::Writer::create(
            path,
            rustation_lasio::Options {
                color: false,
                offset_m: [0.0; 3],
                wkt: "LOCAL_CS[\"synthetic\"]".into(),
                creation_date: (2026, 1),
            },
        )
        .expect("create");
        w.write(&rustation_lasio::Point {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            gps_time: rustation_time::GpsTime::from_ns(1_400_000_000_000_000_000),
            intensity: 1,
            return_number: 1,
            number_of_returns: 1,
            scan_angle_rad: 0.0,
            point_source_id: 2,
            rgb: None,
        })
        .expect("write");
        w.finish().expect("finish");
    }
    let (a, b, out) = (path_arg(&a), path_arg(&b), path_arg(&out));
    for args in [
        &["merge"][..],
        &["merge", a, "-o", out],
        &["merge", a, b],
        &["merge", a, b, "-o", "x.txt"],
        &["merge", a, b, "-o", out, "--nope"],
    ] {
        assert_eq!(run(args).status.code(), Some(2), "{args:?}");
    }
    let done = run(&["merge", a, b, "-o", out, "--progress"]);
    let (so, se) = text(&done);
    assert!(done.status.success(), "{se}");
    assert!(
        so.starts_with("points: 2\nid_shift: a.las 0\nid_shift: b.las 2\nseconds: "),
        "{so}"
    );
    assert!(
        se.starts_with("progress: 0\n") && se.ends_with("progress: 100\n"),
        "{se}"
    );
    assert_eq!(run(&["merge", a, b, "-o", out]).status.code(), Some(1));
    assert_eq!(
        run(&["merge", a, b, "-o", out, "--overwrite"])
            .status
            .code(),
        Some(0)
    );
    let twice = run(&["merge", a, a, "-o", out, "--overwrite"]);
    assert_eq!(twice.status.code(), Some(1));
    assert!(text(&twice).1.contains("twice"));
}
