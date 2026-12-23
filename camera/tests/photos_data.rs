//! Photo/event pairing and decoding on the sample flights. Needs `RUSTATION_DATA` (skipped without
//! it, failure with `RUSTATION_REQUIRE_DATA=1`). Only counts are printed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::BufReader;
use std::path::PathBuf;

use rustation_camera::{Image, photo_times};
use rustation_geo::trajectory_from_sbg;
use rustation_parse::summary::sbg_event_times;
use rustation_testdata::data_file;

/// Photos decoded at each end of the flight.
const DECODE_EACH_END: usize = 3;

fn flight(sample: &str, sbg: &str) {
    let Some(sbg) = data_file(&format!("{sample}/{sbg}")) else {
        println!("skip {sample}: data not available");
        return;
    };
    let mut photos: Vec<PathBuf> = fs::read_dir(
        sbg.parent()
            .expect("flight folder")
            .join("EmbeddedCameraPhotos"),
    )
    .expect("photo folder")
    .map(|e| e.expect("photo entry").path())
    .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
    .collect();
    photos.sort();

    let events =
        sbg_event_times(BufReader::new(File::open(&sbg).expect("open sbg"))).expect("event times");
    assert_eq!(events.overflows, 0);
    assert_eq!(events.times.len(), photos.len() + 1);
    let times = photo_times(&events.times, photos.len(), 0.0).expect("photo times");

    let (traj, _) = trajectory_from_sbg(BufReader::new(File::open(&sbg).expect("open sbg")))
        .expect("trajectory");
    assert!(times.iter().all(|&t| traj.pose(t).is_some()));

    let ends = photos.iter().take(DECODE_EACH_END);
    for p in ends.chain(photos.iter().rev().take(DECODE_EACH_END)) {
        let img = Image::from_jpeg(&fs::read(p).expect("read photo")).expect("decode photo");
        assert_eq!((img.width(), img.height()), (3280, 2464));
    }
    println!(
        "{sample}: photos {} events {}",
        photos.len(),
        events.times.len()
    );
}

#[test]
fn sample1() {
    flight("sample1", "YS-20261126-084418.sbg");
}

#[test]
fn sample6() {
    flight("sample6", "YS-20261219-023708.sbg");
}
