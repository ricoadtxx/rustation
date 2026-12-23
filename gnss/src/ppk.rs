use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustation_time::GpsTime;

use crate::config::PpkConfig;
use crate::error::GnssError;
use crate::pos::{PosSummary, read_pos, summarize};
use crate::rinex::{has_snr, obs_span};
use crate::rtklib::{Rtklib, Tool, native};
use crate::status::stat_path;
use crate::tolerance::POS_SPAN_NS;

fn no_output(reason: impl Into<String>) -> GnssError {
    GnssError::NoOutput {
        tool: Tool::Rnx2rtkp.name(),
        reason: reason.into(),
    }
}

fn remove_if_exists(p: &Path) -> Result<(), GnssError> {
    if p.exists() {
        fs::remove_file(p).map_err(|source| GnssError::Io {
            path: p.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}

/// Remove the previous run's status file; `false` if it stays (e.g. locked), so that it is not
/// read as this run's. RTKLIB only skips a status file it cannot write, so this is not an error.
fn clear_status(p: &Path) -> bool {
    match fs::remove_file(p) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Run PPK of the rover against the base. Writes `<out_pos>.conf` (it holds the base position;
/// treat it like the data; so is the status file at [`stat_path`], which RTKLIB writes), then runs `rnx2rtkp -k <conf> -o <out_pos> rover base navs...`.
/// The SNR mask is switched off if the rover or base observations carry no SNR.
///
/// Success is judged from the `.pos`: it parses, has epochs, and lies within the rover
/// observation span. The exit code is ignored (RTKLIB exits 0 on bad options).
pub fn rnx2rtkp(
    rtklib: &Rtklib,
    config: &PpkConfig,
    rover_obs: &Path,
    base_obs: &Path,
    navs: &[PathBuf],
    out_pos: &Path,
    timeout: Duration,
) -> Result<PosSummary, GnssError> {
    rnx2rtkp_with_progress(
        rtklib,
        config,
        rover_obs,
        base_obs,
        navs,
        out_pos,
        timeout,
        &mut |_| {},
    )
}

/// [`rnx2rtkp`] that calls `on_poll` on this thread, many times a second, while the solver runs:
/// with the GPST epoch it last printed, or `None` before the first one. With a combined solution
/// the epochs go forward over the rover span and then backward.
#[allow(clippy::too_many_arguments)]
pub fn rnx2rtkp_with_progress(
    rtklib: &Rtklib,
    config: &PpkConfig,
    rover_obs: &Path,
    base_obs: &Path,
    navs: &[PathBuf],
    out_pos: &Path,
    timeout: Duration,
    on_poll: &mut dyn FnMut(Option<GpsTime>),
) -> Result<PosSummary, GnssError> {
    let (rover_obs, base_obs, out_pos) = (native(rover_obs), native(base_obs), native(out_pos));
    let (rover_obs, base_obs, out_pos) = (&*rover_obs, &*base_obs, &*out_pos);
    let span = obs_span(rover_obs)?;
    let snr = if has_snr(rover_obs)? && has_snr(base_obs)? {
        config.snr_mask_l1_dbhz
    } else {
        None
    };
    let mut conf_path = out_pos.as_os_str().to_owned();
    conf_path.push(".conf");
    let conf_path = PathBuf::from(conf_path);
    fs::write(&conf_path, config.to_conf_with_snr(snr)?).map_err(|source| GnssError::Io {
        path: conf_path.clone(),
        source,
    })?;
    remove_if_exists(out_pos)?;
    let status_fresh = clear_status(&stat_path(out_pos));

    let mut args: Vec<&std::ffi::OsStr> = vec![
        "-k".as_ref(),
        conf_path.as_os_str(),
        "-o".as_ref(),
        out_pos.as_os_str(),
        rover_obs.as_os_str(),
        base_obs.as_os_str(),
    ];
    let navs: Vec<PathBuf> = navs.iter().map(|p| native(p)).collect();
    args.extend(navs.iter().map(|p| p.as_os_str()));
    rtklib.run_polled(Tool::Rnx2rtkp, args, timeout, on_poll)?;

    let file = File::open(out_pos).map_err(|_| no_output(".pos file was not written"))?;
    let epochs = read_pos(BufReader::new(file))?;
    let mut summary = summarize(&epochs);
    summary.status_fresh = status_fresh;
    let (Some(t0), Some(t1)) = (summary.t0, summary.t1) else {
        return Err(no_output(".pos has no epochs"));
    };
    if t0.as_ns() < span.first.as_ns() - POS_SPAN_NS || t1.as_ns() > span.last.as_ns() + POS_SPAN_NS
    {
        return Err(no_output(
            ".pos epochs lie outside the rover observation span",
        ));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_file_that_stays_is_not_fresh() {
        let dir = std::env::temp_dir().join(format!("rustation-status-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("solution.pos.stat");
        assert!(clear_status(&file));
        fs::write(&file, "old").unwrap();
        assert!(clear_status(&file) && !file.exists());
        // a directory cannot be removed as a file, like a locked file
        assert!(!clear_status(&dir));
        fs::remove_dir(&dir).unwrap();
    }
}
