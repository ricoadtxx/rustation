//! Invariants on the real sample flights. Skipped when `RUSTATION_DATA` is unset.
//! Header values are never printed; only counts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};

use rustation_parse::sbg::*;
use rustation_parse::ys::{GNSS_LEVER_ARM_TAG, YsHeader};
use rustation_testdata::data_file;

fn check(ys_rel: &str, sbg_rel: &str) {
    let (Some(ys), Some(sbg)) = (data_file(ys_rel), data_file(sbg_rel)) else {
        println!("skip {ys_rel}: data not available");
        return;
    };

    let mut head = Vec::new();
    File::open(&ys)
        .unwrap()
        .take(64 * 1024)
        .read_to_end(&mut head)
        .unwrap();
    let h = YsHeader::parse(&head).unwrap();
    assert_eq!(h.version, 1);
    assert!(h.tags.contains(&(GNSS_LEVER_ARM_TAG, 48)));
    let arm = h.gnss_lever_arm.expect("lever arm present");
    assert!(arm.xyz_m.iter().all(|v| v.is_finite()));
    let norm = arm.xyz_m.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!(norm < 3.0, "lever arm norm out of range");
    let first = head.get(h.body_offset as usize).copied();
    assert!(
        matches!(first, Some(0x01 | 0xFF)),
        "body must start with a 01 record or an FF 5A frame"
    );
    println!(
        "{ys_rel}: tags={} body_offset={}",
        h.tags.len(),
        h.body_offset
    );

    // Body: seek past the header and read sbgECom frames.
    let mut f = File::open(&ys).unwrap();
    f.seek(SeekFrom::Start(h.body_offset)).unwrap();
    let mut reader = FrameReader::new(BufReader::new(f));
    let mut ys_nav: Vec<(u32, Vec<u8>)> = Vec::new();
    while let Some(frame) = reader.next_frame().unwrap() {
        assert_eq!(frame.class, 0, "non-zero class at offset {}", frame.offset);
        assert_ne!(frame.msg, MSG_GPS1_RAW);
        assert_ne!(frame.msg, MSG_IMU_SHORT);
        if frame.msg == MSG_EKF_NAV
            && let Some(t) = frame
                .payload
                .get(..4)
                .and_then(|b| <[u8; 4]>::try_from(b).ok())
        {
            ys_nav.push((u32::from_le_bytes(t), frame.payload));
        }
    }
    let st = reader.stats();
    println!(
        "{ys_rel}: frames={} skipped={} nav={}",
        st.valid_frames,
        st.skipped_bytes,
        ys_nav.len()
    );
    assert!(st.valid_frames > 0);
    assert_eq!(st.crc_failures, 0);
    assert_eq!(st.etx_failures, 0);
    assert_eq!(st.skipped_bytes % 10, 0, "skipped bytes are 10 B records");

    // Cross-check EKF_NAV payloads against the .sbg copy, keyed by device time.
    let mut sbg_nav: HashMap<u32, Vec<u8>> = HashMap::new();
    let mut r = FrameReader::new(BufReader::new(File::open(&sbg).unwrap()));
    while let Some(frame) = r.next_frame().unwrap() {
        if frame.msg == MSG_EKF_NAV
            && let Some(t) = frame
                .payload
                .get(..4)
                .and_then(|b| <[u8; 4]>::try_from(b).ok())
        {
            let dup = sbg_nav.insert(u32::from_le_bytes(t), frame.payload);
            assert!(dup.is_none(), "duplicate EKF_NAV device time in .sbg");
        }
    }
    let (mut compared, mut matched) = (0u64, 0u64);
    for (t, payload) in &ys_nav {
        if let Some(other) = sbg_nav.get(t) {
            compared += 1;
            matched += u64::from(other == payload);
        }
    }
    println!("{ys_rel}: ekf_nav compared={compared} matched={matched}");
    assert_eq!(
        matched, compared,
        "every shared EKF_NAV payload is identical"
    );
    // .ys starts slightly later / ends later than .sbg; nearly all .sbg epochs must be shared
    assert!(
        compared * 100 >= sbg_nav.len() as u64 * 99,
        "too few shared EKF_NAV epochs"
    );
}

#[test]
fn sample1() {
    check(
        "sample1/YS-20261126-084418.ys",
        "sample1/YS-20261126-084418.sbg",
    );
}

#[test]
fn sample6() {
    check(
        "sample6/YS-20261219-023708.ys",
        "sample6/YS-20261219-023708.sbg",
    );
}
