//! `rustation sbet`: flight folder to an SBET trajectory (IMU rate, smoothed) and its smrmsg
//! accuracy file. Chain: PPK (`ppk::solve`), IMU, SBG trajectory (start only), `.ys` lever arm,
//! forward filter, RTS smoother, writers. The math lives in `rustation-ins`.
//!
//! Sensitive data: nothing positional is printed (see `ppk`). The summary holds counts and
//! statistics. The folder `<out_stem>_ppk/` holds the base position: treat it like the flight data.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::time::Instant;

use rustation_geo::{Body, Vec3, trajectory_from_sbg};
use rustation_gnss::summarize;
use rustation_ins::{InsConfig, forward, read_imu, smooth, write_sbet, write_smrmsg};
use rustation_parse::ys::YsHeader;

use crate::CliError;
use crate::info::{fail, find_one, open, usage};
use crate::ppk::{parse_args, solve};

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
    let lever = ys_lever_arm(a.flight)?;

    let solved = solve(&a, None)?;
    let imu =
        read_imu(BufReader::new(open(&solved.sbg, "sbg")?)).map_err(|e| fail(e.to_string()))?;
    let (traj, _) = trajectory_from_sbg(BufReader::new(open(&solved.sbg, "sbg")?))
        .map_err(|e| fail(format!("sbg: {e}")))?;
    let fw = forward(&imu, &solved.epochs, lever, &traj, &InsConfig::default())
        .map_err(|e| fail(e.to_string()))?;
    let sm = smooth(&fw).map_err(|e| fail(e.to_string()))?;

    let create = |p: &Path| {
        File::create(p)
            .map(BufWriter::new)
            .map_err(|e| fail(format!("cannot create the output file: {e}")))
    };
    let flush = |mut w: BufWriter<File>| {
        w.flush()
            .map_err(|e| fail(format!("cannot write the output file: {e}")))
    };
    let mut w = create(a.out)?;
    let n_sbet = write_sbet(&mut w, &sm, &imu).map_err(|e| fail(e.to_string()))?;
    flush(w)?;
    let mut w = create(&smrmsg_path)?;
    let n_smr = write_smrmsg(&mut w, &sm).map_err(|e| fail(e.to_string()))?;
    flush(w)?;

    let deg = f64::to_degrees;
    let e = &sm.epochs;
    let sep = &sm.separation;
    let roll_pitch = ((sep.att_rad[0].rms.powi(2) + sep.att_rad[1].rms.powi(2)) / 2.0).sqrt();
    let out = format!(
        "ppk_epochs: {}\nppk_fix_pct: {:.2}\nupdates_used: {}\nupdates_rejected: {}\nupdates_forced: {}\nmean_nis: {:.2}\nsep_h_rms_m: {:.4}\nsep_v_rms_m: {:.4}\nsep_roll_pitch_rms_deg: {:.4}\nsep_heading_rms_deg: {:.4}\nsigma_h_mean_m: {:.4}\nsigma_v_mean_m: {:.4}\nsigma_roll_mean_deg: {:.4}\nsigma_pitch_mean_deg: {:.4}\nsigma_heading_mean_deg: {:.4}\nsbet_records: {n_sbet}\nsmrmsg_records: {n_smr}\nseconds: {:.1}\n",
        solved.epochs.len(),
        summarize(&solved.epochs).fix_pct,
        fw.stats.used,
        fw.stats.rejected,
        fw.stats.forced,
        fw.mean_nis(),
        sep.horizontal_m.rms,
        sep.vertical_m.rms,
        deg(roll_pitch),
        deg(sep.att_rad[2].rms),
        mean(
            e.iter()
                .map(|x| x.sigma.pos_ned_m[0].hypot(x.sigma.pos_ned_m[1]))
        ),
        mean(e.iter().map(|x| x.sigma.pos_ned_m[2])),
        deg(mean(e.iter().map(|x| x.sigma.att_rph_rad[0]))),
        deg(mean(e.iter().map(|x| x.sigma.att_rph_rad[1]))),
        deg(mean(e.iter().map(|x| x.sigma.att_rph_rad[2]))),
        start.elapsed().as_secs_f64()
    );
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}
