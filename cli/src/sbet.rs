//! `rustation sbet`: flight folder to an SBET trajectory (IMU rate, smoothed) and its smrmsg
//! accuracy file. Chain: PPK (`ppk::solve`), IMU, SBG trajectory (start only), `.ys` lever arm,
//! forward filter, RTS smoother, writers, report (`sbet_report`). The math lives in `rustation-ins`.
//!
//! Sensitive data: nothing positional is printed (see `ppk`). The summary holds counts and
//! statistics. The folder `<out_stem>_ppk/` holds the base position: treat it like the flight data.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::time::Instant;

use rustation_geo::wgs84::Geodetic;
use rustation_geo::{Body, Vec3, survey_lines};
use rustation_gnss::{BasePosition, PosEpoch, PpkConfig, obs_span, summarize};
use rustation_ins::{InsConfig, forward, read_imu, smooth, write_sbet, write_smrmsg};
use rustation_parse::ys::YsHeader;

use crate::CliError;
use crate::info::{fail, find_one, open, usage};
use crate::ppk::{line_stats, parse_args, solve, stage, work_dir};
use crate::process::Progress;
use crate::satellite_report::SatData;
use crate::sbet_report::{
    Base, Exported, Line, Obs, SbetReport, nav_rows, sigma_row, write_report,
};

/// The `.ys` header sits in the first bytes of the file (as `info` reads it).
const YS_HEADER_BYTES: u64 = 65_536;

fn ys_lever_arm(flight: &Path) -> Result<Vec3<Body>, CliError> {
    let ys = find_one(flight, "ys", "flight folder")?
        .ok_or_else(|| fail("no *.ys file in the flight folder (needed for the lever arm)"))?;
    let mut head = Vec::new();
    open(&ys, "ys")?
        .take(YS_HEADER_BYTES)
        .read_to_end(&mut head)
        .map_err(|e| fail(format!("cannot read the ys file: {e}")))?;
    let la = YsHeader::parse(&head)
        .map_err(|e| fail(format!("ys header: {e}")))?
        .gnss_lever_arm
        .ok_or_else(|| fail("the ys header has no GNSS lever arm"))?
        .xyz_m;
    Ok(Vec3::new(la[0], la[1], la[2]))
}

/// The PPK options of the report, read back from the configuration RTKLIB gets (only these keys:
/// the file also holds the base position). `snr` is the mask that was applied.
fn ppk_options(config: &PpkConfig, snr: &str) -> Result<Vec<(&'static str, String)>, CliError> {
    let conf = config.to_conf().map_err(|e| fail(e.to_string()))?;
    let get = |key: &str| {
        conf.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or("-")
            .to_string()
    };
    let navsys: u32 = get("pos1-navsys").parse().unwrap_or(0);
    let systems: Vec<&str> = [
        (1, "GPS"),
        (2, "SBAS"),
        (4, "GLONASS"),
        (8, "Galileo"),
        (16, "QZSS"),
        (32, "BeiDou"),
    ]
    .into_iter()
    .filter(|s| navsys & s.0 != 0)
    .map(|s| s.1)
    .collect();
    Ok(vec![
        ("Frequencies", get("pos1-frequency").to_uppercase()),
        ("Solution", get("pos1-soltype")),
        ("Elevation mask (°)", get("pos1-elmask")),
        ("Constellations", systems.join(", ")),
        ("Ambiguity resolution", get("pos2-armode")),
        ("GLONASS ambiguity resolution", get("pos2-gloarmode")),
        ("L1 SNR mask", snr_label(snr)),
        ("Base observation interpolation", get("misc-timeinterp")),
        (
            "Ionosphere / troposphere model",
            format!("{} / {}", get("pos1-ionoopt"), get("pos1-tropopt")),
        ),
    ])
}

/// The applied mask with its unit; `off` can carry a reason, for example no SNR in the RINEX.
fn snr_label(snr: &str) -> String {
    if snr.starts_with("off") {
        snr.to_string()
    } else {
        format!("{snr} dB-Hz")
    }
}

/// Fails when an existing report cannot be written, as when a PDF viewer holds it open.
pub(crate) fn check_replaceable(path: &Path) -> Result<(), CliError> {
    match std::fs::OpenOptions::new().write(true).open(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(fail(format!(
            "cannot replace the old report, close it if it is open: {e}"
        ))),
        _ => Ok(()),
    }
}

/// Distance from the base reference point to each PPK epoch, metres.
fn baselines(base: (f64, f64, f64), epochs: &[PosEpoch]) -> Vec<f64> {
    let ecef = |lat_rad, lon_rad, h_m| {
        Geodetic {
            lat_rad,
            lon_rad,
            h_m,
        }
        .to_ecef()
    };
    let b = ecef(base.0, base.1, base.2);
    epochs
        .iter()
        .map(|e| (ecef(e.lat_rad, e.lon_rad, e.h_m) - b).norm())
        .collect()
}

/// Mean; 0 for an empty list (no smoother epochs).
fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (s, n) = v.fold((0.0, 0usize), |(s, n), x| (s + x, n + 1));
    if n == 0 { 0.0 } else { s / n as f64 }
}

pub fn run(args: &[String]) -> Result<(), CliError> {
    let a = parse_args(args, "sbet", "sbet")?;
    let start = Instant::now();
    let out_stem = a
        .out
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| usage("output file name must be valid Unicode"))?;
    let smrmsg_path = a.out.with_file_name(format!("{out_stem}_smrmsg.out"));
    let report_path = a.out.with_file_name(format!("{out_stem}_sbet_report.pdf"));
    // the report of earlier versions
    let old_html = a.out.with_file_name(format!("{out_stem}_sbet_report.html"));
    let lever = ys_lever_arm(a.flight)?;
    // before the minutes of PPK, not after them
    check_replaceable(&report_path)?;
    check_replaceable(&old_html)?;

    let mut progress = a.progress.then(|| Progress::new(1));
    let mut report = |percent| {
        if let Some(p) = progress.as_mut() {
            p.report(percent);
        }
    };
    let solved = solve(&a, None, &mut report)?;
    report(stage::PPK);
    let inputs = &solved.inputs;
    let imu =
        read_imu(BufReader::new(open(&solved.sbg, "sbg")?)).map_err(|e| fail(e.to_string()))?;
    let traj = solved.traj.map_err(fail)?;
    report(stage::IMU);
    let config = InsConfig::default();
    let fw =
        forward(&imu, &solved.epochs, lever, &traj, &config).map_err(|e| fail(e.to_string()))?;
    report(stage::FORWARD);
    let sm = smooth(&fw).map_err(|e| fail(e.to_string()))?;
    report(stage::SMOOTH);

    let create = |p: &Path| {
        File::create(p)
            .map(BufWriter::new)
            .map_err(|e| fail(format!("cannot create the output file: {e}")))
    };
    let flush = |mut w: BufWriter<File>| {
        w.flush()
            .map_err(|e| fail(format!("cannot write the output file: {e}")))
    };
    // an older report must not survive beside a new trajectory
    for old in [&report_path, &old_html] {
        match std::fs::remove_file(old) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(fail(format!("cannot remove the old report: {e}")));
            }
            _ => {}
        }
    }
    let mut w = create(a.out)?;
    let n_sbet = write_sbet(&mut w, &sm, &imu).map_err(|e| fail(e.to_string()))?;
    flush(w)?;
    report(stage::SBET);
    let mut w = create(&smrmsg_path)?;
    let n_smr = write_smrmsg(&mut w, &sm).map_err(|e| fail(e.to_string()))?;
    flush(w)?;
    report(stage::SMRMSG);

    let deg = f64::to_degrees;
    let e = &sm.epochs;
    let sep = &sm.separation;
    let roll_pitch = ((sep.att_rad[0].rms.powi(2) + sep.att_rad[1].rms.powi(2)) / 2.0).sqrt();
    let separation = [
        sep.horizontal_m.rms,
        sep.vertical_m.rms,
        deg(roll_pitch),
        deg(sep.att_rad[2].rms),
    ];
    let sigma = [
        mean(
            e.iter()
                .map(|x| x.sigma.pos_ned_m[0].hypot(x.sigma.pos_ned_m[1])),
        ),
        mean(e.iter().map(|x| x.sigma.pos_ned_m[2])),
        deg(mean(e.iter().map(|x| x.sigma.att_rph_rad[0]))),
        deg(mean(e.iter().map(|x| x.sigma.att_rph_rad[1]))),
        deg(mean(e.iter().map(|x| x.sigma.att_rph_rad[2]))),
    ];
    let BasePosition::Llh {
        lat_rad,
        lon_rad,
        h_ellipsoid_m,
    } = solved.config.base
    else {
        return Err(fail("the base position is not set"));
    };
    let [rover, base_obs] = solved.obs.each_ref().map(|p| {
        // information only: the report leaves it out when the file cannot be read
        obs_span(p).ok().map(|s| Obs {
            epochs: s.epochs,
            first: s.first,
            last: s.last,
        })
    });
    let snr = inputs
        .lines()
        .find_map(|l| l.strip_prefix("snr_mask_l1_dbhz: "))
        .unwrap_or("-");
    let lines: Vec<Line> = survey_lines(&traj)
        .iter()
        .zip(line_stats(&solved.epochs, &traj))
        .map(|(l, s)| Line {
            t0: l.t0,
            t1: l.t1,
            epochs: s.epochs,
            fix_pct: s.fix_pct,
        })
        .collect();
    let file = |path: &Path, records, format| {
        let bytes = std::fs::metadata(path)
            .map_err(|e| fail(format!("cannot read the output file: {e}")))?
            .len();
        Ok::<_, CliError>(Exported {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            records,
            bytes,
            format,
        })
    };
    let files = [
        file(
            a.out,
            n_sbet,
            "SBET, 17 little-endian 64-bit floats (136 bytes) per IMU epoch: GPS seconds of week, latitude, longitude, ellipsoidal height, velocity, attitude, wander angle, acceleration, angular rate.",
        )?,
        file(
            &smrmsg_path,
            n_smr,
            "smrmsg, 10 little-endian 64-bit floats (80 bytes) per smoother epoch: time and estimated standard deviations of position, velocity and attitude.",
        )?,
    ];
    let sats = SatData::read(
        &work_dir(a.out)?.join("solution.pos"),
        solved.status_fresh,
        &solved.obs,
        sm.nav.first().zip(sm.nav.last()).map(|(a, b)| (a.t, b.t)),
    );
    let pdf = write_report(&SbetReport {
        name: out_stem,
        leap_s: solved.leap_s,
        imu: &imu,
        rover,
        base: Base {
            name: a.base_name,
            lat_deg: deg(lat_rad),
            lon_deg: deg(lon_rad),
            h_ellipsoid_m,
            orthometric: solved.orthometric,
            antenna_enu_m: solved.config.base_antenna_enu_m,
            antenna_source: solved.antenna_source,
            obs: base_obs,
        },
        ppk: &ppk_options(&solved.config, snr)?,
        ins: &config,
        epochs: &solved.epochs,
        baseline_m: &baselines((lat_rad, lon_rad, h_ellipsoid_m), &solved.epochs),
        lines: &lines,
        nav: &nav_rows(&fw.nav, &sm.nav),
        sigma: &e
            .iter()
            .map(|x| (x.t, sigma_row(&x.sigma)))
            .collect::<Vec<_>>(),
        innovation: &fw
            .updates
            .iter()
            .filter_map(|u| Some((u.t, u.innov_enu?)))
            .collect::<Vec<_>>(),
        updates: [fw.stats.used, fw.stats.rejected, fw.stats.forced],
        mean_nis: fw.mean_nis(),
        files: &files,
        sats: &sats,
    });
    std::fs::write(&report_path, pdf).map_err(|e| fail(format!("cannot write the report: {e}")))?;
    report(stage::REPORT);
    let [sep_h, sep_v, sep_rp, sep_heading] = separation;
    let [sig_h, sig_v, sig_roll, sig_pitch, sig_heading] = sigma;
    let out = format!(
        "{inputs}ppk_epochs: {}\nppk_fix_pct: {:.2}\nupdates_used: {}\nupdates_rejected: {}\nupdates_forced: {}\nmean_nis: {:.2}\nsep_h_rms_m: {sep_h:.4}\nsep_v_rms_m: {sep_v:.4}\nsep_roll_pitch_rms_deg: {sep_rp:.4}\nsep_heading_rms_deg: {sep_heading:.4}\nsigma_h_mean_m: {sig_h:.4}\nsigma_v_mean_m: {sig_v:.4}\nsigma_roll_mean_deg: {sig_roll:.4}\nsigma_pitch_mean_deg: {sig_pitch:.4}\nsigma_heading_mean_deg: {sig_heading:.4}\nsbet_records: {n_sbet}\nsmrmsg_records: {n_smr}\nseconds: {:.1}\n",
        solved.epochs.len(),
        summarize(&solved.epochs).fix_pct,
        fw.stats.used,
        fw.stats.rejected,
        fw.stats.forced,
        fw.mean_nis(),
        start.elapsed().as_secs_f64()
    );
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))?;
    report(100);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snr_label_has_a_unit_only_with_a_mask() {
        assert_eq!(snr_label("35.0"), "35.0 dB-Hz");
        for off in ["off", "off (no SNR in the base or rover RINEX)"] {
            assert_eq!(snr_label(off), off);
        }
    }

    #[test]
    fn a_report_that_cannot_be_written_stops_the_run_early() {
        let path = std::env::temp_dir().join(format!("rustation-old-{}.pdf", std::process::id()));
        assert!(check_replaceable(&path).is_ok());
        std::fs::write(&path, "old").unwrap();
        assert!(check_replaceable(&path).is_ok());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        std::fs::remove_file(&path).unwrap();
        // a folder cannot be opened for writing on any platform
        assert!(check_replaceable(Path::new(env!("CARGO_MANIFEST_DIR"))).is_err());
    }
}
