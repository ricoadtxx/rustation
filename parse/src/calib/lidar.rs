//! LiDAR `.profile`: global and per-beam mounting plus the set CloudStation selects.

use std::fmt;

use yaml_rust2::Yaml;

use super::{CalibError, Mounting, child, err, field, hash, int_keyed, load_required};

/// Key of the global mounting set under `calibration`.
pub(crate) const GLOBAL_KEY: &str = "mounting-parameters";
/// Key of the per-beam mounting set under `calibration`.
pub(crate) const PER_BEAM_KEY: &str = "mounting-parameters-per-beam";
/// Number of beams (Hesai XT32M2X channels).
const BEAMS: usize = 32;

/// Which mounting set is in use (the file's `calibration.selected`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LidarSet {
    /// One mounting for all beams (`mounting-parameters`).
    Global,
    /// One mounting per beam (`mounting-parameters-per-beam`).
    PerBeam,
}

impl LidarSet {
    pub(crate) fn from_key(s: &str) -> Option<LidarSet> {
        match s {
            GLOBAL_KEY => Some(LidarSet::Global),
            PER_BEAM_KEY => Some(LidarSet::PerBeam),
            _ => None,
        }
    }
}

/// LiDAR calibration from a `.profile`. Metadata (name, serial, date) is not kept.
#[derive(Clone)]
pub struct LidarCalibration {
    /// The set selected in the file.
    pub selected: LidarSet,
    /// Global mounting.
    pub global: Mounting,
    /// Per-beam mounting; index `k` is Hesai channel `k + 1`.
    pub per_beam: [Mounting; BEAMS],
}

impl fmt::Debug for LidarCalibration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LidarCalibration { .. }")
    }
}

impl LidarCalibration {
    /// Parse a `.profile` (YAML text). Unknown keys are ignored (the vendor may add fields).
    /// Requires `calibration.selected`, the global set and all 32 beams (keys `0..=31`).
    pub fn from_yaml(src: &str) -> Result<LidarCalibration, CalibError> {
        let root = load_required(src)?;
        let root = hash(&root, "")?;
        let cal_path = "calibration";
        let cal = hash(field(root, cal_path, "")?, cal_path)?;

        let sel_path = child(cal_path, "selected");
        let selected = match field(cal, "selected", cal_path)? {
            Yaml::String(s) => {
                LidarSet::from_key(s).ok_or_else(|| err(&sel_path, "unknown selected set"))?
            }
            _ => return Err(err(&sel_path, "unknown selected set")),
        };

        let g_path = child(cal_path, GLOBAL_KEY);
        let global =
            Mounting::from_yaml(hash(field(cal, GLOBAL_KEY, cal_path)?, &g_path)?, &g_path)?;

        let b_path = child(cal_path, PER_BEAM_KEY);
        let beams = int_keyed(field(cal, PER_BEAM_KEY, cal_path)?, &b_path)?;
        let mut per_beam = [Mounting::ZERO; BEAMS];
        let mut seen = [false; BEAMS];
        for (k, v) in beams {
            let p = child(&b_path, k);
            let (Some(slot), Some(flag)) = (per_beam.get_mut(k), seen.get_mut(k)) else {
                return Err(err(&p, "beam index out of range 0..=31"));
            };
            *slot = Mounting::from_yaml(hash(v, &p)?, &p)?;
            *flag = true;
        }
        if let Some(missing) = seen.iter().position(|s| !s) {
            return Err(err(&child(&b_path, missing), "missing beam"));
        }
        Ok(LidarCalibration {
            selected,
            global,
            per_beam,
        })
    }

    /// Mounting of Hesai channel `channel` (1..=32) under the selected set; `None` outside 1..=32.
    pub fn mounting_for_channel(&self, channel: u8) -> Option<&Mounting> {
        let beam = usize::from(channel.checked_sub(1)?);
        let per_beam = self.per_beam.get(beam)?;
        match self.selected {
            LidarSet::Global => Some(&self.global),
            LidarSet::PerBeam => Some(per_beam),
        }
    }
}
