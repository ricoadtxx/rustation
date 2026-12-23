//! Forward INS filter on the sample flights. Needs `RUSTATION_DATA` (skipped without it, failure with
//! `RUSTATION_REQUIRE_DATA=1`) and RTKLIB (`RUSTATION_RTKLIB`; `RUSTATION_REQUIRE_RTKLIB=1` makes a
//! missing one a failure). Base position, antenna height and lever arm are read from the data and
//! never printed. Only counts, differences and statistics are printed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use nalgebra::{Matrix3, Vector3};
use rustation_geo::wgs84::ecef_to_geodetic;
use rustation_geo::{Body, Trajectory, Vec3, survey_lines, trajectory_from_sbg};
use rustation_gnss::{
    BasePosition, PosEpoch, PpkConfig, Rtklib, antenna_delta, convbin, extract_ubx, read_pos,
    rnx2rtkp,
};
use rustation_ins::tolerance::{
    IMU_FRAME_DEG, IMU_GAP_NS, MAX_REJECT_FRACTION, MEAN_NIS_RANGE, OUTAGE_P95_M, QUIET_GYRO_RADPS,
    QUIET_WINDOW_S, SMOOTH_OUTAGE_P95_M,
};
use rustation_ins::{ImuSample, InsConfig, NavSample, Smoothed, forward, read_imu, smooth};
use rustation_parse::sbg::{FrameReader, Message, decode};
use rustation_parse::ys::YsHeader;
use rustation_testdata::{data_file, data_file_with_ext};
use rustation_time::GpsTime;

const TOOL_TIMEOUT: Duration = Duration::from_secs(600);
const NS: f64 = 1e9;
const OUTAGE_S: f64 = 10.0;

/// Median geoid undulation (m) of the EKF_NAV messages of a `.sbg`: the SBG internal geoid model at
/// the rover, used to turn an orthometric base height into an ellipsoid height (the base is within a
/// few km, where the geoid changes by centimetres).
fn sbg_undulation(sbg: &std::path::Path) -> f64 {
    let mut r = FrameReader::new(BufReader::new(File::open(sbg).expect("open sbg")));
    let mut n = Vec::new();
    while let Some(frame) = r.next_frame().expect("sbg frame") {
        if let Ok(Message::EkfNav(m)) = decode(&frame) {
            n.push(m.undulation_m);
        }
    }
    pct(&mut n, 0.5)
}

/// Base marker position (never printed): the official `koordinat_base.txt` when the flight has one
/// (3 lines `<label>\t..<value>`: latitude and longitude in degrees, then `Tinggi (geodetic):` =
/// ellipsoid height or `Tinggi (orthometric):` = orthometric height, metres; an orthometric height
/// gets the `.sbg` geoid undulation), else the base RINEX header `APPROX POSITION XYZ`. The antenna
/// height comes from the header through `gnss::antenna_delta`.
fn base_setup(
    sample: &str,
    obs: &std::path::Path,
    sbg: &std::path::Path,
) -> (BasePosition, [f64; 3]) {
    let enu = antenna_delta(obs)
        .expect("read base header")
        .expect("antenna delta in header");
    if let Some(file) = data_file(&format!("{sample}/koordinat_base.txt")) {
        let text = fs::read_to_string(file).expect("read koordinat_base");
        let v: Vec<f64> = text
            .lines()
            .filter_map(|l| l.split('\t').next_back()?.trim().parse().ok())
            .collect();
        assert_eq!(v.len(), 3, "koordinat_base has 3 values");
        let orthometric = text.contains("orthometric");
        let n = if orthometric {
            sbg_undulation(sbg)
        } else {
            0.0
        };
        println!(
            "{sample}: base_height={}",
            if orthometric {
                "orthometric+sbg_undulation"
            } else {
                "ellipsoid"
            }
        );
        let base = BasePosition::Llh {
            lat_rad: v[0].to_radians(),
            lon_rad: v[1].to_radians(),
            h_ellipsoid_m: v[2] + n,
        };
        return (base, enu);
    }
    let text = fs::read_to_string(obs).expect("read base obs");
    let line = text
        .lines()
        .take_while(|l| !l.contains("END OF HEADER"))
        .find(|l| l.contains("APPROX POSITION XYZ"))
        .expect("APPROX POSITION XYZ");
    let p: Vec<f64> = line[..60]
        .split_whitespace()
        .map(|s| s.parse().expect("number"))
        .collect();
    let g = ecef_to_geodetic(&Vec3::new(p[0], p[1], p[2]));
    let base = BasePosition::Llh {
        lat_rad: g.lat_rad,
        lon_rad: g.lon_rad,
        h_ellipsoid_m: g.h_m,
    };
    (base, enu)
}

fn pct(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(((v.len() as f64 - 1.0) * q).round() as usize)
        .copied()
        .unwrap_or(f64::NAN)
}

fn wrap(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}

fn rpy(m: &Matrix3<f64>) -> [f64; 3] {
    [
        m[(2, 1)].atan2(m[(2, 2)]),
        -m[(2, 0)].clamp(-1.0, 1.0).asin(),
        m[(1, 0)].atan2(m[(0, 0)]),
    ]
}

/// Angles (deg) between the mean specific force of each quiet 5 s window and the direction the EKF
/// attitude predicts for a non-accelerating IMU, `R_bn * (0, 0, -1)`. A window is quiet when the
/// mean gyro vector is small and the mean specific force has about the norm of gravity (the raw
/// samples carry vibration, so single samples are not quiet), and it lies inside the trajectory.
/// Windows do not overlap; the list is in time order.
fn imu_frame_angles(imu: &[ImuSample], traj: &Trajectory) -> Vec<f64> {
    let (t0, t1) = traj.span();
    let win = (QUIET_WINDOW_S * NS) as i64;
    let mut out = Vec::new();
    let mut a = 0;
    while let Some(first) = imu.get(a) {
        let b = imu.partition_point(|s| s.t.as_ns() < first.t.as_ns() + win);
        let Some(w) = imu.get(a..b).filter(|w| w.len() > 1 && b < imu.len()) else {
            break;
        };
        a = b;
        let n = w.len() as f64;
        let mean = |f: fn(&ImuSample) -> [f64; 3]| {
            w.iter()
                .fold(Vector3::zeros(), |m, s| m + Vector3::from(f(s)))
                / n
        };
        let (f, g) = (mean(|s| s.accel), mean(|s| s.gyro));
        let last = w.last().map_or(first.t, |s| s.t);
        let mid = GpsTime::from_ns((first.t.as_ns() + last.as_ns()) / 2);
        if first.t < t0 || last > t1 || g.norm() >= QUIET_GYRO_RADPS || (f.norm() - 9.8).abs() > 0.3
        {
            continue;
        }
        let Some(p) = traj.pose(mid) else { continue };
        let want = p.r_nb.matrix().transpose() * Vector3::new(0.0, 0.0, -1.0);
        out.push(
            f.normalize()
                .dot(&want)
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees(),
        );
    }
    out
}

/// Forward or smoothed trajectory against the SBG EKF on the survey lines; prints the statistics and
/// returns the horizontal p95 (m).
fn vs_sbg(
    sample: &str,
    label: &str,
    nav: &[NavSample],
    traj: &Trajectory,
    lines: &[rustation_geo::SurveyLine],
) -> f64 {
    let (mut horiz, mut vert) = (Vec::new(), Vec::new());
    let mut att: [Vec<f64>; 3] = Default::default();
    for l in lines {
        let a = nav.partition_point(|s| s.t < l.t0);
        let b = nav.partition_point(|s| s.t <= l.t1);
        for s in nav.get(a..b).unwrap_or_default() {
            let Some(p) = traj.pose(s.t) else { continue };
            let r_ne = p.r_ne.matrix();
            let d = r_ne.transpose()
                * (s.r_e - Vector3::new(p.position.x(), p.position.y(), p.position.z()));
            horiz.push(d.x.hypot(d.y));
            vert.push(d.z.abs());
            let (f, e) = (rpy(&(r_ne.transpose() * s.c_eb)), rpy(&p.r_nb.matrix()));
            for k in 0..3 {
                att[k].push(wrap(f[k] - e[k]).abs().to_degrees());
            }
        }
    }
    let hp95 = pct(&mut horiz, 0.95);
    println!(
        "{sample}: {label} lines={} vs_sbg_ekf horiz_m median={:.3} p95={hp95:.3} vert_m median={:.3} p95={:.3} roll_deg median={:.3} p95={:.3} pitch_deg median={:.3} p95={:.3} yaw_deg median={:.3} p95={:.3}",
        lines.len(),
        pct(&mut horiz, 0.5),
        pct(&mut vert, 0.5),
        pct(&mut vert, 0.95),
        pct(&mut att[0], 0.5),
        pct(&mut att[0], 0.95),
        pct(&mut att[1], 0.5),
        pct(&mut att[1], 0.95),
        pct(&mut att[2], 0.5),
        pct(&mut att[2], 0.95),
    );
    hp95
}

fn flight(sample: &str, sbg: &str, base_obs: &str) {
    let (Some(sbg), Some(base), Some(ys)) = (
        data_file(&format!("{sample}/{sbg}")),
        data_file(&format!("{sample}/{base_obs}")),
        data_file_with_ext(sample, "ys"),
    ) else {
        println!("skip {sample}: data not available");
        return;
    };
    let Ok(rtklib) = Rtklib::locate() else {
        assert!(
            !std::env::var("RUSTATION_REQUIRE_RTKLIB").is_ok_and(|v| v == "1"),
            "RTKLIB required but not found"
        );
        println!("skip {sample}: RTKLIB not available");
        return;
    };
    let tmp: PathBuf =
        std::env::temp_dir().join(format!("rustation-ins-{sample}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("scratch dir");

    // PPK, same chain as `rustation ppk`: official base marker plus the header antenna height
    let ubx = tmp.join("rover.ubx");
    extract_ubx(
        BufReader::new(File::open(&sbg).expect("open sbg")),
        BufWriter::new(File::create(&ubx).expect("create ubx")),
    )
    .expect("extract ubx");
    let rinex = convbin(&rtklib, &ubx, &tmp, TOOL_TIMEOUT).expect("convbin");
    let (base_pos, enu) = base_setup(sample, &base, &sbg);
    let cfg_ppk = PpkConfig {
        base: base_pos,
        base_antenna_enu_m: enu,
        ..PpkConfig::default()
    };
    let solution = tmp.join("solution.pos");
    rnx2rtkp(
        &rtklib,
        &cfg_ppk,
        &rinex.obs,
        &base,
        std::slice::from_ref(&rinex.nav),
        &solution,
        TOOL_TIMEOUT,
    )
    .expect("rnx2rtkp");
    let pos = read_pos(BufReader::new(File::open(&solution).expect("open pos"))).expect("read pos");

    let imu = read_imu(BufReader::new(File::open(&sbg).expect("open sbg"))).expect("read imu");
    let (traj, _) =
        trajectory_from_sbg(BufReader::new(File::open(&sbg).expect("open sbg"))).expect("traj");
    let mut head = Vec::new();
    File::open(&ys)
        .expect("open ys")
        .take(65_536)
        .read_to_end(&mut head)
        .expect("read ys");
    let la = YsHeader::parse(&head)
        .expect("ys header")
        .gnss_lever_arm
        .expect("lever arm")
        .xyz_m;
    let lever = Vec3::<Body>::new(la[0], la[1], la[2]);

    // IMU basics
    let (i0, i1) = (imu.first().unwrap().t, imu.last().unwrap().t);
    let (t0, t1) = traj.span();
    assert!(
        i0 <= t1 && t0 <= i1,
        "IMU and trajectory spans do not overlap"
    );
    let gaps = imu
        .windows(2)
        .filter(|w| w[1].t.as_ns() - w[0].t.as_ns() > IMU_GAP_NS)
        .count();
    println!(
        "{sample}: imu_samples={} imu_span_s={:.1} traj_span_s={:.1} imu_gaps_over_50ms={gaps} pos_epochs={}",
        imu.len(),
        (i1.as_ns() - i0.as_ns()) as f64 / NS,
        (t1.as_ns() - t0.as_ns()) as f64 / NS,
        pos.len()
    );

    let mut angles = imu_frame_angles(&imu, &traj);
    let first = angles.first().copied();
    let count = angles.len();
    let (med, max) = (pct(&mut angles, 0.5), pct(&mut angles, 1.0));
    println!(
        "{sample}: imu_frame_angle_deg first={first:?} median={med:.3} max={max:.3} windows={count}"
    );
    assert!(
        med < IMU_FRAME_DEG,
        "IMU frame check failed: first {first:?} median {med} (limit {IMU_FRAME_DEG} deg)"
    );

    let cfg = InsConfig::default();
    let start = Instant::now();
    let fw = forward(&imu, &pos, lever, &traj, &cfg).expect("forward");
    let secs = start.elapsed().as_secs_f64();
    let rms = fw.innovation_rms_enu();
    println!(
        "{sample}: used={} rejected={} forced={} reject_frac={:.4} skipped_quality={} imu_gaps={} mean_nis_used={:.2} mean_nis_tested={:.2} innov_rms_enu_m=[{:.4}, {:.4}, {:.4}] nav_samples={} forward_s={secs:.1}",
        fw.stats.used,
        fw.stats.rejected,
        fw.stats.forced,
        fw.reject_fraction(),
        fw.stats.skipped_quality,
        fw.stats.imu_gaps,
        fw.mean_nis(),
        fw.mean_nis_tested(),
        rms[0],
        rms[1],
        rms[2],
        fw.nav.len()
    );
    assert!(
        fw.reject_fraction() <= MAX_REJECT_FRACTION,
        "reject fraction {}",
        fw.reject_fraction()
    );
    let nis = fw.mean_nis_tested();
    assert!(
        (MEAN_NIS_RANGE.0..=MEAN_NIS_RANGE.1).contains(&nis),
        "mean NIS {nis}"
    );

    // forward vs SBG EKF on survey lines
    let lines = survey_lines(&traj);
    let hp95 = vs_sbg(sample, "forward", &fw.nav, &traj, &lines);
    // the SBG EKF is a real-time solution with metre-level GNSS error, so this only catches gross errors
    assert!(hp95 < 10.0, "horizontal p95 vs SBG EKF {hp95} m");

    // smoother
    let t_s = Instant::now();
    let sm = smooth(&fw).expect("smooth");
    let smooth_s = t_s.elapsed().as_secs_f64();
    let sep = sm.separation;
    let rec = std::mem::size_of::<rustation_ins::UpdateRecord>();
    let nodes = fw
        .updates
        .iter()
        .filter(|r| r.kind == rustation_ins::RecordKind::Node)
        .count();
    println!(
        "{sample}: records={} (nodes={nodes}) record_bytes={rec} forward_records_mib={:.1}",
        fw.updates.len(),
        (fw.updates.len() * rec) as f64 / 1_048_576.0
    );
    println!(
        "{sample}: smooth_s={smooth_s:.2} epochs={} forward_vs_smoothed horiz_m median={:.4} rms={:.4} max={:.4} vert_m median={:.4} rms={:.4} max={:.4} roll_deg rms={:.4} max={:.4} pitch_deg rms={:.4} max={:.4} heading_deg rms={:.4} max={:.4}",
        sm.epochs.len(),
        sep.horizontal_m.median_abs,
        sep.horizontal_m.rms,
        sep.horizontal_m.max_abs,
        sep.vertical_m.median_abs,
        sep.vertical_m.rms,
        sep.vertical_m.max_abs,
        sep.att_rad[0].rms.to_degrees(),
        sep.att_rad[0].max_abs.to_degrees(),
        sep.att_rad[1].rms.to_degrees(),
        sep.att_rad[1].max_abs.to_degrees(),
        sep.att_rad[2].rms.to_degrees(),
        sep.att_rad[2].max_abs.to_degrees(),
    );
    println!(
        "{sample}: vendor_sbet_sample1 (forward vs backward, not vs smoothed) separation horiz_rms=0.0216 vert_rms=0.019 roll_pitch_rms_deg=0.0183 heading_rms_deg=0.2227"
    );
    let mean_sd = |f: fn(&rustation_ins::Sigma) -> f64| {
        sm.epochs.iter().map(|e| f(&e.sigma)).sum::<f64>() / sm.epochs.len() as f64
    };
    println!(
        "{sample}: smoothed mean sd pos_ned_m=[{:.4}, {:.4}, {:.4}] vel_ned_mps=[{:.5}, {:.5}, {:.5}] roll_pitch_heading_deg=[{:.5}, {:.5}, {:.5}]",
        mean_sd(|s| s.pos_ned_m[0]),
        mean_sd(|s| s.pos_ned_m[1]),
        mean_sd(|s| s.pos_ned_m[2]),
        mean_sd(|s| s.vel_ned_mps[0]),
        mean_sd(|s| s.vel_ned_mps[1]),
        mean_sd(|s| s.vel_ned_mps[2]),
        mean_sd(|s| s.att_rph_rad[0]).to_degrees(),
        mean_sd(|s| s.att_rph_rad[1]).to_degrees(),
        mean_sd(|s| s.att_rph_rad[2]).to_degrees(),
    );
    vs_sbg(sample, "smoothed", &sm.nav, &traj, &lines);

    // outage: drop 10 s in the middle of every other line, compare the end of it with the full run
    let half = (OUTAGE_S / 2.0 * NS) as i64;
    let windows: Vec<(GpsTime, GpsTime)> = lines
        .iter()
        .step_by(2)
        .map(|l| {
            let mid = (l.t0.as_ns() + l.t1.as_ns()) / 2;
            (GpsTime::from_ns(mid - half), GpsTime::from_ns(mid + half))
        })
        .collect();
    let kept: Vec<PosEpoch> = pos
        .iter()
        .filter(|e| !windows.iter().any(|&(a, b)| e.t >= a && e.t <= b))
        .copied()
        .collect();
    let cut = forward(&imu, &kept, lever, &traj, &cfg).expect("forward with outages");
    let mut d: Vec<f64> = windows
        .iter()
        .filter_map(|&(_, end)| {
            let (i, j) = (
                fw.nav.partition_point(|s| s.t < end),
                cut.nav.partition_point(|s| s.t < end),
            );
            Some((fw.nav.get(i)?.r_e - cut.nav.get(j)?.r_e).norm())
        })
        .collect();
    let op95 = pct(&mut d, 0.95);
    println!(
        "{sample}: outage_10s windows={} end_pos_diff_m median={:.3} p95={op95:.3} max={:.3} (used={} rejected={} forced={})",
        d.len(),
        pct(&mut d, 0.5),
        pct(&mut d, 1.0),
        cut.stats.used,
        cut.stats.rejected,
        cut.stats.forced
    );
    assert!(op95 < OUTAGE_P95_M, "outage p95 {op95} m");

    // the same outage, smoothed: end and middle of the outage against the full smoothed run
    let sm_cut = smooth(&cut).expect("smooth with outages");
    let at =
        |s: &Smoothed, t: GpsTime| s.nav.get(s.nav.partition_point(|x| x.t < t)).map(|x| x.r_e);
    let diff = |a: &Smoothed, b: &Smoothed, t: GpsTime| Some((at(a, t)? - at(b, t)?).norm());
    let mid = |a: GpsTime, b: GpsTime| GpsTime::from_ns((a.as_ns() + b.as_ns()) / 2);
    let mut s_end: Vec<f64> = windows
        .iter()
        .filter_map(|&(_, e)| diff(&sm, &sm_cut, e))
        .collect();
    let mut s_mid: Vec<f64> = windows
        .iter()
        .filter_map(|&(a, e)| diff(&sm, &sm_cut, mid(a, e)))
        .collect();
    let mut f_mid: Vec<f64> = windows
        .iter()
        .filter_map(|&(a, e)| {
            let t = mid(a, e);
            let (i, j) = (
                fw.nav.partition_point(|s| s.t < t),
                cut.nav.partition_point(|s| s.t < t),
            );
            Some((fw.nav.get(i)?.r_e - cut.nav.get(j)?.r_e).norm())
        })
        .collect();
    let (se95, sm95) = (pct(&mut s_end, 0.95), pct(&mut s_mid, 0.95));
    let fm95 = pct(&mut f_mid, 0.95);
    println!(
        "{sample}: outage_10s smoothed windows={} end_diff_m median={:.3} p95={se95:.3} max={:.3} mid_diff_m median={:.3} p95={sm95:.3} max={:.3} (forward mid_diff_m median={:.3} p95={:.3})",
        s_end.len(),
        pct(&mut s_end, 0.5),
        pct(&mut s_end, 1.0),
        pct(&mut s_mid, 0.5),
        pct(&mut s_mid, 1.0),
        pct(&mut f_mid, 0.5),
        fm95,
    );
    assert!(
        sm95 < fm95,
        "smoothed mid p95 {sm95} not below forward {fm95}"
    );
    assert!(
        se95 < op95,
        "smoothed end p95 {se95} not below forward {op95}"
    );
    assert!(
        se95 < SMOOTH_OUTAGE_P95_M && sm95 < SMOOTH_OUTAGE_P95_M,
        "smoothed outage p95 end {se95} mid {sm95} (limit {SMOOTH_OUTAGE_P95_M} m)"
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418.sbg", "0174330b.26o");
}

#[test]
fn sample6() {
    flight("sample6", "YS-20261219-023708.sbg", "BM1_3531.26O");
}
