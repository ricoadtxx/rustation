//! Camera `.camera`: image size, intrinsics, mounting and time offset of each camera.

use std::fmt;

use yaml_rust2::Yaml;

use super::{CalibError, Mounting, child, err, field, hash, load_required, number, positive_u32};

/// Keys of `intrinsic-parameters` in the order of [`RadialTangential::to_array`].
pub(crate) const INTRINSIC_KEYS: [&str; 10] =
    ["f", "px", "py", "s", "a", "k1", "k2", "k3", "t1", "t2"];
/// The only supported `camera-model-type`.
pub(crate) const MODEL: &str = "RadialTangential";

/// Radial-tangential intrinsics, stored exactly as in the file. Units and the roles of `s` and
/// `a` are not confirmed. Sensitive: never print or log.
#[derive(Clone, Copy)]
pub struct RadialTangential {
    /// Focal length.
    pub f: f64,
    /// Principal point x.
    pub px: f64,
    /// Principal point y.
    pub py: f64,
    /// Parameter `s`.
    pub s: f64,
    /// Parameter `a`.
    pub a: f64,
    /// Radial distortion k1.
    pub k1: f64,
    /// Radial distortion k2.
    pub k2: f64,
    /// Radial distortion k3.
    pub k3: f64,
    /// Tangential distortion t1.
    pub t1: f64,
    /// Tangential distortion t2.
    pub t2: f64,
}

impl fmt::Debug for RadialTangential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RadialTangential { .. }")
    }
}

impl RadialTangential {
    pub(crate) fn from_array(v: [f64; 10]) -> RadialTangential {
        let [f, px, py, s, a, k1, k2, k3, t1, t2] = v;
        RadialTangential {
            f,
            px,
            py,
            s,
            a,
            k1,
            k2,
            k3,
            t1,
            t2,
        }
    }

    pub(crate) fn to_array(self) -> [f64; 10] {
        [
            self.f, self.px, self.py, self.s, self.a, self.k1, self.k2, self.k3, self.t1, self.t2,
        ]
    }
}

/// One camera of a `.camera`. Metadata (ids, serials, dates) is not kept.
#[derive(Clone)]
pub struct CameraCalibration {
    /// Image width in pixels (positive).
    pub width: u32,
    /// Image height in pixels (positive).
    pub height: u32,
    /// Intrinsics (`camera-model-type` must be `RadialTangential`).
    pub intrinsics: RadialTangential,
    /// Mounting in the vehicle frame; angles in radians, lever arm in metres.
    pub mounting: Mounting,
    /// `time-offset` as in the file; unit unknown. Sensitive: never print or log.
    pub time_offset: f64,
}

impl fmt::Debug for CameraCalibration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CameraCalibration { .. }")
    }
}

impl CameraCalibration {
    /// Parse a `.camera` (YAML text): every entry of `cameras`. Unknown keys are ignored.
    pub fn from_yaml(src: &str) -> Result<Vec<CameraCalibration>, CalibError> {
        let root = load_required(src)?;
        let root = hash(&root, "")?;
        let Yaml::Array(list) = field(root, "cameras", "")? else {
            return Err(err("cameras", "expected a list"));
        };
        list.iter()
            .enumerate()
            .map(|(i, y)| Self::one(y, &child("cameras", i)))
            .collect()
    }

    fn one(y: &Yaml, path: &str) -> Result<CameraCalibration, CalibError> {
        let h = hash(y, path)?;

        let size_path = child(path, "image-size");
        let size = hash(field(h, "image-size", path)?, &size_path)?;
        let width = positive_u32(
            field(size, "width", &size_path)?,
            &child(&size_path, "width"),
        )?;
        let height = positive_u32(
            field(size, "height", &size_path)?,
            &child(&size_path, "height"),
        )?;

        let i_path = child(path, "intrinsic-parameters");
        let intr = hash(field(h, "intrinsic-parameters", path)?, &i_path)?;
        let model_path = child(&i_path, "camera-model-type");
        match field(intr, "camera-model-type", &i_path)? {
            Yaml::String(s) if s == MODEL => {}
            _ => return Err(err(&model_path, "unsupported camera model")),
        }
        let mut v = [0.0; 10];
        for (dst, key) in v.iter_mut().zip(INTRINSIC_KEYS) {
            *dst = number(field(intr, key, &i_path)?, &child(&i_path, key))?;
        }

        let m_path = child(path, "mounting-parameters");
        let mounting = Mounting::from_yaml(
            hash(field(h, "mounting-parameters", path)?, &m_path)?,
            &m_path,
        )?;

        let time_offset = number(field(h, "time-offset", path)?, &child(path, "time-offset"))?;
        Ok(CameraCalibration {
            width,
            height,
            intrinsics: RadialTangential::from_array(v),
            mounting,
            time_offset,
        })
    }
}
