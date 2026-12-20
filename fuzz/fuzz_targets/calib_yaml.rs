#![no_main]

use libfuzzer_sys::fuzz_target;
use rustation_parse::calib::{CameraCalibration, LidarCalibration, Overrides};

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = LidarCalibration::from_yaml(s);
        let _ = CameraCalibration::from_yaml(s);
        let _ = Overrides::from_yaml(s);
    }
});
