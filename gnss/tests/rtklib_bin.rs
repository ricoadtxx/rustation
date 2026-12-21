//! Real RTKLIB-EX binaries on bad input. Skipped when RTKLIB is not found (`RUSTATION_RTKLIB`),
//! unless `RUSTATION_REQUIRE_RTKLIB=1`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::time::Duration;

use rustation_gnss::{GnssError, PpkConfig, Tool, convbin, rnx2rtkp};

const T: Duration = Duration::from_secs(120);

#[test]
fn convbin_on_garbage_gives_no_output() {
    let Some(rtklib) = common::rtklib() else {
        return;
    };
    let dir = common::scratch("garbage");
    let ubx = dir.join("garbage.ubx");
    std::fs::write(&ubx, [0x42u8; 4096]).unwrap();
    let r = convbin(&rtklib, &ubx, &dir.join("out"), T);
    assert!(matches!(r, Err(GnssError::NoOutput { .. })), "got {r:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rnx2rtkp_bad_input_is_no_output_though_exit_is_zero() {
    let Some(rtklib) = common::rtklib() else {
        return;
    };
    let dir = common::scratch("nobasepos");
    // synthetic files: valid rover header + one epoch; base header without APPROX POSITION XYZ
    let version =
        "     3.04           OBSERVATION DATA    M                   RINEX VERSION / TYPE\n";
    let types = "G    1 C1C                                                  SYS / # / OBS TYPES\n";
    let end = "                                                            END OF HEADER\n";
    let rover = dir.join("rover.obs");
    std::fs::write(
        &rover,
        format!("{version}{types}{end}> 2026 12 19 02 37 26.0000000  0  1\nG01  20000000.000\n"),
    )
    .unwrap();
    let base = dir.join("base.obs");
    std::fs::write(&base, format!("{version}{types}{end}")).unwrap();
    let nav = dir.join("a.nav");
    std::fs::write(&nav, "").unwrap();
    let pos = dir.join("o.pos");

    let r = rnx2rtkp(
        &rtklib,
        &PpkConfig::default(),
        &rover,
        &base,
        std::slice::from_ref(&nav),
        &pos,
        T,
    );
    assert!(matches!(r, Err(GnssError::NoOutput { .. })), "got {r:?}");

    // the same call by hand: RTKLIB exits 0 and writes no .pos
    let conf = dir.join("o.pos.conf");
    let out = rtklib
        .run(
            Tool::Rnx2rtkp,
            [
                "-k".as_ref(),
                conf.as_os_str(),
                "-o".as_ref(),
                pos.as_os_str(),
                rover.as_os_str(),
                base.as_os_str(),
                nav.as_os_str(),
            ],
            T,
        )
        .unwrap();
    assert!(out.status.success(), "exit code {:?}", out.status.code());
    assert!(!pos.exists());
    std::fs::remove_dir_all(dir).unwrap();
}
