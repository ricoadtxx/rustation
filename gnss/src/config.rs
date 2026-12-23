use std::fmt;

use crate::error::GnssError;

/// Where the base station is. Never read from `koordinat_base.txt` here: the caller supplies it.
#[derive(Clone, Copy, PartialEq)]
pub enum BasePosition {
    /// Geodetic position on the WGS84 ellipsoid (height above the ellipsoid, not orthometric).
    Llh {
        /// Latitude, radians.
        lat_rad: f64,
        /// Longitude, radians.
        lon_rad: f64,
        /// Ellipsoidal height, metres.
        h_ellipsoid_m: f64,
    },
    /// Approximate position from the base RINEX header (`rinexhead`). For tests and quick looks only.
    RinexHeader,
}

impl fmt::Debug for BasePosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Llh { .. } => f.write_str("BasePosition::Llh(<redacted>)"),
            Self::RinexHeader => f.write_str("BasePosition::RinexHeader"),
        }
    }
}

/// PPK settings for `rnx2rtkp`. `Default` is the configuration tested on both sample flights
/// (kinematic, L1+L2, combined, GPS+GLONASS+Galileo, AR continuous, SNR mask L1 35 dB-Hz).
/// It is NOT yet a validated setting (AGENTS.md §14): do not change it without owner approval.
#[derive(Debug, Clone, PartialEq)]
pub struct PpkConfig {
    /// Base station position.
    pub base: BasePosition,
    /// Elevation mask, radians.
    pub elevation_mask_rad: f64,
    /// SNR mask for L1 on rover and base, dB-Hz; `None` = off. Switched off automatically by
    /// `rnx2rtkp` when a RINEX file has no SNR observations.
    pub snr_mask_l1_dbhz: Option<f64>,
    /// GLONASS ambiguity resolution.
    pub glonass_ar: bool,
    /// Interpolate base observations to the rover epoch (needed: rover epochs are off whole seconds).
    pub base_time_interp: bool,
    /// Base antenna offset east, north, up, metres.
    pub base_antenna_enu_m: [f64; 3],
}

impl Default for PpkConfig {
    fn default() -> Self {
        Self {
            base: BasePosition::RinexHeader,
            elevation_mask_rad: 15.0_f64.to_radians(),
            snr_mask_l1_dbhz: Some(35.0),
            glonass_ar: false,
            base_time_interp: true,
            base_antenna_enu_m: [0.0; 3],
        }
    }
}

/// Fixed keys, all names as in the `f9p_ppk.conf` sample of RTKLIB-EX 2.5.1. `.pos` parsing
/// depends on `out-*`: llh in degrees, GPST as week and time of week, 3 decimals.
const FIXED: &[(&str, &str)] = &[
    ("pos1-posmode", "kinematic"),
    ("pos1-frequency", "l1+l2"),
    ("pos1-soltype", "combined"),
    ("pos1-snrmask_L2", "0,0,0,0,0,0,0,0,0"),
    // As in the tested conf; unused with `l1+l2` (only L1 is masked).
    ("pos1-snrmask_L5", "35,35,35,35,35,35,35,35,35"),
    ("pos1-dynamics", "on"),
    ("pos1-tidecorr", "off"),
    ("pos1-ionoopt", "brdc"),
    ("pos1-tropopt", "saas"),
    ("pos1-sateph", "brdc"),
    ("pos1-posopt1", "off"),
    ("pos1-posopt2", "off"),
    ("pos1-posopt3", "off"),
    ("pos1-posopt4", "off"),
    ("pos1-posopt5", "off"),
    ("pos1-posopt6", "off"),
    ("pos1-exclsats", ""),
    ("pos1-navsys", "13"),
    ("pos2-armode", "continuous"),
    ("pos2-bdsarmode", "off"),
    ("pos2-arfilter", "on"),
    ("pos2-arthres", "3"),
    ("pos2-arthresmin", "3"),
    ("pos2-arthresmax", "3"),
    ("pos2-arthres1", "0.1"),
    ("pos2-arthres2", "0"),
    ("pos2-arthres3", "1e-09"),
    ("pos2-arthres4", "1e-05"),
    ("pos2-varholdamb", "0.1"),
    ("pos2-gainholdamb", "0.01"),
    ("pos2-arlockcnt", "5"),
    ("pos2-minfixsats", "4"),
    ("pos2-minholdsats", "5"),
    ("pos2-mindropsats", "10"),
    ("pos2-arelmask", "25"),
    ("pos2-arminfix", "20"),
    ("pos2-armaxiter", "1"),
    ("pos2-elmaskhold", "15"),
    ("pos2-aroutcnt", "20"),
    ("pos2-maxage", "30"),
    ("pos2-syncsol", "off"),
    ("pos2-slipthres", "0.05"),
    ("pos2-dopthres", "0"),
    ("pos2-rejionno", "5"),
    ("pos2-rejcode", "10"),
    ("pos2-niter", "1"),
    ("pos2-baselen", "0"),
    ("pos2-basesig", "0"),
    ("out-solformat", "llh"),
    ("out-outhead", "on"),
    ("out-outopt", "on"),
    ("out-outvel", "off"),
    ("out-timesys", "gpst"),
    ("out-timeform", "tow"),
    ("out-timendec", "3"),
    ("out-degform", "deg"),
    ("out-fieldsep", ""),
    ("out-outsingle", "off"),
    ("out-maxsolstd", "0"),
    ("out-height", "ellipsoidal"),
    ("out-geoid", "internal"),
    ("out-solstatic", "all"),
    ("out-nmeaintv1", "0"),
    ("out-nmeaintv2", "0"),
    ("out-outstat", "residual"),
    ("stats-eratio1", "300"),
    ("stats-eratio2", "300"),
    ("stats-eratio5", "300"),
    ("stats-errphase", "0.005"),
    ("stats-errphaseel", "0.005"),
    ("stats-errphasebl", "0"),
    ("stats-errdoppler", "1"),
    ("stats-snrmax", "52"),
    ("stats-errsnr", "0"),
    ("stats-errrcv", "0"),
    ("stats-stdbias", "30"),
    ("stats-stdiono", "0.03"),
    ("stats-stdtrop", "0.3"),
    ("stats-prnaccelh", "3"),
    ("stats-prnaccelv", "1"),
    ("stats-prnbias", "0.0001"),
    ("stats-prniono", "0.001"),
    ("stats-prntrop", "0.0001"),
    ("stats-prnpos", "0"),
    ("stats-clkstab", "5e-12"),
    ("ant1-postype", "llh"),
    ("ant1-anttype", ""),
    ("ant1-antdele", "0"),
    ("ant1-antdeln", "0"),
    ("ant1-antdelu", "0"),
    ("ant2-anttype", ""),
    ("ant2-maxaveep", "1"),
    ("ant2-initrst", "on"),
    ("misc-sbasatsel", "0"),
    ("misc-rnxopt1", ""),
    ("misc-rnxopt2", ""),
    ("misc-pppopt", ""),
];

fn onoff(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

impl PpkConfig {
    /// Text of the `.conf` file, with the SNR mask as configured.
    pub fn to_conf(&self) -> Result<String, GnssError> {
        self.to_conf_with_snr(self.snr_mask_l1_dbhz)
    }

    /// As `to_conf`, with the L1 SNR mask overridden (used when a RINEX file has no SNR).
    pub(crate) fn to_conf_with_snr(&self, snr_l1: Option<f64>) -> Result<String, GnssError> {
        let el = self.elevation_mask_rad.to_degrees();
        if !(0.0..90.0).contains(&el) {
            return Err(GnssError::BadConfig("elevation mask not in 0..90 deg"));
        }
        if snr_l1.is_some_and(|s| !(0.0..100.0).contains(&s)) {
            return Err(GnssError::BadConfig("SNR mask not in 0..100 dB-Hz"));
        }
        if self.base_antenna_enu_m.iter().any(|v| !v.is_finite()) {
            return Err(GnssError::BadConfig("antenna offset not finite"));
        }
        let [e, n, u] = self.base_antenna_enu_m;
        let mut kv: Vec<(&str, String)> = vec![
            ("pos1-elmask", format!("{el:.3}")),
            ("pos1-snrmask_r", onoff(snr_l1.is_some()).into()),
            ("pos1-snrmask_b", onoff(snr_l1.is_some()).into()),
            (
                "pos1-snrmask_L1",
                vec![format!("{:.1}", snr_l1.unwrap_or(0.0)); 9].join(","),
            ),
            ("pos2-gloarmode", onoff(self.glonass_ar).into()),
            ("misc-timeinterp", onoff(self.base_time_interp).into()),
            ("ant2-antdele", e.to_string()),
            ("ant2-antdeln", n.to_string()),
            ("ant2-antdelu", u.to_string()),
        ];
        match self.base {
            BasePosition::RinexHeader => kv.push(("ant2-postype", "rinexhead".into())),
            BasePosition::Llh {
                lat_rad,
                lon_rad,
                h_ellipsoid_m,
            } => {
                let (lat, lon) = (lat_rad.to_degrees(), lon_rad.to_degrees());
                if !(lat.abs() <= 90.0 && lon.abs() <= 180.0 && h_ellipsoid_m.is_finite()) {
                    return Err(GnssError::BadConfig("base position out of range"));
                }
                kv.push(("ant2-postype", "llh".into()));
                kv.push(("ant2-pos1", format!("{lat:.12}")));
                kv.push(("ant2-pos2", format!("{lon:.12}")));
                kv.push(("ant2-pos3", format!("{h_ellipsoid_m:.4}")));
            }
        }
        let mut out =
            String::from("# rustation PPK config (RTKLIB-EX 2.5.1); generated, do not edit\n");
        let fixed = FIXED.iter().map(|&(k, v)| (k, v.to_owned()));
        for (k, v) in fixed.chain(kv) {
            out.push_str(&format!("{k}={v}\n"));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(conf: &'a str, key: &str) -> Option<&'a str> {
        conf.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
    }

    #[test]
    fn default_keys_and_values() {
        let c = PpkConfig::default().to_conf().unwrap();
        for (k, v) in [
            ("pos1-posmode", "kinematic"),
            ("pos1-frequency", "l1+l2"),
            ("pos1-soltype", "combined"),
            ("pos1-elmask", "15.000"),
            ("pos1-navsys", "13"),
            ("pos2-armode", "continuous"),
            ("pos2-rejionno", "5"),
            ("pos2-gloarmode", "off"),
            ("misc-timeinterp", "on"),
            ("pos1-snrmask_r", "on"),
            ("pos1-snrmask_b", "on"),
            (
                "pos1-snrmask_L1",
                "35.0,35.0,35.0,35.0,35.0,35.0,35.0,35.0,35.0",
            ),
            ("pos1-snrmask_L2", "0,0,0,0,0,0,0,0,0"),
            ("ant2-postype", "rinexhead"),
            ("ant2-antdele", "0"),
            ("out-solformat", "llh"),
            ("out-timesys", "gpst"),
            ("out-outstat", "residual"),
            ("out-timeform", "tow"),
        ] {
            assert_eq!(value(&c, k), Some(v), "key {k}");
        }
        assert!(value(&c, "ant2-pos1").is_none());
    }

    #[test]
    fn snr_override_turns_mask_off() {
        let c = PpkConfig::default().to_conf_with_snr(None).unwrap();
        assert_eq!(value(&c, "pos1-snrmask_r"), Some("off"));
        assert_eq!(value(&c, "pos1-snrmask_b"), Some("off"));
    }

    #[test]
    fn llh_round_trip_in_degrees() {
        // synthetic position, not a real station
        let (lat, lon, h) = (
            -0.123_456_789_012_345_f64,
            1.234_567_890_123_45_f64,
            123.4567,
        );
        let cfg = PpkConfig {
            base: BasePosition::Llh {
                lat_rad: lat,
                lon_rad: lon,
                h_ellipsoid_m: h,
            },
            ..PpkConfig::default()
        };
        let c = cfg.to_conf().unwrap();
        assert_eq!(value(&c, "ant2-postype"), Some("llh"));
        let get = |k| value(&c, k).unwrap().parse::<f64>().unwrap();
        // printed to 1e-12 deg (1.7e-14 rad); 1e-12 rad leaves margin
        assert!((get("ant2-pos1").to_radians() - lat).abs() < 1e-12);
        assert!((get("ant2-pos2").to_radians() - lon).abs() < 1e-12);
        assert!((get("ant2-pos3") - h).abs() < 1e-4);
    }

    #[test]
    fn bad_values_rejected() {
        let c = PpkConfig {
            elevation_mask_rad: f64::NAN,
            ..PpkConfig::default()
        };
        assert!(c.to_conf().is_err());
        let c = PpkConfig {
            base: BasePosition::Llh {
                lat_rad: 2.0,
                lon_rad: 0.0,
                h_ellipsoid_m: 0.0,
            },
            ..PpkConfig::default()
        };
        assert!(c.to_conf().is_err());
    }

    #[test]
    fn debug_hides_position() {
        let b = BasePosition::Llh {
            lat_rad: 0.123_456,
            lon_rad: 0.654_321,
            h_ellipsoid_m: 987.654,
        };
        let s = format!(
            "{b:?} {:?}",
            PpkConfig {
                base: b,
                ..PpkConfig::default()
            }
        );
        assert!(!s.contains("123456") && !s.contains("654321") && !s.contains("987.654"));
    }
}
