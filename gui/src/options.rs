//! Processing options: what the forms hold, their checks, and the pipeline arguments they become.
//!
//! An option set is a map of the typed strings; a missing key is the default. The same map is what
//! the form edits, what the project file stores and what tells whether a result is out of date.
//!
//! Sensitive data: the base position and typed calibration values. Nothing here puts a value into
//! a message.

use rustation_geo::{GcpError, read_gcp};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

/// A part of the options; trajectory, calibration and colour can be overridden per flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Trajectory,
    Calibration,
    Processing,
    Color,
}

macro_rules! fields {
    ($($group:ident { $($field:ident => $key:literal,)* })*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum Field {
            $($($field,)*)*
        }

        impl Field {
            pub const ALL: &[Self] = &[$($(Self::$field,)*)*];

            /// Name in the project file.
            pub fn key(self) -> &'static str {
                match self {
                    $($(Self::$field => $key,)*)*
                }
            }

            pub fn group(self) -> Group {
                match self {
                    $($(Self::$field)|* => Group::$group,)*
                }
            }
        }
    };
}

fields! {
    Trajectory {
        Source => "trajectory",
        Lat => "base_latitude",
        Lon => "base_longitude",
        Height => "base_height",
        HeightType => "base_height_type",
        Geoid => "geoid",
        GeoidN => "geoid_n",
        Antenna => "antenna",
        AntennaH => "antenna_height",
        BaseObs => "base_obs",
        Snr => "snr_mask",
        SnrValue => "snr_mask_value",
        SbetFile => "sbet_file",
        // information only: never a pipeline argument, never makes a result outdated
        Datum => "base_datum",
        // the benchmark name of the base point; information only, like the datum
        BaseName => "base_name",
    }
    Calibration {
        CalibFolder => "calib_folder",
        Override => "override",
        OverrideFile => "override_file",
        LidarBoresightX => "lidar_boresight_x",
        LidarBoresightY => "lidar_boresight_y",
        LidarBoresightZ => "lidar_boresight_z",
        LidarLeverX => "lidar_lever_x",
        LidarLeverY => "lidar_lever_y",
        LidarLeverZ => "lidar_lever_z",
        CameraIndex => "camera_index",
        CameraBoresightX => "camera_boresight_x",
        CameraBoresightY => "camera_boresight_y",
        CameraBoresightZ => "camera_boresight_z",
        CameraLeverX => "camera_lever_x",
        CameraLeverY => "camera_lever_y",
        CameraLeverZ => "camera_lever_z",
        CameraF => "camera_f",
        CameraPx => "camera_px",
        CameraPy => "camera_py",
        CameraS => "camera_s",
        CameraA => "camera_a",
        CameraK1 => "camera_k1",
        CameraK2 => "camera_k2",
        CameraK3 => "camera_k3",
        CameraT1 => "camera_t1",
        CameraT2 => "camera_t2",
    }
    Processing {
        Gcp => "gcp_file",
        Adjust => "adjust",
        AdjustMethod => "adjust_method",
        ScanAngle => "scan_angle_deg",
        RemoveOutliers => "remove_outliers",
    }
    Color {
        ColorSource => "color_source",
        PhotoFolder => "photo_folder",
        CameraFolder => "camera_calib_folder",
        PhotoLatency => "photo_latency",
        OrthoFile => "ortho_file",
    }
}

/// Datums offered for the typed base position; the empty value is "not stated". Nothing is
/// transformed.
pub const DATUMS: [&str; 6] = [
    "WGS84 (G2139)",
    "ITRF2020",
    "ITRF2014",
    "ITRF2008",
    "SRGI2013",
    "DGN95",
];

/// Keys of the override file, in the order of [`INTRINSICS`].
const INTRINSIC_KEYS: [&str; 10] = ["f", "px", "py", "s", "a", "k1", "k2", "k3", "t1", "t2"];
pub const INTRINSICS: [Field; 10] = {
    use Field::*;
    [
        CameraF, CameraPx, CameraPy, CameraS, CameraA, CameraK1, CameraK2, CameraK3, CameraT1,
        CameraT2,
    ]
};

/// (values that must be typed together, largest magnitude): degrees for boresights, metres for
/// lever arms. LiDAR first, then camera.
pub const VECTORS: [([Field; 3], f64); 4] = {
    use Field::*;
    [
        ([LidarBoresightX, LidarBoresightY, LidarBoresightZ], 180.0),
        ([LidarLeverX, LidarLeverY, LidarLeverZ], 10.0),
        (
            [CameraBoresightX, CameraBoresightY, CameraBoresightZ],
            180.0,
        ),
        ([CameraLeverX, CameraLeverY, CameraLeverZ], 10.0),
    ]
};

/// Largest photo latency the pipeline takes, seconds.
const MAX_LATENCY_S: f64 = 5.0;
/// The pipeline's latency when none is given (`rustation_camera::DEFAULT_PHOTO_LATENCY_S`), as its
/// shortest decimal text, so that a typed value is compared as text and not as a float.
const DEFAULT_LATENCY: &str = "0.25";
/// Largest GCP file that is read, bytes.
const GCP_MAX_BYTES: u64 = 1 << 20;

/// The typed strings of an option set.
pub type Values = BTreeMap<Field, String>;

/// Why a field cannot be used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    Required,
    NotNumber,
    NotCoordinate,
    Range(f64, f64),
    /// Must be greater than this.
    Above(f64),
    /// Three values of a vector belong together.
    AllThree,
    /// Typed LiDAR values replace the whole mounting: boresight and lever arm belong together.
    AllSix,
    /// The GCP file cannot be read by the pipeline; holds line numbers only.
    Gcp(GcpError),
    Unreadable,
    /// "Typed values" chosen and every field is empty.
    NothingTyped,
    NotFullPath,
    NotFile,
    NotFolder,
    NotTiff,
    /// A camera calibration folder needs exactly one `.camera`.
    NotOneCamera,
    /// A photo folder without a `.jpg` directly inside.
    NoJpg,
    /// The typed photo folder is also another flight's.
    SharedPhotos,
    /// The flight has no photo folder with photos of its own and none is given.
    NoPhotos,
    /// The same for the camera calibration.
    NoCameraCalib,
    /// The SBET file cannot be used by the pipeline.
    SbetUnreadable,
    /// The SBET file covers less than half of the flight.
    SbetNoCoverage,
    /// No base file is chosen and the flight folder has none, or more than one.
    NoBaseObs,
    ManyBaseObs,
    /// The flight folder has none and several files of the other flights fit.
    ManySharedBaseObs,
    /// The typed latitude is on the other side of the equator than the RINEX header says; `true`
    /// when it should be south.
    LatSign(bool),
    /// The same for the longitude; `true` when it should be west.
    LonSign(bool),
}

/// The value as used: trimmed, without the quotes of Explorer's "Copy as path".
pub fn get(v: &Values, f: Field) -> &str {
    v.get(&f).map_or("", |s| s.trim().trim_matches('"'))
}

/// Whether the field has any effect with the other choices in `v`.
pub fn relevant(v: &Values, f: Field) -> bool {
    use Field::*;
    let own = get(v, Source) == "own";
    match f {
        Source | CalibFolder | Override | Gcp | Adjust | ScanAngle | RemoveOutliers
        | ColorSource => true,
        PhotoFolder | CameraFolder | PhotoLatency => get(v, ColorSource) == "photos",
        OrthoFile => get(v, ColorSource) == "ortho",
        // no effect: the pipeline takes one camera, number 0; the key stays so old projects open
        CameraIndex => false,
        Lat | Lon | Height | HeightType | Antenna | BaseObs | Snr | Datum | BaseName => own,
        SbetFile => get(v, Source) == "file",
        Geoid => own && get(v, HeightType) == "orthometric",
        GeoidN => relevant(v, Geoid) && get(v, Geoid) == "typed",
        AntennaH => own && get(v, Antenna) == "typed",
        SnrValue => own && get(v, Snr) == "value",
        OverrideFile => get(v, Override) == "file",
        AdjustMethod => get(v, Adjust) == "yes",
        _ => get(v, Override) == "typed",
    }
}

fn is_lidar(f: Field) -> bool {
    VECTORS[..2].iter().any(|(fields, _)| fields.contains(&f))
}

fn is_camera(f: Field) -> bool {
    (Field::CameraBoresightX..=Field::CameraT2).contains(&f)
}

/// Only what affects the result: empty and unused fields are dropped, and camera values unless
/// the photos are the colour source. Camera values that [`check`] refuses stay, so that the run is
/// refused like the form says instead of going on without them.
pub fn canonical(v: &Values) -> Values {
    let typed = |of: fn(Field) -> bool| Field::ALL.iter().any(|&f| of(f) && !get(v, f).is_empty());
    let photos = get(v, Field::ColorSource) == "photos";
    // without photos, camera values only leave the pipeline nothing to override
    let unused_camera = !photos && !check(v).iter().any(|&(f, _)| is_camera(f));
    let camera_only = unused_camera && typed(is_camera) && !typed(is_lidar);
    let default_latency = |f: Field| {
        f == Field::PhotoLatency
            && number(get(v, f)).is_ok_and(|n| n.to_string() == DEFAULT_LATENCY)
    };
    Field::ALL
        .iter()
        .filter(|&&f| relevant(v, f) && !get(v, f).is_empty())
        .filter(|&&f| !matches!(f, Field::Datum | Field::BaseName))
        // robust is the absent key, so that results from before the choice stay valid
        .filter(|&&f| f != Field::AdjustMethod || precise(v))
        .filter(|&&f| !(unused_camera && is_camera(f)) && !default_latency(f))
        .filter(|&&f| !(f == Field::Override && camera_only && get(v, f) == "typed"))
        .map(|&f| (f, get(v, f).to_owned()))
        .collect()
}

/// The fields that hold a path.
pub const PATHS: [Field; 8] = [
    Field::BaseObs,
    Field::SbetFile,
    Field::CalibFolder,
    Field::OverrideFile,
    Field::Gcp,
    Field::PhotoFolder,
    Field::CameraFolder,
    Field::OrthoFile,
];

/// The paths among the fields that have an effect.
pub fn paths(v: &Values) -> impl Iterator<Item = (Field, &str)> {
    PATHS
        .into_iter()
        .filter(|&f| relevant(v, f))
        .map(|f| (f, get(v, f)))
        .filter(|(_, s)| !s.is_empty())
}

/// The folders of the flight that stand in for the photo and camera calibration fields left
/// empty, when the photos are the colour source.
pub fn default_paths(v: &Values, flight: &Path) -> Vec<(Field, String)> {
    use Field::*;
    [
        (PhotoFolder, flight.join("EmbeddedCameraPhotos")),
        (CameraFolder, flight.join("calibration").join("Camera")),
    ]
    .into_iter()
    .filter(|&(f, _)| relevant(v, f) && get(v, f).is_empty())
    .map(|(f, p)| (f, p.to_string_lossy().into_owned()))
    .collect()
}

/// Files directly in `dir` with the extension, in any case (the pipeline's rule).
fn files_with(dir: &Path, extension: &str) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        let wanted = |p: &Path| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
                && p.is_file()
        };
        entries.flatten().filter(|e| wanted(&e.path())).count()
    })
}

/// What the file system says about one of [`paths`]. It can block on a network path.
pub fn check_path(f: Field, path: &str) -> Option<Problem> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Some(Problem::NotFullPath);
    }
    if matches!(
        f,
        Field::CalibFolder | Field::PhotoFolder | Field::CameraFolder
    ) {
        // a calibration may also be the file itself
        let extension = match f {
            Field::CalibFolder => Some("profile"),
            Field::CameraFolder => Some("camera"),
            _ => None,
        };
        let named = path
            .extension()
            .is_some_and(|e| extension.is_some_and(|x| e.eq_ignore_ascii_case(x)));
        if named && !path.is_dir() {
            return (!path.is_file()).then_some(Problem::NotFile);
        }
        if !path.is_dir() {
            return Some(Problem::NotFolder);
        }
        return match f {
            Field::CameraFolder if files_with(path, "camera") != 1 => Some(Problem::NotOneCamera),
            Field::PhotoFolder if files_with(path, "jpg") == 0 => Some(Problem::NoJpg),
            _ => None,
        };
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return Some(Problem::NotFile);
    };
    if !meta.is_file() {
        return Some(Problem::NotFile);
    }
    let tiff =
        |e: &std::ffi::OsStr| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff");
    if f == Field::OrthoFile && !path.extension().is_some_and(tiff) {
        return Some(Problem::NotTiff);
    }
    if f != Field::Gcp {
        return None;
    }
    gcp_count(path).err()
}

/// The number of points of a GCP file.
pub fn gcp_count(path: &Path) -> Result<usize, Problem> {
    let meta = std::fs::metadata(path).map_err(|_| Problem::NotFile)?;
    if !meta.is_file() {
        return Err(Problem::NotFile);
    }
    if meta.len() > GCP_MAX_BYTES {
        return Err(Problem::Unreadable);
    }
    let text = std::fs::read_to_string(path).map_err(|_| Problem::Unreadable)?;
    read_gcp(&text).map(|g| g.len()).map_err(Problem::Gcp)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
    Latitude,
    Longitude,
}

/// Decimal degrees (`-7.5`, `7.5 S`) or degrees, minutes, seconds (`7 30 15.2 S`,
/// `7°30'15.2"S`). Hemisphere letters: N/S/E/W, or the Indonesian U/S/T/B.
pub fn parse_coordinate(text: &str, axis: Axis) -> Result<f64, Problem> {
    let (limit, positive, negative): (f64, [char; 2], [char; 2]) = match axis {
        Axis::Latitude => (90.0, ['N', 'U'], ['S', 'S']),
        // B (Barat) is west, like W
        Axis::Longitude => (180.0, ['E', 'T'], ['W', 'B']),
    };
    let mut s = text.trim().to_ascii_uppercase();
    let mut sign = None;
    let letter = |c: Option<char>| c.filter(char::is_ascii_alphabetic);
    let found = letter(s.chars().next())
        .map(|c| (0, c))
        .or_else(|| letter(s.chars().last()).map(|c| (s.len() - 1, c)));
    if let Some((at, c)) = found {
        sign = Some(if positive.contains(&c) {
            1.0
        } else if negative.contains(&c) {
            -1.0
        } else {
            return Err(Problem::NotCoordinate);
        });
        s.remove(at);
    }
    let mut s = s.trim();
    if let Some(rest) = s.strip_prefix(['-', '+']) {
        if sign.is_some() {
            return Err(Problem::NotCoordinate);
        }
        sign = Some(if s.starts_with('-') { -1.0 } else { 1.0 });
        s = rest;
    }
    let parts: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || "°º'\"′″’”".contains(c))
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() || parts.len() > 3 {
        return Err(Problem::NotCoordinate);
    }
    let mut value = 0.0;
    for (i, part) in parts.iter().enumerate() {
        let n: f64 = part
            .parse()
            .ok()
            .filter(|_| part.chars().all(|c| c.is_ascii_digit() || c == '.'))
            .ok_or(Problem::NotCoordinate)?;
        // only the last part may have decimals; minutes and seconds stay below 60
        if (i + 1 < parts.len() && n.fract() > 0.0) || (i > 0 && n >= 60.0) {
            return Err(Problem::NotCoordinate);
        }
        value += n / 60f64.powi(i as i32);
    }
    if value > limit {
        return Err(Problem::Range(-limit, limit));
    }
    Ok(sign.unwrap_or(1.0) * value)
}

/// `latitude, longitude` or `latitude, longitude, height` pasted as one text. `None` unless it can
/// only be read that way: a decimal comma is never a separator, so latitude and longitude must
/// each carry a decimal point, a hemisphere letter or a degree sign.
pub fn split_pasted(text: &str) -> Option<(String, String, Option<String>)> {
    let text = text.trim().trim_matches('"');
    let parts: Vec<&str> = if text.contains([';', '\t']) {
        text.split([';', '\t']).map(str::trim).collect()
    } else {
        text.split(',').map(str::trim).collect()
    };
    let marked = |s: &str| s.contains(['.', '°']) || s.chars().any(char::is_alphabetic);
    let coordinate = |s: &str, axis| marked(s) && parse_coordinate(s, axis).is_ok();
    let (lat, lon, height) = match parts[..] {
        [lat, lon] => (lat, lon, None),
        [lat, lon, height] => (lat, lon, Some(height)),
        _ => return None,
    };
    (coordinate(lat, Axis::Latitude)
        && coordinate(lon, Axis::Longitude)
        && height.is_none_or(|h| number(h).is_ok()))
    .then(|| (lat.to_owned(), lon.to_owned(), height.map(str::to_owned)))
}

/// Writes a pasted position ([`split_pasted`]) over the typed one, so that two stations are never
/// mixed: a height that the paste does not give is emptied. `None`: not a position, nothing is
/// changed. `Some(true)`: a filled height was emptied.
pub fn paste_position(v: &mut Values, pasted: &str) -> Option<bool> {
    let (lat, lon, height) = split_pasted(pasted)?;
    let cleared = height.is_none() && !get(v, Field::Height).is_empty();
    v.insert(Field::Lat, lat);
    v.insert(Field::Lon, lon);
    v.insert(Field::Height, height.unwrap_or_default());
    Some(cleared)
}

fn number(s: &str) -> Result<f64, Problem> {
    s.parse()
        .ok()
        .filter(|n: &f64| n.is_finite())
        .ok_or(Problem::NotNumber)
}

/// Every field that stops the options from being used, in [`Field::ALL`] order. It does not touch
/// the file system: see [`check_path`] for that.
pub fn check(v: &Values) -> Vec<(Field, Problem)> {
    use Field::*;
    // `open`: the pipeline refuses the limits themselves
    let range = |s: &str, lo: f64, hi: f64, open: bool| {
        let n = number(s)?;
        if n < lo || n > hi || (open && (n <= lo || n >= hi)) {
            Err(Problem::Range(lo, hi))
        } else {
            Ok(())
        }
    };
    let above = |n: f64, limit: f64| {
        if n > limit {
            Ok(())
        } else {
            Err(Problem::Above(limit))
        }
    };
    let lidar_typed = Field::ALL
        .iter()
        .any(|&f| is_lidar(f) && !get(v, f).is_empty());
    let mut problems = Vec::new();
    for &f in Field::ALL.iter().filter(|&&f| relevant(v, f)) {
        let s = get(v, f);
        let vector = VECTORS.iter().find(|(fields, _)| fields.contains(&f));
        let result = if s.is_empty() {
            match f {
                Lat | Lon | Height | GeoidN | AntennaH | SnrValue | OverrideFile | OrthoFile
                | SbetFile => Err(Problem::Required),
                _ if is_lidar(f) && lidar_typed => Err(Problem::AllSix),
                _ => match vector {
                    Some((fields, _)) if fields.iter().any(|&o| !get(v, o).is_empty()) => {
                        Err(Problem::AllThree)
                    }
                    _ => Ok(()),
                },
            }
        } else {
            match f {
                Lat => parse_coordinate(s, Axis::Latitude).map(|_| ()),
                Lon => parse_coordinate(s, Axis::Longitude).map(|_| ()),
                Height => range(s, -1000.0, 10_000.0, false),
                GeoidN => range(s, -150.0, 150.0, true),
                AntennaH => range(s, -100.0, 100.0, true),
                SnrValue => range(s, 0.0, 100.0, true),
                ScanAngle => range(s, 0.0, 180.0, false).and_then(|()| match number(s)? {
                    n if n > 0.0 => Ok(()),
                    _ => Err(Problem::Range(0.0, 180.0)),
                }),
                PhotoLatency => range(s, -MAX_LATENCY_S, MAX_LATENCY_S, false),
                BaseObs | OverrideFile | Gcp | CalibFolder | PhotoFolder | CameraFolder
                | OrthoFile | SbetFile => {
                    if Path::new(s).is_absolute() {
                        Ok(())
                    } else {
                        Err(Problem::NotFullPath)
                    }
                }
                // `CameraModel::new` wants both focal lengths positive; `from_calibration`
                // makes fy = f * (1 + a) for |a| < 0.5 and f * a otherwise
                CameraF => number(s).and_then(|n| above(n, 0.0)),
                CameraA => number(s).and_then(|n| above(n, -0.5)),
                Source | HeightType | Geoid | Antenna | Snr | Override | Adjust | AdjustMethod
                | RemoveOutliers | ColorSource | Datum | BaseName => Ok(()),
                _ => match vector {
                    Some((_, max)) => range(s, -max, *max, false),
                    None => number(s).map(|_| ()),
                },
            }
        };
        if let Err(p) = result {
            problems.push((f, p));
        }
    }
    if get(v, Override) == "typed"
        && !Field::ALL
            .iter()
            .any(|&f| (is_lidar(f) || is_camera(f)) && !get(v, f).is_empty())
    {
        problems.push((Override, Problem::NothingTyped));
    }
    problems
}

/// The override file of the typed calibration values (`rustation_parse::calib::Overrides`:
/// degrees and metres, only the typed keys). `None` unless typed values are chosen.
pub fn override_yaml(v: &Values) -> Option<String> {
    use Field::*;
    if get(v, Override) != "typed" {
        return None;
    }
    let value = |f| number(get(v, f)).ok();
    let mounting = |first: usize, indent: &str| {
        let mut out = String::new();
        for ((fields, _), key) in VECTORS[first..first + 2]
            .iter()
            .zip(["boresights", "lever-arms"])
        {
            if let [Some(x), Some(y), Some(z)] = fields.map(value) {
                out.push_str(&format!("{indent}{key}: [{x}, {y}, {z}]\n"));
            }
        }
        out
    };
    let mut out = String::new();
    let lidar = mounting(0, "      ");
    if !lidar.is_empty() {
        // typed values are one mounting for all beams, so that set must be the one in use
        out.push_str(&format!(
            "lidar:\n  calibration:\n    selected: mounting-parameters\n    mounting-parameters:\n{lidar}"
        ));
    }
    let intrinsics: String = INTRINSICS
        .iter()
        .zip(INTRINSIC_KEYS)
        .filter_map(|(&f, key)| value(f).map(|n| format!("        {key}: {n}\n")))
        .collect();
    let camera = mounting(2, "        ");
    if !intrinsics.is_empty() || !camera.is_empty() {
        // the pipeline takes one camera, number 0
        out.push_str("camera:\n  cameras:\n    0:\n");
        if !intrinsics.is_empty() {
            out.push_str(&format!("      intrinsic-parameters:\n{intrinsics}"));
        }
        if !camera.is_empty() {
            out.push_str(&format!("      mounting-parameters:\n{camera}"));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Arguments of `rustation sbet` after the flight and `-o`; `None` for the `.sbg` trajectory.
/// Expects values that passed [`check`].
pub fn sbet_args(v: &Values) -> Option<Vec<OsString>> {
    use Field::*;
    if get(v, Source) != "own" {
        return None;
    }
    let coordinate = |f, axis| parse_coordinate(get(v, f), axis).unwrap_or(f64::NAN);
    let llh = format!(
        "{},{},{}",
        coordinate(Lat, Axis::Latitude),
        coordinate(Lon, Axis::Longitude),
        get(v, Height)
    );
    let mut args: Vec<OsString> = vec!["--base-llh".into(), llh.into()];
    let mut add = |name: &str, value: &str| args.extend([name.into(), value.into()]);
    // information for the report, cut to what `sbet` accepts
    let name: String = get(v, BaseName)
        .chars()
        .filter(|c| !c.is_control())
        .skip_while(|c| *c == '-')
        .take(64)
        .collect();
    if !name.is_empty() {
        add("--base-name", &name);
    }
    if get(v, HeightType) == "orthometric" {
        add("--base-height", "orthometric");
        let typed = relevant(v, GeoidN);
        add("--geoid-n", if typed { get(v, GeoidN) } else { "sbg" });
    }
    if relevant(v, AntennaH) {
        add("--base-ant-h", get(v, AntennaH));
    }
    if !get(v, BaseObs).is_empty() {
        add("--base-obs", get(v, BaseObs));
    }
    match get(v, Snr) {
        "off" => add("--snr-mask", "off"),
        "value" => add("--snr-mask", get(v, SnrValue)),
        _ => {}
    }
    Some(args)
}

/// Stores whether the strip adjustment is used.
pub fn set_adjust(v: &mut Values, on: bool) {
    if on {
        v.insert(Field::Adjust, "yes".into());
    } else {
        v.remove(&Field::Adjust);
    }
}

/// Whether the strip adjustment method is precise; anything else is robust.
pub fn precise(v: &Values) -> bool {
    get(v, Field::AdjustMethod) == "precise"
}

pub fn set_precise(v: &mut Values, on: bool) {
    if on {
        v.insert(Field::AdjustMethod, "precise".into());
    } else {
        v.remove(&Field::AdjustMethod);
    }
}

/// Outlier removal is on unless the project says "no".
pub fn removes_outliers(v: &Values) -> bool {
    get(v, Field::RemoveOutliers) != "no"
}

pub fn set_remove_outliers(v: &mut Values, on: bool) {
    if on {
        v.remove(&Field::RemoveOutliers);
    } else {
        v.insert(Field::RemoveOutliers, "no".into());
    }
}

/// Arguments of `rustation process` after the flight and `-o`, without the trajectory and the
/// typed override file (the job owns those paths).
pub fn process_args(v: &Values) -> Vec<OsString> {
    use Field::*;
    let mut args = Vec::new();
    if get(v, ColorSource) == "photos" {
        args.push("--color".into());
    }
    for (f, name) in [
        (CalibFolder, "--calib"),
        (OverrideFile, "--overrides"),
        (Gcp, "--gcp"),
        (ScanAngle, "--scan-angle"),
        (PhotoFolder, "--photos"),
        (CameraFolder, "--camera-calib"),
        (PhotoLatency, "--photo-latency"),
        (OrthoFile, "--ortho"),
        // without an own trajectory's `sbet` step, which the job adds itself
        (SbetFile, "--trajectory"),
    ] {
        if relevant(v, f) && !get(v, f).is_empty() {
            args.extend([name.into(), get(v, f).into()]);
        }
    }
    // `Project::effective` writes out the outlier default, so "yes" is all that counts here
    for (f, name) in [(Adjust, "--adjust"), (RemoveOutliers, "--remove-outliers")] {
        if get(v, f) == "yes" {
            args.push(name.into());
        }
    }
    if get(v, Adjust) == "yes" && precise(v) {
        args.extend(["--method".into(), "precise".into()]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use Field::*;
    use rustation_parse::calib::{CameraCalibration, LidarCalibration, LidarSet, Overrides};

    fn values(list: &[(Field, &str)]) -> Values {
        list.iter().map(|&(f, s)| (f, s.to_owned())).collect()
    }

    #[test]
    fn the_adjustment_choice_is_stored_both_ways() {
        let mut v = values(&[(Gcp, "g")]);
        set_adjust(&mut v, true);
        assert_eq!(get(&v, Adjust), "yes");
        set_adjust(&mut v, false);
        assert_eq!(v, values(&[(Gcp, "g")]));
    }

    #[test]
    fn outlier_removal_is_on_unless_refused() {
        let mut v = Values::new();
        assert!(removes_outliers(&v));
        set_remove_outliers(&mut v, false);
        assert!(!removes_outliers(&v) && get(&v, RemoveOutliers) == "no");
        assert!(process_args(&v).is_empty());
        assert_eq!(canonical(&v), v);
        assert!(check(&v).is_empty());
        set_remove_outliers(&mut v, true);
        assert!(v.is_empty());
        let on = values(&[(RemoveOutliers, "yes")]);
        assert_eq!(process_args(&on), ["--remove-outliers"]);
    }

    #[test]
    fn a_calibration_is_a_folder_or_the_file_itself() {
        let dir = std::env::temp_dir().join(format!("rustation-calib-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (field, name) in [(CalibFolder, "a.Profile"), (CameraFolder, "a.CAMERA")] {
            let file = dir.join(name);
            let text = file.to_str().unwrap();
            assert_eq!(check_path(field, text), Some(Problem::NotFile));
            std::fs::write(&file, "").unwrap();
            assert_eq!(check_path(field, text), None);
            assert_eq!(check_path(field, dir.to_str().unwrap()), None);
        }
        // a file of the other kind is not taken
        let other = dir.join("a.CAMERA");
        assert_eq!(
            check_path(CalibFolder, other.to_str().unwrap()),
            Some(Problem::NotFolder)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn coordinates() {
        use Axis::*;
        let dms = 7.0 + 30.0 / 60.0 + 36.0 / 3600.0;
        for (text, axis, want) in [
            ("-7.5", Latitude, -7.5),
            ("7.5", Latitude, 7.5),
            ("7.5 S", Latitude, -7.5),
            ("7.5 U", Latitude, 7.5),
            ("s7.5", Latitude, -7.5),
            ("100.25 T", Longitude, 100.25),
            ("100.25 E", Longitude, 100.25),
            ("100.25 B", Longitude, -100.25),
            ("W 100.25", Longitude, -100.25),
            ("7 30 36 S", Latitude, -dms),
            ("7°30'36\"S", Latitude, -dms),
            ("-7° 30′ 36″", Latitude, -dms),
            ("-0 30", Latitude, -0.5),
            ("N 7 30.6", Latitude, 7.51),
        ] {
            let got = parse_coordinate(text, axis).unwrap_or_else(|e| panic!("{text}: {e:?}"));
            assert!((got - want).abs() < 1e-12, "{text}: {got}");
        }
        for (text, axis) in [
            ("", Latitude),
            ("abc", Latitude),
            ("7,5", Latitude),
            ("7.5 E", Latitude),
            ("7.5 B", Latitude),
            ("7.5 N", Longitude),
            ("-7.5 S", Latitude),
            ("--7.5", Latitude),
            ("7 60 0", Latitude),
            ("7.5 30", Latitude),
            ("1 2 3 4", Latitude),
            ("inf", Latitude),
            ("1e1", Latitude),
        ] {
            assert_eq!(
                parse_coordinate(text, axis),
                Err(Problem::NotCoordinate),
                "{text}"
            );
        }
        assert_eq!(
            parse_coordinate("90.1", Latitude),
            Err(Problem::Range(-90.0, 90.0))
        );
        assert_eq!(
            parse_coordinate("181 T", Longitude),
            Err(Problem::Range(-180.0, 180.0))
        );
    }

    #[test]
    fn checks_name_the_field() {
        assert_eq!(check(&Values::new()), []);
        // unused fields are neither checked nor kept
        let unused = values(&[(Lat, "junk"), (SnrValue, "junk"), (LidarLeverX, "junk")]);
        assert_eq!(check(&unused), []);
        assert_eq!(canonical(&unused), Values::new());
        let empty = values(&[(Source, "own")]);
        assert_eq!(
            check(&empty),
            [
                (Lat, Problem::Required),
                (Lon, Problem::Required),
                (Height, Problem::Required)
            ]
        );
        let bad = values(&[
            (Source, "own"),
            (Lat, "1"),
            (Lon, "2"),
            (Height, "x"),
            (HeightType, "orthometric"),
            (Geoid, "typed"),
            (GeoidN, "150"),
            (Antenna, "typed"),
            (AntennaH, "-100"),
            (BaseObs, "relative"),
            (Snr, "value"),
            (SnrValue, "0"),
            (ScanAngle, "0"),
        ]);
        assert_eq!(
            check(&bad),
            [
                (Height, Problem::NotNumber),
                (GeoidN, Problem::Range(-150.0, 150.0)),
                (AntennaH, Problem::Range(-100.0, 100.0)),
                (BaseObs, Problem::NotFullPath),
                (SnrValue, Problem::Range(0.0, 100.0)),
                (ScanAngle, Problem::Range(0.0, 180.0)),
            ]
        );
        // an old project's camera number has no effect and is not checked
        let typed = values(&[(Override, "typed"), (CameraIndex, "junk")]);
        assert_eq!(check(&typed), [(Override, Problem::NothingTyped)]);
        assert_eq!(canonical(&typed), values(&[(Override, "typed")]));
        assert_eq!(check(&canonical(&typed)), check(&typed));
        // one LiDAR vector alone would silently change the other one
        let part = values(&[
            (Override, "typed"),
            (LidarBoresightX, "1"),
            (LidarBoresightY, "1"),
            (LidarBoresightZ, "1"),
        ]);
        assert_eq!(
            check(&part),
            [LidarLeverX, LidarLeverY, LidarLeverZ].map(|f| (f, Problem::AllSix))
        );
        let part = values(&[(Override, "typed"), (CameraLeverY, "1")]);
        assert_eq!(
            check(&part),
            [
                (CameraLeverX, Problem::AllThree),
                (CameraLeverZ, Problem::AllThree)
            ]
        );
        // the file system is only asked by `check_path`
        let gone = std::env::temp_dir().join("rustation-none");
        let gone = gone.to_str().unwrap();
        assert_eq!(check(&values(&[(CalibFolder, gone), (Gcp, gone)])), []);
        assert_eq!(check_path(CalibFolder, gone), Some(Problem::NotFolder));
        assert_eq!(check_path(Gcp, gone), Some(Problem::NotFile));
        assert_eq!(check_path(BaseObs, "rel"), Some(Problem::NotFullPath));
    }

    #[test]
    fn gcp_file_is_checked_before_the_run() {
        let path = std::env::temp_dir().join(format!("rustation-gcp-{}", std::process::id()));
        let text = path.to_str().unwrap();
        for (content, want) in [
            ("ID X Y Z\nA 1 2 3\n", None),
            ("A 1 2 3\n", Some(GcpError::BadHeader)),
            ("ID X Y Z\n", Some(GcpError::Empty)),
            ("ID X Y Z\nA 1 2\n", Some(GcpError::BadColumns { line: 2 })),
            ("ID X Y Z\nA 1 x 3\n", Some(GcpError::BadNumber { line: 2 })),
        ] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(check_path(Gcp, text), want.map(Problem::Gcp), "{content}");
            let count = gcp_count(Path::new(text)).ok();
            assert_eq!(count.is_some(), want.is_none());
        }
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert_eq!(check_path(Gcp, text), Some(Problem::Unreadable));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn camera_values_count_only_with_photos() {
        let lidar = [(Override, "typed"), (LidarLeverX, "1")];
        let mut v = values(&lidar);
        v.insert(CameraK1, "1".into());
        assert_eq!(canonical(&v), values(&lidar));
        let camera = values(&[(Override, "typed"), (CameraK1, "1")]);
        assert_eq!(canonical(&camera), Values::new());
        assert_eq!(override_yaml(&canonical(&camera)), None);
        // nothing typed at all is still a mistake
        let none = values(&[(Override, "typed")]);
        assert_eq!(canonical(&none), none);
        let mut ortho = camera.clone();
        ortho.insert(ColorSource, "ortho".into());
        assert_eq!(override_yaml(&canonical(&ortho)), None);
        let mut photos = camera;
        photos.insert(ColorSource, "photos".into());
        assert_eq!(canonical(&photos), photos);
        // what a run with the canonical values writes reaches the camera and only it
        let yaml = override_yaml(&canonical(&photos)).unwrap();
        let mut cameras = [zero_camera()];
        Overrides::from_yaml(&yaml)
            .unwrap()
            .apply_cameras(&mut cameras)
            .unwrap();
        assert_eq!(cameras[0].intrinsics.k1, 1.0);
        assert!(!yaml.contains("time-offset"));
    }

    #[test]
    fn refused_camera_values_stay_without_photos() {
        for list in [
            &[(Override, "typed"), (CameraLeverY, "1")][..],
            &[(Override, "typed"), (CameraK1, "x")],
            &[(Override, "typed"), (CameraF, "0")],
        ] {
            let v = values(list);
            assert!(!check(&v).is_empty());
            assert_eq!(check(&canonical(&v)), check(&v), "{list:?}");
        }
    }

    #[test]
    fn impossible_intrinsics_are_refused() {
        for (field, text, ok) in [
            (CameraF, "0", false),
            (CameraF, "-1", false),
            (CameraF, "0.1", true),
            (CameraA, "-0.5", false),
            (CameraA, "-0.49", true),
            (CameraA, "0", true),
            (CameraA, "1", true),
        ] {
            let v = values(&[(Override, "typed"), (field, text)]);
            assert_eq!(check(&v).is_empty(), ok, "{field:?} {text}");
        }
    }

    #[test]
    fn default_latency_counts_as_empty() {
        let empty = values(&[(ColorSource, "photos")]);
        for text in ["0.25", "0.250", ".25"] {
            let v = values(&[(ColorSource, "photos"), (PhotoLatency, text)]);
            assert_eq!(canonical(&v), empty, "{text}");
        }
        let other = values(&[(ColorSource, "photos"), (PhotoLatency, "0.2")]);
        assert_eq!(canonical(&other), other);
    }

    #[test]
    fn colour_options() {
        // fields of another source are neither checked nor kept
        let mut v = values(&[
            (PhotoLatency, "9"),
            (PhotoFolder, "rel"),
            (OrthoFile, "rel"),
        ]);
        assert_eq!(check(&v), []);
        assert_eq!(canonical(&v), Values::new());
        assert!(process_args(&v).is_empty());
        v.insert(ColorSource, "photos".into());
        assert_eq!(
            check(&v),
            [
                (PhotoFolder, Problem::NotFullPath),
                (PhotoLatency, Problem::Range(-5.0, 5.0))
            ]
        );
        assert!(!canonical(&v).contains_key(&OrthoFile));
        for (latency, ok) in [("-5", true), ("5", true), ("-5.01", false), ("inf", false)] {
            let v = values(&[(ColorSource, "photos"), (PhotoLatency, latency)]);
            assert_eq!(check(&v).is_empty(), ok, "{latency}");
        }
        v.insert(ColorSource, "ortho".into());
        assert_eq!(check(&v), [(OrthoFile, Problem::NotFullPath)]);
        assert_eq!(
            canonical(&v),
            values(&[(ColorSource, "ortho"), (OrthoFile, "rel")])
        );
        let v = values(&[(ColorSource, "ortho")]);
        assert_eq!(check(&v), [(OrthoFile, Problem::Required)]);
    }

    #[test]
    fn colour_arguments() {
        let photos = values(&[(ColorSource, "photos")]);
        assert_eq!(process_args(&photos), ["--color"]);
        let all = values(&[
            (ColorSource, "photos"),
            (PhotoFolder, "\"C:/Foto Udara é\""),
            (CameraFolder, "C:/kalib 測"),
            (PhotoLatency, "-0.1"),
            (OrthoFile, "C:/o.tif"),
        ]);
        assert_eq!(
            process_args(&all),
            [
                "--color",
                "--photos",
                "C:/Foto Udara é",
                "--camera-calib",
                "C:/kalib 測",
                "--photo-latency",
                "-0.1"
            ]
        );
        let mut ortho = all;
        ortho.insert(ColorSource, "ortho".into());
        ortho.insert(OrthoFile, "C:/Peta Ünïcode/o 1.tif".into());
        assert_eq!(process_args(&ortho), ["--ortho", "C:/Peta Ünïcode/o 1.tif"]);
    }

    #[test]
    fn colour_paths_are_checked() {
        let root = crate::project::tests::temp("colour-paths");
        let flight = root.join("terbang é");
        let photos = values(&[(ColorSource, "photos")]);
        let defaults = default_paths(&photos, &flight);
        assert_eq!(
            defaults.iter().map(|d| d.0).collect::<Vec<_>>(),
            [PhotoFolder, CameraFolder]
        );
        assert!(default_paths(&Values::new(), &flight).is_empty());
        let typed = values(&[(ColorSource, "photos"), (PhotoFolder, "x")]);
        assert_eq!(default_paths(&typed, &flight).len(), 1);

        let dir = root.to_str().unwrap();
        // only a `.jpg` file directly inside counts
        std::fs::create_dir_all(root.join("sub.jpg")).unwrap();
        std::fs::write(root.join("sub.jpg").join("a.jpg"), "").unwrap();
        std::fs::write(root.join("a.jpeg"), "").unwrap();
        assert_eq!(check_path(PhotoFolder, dir), Some(Problem::NoJpg));
        std::fs::write(root.join("a.JPG"), "").unwrap();
        assert_eq!(check_path(PhotoFolder, dir), None);
        assert_eq!(check_path(CameraFolder, dir), Some(Problem::NotOneCamera));
        std::fs::write(root.join("a.CAMERA"), "").unwrap();
        assert_eq!(check_path(CameraFolder, dir), None);
        std::fs::write(root.join("b.camera"), "").unwrap();
        assert_eq!(check_path(CameraFolder, dir), Some(Problem::NotOneCamera));
        let file = root.join("a.CAMERA");
        assert_eq!(
            check_path(OrthoFile, file.to_str().unwrap()),
            Some(Problem::NotTiff)
        );
        for name in ["o.tif", "o.TIFF"] {
            std::fs::write(root.join(name), "").unwrap();
            assert_eq!(
                check_path(OrthoFile, root.join(name).to_str().unwrap()),
                None
            );
        }
        assert_eq!(check_path(OrthoFile, dir), Some(Problem::NotFile));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn arguments() {
        assert_eq!(sbet_args(&Values::new()), None);
        assert!(process_args(&Values::new()).is_empty());
        let mut v = values(&[
            (Source, "own"),
            (Lat, "1 30 S"),
            (Lon, "2.5 B"),
            (Height, "100"),
        ]);
        assert_eq!(sbet_args(&v).unwrap(), ["--base-llh", "-1.5,-2.5,100"]);
        v.extend(values(&[
            (HeightType, "orthometric"),
            (Antenna, "typed"),
            (AntennaH, "1.5"),
            (BaseObs, "base.26o"),
            (Snr, "off"),
        ]));
        assert_eq!(
            sbet_args(&v).unwrap()[2..],
            [
                "--base-height",
                "orthometric",
                "--geoid-n",
                "sbg",
                "--base-ant-h",
                "1.5",
                "--base-obs",
                "base.26o",
                "--snr-mask",
                "off"
            ]
        );
        v.extend(values(&[
            (Geoid, "typed"),
            (GeoidN, "-5"),
            (Snr, "value"),
            (SnrValue, "40"),
        ]));
        let args = sbet_args(&v).unwrap();
        assert!(args.windows(2).any(|w| w == ["--geoid-n", "-5"]));
        assert!(args.windows(2).any(|w| w == ["--snr-mask", "40"]));
        let p = values(&[
            (CalibFolder, "c"),
            (Override, "file"),
            (OverrideFile, "o.yaml"),
            (Gcp, "g.txt"),
            (ScanAngle, "45"),
            (Adjust, "yes"),
        ]);
        assert_eq!(
            process_args(&p),
            [
                "--calib",
                "c",
                "--overrides",
                "o.yaml",
                "--gcp",
                "g.txt",
                "--scan-angle",
                "45",
                "--adjust"
            ]
        );
    }

    #[test]
    fn the_adjustment_method_counts_only_when_precise_and_on() {
        let off = values(&[(AdjustMethod, "precise")]);
        assert_eq!(canonical(&off), Values::new());
        assert!(process_args(&off).is_empty());
        for word in ["robust", "other", ""] {
            let v = values(&[(Adjust, "yes"), (AdjustMethod, word)]);
            assert_eq!(canonical(&v), values(&[(Adjust, "yes")]), "{word}");
            assert_eq!(process_args(&v), ["--adjust"], "{word}");
            assert!(check(&v).is_empty());
        }
        let mut v = values(&[(Adjust, "yes")]);
        set_precise(&mut v, true);
        assert_eq!(canonical(&v), v);
        assert_eq!(process_args(&v), ["--adjust", "--method", "precise"]);
        set_precise(&mut v, false);
        assert_eq!(v, values(&[(Adjust, "yes")]));
    }

    /// A calibration with every value zero and the per-beam set selected.
    fn zero_lidar() -> LidarCalibration {
        let zero = "boresights: [0, 0, 0]\n      lever-arms: [0, 0, 0]\n";
        let beams: String = (0..32).map(|k| format!("    {k}:\n      {zero}")).collect();
        LidarCalibration::from_yaml(&format!(
            "calibration:\n  selected: mounting-parameters-per-beam\n  mounting-parameters:\n      {zero}  mounting-parameters-per-beam:\n{beams}"
        ))
        .unwrap()
    }

    fn zero_camera() -> CameraCalibration {
        let intrinsics: String = INTRINSIC_KEYS
            .iter()
            .map(|k| format!("      {k}: 0\n"))
            .collect();
        CameraCalibration::from_yaml(&format!(
            "cameras:\n  - image-size:\n      width: 10\n      height: 10\n    intrinsic-parameters:\n      camera-model-type: RadialTangential\n{intrinsics}    mounting-parameters:\n      boresights: [0, 0, 0]\n      lever-arms: [0, 0, 0]\n    time-offset: 0\n"
        ))
        .unwrap()
        .remove(0)
    }

    #[test]
    fn typed_calibration_is_read_back_by_the_pipeline_reader() {
        let mut v = values(&[(Override, "typed")]);
        for (i, (fields, _)) in VECTORS.iter().enumerate() {
            for (k, &f) in fields.iter().enumerate() {
                v.insert(f, format!("{}.{}", i + 1, k + 1));
            }
        }
        for (k, &f) in INTRINSICS.iter().enumerate() {
            v.insert(f, format!("{}", 100 + k));
        }
        assert_eq!(check(&v), []);
        let o = Overrides::from_yaml(&override_yaml(&v).unwrap()).unwrap();

        let mut lidar = zero_lidar();
        o.apply_lidar(&mut lidar).unwrap();
        assert_eq!(lidar.selected, LidarSet::Global);
        assert_eq!(
            lidar.global.boresight_rad,
            [1.1f64, 1.2, 1.3].map(f64::to_radians)
        );
        assert_eq!(lidar.global.lever_arm_m, [2.1, 2.2, 2.3]);

        let mut cameras = [zero_camera()];
        o.apply_cameras(&mut cameras).unwrap();
        let c = &cameras[0];
        assert_eq!(
            c.mounting.boresight_rad,
            [3.1f64, 3.2, 3.3].map(f64::to_radians)
        );
        assert_eq!(c.mounting.lever_arm_m, [4.1, 4.2, 4.3]);
        let i = &c.intrinsics;
        assert_eq!(
            [i.f, i.px, i.py, i.s, i.a, i.k1, i.k2, i.k3, i.t1, i.t2],
            std::array::from_fn(|k| 100.0 + k as f64)
        );
    }

    #[test]
    fn empty_typed_fields_are_not_written() {
        assert_eq!(override_yaml(&Values::new()), None);
        let v = values(&[(Override, "typed"), (CameraIndex, "1"), (CameraK1, "-0.5")]);
        let yaml = override_yaml(&v).unwrap();
        assert_eq!(
            yaml,
            "camera:\n  cameras:\n    0:\n      intrinsic-parameters:\n        k1: -0.5\n"
        );
        assert!(Overrides::from_yaml(&yaml).is_ok());
        let v = values(&[
            (Override, "typed"),
            (LidarLeverX, "1"),
            (LidarLeverY, "0"),
            (LidarLeverZ, "0"),
        ]);
        let yaml = override_yaml(&v).unwrap();
        assert!(!yaml.contains("boresights") && !yaml.contains("camera"));
        assert!(Overrides::from_yaml(&yaml).is_ok());
    }

    #[test]
    fn pasted_positions() {
        for (text, height) in [
            ("-7.5, 110.25", None),
            ("-7.5,110.25,12", Some("12")),
            ("7 30 15.2 S; 110 15 0.5 E; 12.5", Some("12.5")),
            ("-7.5\t110.25\t-3", Some("-3")),
            ("\"7.5 S, 110.25 T\"", None),
        ] {
            let got = split_pasted(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(got.2.as_deref(), height, "{text}");
        }
        // decimal commas, single values and things that are no position
        for text in [
            "-7,5",
            "110,123456",
            "7, 5",
            "-7,5; 110,25",
            "-7,5,110,25",
            "-7.5",
            "-7.5, 110",
            "-7.5, 110.25, x",
            "-97.5, 110.25",
            "-7.5, 110.25, 1, 2",
        ] {
            assert_eq!(split_pasted(text), None, "{text}");
        }
    }

    #[test]
    fn a_pasted_position_replaces_the_whole_station() {
        let old = values(&[(Lat, "1.5"), (Lon, "2.5"), (Height, "3")]);
        let mut v = old.clone();
        assert_eq!(paste_position(&mut v, "-4.5, 5.5, 6"), Some(false));
        assert_eq!(v, values(&[(Lat, "-4.5"), (Lon, "5.5"), (Height, "6")]));
        assert_eq!(paste_position(&mut v, "-7.5, 8.5"), Some(true));
        assert_eq!(v, values(&[(Lat, "-7.5"), (Lon, "8.5"), (Height, "")]));
        assert_eq!(paste_position(&mut v, "-7.5, 8.5"), Some(false));
        let mut v = old.clone();
        assert_eq!(paste_position(&mut v, "-7,5"), None);
        assert_eq!(v, old);
    }

    #[test]
    fn an_sbet_file_replaces_the_sbet_step() {
        let v = values(&[(Source, "file")]);
        assert_eq!(check(&v), [(SbetFile, Problem::Required)]);
        let relative = values(&[(Source, "file"), (SbetFile, "a.sbet")]);
        assert_eq!(check(&relative), [(SbetFile, Problem::NotFullPath)]);
        // base fields have no effect with a file
        let full = values(&[(Source, "file"), (SbetFile, "a.sbet"), (Lat, "junk")]);
        assert_eq!(sbet_args(&full), None);
        assert_eq!(process_args(&full), ["--trajectory", "a.sbet"]);
        assert_eq!(canonical(&full), relative);
        // and the file has none without that source
        assert_eq!(canonical(&values(&[(SbetFile, "a.sbet")])), Values::new());
    }

    #[test]
    fn the_datum_and_benchmark_name_are_information_only() {
        let v = values(&[(Source, "own"), (Lat, "1"), (Lon, "2"), (Height, "3")]);
        let mut with = v.clone();
        with.insert(Datum, DATUMS[1].into());
        with.insert(BaseName, "BM_01".into());
        assert_eq!(canonical(&with), canonical(&v));
        assert_eq!(check(&with), check(&v));
        // the name goes to the report of `sbet`, and nothing else changes
        let mut args = sbet_args(&v).unwrap();
        args.splice(2..2, ["--base-name".into(), "BM_01".into()]);
        assert_eq!(sbet_args(&with).unwrap(), args);
        with.insert(BaseName, format!("--a\n{}", "b".repeat(80)));
        let long = sbet_args(&with).unwrap();
        assert_eq!(long[3], OsString::from(format!("a{}", "b".repeat(63))));
        assert_eq!(process_args(&with), process_args(&v));
    }
}
