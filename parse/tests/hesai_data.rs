//! Invariants of `.hesai` on the real sample flights. Skipped when `RUSTATION_DATA` is unset.
//! Reads the first 500 000 packets with the streaming reader and the last 50 000 by seeking.
//! Only counts are printed: the header calibration and text are never shown.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};

use rustation_parse::hesai::*;
use rustation_parse::sbg::{FrameReader, Message, decode};
use rustation_testdata::data_file;
use rustation_time::{ClockModel, DeviceClock, GpsTime, TiePoint};

const HEAD_PACKETS: usize = 500_000;
const TAIL_PACKETS: u64 = 50_000;
/// The sbg UTC_TIME span may end a few seconds before the last packets; same margin as sbg_time.
const MARGIN_NS: i64 = 2_000_000_000;
/// Longest time between consecutive firing groups still treated as one sweep (1 ms).
const SWEEP_GAP_NS: i64 = 1_000_000;
/// Allowed deviation of table elevations from the manual design values, degrees.
const ELEVATION_DESIGN_TOL_DEG: f64 = 0.5;
/// Largest azimuth offset in the table, degrees.
const AZIMUTH_OFFSET_MAX_DEG: f64 = 1.0;

/// GPST span and leap seconds of the flight from its `.sbg`.
fn sbg_span(rel: &str) -> (i64, i64, i64) {
    let path = data_file(rel).unwrap();
    let mut reader = FrameReader::new(BufReader::new(File::open(path).unwrap()));
    let mut clock = DeviceClock::new();
    let mut ties: Vec<TiePoint> = Vec::new();
    while let Some(frame) = reader.next_frame().unwrap() {
        match decode(&frame).unwrap() {
            Message::UtcTime(m) => {
                let us = clock.unwrap(m.time);
                if m.is_time_reference() {
                    ties.push(m.tie_point(us));
                }
            }
            Message::ImuShort(m) => {
                clock.unwrap(m.time);
            }
            Message::EkfNav(m) => {
                clock.unwrap(m.time);
            }
            Message::EkfEuler(m) => {
                clock.unwrap(m.time);
            }
            Message::EventC(m) => {
                clock.unwrap(m.time);
            }
            _ => {}
        }
    }
    let model = ClockModel::fit(&ties).unwrap();
    (
        model.gps(ties[0].device_us).as_ns(),
        model.gps(ties[ties.len() - 1].device_us).as_ns(),
        model.report().leap_seconds,
    )
}

/// Checks accumulated over a run of consecutive packets.
#[derive(Default)]
struct Acc {
    packets: u64,
    returns: u64,
    /// Firings with 1, 2, 3 returns (index = count).
    hist: [u64; 4],
    prev_time: Option<i64>,
    prev_group: Option<(i64, u16)>,
    fwd: u64,
    steps: u64,
    first_ns: Option<i64>,
    last_ns: i64,
}

impl Acc {
    fn feed(&mut self, p: &Packet, angles: &AngleTable, leap: i64, span: (i64, i64)) {
        self.packets += 1;
        assert_eq!(p.return_mode, ReturnMode::TripleFirstLastStrongest);
        assert!((590..=610).contains(&p.motor_rpm), "motor rpm out of range");
        for b in &p.blocks {
            assert!(
                (9_000..=27_020).contains(&b.azimuth_cdeg),
                "block azimuth outside 90..270.2 deg at offset {}",
                p.offset
            );
        }
        let t0 = GpsTime::from_utc(&p.utc, leap).unwrap().as_ns();
        if let Some(prev) = self.prev_time {
            assert!(
                t0 >= prev,
                "packet time went backward at offset {}",
                p.offset
            );
        }
        self.prev_time = Some(t0);
        self.first_ns.get_or_insert(t0);
        self.last_ns = t0;
        assert!(
            t0 >= span.0 - MARGIN_NS && t0 <= span.1 + MARGIN_NS,
            "packet GPST outside the sbg span at offset {}",
            p.offset
        );

        // Rotation direction: azimuth of consecutive firing groups.
        for grp in 0..2usize {
            let t = t0 - 50_000 * (1 - grp as i64);
            let az = p.blocks[grp * 3].azimuth_cdeg;
            if let Some((pt, pa)) = self.prev_group
                && t - pt > 0
                && t - pt <= SWEEP_GAP_NS
            {
                let step = (i32::from(az) - i32::from(pa)).rem_euclid(36_000);
                self.steps += 1;
                if (1..1_000).contains(&step) {
                    self.fwd += 1;
                }
            }
            self.prev_group = Some((t, az));
        }

        let v = p.returns(angles, leap, DEFAULT_MIN_RANGE_M).unwrap();
        self.returns += v.len() as u64;
        for run in v.chunk_by(|a, b| a.time == b.time && a.channel == b.channel) {
            assert!(run.len() <= 3, "more than 3 returns in a firing");
            self.hist[run.len()] += 1;
            for (i, r) in run.iter().enumerate() {
                assert!(
                    r.range_m >= DEFAULT_MIN_RANGE_M,
                    "return below minimum range"
                );
                assert_eq!(usize::from(r.return_number), i + 1);
                assert_eq!(usize::from(r.number_of_returns), run.len());
                if i > 0 {
                    assert!(
                        run[i - 1].range_m < r.range_m,
                        "duplicate or unsorted range"
                    );
                }
            }
        }
    }
}

fn check_table(angles: &AngleTable) {
    let mut prev = f64::INFINITY;
    for ch in 1..=32u8 {
        let el = angles.elevation_rad(ch).unwrap().to_degrees();
        let design = 19.5 - 1.3 * f64::from(ch - 1);
        assert!(
            el < prev,
            "elevation not strictly descending at channel {ch}"
        );
        prev = el;
        assert!(
            (el - design).abs() <= ELEVATION_DESIGN_TOL_DEG,
            "elevation far from design at channel {ch}"
        );
        let az = angles.azimuth_offset_rad(ch).unwrap().to_degrees();
        assert!(
            az.abs() < AZIMUTH_OFFSET_MAX_DEG,
            "azimuth offset too large at channel {ch}"
        );
    }
}

fn check(hesai_rel: &str, sbg_rel: &str) {
    let (Some(path), Some(_)) = (data_file(hesai_rel), data_file(sbg_rel)) else {
        println!("skip {hesai_rel}: data not available");
        return;
    };
    let (span_first, span_last, leap) = sbg_span(sbg_rel);
    assert_eq!(leap, 18);
    let span = (span_first, span_last);

    let size = std::fs::metadata(&path).unwrap().len();
    let body = size - HEADER_LEN as u64;
    assert_eq!(
        body % PACKET_LEN as u64,
        0,
        "file is not header + whole packets"
    );
    let n = body / PACKET_LEN as u64;
    assert!(n > TAIL_PACKETS + HEAD_PACKETS as u64);

    let mut reader = HesaiReader::new(BufReader::with_capacity(
        1 << 20,
        File::open(&path).unwrap(),
    ))
    .unwrap();
    check_table(reader.angles());
    let angles = reader.angles().clone();
    let mut head = Acc::default();
    for _ in 0..HEAD_PACKETS {
        let p = reader
            .next_packet()
            .unwrap()
            .expect("file shorter than expected");
        head.feed(&p, &angles, leap, span);
    }
    let st = reader.stats().clone();
    assert_eq!(st.bad_packets, 0);
    assert_eq!(st.truncated_bytes, 0);
    assert_eq!(st.packets, HEAD_PACKETS as u64);
    let lost_pct = 100.0 * st.seq_lost as f64 / (st.packets + st.seq_lost) as f64;
    assert!(lost_pct < 1.0, "UDP sequence loss above 1 %");

    let mut file = File::open(&path).unwrap();
    let tail_start = HEADER_LEN as u64 + (n - TAIL_PACKETS) * PACKET_LEN as u64;
    file.seek(SeekFrom::Start(tail_start)).unwrap();
    let mut file = BufReader::with_capacity(1 << 20, file);
    let mut tail = Acc::default();
    let mut buf = [0u8; PACKET_LEN];
    for i in 0..TAIL_PACKETS {
        file.read_exact(&mut buf).unwrap();
        let p = Packet::parse(&buf, tail_start + i * PACKET_LEN as u64).unwrap();
        tail.feed(&p, &angles, leap, span);
    }
    assert!(tail.first_ns.unwrap() > head.last_ns);

    for (name, a) in [("head", &head), ("tail", &tail)] {
        let fwd_pct = 100.0 * a.fwd as f64 / a.steps as f64;
        println!(
            "{hesai_rel} {name}: packets={} returns={} firings_with_1_2_3={:?} forward_steps={:.3}% (of {})",
            a.packets,
            a.returns,
            &a.hist[1..],
            fwd_pct,
            a.steps
        );
        assert!(
            a.steps > 0 && a.fwd * 100 > a.steps * 99,
            "rotation direction"
        );
        assert!(a.returns > 0);
    }
    println!(
        "{hesai_rel}: total_packets={n} head_seq_gaps={} head_seq_lost={} ({lost_pct:.3}%)",
        st.seq_gaps, st.seq_lost
    );
}

#[test]
fn sample1() {
    check(
        "sample1/YS-20261126-084418.hesai",
        "sample1/YS-20261126-084418.sbg",
    );
}

#[test]
fn sample6() {
    check(
        "sample6/YS-20261219-023708.hesai",
        "sample6/YS-20261219-023708.sbg",
    );
}
