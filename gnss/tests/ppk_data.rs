//! UBX -> RINEX -> PPK on the sample flights. Needs `RUSTATION_DATA` (or `RUSTATION_REQUIRE_DATA=1`
//! fails) and RTKLIB. Prints counts and fix % only, never positions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustation_gnss::tolerance::POS_SPAN_NS;
use rustation_gnss::{
    PpkConfig, Rtklib, Tool, convbin, extract_ubx, obs_span, read_obs, read_pos, read_status,
    rnx2rtkp, stat_path,
};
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
        // default base position is `rinexhead`: RTKLIB takes the antenna delta from the header
        &PpkConfig::default(),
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

    check_status(&rtklib, sample, &rinex.obs, &base, &rinex.nav, &pos);
    let obs = read_obs(&rinex.obs, span.first, span.last).unwrap();
    assert_eq!(obs.epochs().count(), span.epochs);
    let mut cn0 = 0usize;
    for (_, signals) in obs.epochs() {
        for v in signals.iter().filter_map(|s| s.s_dbhz()) {
            assert!((10.0..=60.0).contains(&v), "rover C/N0 outside 10..60");
            cn0 += 1;
        }
    }
    assert!(cn0 > 0);
    let base_obs = read_obs(&base, span.first, span.last).unwrap();
    assert!(base_obs.epochs().any(|(_, s)| !s.is_empty()));
    println!(
        "{sample}: rover_cn0={cn0} base_epochs={}",
        base_obs.epochs().count()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// Solution lines of a `.pos` (no `%` header lines).
fn solution(pos: &Path) -> Vec<Vec<u8>> {
    let bytes = std::fs::read(pos).unwrap();
    bytes
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty() && !l.starts_with(b"%"))
        .map(<[u8]>::to_vec)
        .collect()
}

/// The status file must not change the solution, and must cover it.
fn check_status(rtklib: &Rtklib, sample: &str, rover: &Path, base: &Path, nav: &Path, pos: &Path) {
    // RTKLIB on Windows needs one separator kind
    let native = |p: &Path| p.components().collect::<PathBuf>();
    let mut conf = pos.as_os_str().to_owned();
    conf.push(".conf");
    let text = std::fs::read_to_string(&conf).unwrap();
    let off = text.replace("out-outstat=residual", "out-outstat=off");
    assert!(off != text);
    let off_conf = pos.with_file_name("off.conf");
    std::fs::write(&off_conf, off).unwrap();
    let off_pos = pos.with_file_name("off.pos");
    let paths = [&off_conf, &off_pos, rover, base, nav].map(native);
    let [conf, out, rover, base, nav] = paths.each_ref().map(|p| p.as_os_str());
    rtklib
        .run(
            Tool::Rnx2rtkp,
            ["-k".as_ref(), conf, "-o".as_ref(), out, rover, base, nav],
            Duration::from_secs(1800),
        )
        .unwrap();
    assert!(!stat_path(&off_pos).exists());
    let (on_lines, off_lines) = (solution(pos), solution(&off_pos));
    assert!(!on_lines.is_empty());
    let identical = on_lines == off_lines;
    println!("{sample}: solution identical with outstat off and residual: {identical}");
    assert!(identical);

    let stat = File::open(stat_path(pos)).unwrap();
    let status = read_status(BufReader::new(stat)).unwrap();
    let mut times: Vec<i64> = status.iter().map(|s| s.t.as_ns()).collect();
    times.dedup();
    let epochs = read_pos(BufReader::new(File::open(pos).unwrap())).unwrap();
    // `.pos` rounds times to 0.1 s; the nearest status epoch must be within that
    let worst = epochs
        .iter()
        .map(|e| {
            let t = e.t.as_ns();
            let i = times.partition_point(|&v| v < t);
            [i.checked_sub(1), Some(i)]
                .into_iter()
                .flatten()
                .filter_map(|i| times.get(i))
                .map(|&v| (v - t).abs())
                .min()
                .unwrap_or(i64::MAX)
        })
        .max()
        .unwrap();
    println!(
        "{sample}: stat_entries={} stat_epochs={} pos_epochs={} used={} fixed={} worst_dt_ms={}",
        status.len(),
        times.len(),
        epochs.len(),
        status.iter().filter(|s| s.used).count(),
        status.iter().filter(|s| s.fixed).count(),
        worst / 1_000_000
    );
    assert!(worst <= POS_SPAN_NS);
    // RTKLIB lists satellites below the 15 degree mask too; used ones are above the horizon
    assert!(
        status
            .iter()
            .all(|s| (0.0..=90.0).contains(&s.el_rad.to_degrees()))
    );
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418.sbg", "0174330b.26o");
}

#[test]
fn sample2() {
    flight("sample2", "YS-20261219-023708.sbg", "BM1_3531.26O");
}
