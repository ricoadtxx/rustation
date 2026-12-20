//! User override file: YAML with the same keys as the vendor files under `lidar:` and `camera:`.
//!
//! ```yaml
//! lidar:
//!   calibration:
//!     selected: mounting-parameters
//!     mounting-parameters-per-beam:
//!       5:
//!         boresights: [0.0, 0.1, 0.0]
//! camera:
//!   cameras:
//!     0:
//!       time-offset: 0.0
//! ```
//!
//! Only the keys written replace values; units are those of the vendor files (degrees, metres).
//! Unknown keys, metadata keys, bad shapes and non-finite numbers are errors, so a typo is never
//! silently ignored. The whole document is validated by [`Overrides::from_yaml`].

use std::fmt;

use yaml_rust2::Yaml;

use super::camera::{CameraCalibration, INTRINSIC_KEYS, MODEL, RadialTangential};
use super::lidar::{GLOBAL_KEY, LidarCalibration, LidarSet, PER_BEAM_KEY};
use super::{
    CalibError, Mounting, child, err, get, int_keyed, load, number, positive_u32, strict, vec3,
};

#[derive(Default)]
struct MountingPatch {
    boresight_rad: Option<[f64; 3]>,
    lever_arm_m: Option<[f64; 3]>,
}

impl MountingPatch {
    fn from_yaml(y: &Yaml, path: &str) -> Result<MountingPatch, CalibError> {
        let h = strict(y, &["boresights", "lever-arms"], path)?;
        let read = |key: &str| get(h, key).map(|v| vec3(v, &child(path, key))).transpose();
        Ok(MountingPatch {
            boresight_rad: read("boresights")?.map(|b| b.map(f64::to_radians)),
            lever_arm_m: read("lever-arms")?,
        })
    }

    fn apply(&self, m: &mut Mounting) {
        if let Some(b) = self.boresight_rad {
            m.boresight_rad = b;
        }
        if let Some(l) = self.lever_arm_m {
            m.lever_arm_m = l;
        }
    }
}

#[derive(Default)]
struct LidarPatch {
    selected: Option<LidarSet>,
    global: Option<MountingPatch>,
    per_beam: Vec<(usize, MountingPatch)>,
}

impl LidarPatch {
    fn from_yaml(y: &Yaml) -> Result<LidarPatch, CalibError> {
        let root = strict(y, &["calibration"], "lidar")?;
        let Some(cal) = get(root, "calibration") else {
            return Ok(LidarPatch::default());
        };
        let cal_path = "lidar.calibration";
        let cal = strict(cal, &["selected", GLOBAL_KEY, PER_BEAM_KEY], cal_path)?;
        let selected = get(cal, "selected")
            .map(|s| {
                let set = match s {
                    Yaml::String(s) => LidarSet::from_key(s),
                    _ => None,
                };
                set.ok_or_else(|| err(&child(cal_path, "selected"), "unknown selected set"))
            })
            .transpose()?;
        let g_path = child(cal_path, GLOBAL_KEY);
        let global = get(cal, GLOBAL_KEY)
            .map(|g| MountingPatch::from_yaml(g, &g_path))
            .transpose()?;
        let b_path = child(cal_path, PER_BEAM_KEY);
        let mut per_beam = Vec::new();
        if let Some(b) = get(cal, PER_BEAM_KEY) {
            for (k, v) in int_keyed(b, &b_path)? {
                let p = child(&b_path, k);
                if k >= 32 {
                    return Err(err(&p, "beam index out of range 0..=31"));
                }
                per_beam.push((k, MountingPatch::from_yaml(v, &p)?));
            }
        }
        Ok(LidarPatch {
            selected,
            global,
            per_beam,
        })
    }
}

#[derive(Default)]
struct CameraPatch {
    width: Option<u32>,
    height: Option<u32>,
    intrinsics: [Option<f64>; 10],
    mounting: Option<MountingPatch>,
    time_offset: Option<f64>,
}

impl CameraPatch {
    fn from_yaml(y: &Yaml, path: &str) -> Result<CameraPatch, CalibError> {
        let h = strict(
            y,
            &[
                "image-size",
                "intrinsic-parameters",
                "mounting-parameters",
                "time-offset",
            ],
            path,
        )?;
        let mut p = CameraPatch::default();
        if let Some(sz) = get(h, "image-size") {
            let sp = child(path, "image-size");
            let sz = strict(sz, &["width", "height"], &sp)?;
            let read = |key: &str| {
                get(sz, key)
                    .map(|v| positive_u32(v, &child(&sp, key)))
                    .transpose()
            };
            p.width = read("width")?;
            p.height = read("height")?;
        }
        if let Some(intr) = get(h, "intrinsic-parameters") {
            let ip = child(path, "intrinsic-parameters");
            let mut allowed = INTRINSIC_KEYS.to_vec();
            allowed.push("camera-model-type");
            let intr = strict(intr, &allowed, &ip)?;
            if let Some(m) = get(intr, "camera-model-type")
                && !matches!(m, Yaml::String(s) if s == MODEL)
            {
                return Err(err(
                    &child(&ip, "camera-model-type"),
                    "unsupported camera model",
                ));
            }
            for (dst, key) in p.intrinsics.iter_mut().zip(INTRINSIC_KEYS) {
                *dst = get(intr, key)
                    .map(|v| number(v, &child(&ip, key)))
                    .transpose()?;
            }
        }
        if let Some(m) = get(h, "mounting-parameters") {
            p.mounting = Some(MountingPatch::from_yaml(
                m,
                &child(path, "mounting-parameters"),
            )?);
        }
        if let Some(t) = get(h, "time-offset") {
            p.time_offset = Some(number(t, &child(path, "time-offset"))?);
        }
        Ok(p)
    }

    fn apply(&self, c: &mut CameraCalibration) {
        c.width = self.width.unwrap_or(c.width);
        c.height = self.height.unwrap_or(c.height);
        let mut v = c.intrinsics.to_array();
        for (dst, new) in v.iter_mut().zip(self.intrinsics) {
            *dst = new.unwrap_or(*dst);
        }
        c.intrinsics = RadialTangential::from_array(v);
        if let Some(m) = &self.mounting {
            m.apply(&mut c.mounting);
        }
        c.time_offset = self.time_offset.unwrap_or(c.time_offset);
    }
}

/// A validated user override document. Build with [`Overrides::from_yaml`], then apply.
#[derive(Default)]
pub struct Overrides {
    lidar: LidarPatch,
    cameras: Vec<(usize, CameraPatch)>,
}

impl fmt::Debug for Overrides {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Overrides { .. }")
    }
}

impl Overrides {
    /// Parse and fully validate an override document. An empty input is a valid no-op.
    pub fn from_yaml(src: &str) -> Result<Overrides, CalibError> {
        let Some(root) = load(src)? else {
            return Ok(Overrides::default());
        };
        let root = strict(&root, &["lidar", "camera"], "")?;
        let lidar = get(root, "lidar")
            .map(LidarPatch::from_yaml)
            .transpose()?
            .unwrap_or_default();
        let mut cameras = Vec::new();
        if let Some(cam) = get(root, "camera") {
            let cam = strict(cam, &["cameras"], "camera")?;
            if let Some(list) = get(cam, "cameras") {
                let lp = "camera.cameras";
                for (i, v) in int_keyed(list, lp)? {
                    cameras.push((i, CameraPatch::from_yaml(v, &child(lp, i))?));
                }
            }
        }
        Ok(Overrides { lidar, cameras })
    }

    /// Replace the keys written in the file. Cannot fail today (beams are range-checked in
    /// `from_yaml`); returns `Result` so later checks need no API change.
    pub fn apply_lidar(&self, cal: &mut LidarCalibration) -> Result<(), CalibError> {
        let p = &self.lidar;
        if let Some(s) = p.selected {
            cal.selected = s;
        }
        if let Some(g) = &p.global {
            g.apply(&mut cal.global);
        }
        for (k, patch) in &p.per_beam {
            if let Some(m) = cal.per_beam.get_mut(*k) {
                patch.apply(m);
            }
        }
        Ok(())
    }

    /// Replace the keys written in the file for the cameras they name (by list index). All
    /// indices are checked first; on error nothing is changed.
    pub fn apply_cameras(&self, cams: &mut [CameraCalibration]) -> Result<(), CalibError> {
        if let Some((i, _)) = self.cameras.iter().find(|(i, _)| *i >= cams.len()) {
            return Err(err(
                &child("camera.cameras", i),
                "camera index out of range",
            ));
        }
        for (i, patch) in &self.cameras {
            if let Some(c) = cams.get_mut(*i) {
                patch.apply(c);
            }
        }
        Ok(())
    }
}
