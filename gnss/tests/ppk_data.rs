//! UBX -> RINEX -> PPK on the sample flights. Needs `RUSTATION_DATA` (or `RUSTATION_REQUIRE_DATA=1`
//! fails) and RTKLIB. Prints counts and fix % only, never positions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::time::{Duration, Instant};

use rustation_gnss::{PpkConfig, antenna_delta, convbin, extract_ubx, obs_span, rnx2rtkp};
use rustation_testdata::data_file;

fn flight(sample: &str, sbg: &str, base_obs: &str) {
    let (Some(sbg), Some(base)) = (
        data_file(&format!("{sample}/{sbg}")),
        data_file(&format!("{sample}/{base_obs}")),
    ) else {
        println!("skip {sample}: data not available");
        return;
    };
    let Some(rtklib) = common::rtklib() else {
        return;
    };
    let dir = common::scratch(sample);
    let t = Instant::now();

    let ubx = dir.join("rover.ubx");
    let st = extract_ubx(
        BufReader::new(File::open(&sbg).unwrap()),
        BufWriter::new(File::create(&ubx).unwrap()),
    )
    .unwrap();
    assert!(st.bytes > 0);

    let long = Duration::from_secs(1800);
    let rinex = convbin(&rtklib, &ubx, &dir, long).unwrap();
    let span = obs_span(&rinex.obs).unwrap();

    let pos = dir.join("rover.pos");
    let s = rnx2rtkp(
        &rtklib,
        &PpkConfig {
            base_antenna_enu_m: antenna_delta(&base).unwrap().unwrap_or([0.0; 3]),
            ..PpkConfig::default()
        },
        &rinex.obs,
        &base,
        std::slice::from_ref(&rinex.nav),
        &pos,
        long,
    )
    .unwrap();

    // Full coverage is expected on these flights (no epoch without a solution).
    assert_eq!(s.epochs, span.epochs, "pos epochs differ from rover epochs");
    assert!(s.fix_pct > 0.0);
    assert_eq!(s.by_quality.values().sum::<usize>(), s.epochs);

    println!(
        "{sample}: ubx_frames={} ubx_bytes={} obs_epochs={} pos_epochs={} fix_pct={:.2} by_q={:?} secs={:.0}",
        st.frames,
        st.bytes,
        span.epochs,
        s.epochs,
        s.fix_pct,
        s.by_quality,
        t.elapsed().as_secs_f64()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418.sbg", "0174330b.26o");
}

#[test]
fn sample2() {
    flight("sample2", "YS-20261219-023708.sbg", "BM1_3531.26O");
}
