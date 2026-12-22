//! `rustation info`: summary of one flight file or flight folder.
//!
//! Sensitive data: calibration values and file names (they hold the scanner serial), the `.ys`
//! lever arm, the Hesai angle table, EKF positions, and header text are never printed. Calibration
//! shows only counts, the selected set, and image sizes; error messages never name a file.

use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use rustation_parse::calib::{CameraCalibration, LidarCalibration, LidarSet, Overrides};
use rustation_parse::hesai::ReturnMode;
use rustation_parse::summary::{HesaiSummary, SbgSummary};
use rustation_parse::ys::YsHeader;
use rustation_time::{GpsTime, UtcDateTime};

use crate::CliError;

/// `YsHeader::parse` documents 64 KiB as plenty for the header.
const YS_HEADER_CAP: u64 = 64 * 1024;
/// Calibration and override files above 1 MiB are rejected by `parse`; reading 2 MiB is enough
/// to trigger that without loading a huge file.
const YAML_READ_CAP: u64 = 2 << 20;
const LIDAR_GLOB: &str = "calibration/LiDAR/*.profile";
const CAMERA_GLOB: &str = "calibration/Camera/*.camera";

macro_rules! p {
    ($out:expr, $($a:tt)*) => {{
        $out.push_str(&format!($($a)*));
        $out.push('\n');
    }};
}

pub(crate) fn usage(m: impl Into<String>) -> CliError {
    CliError::Usage(m.into())
}

pub(crate) fn fail(m: impl Into<String>) -> CliError {
    CliError::Failure(m.into())
}

pub fn run(args: &[String]) -> Result<(), CliError> {
    let (mut path, mut overrides) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--overrides" {
            let v = it.next().ok_or_else(|| usage("--overrides needs a file"))?;
            if overrides.replace(Path::new(v)).is_some() {
                return Err(usage("--overrides given twice"));
            }
        } else if a.starts_with('-') {
            return Err(usage(format!("unknown option: {a}")));
        } else if path.replace(Path::new(a)).is_some() {
            return Err(usage("info takes one file or folder"));
        }
    }
    let path = path.ok_or_else(|| usage("info needs a file or folder"))?;
    let mut out = String::new();
    if path.is_dir() {
        let overrides = overrides.map(load_overrides).transpose()?;
        folder(path, overrides.as_ref(), &mut out)?;
    } else {
        file(path, overrides, &mut out)?;
    }
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| fail(format!("cannot write output: {e}")))
}

pub(crate) fn load_overrides(path: &Path) -> Result<Overrides, CliError> {
    Overrides::from_yaml(&read_text(path, "overrides")?).map_err(|e| fail(e.to_string()))
}

/// Single file, kind by extension. A bad combination is a usage error before any file is read.
fn file(path: &Path, overrides: Option<&Path>, out: &mut String) -> Result<(), CliError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let calibration = matches!(ext.as_str(), "profile" | "camera");
    if !calibration && !matches!(ext.as_str(), "sbg" | "hesai" | "ys") {
        return Err(usage(
            "unsupported file type (expected .sbg, .hesai, .ys, .profile, .camera, or a folder)",
        ));
    }
    if overrides.is_some() && !calibration {
        return Err(usage(
            "--overrides applies only to calibration files or a flight folder",
        ));
    }
    let overrides = overrides.map(load_overrides).transpose()?;
    match ext.as_str() {
        "sbg" => sbg_section(Some(path), out)?,
        "hesai" => hesai_section(Some(path), out)?,
        "ys" => ys_section(Some(path), out)?,
        "profile" => {
            p!(out, "[calibration]");
            lidar(path, overrides.as_ref(), "given file", out)?;
            p!(out, "overrides: {}", applied(overrides.is_some()));
        }
        _ => {
            p!(out, "[calibration]");
            cameras(path, overrides.as_ref(), "given file", out)?;
            p!(out, "overrides: {}", applied(overrides.is_some()));
        }
    }
    Ok(())
}

pub(crate) fn applied(yes: bool) -> &'static str {
    if yes { "applied" } else { "none" }
}

/// Flight folder: one `*.sbg`/`*.hesai`/`*.ys` at the root, calibration in its subfolders.
fn folder(dir: &Path, overrides: Option<&Overrides>, out: &mut String) -> Result<(), CliError> {
    let sbg = find_one(dir, "sbg", "flight folder")?;
    let hesai = find_one(dir, "hesai", "flight folder")?;
    let ys = find_one(dir, "ys", "flight folder")?;
    let cal = dir.join("calibration");
    let lidar_file = find_one(&cal.join("LiDAR"), "profile", "calibration/LiDAR")?;
    let camera_file = find_one(&cal.join("Camera"), "camera", "calibration/Camera")?;
    sbg_section(sbg.as_deref(), out)?;
    hesai_section(hesai.as_deref(), out)?;
    ys_section(ys.as_deref(), out)?;
    p!(out, "[calibration]");
    match &lidar_file {
        Some(f) => lidar(f, overrides, LIDAR_GLOB, out)?,
        None => p!(out, "lidar: missing"),
    }
    match &camera_file {
        Some(f) => cameras(f, overrides, CAMERA_GLOB, out)?,
        None => p!(out, "camera: missing"),
    }
    let any = lidar_file.is_some() || camera_file.is_some();
    match overrides {
        Some(_) if !any => p!(out, "overrides: not applied (no calibration files)"),
        o => p!(out, "overrides: {}", applied(o.is_some())),
    }
    Ok(())
}

/// The only file with extension `ext` in `dir`; `None` when there is none or no such folder.
pub(crate) fn find_one(dir: &Path, ext: &str, place: &str) -> Result<Option<PathBuf>, CliError> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let entries = fs::read_dir(dir).map_err(|e| fail(format!("cannot list {place}: {e}")))?;
    let mut found = None;
    for entry in entries {
        let path = entry
            .map_err(|e| fail(format!("cannot list {place}: {e}")))?
            .path();
        let has_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(ext));
        if has_ext && path.is_file() && found.replace(path).is_some() {
            return Err(fail(format!("more than one *.{ext} file in {place}")));
        }
    }
    Ok(found)
}

pub(crate) fn open(path: &Path, kind: &str) -> Result<File, CliError> {
    File::open(path).map_err(|e| fail(format!("cannot open {kind} file: {e}")))
}

pub(crate) fn read_text(path: &Path, kind: &str) -> Result<String, CliError> {
    let mut s = String::new();
    open(path, kind)?
        .take(YAML_READ_CAP + 1)
        .read_to_string(&mut s)
        .map_err(|e| fail(format!("cannot read {kind} file: {e}")))?;
    // A silently cut file would parse as a shorter one (dropped GCPs or calibration lines).
    if s.len() as u64 > YAML_READ_CAP {
        return Err(fail(format!(
            "{kind} file is larger than {YAML_READ_CAP} bytes"
        )));
    }
    Ok(s)
}

/// Flight file names (`YS-<date>-<time>.*`) are not sensitive.
fn file_line(path: &Path, out: &mut String) {
    let name = path.file_name().map(|n| n.to_string_lossy());
    p!(out, "file: {}", name.as_deref().unwrap_or_default());
}

fn gps(t: GpsTime) -> String {
    let (week, sow) = t.week_sow();
    format!("week {week} sow {sow:.6}")
}

fn utc(t: &UtcDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}Z",
        t.year,
        t.month,
        t.day,
        t.hour,
        t.minute,
        t.second,
        t.nanosecond / 1000
    )
}

fn sbg_section(path: Option<&Path>, out: &mut String) -> Result<(), CliError> {
    p!(out, "[sbg]");
    let Some(path) = path else {
        p!(out, "file: missing");
        return Ok(());
    };
    file_line(path, out);
    sbg_body(open(path, "sbg")?, out)
}

fn sbg_body<R: Read>(r: R, out: &mut String) -> Result<(), CliError> {
    let s = SbgSummary::scan(r).map_err(|e| fail(format!("sbg: {e}")))?;
    let st = &s.stats;
    p!(out, "frames: {}", st.valid_frames);
    p!(out, "valid_bytes: {}", st.valid_bytes);
    p!(out, "skipped_bytes: {}", st.skipped_bytes);
    p!(out, "crc_failures: {}", st.crc_failures);
    p!(out, "etx_failures: {}", st.etx_failures);
    p!(out, "bad_length: {}", st.bad_length);
    p!(out, "truncated: {}", st.truncated);
    p!(out, "extended_frames: {}", st.extended);
    p!(out, "decode_errors: {}", s.decode_errors);
    for ((class, msg), n) in &s.frames_by_id {
        p!(out, "frames_class_{class}_msg_{msg}: {n}");
    }
    p!(out, "events: {}", s.events);
    match &s.clock {
        Ok(r) => {
            p!(out, "clock: ok");
            p!(out, "clock_tie_points: {}", r.tie_points);
            p!(out, "clock_used: {}", r.used);
            p!(out, "clock_outliers: {}", r.outliers);
            p!(out, "clock_max_abs_residual_ns: {}", r.max_abs_residual_ns);
            p!(out, "leap: {}", r.leap_seconds);
        }
        Err(e) => p!(out, "clock: error: {e}"),
    }
    match s.imu_span {
        Some((a, b)) => {
            p!(out, "imu_first_gpst: {}", gps(a));
            p!(out, "imu_last_gpst: {}", gps(b));
            p!(
                out,
                "imu_duration_s: {:.3}",
                (b.as_ns() - a.as_ns()) as f64 / 1e9
            );
        }
        None => p!(out, "imu_span: none"),
    }
    Ok(())
}

fn hesai_section(path: Option<&Path>, out: &mut String) -> Result<(), CliError> {
    p!(out, "[hesai]");
    let Some(path) = path else {
        p!(out, "file: missing");
        return Ok(());
    };
    file_line(path, out);
    let f = BufReader::with_capacity(1 << 20, open(path, "hesai")?);
    let s = HesaiSummary::scan(f).map_err(|e| fail(format!("hesai: {e}")))?;
    let st = &s.stats;
    p!(out, "packets: {}", st.packets);
    p!(out, "bad_packets: {}", st.bad_packets);
    p!(out, "truncated_bytes: {}", st.truncated_bytes);
    p!(out, "seq_gaps: {}", st.seq_gaps);
    p!(out, "seq_lost: {}", st.seq_lost);
    for (code, n) in &s.packets_by_mode {
        let name =
            ReturnMode::from_code(*code).map_or(format!("0x{code:02x}"), |m| format!("{m:?}"));
        p!(out, "packets_mode_{name}: {n}");
    }
    if let Some((lo, hi)) = s.rpm {
        p!(out, "rpm_min: {lo}");
        p!(out, "rpm_max: {hi}");
    }
    if let (Some(a), Some(b)) = (&s.utc_first, &s.utc_last) {
        p!(out, "utc_first: {}", utc(a));
        p!(out, "utc_last: {}", utc(b));
    }
    Ok(())
}

fn ys_section(path: Option<&Path>, out: &mut String) -> Result<(), CliError> {
    p!(out, "[ys]");
    let Some(path) = path else {
        p!(out, "file: missing");
        return Ok(());
    };
    file_line(path, out);
    let mut f = open(path, "ys")?;
    let mut head = Vec::new();
    (&mut f)
        .take(YS_HEADER_CAP)
        .read_to_end(&mut head)
        .map_err(|e| fail(format!("cannot read ys file: {e}")))?;
    let h = YsHeader::parse(&head).map_err(|e| fail(e.to_string()))?;
    p!(out, "version: {}", h.version);
    p!(out, "tags: {}", h.tags.len());
    p!(
        out,
        "lever_arm: {}",
        if h.gnss_lever_arm.is_some() {
            "present"
        } else {
            "absent"
        }
    );
    p!(out, "body_offset: {}", h.body_offset);
    f.seek(SeekFrom::Start(h.body_offset))
        .map_err(|e| fail(format!("cannot read ys file: {e}")))?;
    p!(out, "[ys body]");
    sbg_body(f, out)
}

fn lidar(
    path: &Path,
    overrides: Option<&Overrides>,
    label: &str,
    out: &mut String,
) -> Result<(), CliError> {
    let mut cal = LidarCalibration::from_yaml(&read_text(path, "profile")?)
        .map_err(|e| fail(e.to_string()))?;
    if let Some(o) = overrides {
        o.apply_lidar(&mut cal).map_err(|e| fail(e.to_string()))?;
    }
    let set = match cal.selected {
        LidarSet::Global => "global",
        LidarSet::PerBeam => "per-beam",
    };
    p!(out, "lidar: {label}");
    p!(out, "lidar_selected: {set}");
    p!(out, "lidar_beams: {}", cal.per_beam.len());
    Ok(())
}

fn cameras(
    path: &Path,
    overrides: Option<&Overrides>,
    label: &str,
    out: &mut String,
) -> Result<(), CliError> {
    let mut cams = CameraCalibration::from_yaml(&read_text(path, "camera")?)
        .map_err(|e| fail(e.to_string()))?;
    if let Some(o) = overrides {
        o.apply_cameras(&mut cams)
            .map_err(|e| fail(e.to_string()))?;
    }
    p!(out, "camera: {label}");
    p!(out, "cameras: {}", cams.len());
    for (i, c) in cams.iter().enumerate() {
        p!(out, "camera_{i}: {}x{} RadialTangential", c.width, c.height);
    }
    Ok(())
}
