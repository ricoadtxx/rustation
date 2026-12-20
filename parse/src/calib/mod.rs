//! YellowScan calibration: LiDAR `.profile`, camera `.camera` (both YAML) and a user override file.
//!
//! Conventions:
//! - Files hold boresights as `[roll, pitch, heading]` in degrees and lever arms as `[x, y, z]` in
//!   metres. Types hold radians and metres; the conversion happens here, at the I/O boundary.
//!   The rotation order is decided in `geo`, not here.
//! - LiDAR beam `k` (key `0..=31`) is Hesai channel `k + 1`.
//! - Camera intrinsics and `time_offset` are stored exactly as in the file. Their units are not
//!   confirmed (see `docs/research/calib.md`).
//! - Metadata (names, serial numbers, dates, ids) is never stored or exposed.
//!
//! Sensitive data: calibration values are per-unit and must never be printed or logged. `Debug`
//! of every calibration type is redacted, and [`CalibError`] holds only a key path (key names, no
//! values) and a static reason. Vendor files are not touched here: callers read them to a string.
//!
//! Input above 1 MiB is rejected and YAML aliases are refused (an alias bomb would expand a
//! small input into a huge tree).

use std::fmt;

use yaml_rust2::parser::{MarkedEventReceiver, Parser};
use yaml_rust2::scanner::Marker;
use yaml_rust2::yaml::Hash;
use yaml_rust2::{Event, Yaml, YamlLoader};

mod camera;
mod lidar;
mod overrides;

pub use camera::{CameraCalibration, RadialTangential};
pub use lidar::{LidarCalibration, LidarSet};
pub use overrides::Overrides;

const MAX_INPUT_BYTES: usize = 1 << 20;
const MAX_KEY_LEN: usize = 64;

/// Calibration parse error. Never contains a value from the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibError {
    /// Key path of the problem, e.g. `calibration.mounting-parameters-per-beam.5.boresights`.
    /// Empty for document-level problems.
    pub path: String,
    /// Short description.
    pub reason: &'static str,
}

impl fmt::Display for CalibError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "calibration error at `{}`: {}", self.path, self.reason)
    }
}

impl std::error::Error for CalibError {}

/// Sensor mounting: rotation and offset of a sensor in the vehicle frame.
#[derive(Clone, Copy)]
pub struct Mounting {
    /// `[roll, pitch, heading]` in radians. Sensitive: never print or log.
    pub boresight_rad: [f64; 3],
    /// `[x, y, z]` in metres. Sensitive: never print or log.
    pub lever_arm_m: [f64; 3],
}

impl fmt::Debug for Mounting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Mounting { .. }")
    }
}

impl Mounting {
    pub(crate) const ZERO: Mounting = Mounting {
        boresight_rad: [0.0; 3],
        lever_arm_m: [0.0; 3],
    };

    /// Read `boresights` and `lever-arms` (both required) from the mapping at `path`.
    pub(crate) fn from_yaml(h: &Hash, path: &str) -> Result<Mounting, CalibError> {
        let b = vec3(field(h, "boresights", path)?, &child(path, "boresights"))?;
        let l = vec3(field(h, "lever-arms", path)?, &child(path, "lever-arms"))?;
        Ok(Mounting {
            boresight_rad: b.map(f64::to_radians),
            lever_arm_m: l,
        })
    }
}

fn err(path: &str, reason: &'static str) -> CalibError {
    CalibError {
        path: path.to_owned(),
        reason,
    }
}

fn child(path: &str, key: impl fmt::Display) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// Path segment for an arbitrary (possibly hostile) key: strings are cut, other types hidden.
fn key_label(k: &Yaml) -> String {
    match k {
        Yaml::String(s) => s.chars().take(MAX_KEY_LEN).collect(),
        Yaml::Integer(i) => i.to_string(),
        _ => "?".to_owned(),
    }
}

struct AliasCheck(bool);

impl MarkedEventReceiver for AliasCheck {
    fn on_event(&mut self, ev: Event, _mark: Marker) {
        self.0 |= matches!(ev, Event::Alias(_));
    }
}

/// Load at most one YAML document. `None` for an empty input.
fn load(src: &str) -> Result<Option<Yaml>, CalibError> {
    if src.len() > MAX_INPUT_BYTES {
        return Err(err("", "input larger than 1 MiB"));
    }
    let mut check = AliasCheck(false);
    Parser::new_from_str(src)
        .load(&mut check, true)
        .map_err(|_| err("", "invalid YAML"))?;
    if check.0 {
        return Err(err("", "YAML aliases are not supported"));
    }
    let mut docs = YamlLoader::load_from_str(src).map_err(|_| err("", "invalid YAML"))?;
    match docs.len() {
        0 => Ok(None),
        1 => Ok(docs.pop()),
        _ => Err(err("", "more than one YAML document")),
    }
}

/// Like [`load`], but an empty input is an error.
fn load_required(src: &str) -> Result<Yaml, CalibError> {
    load(src)?.ok_or_else(|| err("", "empty document"))
}

fn hash<'a>(y: &'a Yaml, path: &str) -> Result<&'a Hash, CalibError> {
    match y {
        Yaml::Hash(h) => Ok(h),
        _ => Err(err(path, "expected a mapping")),
    }
}

fn get<'a>(h: &'a Hash, name: &str) -> Option<&'a Yaml> {
    h.get(&Yaml::String(name.to_owned()))
}

/// Required key `name` of the mapping at `path`.
fn field<'a>(h: &'a Hash, name: &str, path: &str) -> Result<&'a Yaml, CalibError> {
    get(h, name).ok_or_else(|| err(&child(path, name), "missing key"))
}

/// Finite number; YAML integers and reals are both accepted.
fn number(y: &Yaml, path: &str) -> Result<f64, CalibError> {
    let v = match y {
        Yaml::Integer(i) => *i as f64,
        Yaml::Real(_) => y.as_f64().ok_or_else(|| err(path, "not a number"))?,
        _ => return Err(err(path, "not a number")),
    };
    if v.is_finite() {
        Ok(v)
    } else {
        Err(err(path, "non-finite number"))
    }
}

fn vec3(y: &Yaml, path: &str) -> Result<[f64; 3], CalibError> {
    let Yaml::Array(a) = y else {
        return Err(err(path, "expected a list of 3 numbers"));
    };
    let [x, y, z] = a.as_slice() else {
        return Err(err(path, "expected a list of 3 numbers"));
    };
    Ok([number(x, path)?, number(y, path)?, number(z, path)?])
}

/// Positive integer that fits `u32`.
fn positive_u32(y: &Yaml, path: &str) -> Result<u32, CalibError> {
    match y {
        Yaml::Integer(i) => u32::try_from(*i)
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| err(path, "expected a positive integer")),
        _ => Err(err(path, "expected a positive integer")),
    }
}

/// Mapping whose keys must all be in `allowed` (override file: typos are errors).
fn strict<'a>(y: &'a Yaml, allowed: &[&str], path: &str) -> Result<&'a Hash, CalibError> {
    let h = hash(y, path)?;
    for k in h.keys() {
        match k {
            Yaml::String(s) if allowed.contains(&s.as_str()) => {}
            _ => return Err(err(&child(path, key_label(k)), "unknown key")),
        }
    }
    Ok(h)
}

/// Mapping keyed by integers `0..`; returns `(index, value)` pairs.
fn int_keyed<'a>(y: &'a Yaml, path: &str) -> Result<Vec<(usize, &'a Yaml)>, CalibError> {
    let h = hash(y, path)?;
    h.iter()
        .map(|(k, v)| match k {
            Yaml::Integer(i) => usize::try_from(*i)
                .map(|i| (i, v))
                .map_err(|_| err(&child(path, i), "index must not be negative")),
            _ => Err(err(&child(path, key_label(k)), "expected an integer key")),
        })
        .collect()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod basic_tests {
    use super::*;

    #[test]
    fn rejects_big_input_and_aliases_and_multi_docs() {
        let big = " ".repeat(MAX_INPUT_BYTES + 1);
        assert_eq!(load(&big).unwrap_err().reason, "input larger than 1 MiB");
        let alias = "a: &x [1, 2]\nb: *x\n";
        assert_eq!(
            load(alias).unwrap_err().reason,
            "YAML aliases are not supported"
        );
        assert_eq!(
            load("a: 1\n---\nb: 2\n").unwrap_err().reason,
            "more than one YAML document"
        );
        assert!(load("").unwrap().is_none());
        assert_eq!(load("a: [1").unwrap_err().reason, "invalid YAML");
    }

    #[test]
    fn duplicate_keys_are_rejected() {
        let src = "lidar:\n  calibration:\n    mounting-parameters-per-beam:\n      5:\n        boresights: [0, 0, 0]\n      5:\n        boresights: [1, 1, 1]\n";
        assert_eq!(
            Overrides::from_yaml(src).unwrap_err().reason,
            "invalid YAML"
        );
    }

    #[test]
    fn numbers_accept_integer_and_real_only_when_finite() {
        let docs = YamlLoader::load_from_str("[1, 2.5, .inf, .nan, x, 1e999]").unwrap();
        let Some(Yaml::Array(a)) = docs.first() else {
            panic!("not an array");
        };
        assert!(number(&a[0], "p").is_ok());
        assert!(number(&a[1], "p").is_ok());
        for bad in &a[2..] {
            assert!(number(bad, "p").is_err());
        }
    }
}
