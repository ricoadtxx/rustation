#![no_main]

use libfuzzer_sys::fuzz_target;
use rustation_parse::ys::YsHeader;

fuzz_target!(|data: &[u8]| {
    if let Ok(h) = YsHeader::parse(data) {
        assert!(h.body_offset <= data.len() as u64);
    }
});
