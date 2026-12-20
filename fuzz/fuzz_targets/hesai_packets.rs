#![no_main]

use libfuzzer_sys::fuzz_target;
use rustation_parse::hesai::{AngleTable, DEFAULT_MIN_RANGE_M, HesaiReader, Packet};

fuzz_target!(|data: &[u8]| {
    let angles = AngleTable::new(
        std::array::from_fn(|i| 19_500 - 1_300 * i as i32),
        std::array::from_fn(|i| i as i32 - 16),
    );
    if let Ok(p) = Packet::parse(data, 0) {
        if let Ok(v) = p.returns(&angles, 18, DEFAULT_MIN_RANGE_M) {
            assert!(v.len() <= 6 * 32);
        }
    }
    if let Ok(reader) = HesaiReader::new(data) {
        for p in reader.flatten() {
            let _ = p.returns(&angles, 18, DEFAULT_MIN_RANGE_M);
        }
    }
});
