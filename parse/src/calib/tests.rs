//! Unit and property tests with synthetic YAML. No real calibration values appear here, and no
//! assertion message includes a value.

use proptest::prelude::*;

use super::*;

/// Single float tolerance of this file (degrees to radians and decimal round trips).
const TOL: f64 = 1e-12;
const SENTINEL: &str = "7.7777";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOL
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| close(*x, y))
}

fn mounting_close(a: &Mounting, b: &Mounting) -> bool {
    close3(a.boresight_rad, b.boresight_rad) && close3(a.lever_arm_m, b.lever_arm_m)
}

fn beam_yaml(k: usize) -> String {
    let (kf, bad) = (k as f64, k.is_multiple_of(2));
    format!(
        "    {k}:\n      boresights: [{:?}, 0.5, -0.25]\n      lever-arms: [0.01, {:?}, {}]\n",
        kf * 0.01,
        kf * 0.1,
        if bad { "0.3" } else { "1" } // integer in a float field
    )
}

fn profile_with(selected: &str, beams: impl Iterator<Item = usize>) -> String {
    let mut s = format!(
        "scanner-type: Test\nname: test\nserial-number: SN-SECRET-1\ncalibration-date: 2026-01-01\n\
         extra-vendor-key: 1\ncalibration:\n  selected: {selected}\n  mounting-parameters:\n    \
         boresights: [1.0, 2.0, 3.0]\n    lever-arms: [0.1, 0.2, 0.3]\n  \
         mounting-parameters-per-beam:\n"
    );
    s.extend(beams.map(beam_yaml));
    s
}

fn profile() -> String {
    profile_with("mounting-parameters-per-beam", 0..32)
}

const CAMERA: &str = "id:\n  name: n\n  serial-number: SN-SECRET-2\n  is-internal: true\ncameras:\n  \
    - unique-id: u1\n    image-size: {width: 3280, height: 2464}\n    intrinsic-parameters:\n      \
    camera-model-type: RadialTangential\n      f: 10\n      px: 1.5\n      py: 2.5\n      s: 0.0\n      \
    a: 1.0\n      k1: -0.1\n      k2: 0.01\n      k3: 0.0\n      t1: 0.001\n      t2: -0.002\n    \
    mounting-parameters:\n      boresights: [90.0, 0.5, -1.0]\n      lever-arms: [0.0, 0.1, -0.2]\n    \
    time-offset: 270000.5\n";

fn two_cameras() -> Vec<CameraCalibration> {
    let mut one = CameraCalibration::from_yaml(CAMERA).unwrap();
    one.push(one[0].clone());
    one
}

#[test]
fn lidar_profile_full_and_channel_mapping() {
    let c = LidarCalibration::from_yaml(&profile()).unwrap();
    assert_eq!(c.selected, LidarSet::PerBeam);
    assert!(close3(
        c.global.boresight_rad,
        [1.0, 2.0, 3.0].map(f64::to_radians)
    ));
    assert!(close3(c.global.lever_arm_m, [0.1, 0.2, 0.3]));
    // beam 5: boresight[0] = 0.05 deg, lever arm y = 0.5, z = integer 1
    let b5 = &c.per_beam[5];
    assert!(close(b5.boresight_rad[0], 0.05_f64.to_radians()));
    assert!(close3(b5.lever_arm_m, [0.01, 0.5, 1.0]));
    // channel k+1 is beam k
    assert!(mounting_close(
        c.mounting_for_channel(1).unwrap(),
        &c.per_beam[0]
    ));
    assert!(mounting_close(
        c.mounting_for_channel(6).unwrap(),
        &c.per_beam[5]
    ));
    assert!(mounting_close(
        c.mounting_for_channel(32).unwrap(),
        &c.per_beam[31]
    ));
    assert!(c.mounting_for_channel(0).is_none());
    assert!(c.mounting_for_channel(33).is_none());
}

#[test]
fn lidar_selected_global_uses_global() {
    let c = LidarCalibration::from_yaml(&profile_with("mounting-parameters", 0..32)).unwrap();
    assert_eq!(c.selected, LidarSet::Global);
    assert!(mounting_close(
        c.mounting_for_channel(7).unwrap(),
        &c.global
    ));
    assert!(c.mounting_for_channel(0).is_none());
    assert!(c.mounting_for_channel(33).is_none());
}

#[test]
fn lidar_rejects_bad_selected_and_beams() {
    let e = LidarCalibration::from_yaml(&profile_with("bogus", 0..32)).unwrap_err();
    assert_eq!(
        (e.path.as_str(), e.reason),
        ("calibration.selected", "unknown selected set")
    );

    let e = LidarCalibration::from_yaml(&profile_with(
        "mounting-parameters",
        (0..32).filter(|k| *k != 9),
    ))
    .unwrap_err();
    assert_eq!(e.path, "calibration.mounting-parameters-per-beam.9");

    let e = LidarCalibration::from_yaml(&profile_with("mounting-parameters", 0..33)).unwrap_err();
    assert_eq!(e.reason, "beam index out of range 0..=31");
    let e = LidarCalibration::from_yaml(&profile_with("mounting-parameters", 0..0)).unwrap_err();
    assert_eq!(e.reason, "expected a mapping");

    let e = LidarCalibration::from_yaml("a: 1\n").unwrap_err();
    assert_eq!(e.path, "calibration");
    assert_eq!(
        LidarCalibration::from_yaml("").unwrap_err().reason,
        "empty document"
    );
    assert_eq!(
        LidarCalibration::from_yaml("- 1\n").unwrap_err().reason,
        "expected a mapping"
    );
}

#[test]
fn lidar_rejects_bad_numbers_and_shapes() {
    let base = profile();
    let target = "boresights: [0.05, 0.5, -0.25]";
    assert!(base.contains("boresights: [0.05, 0.5, -0.25]"));
    for (bad, reason) in [
        ("boresights: [0.05, 0.5]", "expected a list of 3 numbers"),
        (
            "boresights: [0.05, 0.5, 1, 2]",
            "expected a list of 3 numbers",
        ),
        ("boresights: 0.05", "expected a list of 3 numbers"),
        ("boresights: [0.05, .nan, 1]", "non-finite number"),
        ("boresights: [0.05, .inf, 1]", "non-finite number"),
        ("boresights: [0.05, abc, 1]", "not a number"),
        ("boresights: [0.05, [1], 1]", "not a number"),
    ] {
        let e = LidarCalibration::from_yaml(&base.replacen(target, bad, 1)).unwrap_err();
        assert_eq!(
            e.path,
            "calibration.mounting-parameters-per-beam.5.boresights"
        );
        assert_eq!(e.reason, reason);
    }
}

#[test]
fn camera_full() {
    let c = CameraCalibration::from_yaml(CAMERA).unwrap();
    assert_eq!(c.len(), 1);
    let c = &c[0];
    assert_eq!((c.width, c.height), (3280, 2464));
    assert!(close(c.intrinsics.f, 10.0)); // integer accepted
    assert!(close(c.intrinsics.t2, -0.002));
    assert!(close(c.time_offset, 270000.5));
    assert!(close(c.mounting.boresight_rad[0], 90.0_f64.to_radians()));
    assert!(close3(c.mounting.lever_arm_m, [0.0, 0.1, -0.2]));
    assert!(
        CameraCalibration::from_yaml("cameras: []\n")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn camera_rejects_bad_input() {
    for (from, to, path, reason) in [
        (
            "RadialTangential",
            "Fisheye",
            "cameras.0.intrinsic-parameters.camera-model-type",
            "unsupported camera model",
        ),
        (
            "width: 3280",
            "width: 0",
            "cameras.0.image-size.width",
            "expected a positive integer",
        ),
        (
            "height: 2464",
            "height: -5",
            "cameras.0.image-size.height",
            "expected a positive integer",
        ),
        (
            "width: 3280",
            "width: 3.5",
            "cameras.0.image-size.width",
            "expected a positive integer",
        ),
        (
            "k1: -0.1",
            "k1: .nan",
            "cameras.0.intrinsic-parameters.k1",
            "non-finite number",
        ),
        (
            "time-offset: 270000.5",
            "time-offset: x",
            "cameras.0.time-offset",
            "not a number",
        ),
        (
            "      s: 0.0\n",
            "",
            "cameras.0.intrinsic-parameters.s",
            "missing key",
        ),
    ] {
        let e = CameraCalibration::from_yaml(&CAMERA.replacen(from, to, 1)).unwrap_err();
        assert_eq!((e.path.as_str(), e.reason), (path, reason));
    }
    let e = CameraCalibration::from_yaml("cameras: 1\n").unwrap_err();
    assert_eq!(e.path, "cameras");
    assert_eq!(
        CameraCalibration::from_yaml("x: 1\n").unwrap_err().reason,
        "missing key"
    );
}

#[test]
fn overrides_partial_lidar() {
    let base = LidarCalibration::from_yaml(&profile()).unwrap();
    let mut c = base.clone();
    let o = Overrides::from_yaml(
        "lidar:\n  calibration:\n    selected: mounting-parameters\n    \
         mounting-parameters:\n      lever-arms: [1, 2, 3]\n    \
         mounting-parameters-per-beam:\n      5:\n        boresights: [0.0, 0.1, 0.0]\n",
    )
    .unwrap();
    o.apply_lidar(&mut c).unwrap();
    assert_eq!(c.selected, LidarSet::Global);
    assert!(close3(c.global.lever_arm_m, [1.0, 2.0, 3.0]));
    assert!(close3(c.global.boresight_rad, base.global.boresight_rad));
    assert!(close3(
        c.per_beam[5].boresight_rad,
        [0.0, 0.1_f64.to_radians(), 0.0]
    ));
    assert!(close3(
        c.per_beam[5].lever_arm_m,
        base.per_beam[5].lever_arm_m
    ));
    for k in (0..32).filter(|k| *k != 5) {
        assert!(mounting_close(&c.per_beam[k], &base.per_beam[k]));
    }
}

#[test]
fn overrides_camera_and_atomic_apply() {
    let base = two_cameras();
    let mut c = base.clone();
    let o = Overrides::from_yaml(
        "camera:\n  cameras:\n    0:\n      time-offset: 1.5\n      \
         intrinsic-parameters:\n        f: 20\n        k1: 0.5\n      image-size:\n        width: 100\n",
    )
    .unwrap();
    o.apply_cameras(&mut c).unwrap();
    assert!(close(c[0].time_offset, 1.5));
    assert!(close(c[0].intrinsics.f, 20.0) && close(c[0].intrinsics.k1, 0.5));
    assert!(close(c[0].intrinsics.k2, base[0].intrinsics.k2));
    assert_eq!((c[0].width, c[0].height), (100, 2464));
    assert!(close(c[1].time_offset, base[1].time_offset));

    // index 1 fine, index 2 out of range: nothing may change
    let o = Overrides::from_yaml(
        "camera:\n  cameras:\n    1:\n      time-offset: 9\n    2:\n      time-offset: 9\n",
    )
    .unwrap();
    let mut c = base.clone();
    let e = o.apply_cameras(&mut c).unwrap_err();
    assert_eq!(e.path, "camera.cameras.2");
    assert_eq!(e.reason, "camera index out of range");
    assert!(close(c[1].time_offset, base[1].time_offset));
}

#[test]
fn overrides_reject_bad_documents() {
    for (src, path, reason) in [
        ("lidr:\n  x: 1\n", "lidr", "unknown key"),
        (
            "lidar:\n  calibration:\n    selcted: x\n",
            "lidar.calibration.selcted",
            "unknown key",
        ),
        (
            "lidar:\n  calibration:\n    selected: nope\n",
            "lidar.calibration.selected",
            "unknown selected set",
        ),
        (
            "lidar:\n  serial-number: x\n",
            "lidar.serial-number",
            "unknown key",
        ),
        ("lidar:\n  name: x\n", "lidar.name", "unknown key"),
        (
            "camera:\n  id:\n    serial-number: x\n",
            "camera.id",
            "unknown key",
        ),
        (
            "camera:\n  cameras:\n    0:\n      unique-id: x\n",
            "camera.cameras.0.unique-id",
            "unknown key",
        ),
        (
            "lidar:\n  calibration:\n    mounting-parameters-per-beam:\n      32:\n        boresights: [0, 0, 0]\n",
            "lidar.calibration.mounting-parameters-per-beam.32",
            "beam index out of range 0..=31",
        ),
        (
            "lidar:\n  calibration:\n    mounting-parameters-per-beam:\n      -1:\n        boresights: [0, 0, 0]\n",
            "lidar.calibration.mounting-parameters-per-beam.-1",
            "index must not be negative",
        ),
        (
            "lidar:\n  calibration:\n    mounting-parameters-per-beam:\n      a:\n        boresights: [0, 0, 0]\n",
            "lidar.calibration.mounting-parameters-per-beam.a",
            "expected an integer key",
        ),
        (
            "lidar:\n  calibration:\n    mounting-parameters:\n      boresights: [0, .nan, 0]\n",
            "lidar.calibration.mounting-parameters.boresights",
            "non-finite number",
        ),
        (
            "lidar:\n  calibration:\n    mounting-parameters:\n      lever-arms: [0, 0]\n",
            "lidar.calibration.mounting-parameters.lever-arms",
            "expected a list of 3 numbers",
        ),
        (
            "camera:\n  cameras:\n    0:\n      intrinsic-parameters:\n        camera-model-type: Pinhole\n",
            "camera.cameras.0.intrinsic-parameters.camera-model-type",
            "unsupported camera model",
        ),
        (
            "camera:\n  cameras:\n    0:\n      image-size:\n        width: 0\n",
            "camera.cameras.0.image-size.width",
            "expected a positive integer",
        ),
        ("lidar:\n", "lidar", "expected a mapping"),
        ("- 1\n", "", "expected a mapping"),
    ] {
        let e = Overrides::from_yaml(src).unwrap_err();
        assert_eq!((e.path.as_str(), e.reason), (path, reason));
    }
    // model name is accepted when correct; empty input is a no-op
    Overrides::from_yaml(
        "camera:\n  cameras:\n    0:\n      intrinsic-parameters:\n        camera-model-type: RadialTangential\n",
    )
    .unwrap();
    let mut c = LidarCalibration::from_yaml(&profile()).unwrap();
    Overrides::from_yaml("")
        .unwrap()
        .apply_lidar(&mut c)
        .unwrap();
}

#[test]
fn debug_is_redacted_and_errors_hold_no_values() {
    let l = LidarCalibration::from_yaml(&profile()).unwrap();
    assert_eq!(format!("{l:?}"), "LidarCalibration { .. }");
    assert_eq!(format!("{:?}", l.global), "Mounting { .. }");
    let c = CameraCalibration::from_yaml(CAMERA).unwrap();
    assert_eq!(format!("{:?}", c[0]), "CameraCalibration { .. }");
    assert_eq!(format!("{:?}", c[0].intrinsics), "RadialTangential { .. }");
    assert_eq!(format!("{:?}", Overrides::default()), "Overrides { .. }");
    let all = format!("{l:?}{c:?}");
    assert!(!all.contains("SN-SECRET"));

    // hostile values and keys: neither shows up in the error
    for src in [
        format!(
            "lidar:\n  calibration:\n    mounting-parameters:\n      boresights: [{SENTINEL}, x{SENTINEL}, 1]\n"
        ),
        format!("calibration:\n  selected: {SENTINEL}\n"),
        format!("lidar:\n  calibration:\n    selected: {SENTINEL}\n"),
        format!("camera:\n  cameras:\n    0:\n      time-offset: {SENTINEL}x\n"),
    ] {
        for e in [
            Overrides::from_yaml(&src).err(),
            LidarCalibration::from_yaml(&src).err(),
            CameraCalibration::from_yaml(&src).err(),
        ]
        .into_iter()
        .flatten()
        {
            assert!(!format!("{e} {e:?}").contains(SENTINEL), "value leaked");
        }
    }
    // a very long unknown key is cut
    let e = Overrides::from_yaml(&format!("{}: 1\n", "k".repeat(500))).unwrap_err();
    assert!(e.path.len() <= MAX_KEY_LEN);
}

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    for depth in [100, 10_000, 100_000] {
        let flow = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let block = (0..depth.min(5_000))
            .map(|i| format!("{}- \n", " ".repeat(i)))
            .collect::<String>();
        for src in [flow, block] {
            let _ = LidarCalibration::from_yaml(&src);
            let _ = CameraCalibration::from_yaml(&src);
            let _ = Overrides::from_yaml(&src);
        }
    }
}

#[test]
fn alias_bomb_is_rejected_fast() {
    let mut s = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x]\n");
    for i in 1..20 {
        let p = i - 1;
        s.push_str(&format!(
            "a{i}: &a{i} [*a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}]\n"
        ));
    }
    assert_eq!(
        Overrides::from_yaml(&s).unwrap_err().reason,
        "YAML aliases are not supported"
    );
}

fn yaml_soup() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just("lidar:"),
            Just("camera:"),
            Just("calibration:"),
            Just("cameras:"),
            Just("boresights:"),
            Just("lever-arms:"),
            Just("selected:"),
            Just("mounting-parameters-per-beam:"),
            Just("0:"),
            Just("5:"),
            Just("- "),
            Just("["),
            Just("]"),
            Just(", "),
            Just("{"),
            Just("}"),
            Just("&x "),
            Just("*x"),
            Just("---"),
            Just("..."),
            Just("1e999"),
            Just(".nan"),
            Just("-3"),
            Just("0.5"),
            Just("\n"),
            Just("\n  "),
            Just("\n    "),
            Just(" "),
            Just("'"),
            Just("\""),
            Just("#"),
            Just("? "),
            Just("!!str "),
            Just("|"),
            Just(">"),
            Just("\t"),
        ],
        0..60,
    )
    .prop_map(|v| v.concat())
}

type Row = [f64; 6];

fn rows() -> impl Strategy<Value = Vec<Row>> {
    proptest::collection::vec(proptest::array::uniform6(-180.0f64..180.0), 33)
}

fn render(rows: &[Row], selected: &str) -> String {
    let m = |r: &Row| {
        format!(
            "boresights: [{:?}, {:?}, {:?}]\n      lever-arms: [{:?}, {:?}, {:?}]\n",
            r[0], r[1], r[2], r[3], r[4], r[5]
        )
    };
    let mut s = format!(
        "calibration:\n  selected: {selected}\n  mounting-parameters:\n      {}  mounting-parameters-per-beam:\n",
        m(&rows[0])
    );
    for (k, r) in rows[1..].iter().enumerate() {
        s.push_str(&format!("    {k}:\n      {}", m(r)));
    }
    s
}

proptest! {
    #[test]
    fn random_text_never_panics(s in ".{0,300}") {
        let _ = LidarCalibration::from_yaml(&s);
        let _ = CameraCalibration::from_yaml(&s);
        let _ = Overrides::from_yaml(&s);
    }

    #[test]
    fn yaml_soup_never_panics(s in yaml_soup()) {
        let _ = LidarCalibration::from_yaml(&s);
        let _ = CameraCalibration::from_yaml(&s);
        let _ = Overrides::from_yaml(&s);
    }

    #[test]
    fn render_then_parse_roundtrips(rows in rows(), global in any::<bool>()) {
        let sel = if global { "mounting-parameters" } else { "mounting-parameters-per-beam" };
        let c = LidarCalibration::from_yaml(&render(&rows, sel)).unwrap();
        prop_assert_eq!(c.selected, if global { LidarSet::Global } else { LidarSet::PerBeam });
        let want = |r: &Row| Mounting {
            boresight_rad: [r[0], r[1], r[2]].map(f64::to_radians),
            lever_arm_m: [r[3], r[4], r[5]],
        };
        prop_assert!(mounting_close(&c.global, &want(&rows[0])));
        for k in 0..32 {
            prop_assert!(mounting_close(&c.per_beam[k], &want(&rows[k + 1])));
        }
    }

    #[test]
    fn override_changes_only_written_keys(
        rows in rows(),
        beam in 0usize..32,
        b in proptest::array::uniform3(-180.0f64..180.0),
    ) {
        let base = LidarCalibration::from_yaml(&render(&rows, "mounting-parameters-per-beam")).unwrap();
        let mut c = base.clone();
        let src = format!(
            "lidar:\n  calibration:\n    mounting-parameters-per-beam:\n      {beam}:\n        boresights: [{:?}, {:?}, {:?}]\n",
            b[0], b[1], b[2]
        );
        Overrides::from_yaml(&src).unwrap().apply_lidar(&mut c).unwrap();
        prop_assert_eq!(c.selected, base.selected);
        prop_assert!(mounting_close(&c.global, &base.global));
        for k in 0..32 {
            if k == beam {
                prop_assert!(close3(c.per_beam[k].boresight_rad, b.map(f64::to_radians)));
                prop_assert!(close3(c.per_beam[k].lever_arm_m, base.per_beam[k].lever_arm_m));
            } else {
                prop_assert!(mounting_close(&c.per_beam[k], &base.per_beam[k]));
            }
        }
    }
}
