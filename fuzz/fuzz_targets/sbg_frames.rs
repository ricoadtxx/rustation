#![no_main]

use libfuzzer_sys::fuzz_target;
use rustation_parse::sbg::{FrameReader, decode};

fuzz_target!(|data: &[u8]| {
    let mut reader = FrameReader::new(data);
    let mut end = 0u64;
    while let Ok(Some(frame)) = reader.next_frame() {
        assert!(frame.offset >= end);
        end = frame.offset + frame.payload.len() as u64 + 9;
        assert!(end <= data.len() as u64);
        let _ = decode(&frame);
    }
    let st = reader.stats();
    assert_eq!(st.valid_bytes + st.skipped_bytes, data.len() as u64);
});
