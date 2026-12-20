//! Packet to polar returns in the sensor frame: unique per distance, with GPST time.
//! Timing: manual App. B (block start and channel firing offsets). Cartesian conversion and
//! the frame convention belong to `geo`.

use std::f64::consts::TAU;

use rustation_time::GpsTime;

use super::packet::{BLOCKS, CHANNELS, Packet, PacketError, ReturnKind};

/// Block start offset between consecutive firing groups, nanoseconds (50 us).
const GROUP_STEP_NS: i64 = 50_000;
/// Channel firing offset: 6.0 us + 2.888 us per channel within a 16-channel bank (ns).
const CHANNEL_BASE_NS: i64 = 6_000;
const CHANNEL_STEP_NS: i64 = 2_888;
/// Distance unit, mm (validated in `Packet::parse`).
const UNIT_MM: u32 = 5;

/// One reflection, polar in the sensor frame. Angles in radians, time in GPST.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LidarReturn {
    /// GPST of the channel firing (packet time + block start + channel offset).
    pub time: GpsTime,
    /// Range, meters.
    pub range_m: f64,
    /// Azimuth, radians in `[0, 2*pi)`: block + channel offset + rotation during the firing.
    pub azimuth_rad: f64,
    /// Elevation from the calibration table, radians.
    pub elevation_rad: f64,
    /// Reflectivity, 1 % per count (maximum over merged returns).
    pub reflectivity: u8,
    /// Channel 1..=32.
    pub channel: u8,
    /// Rank by distance within the firing of this channel, from 1.
    pub return_number: u8,
    /// Number of returns of this channel in this firing.
    pub number_of_returns: u8,
    /// The first-return block reported this distance.
    pub first: bool,
    /// The last-return block reported this distance.
    pub last: bool,
    /// The strongest-return block reported this distance.
    pub strongest: bool,
}

/// Distinct raw distance of one channel in one firing, with the kinds that reported it.
struct Candidate {
    raw: u16,
    reflectivity: u8,
    kinds: [bool; 3],
}

fn kind_index(k: ReturnKind) -> usize {
    match k {
        ReturnKind::First => 0,
        ReturnKind::Last => 1,
        ReturnKind::Strongest => 2,
    }
}

impl Packet {
    /// Returns of this packet. Per firing group and channel: zero distances are dropped,
    /// equal raw distances merge (kinds OR-ed, reflectivity maximum), returns closer than
    /// `min_range_m` are dropped, the rest are ranked by distance. Output order: firing group,
    /// channel, return number. `leap_seconds` is GPST - UTC (from the same flight's `.sbg`).
    /// `min_range_m` must be finite (NaN drops every return). Errors only when the packet time
    /// is not a valid UTC or overflows. Packets stamped before GNSS lock carry a virtual UTC
    /// (e.g. 2000-01-01) and still convert: the caller drops returns outside the `.sbg` span.
    pub fn returns(
        &self,
        angles: &super::AngleTable,
        leap_seconds: i64,
        min_range_m: f64,
    ) -> Result<Vec<LidarReturn>, PacketError> {
        let t0 = GpsTime::from_utc(&self.utc, leap_seconds).map_err(|reason| PacketError {
            offset: self.offset,
            reason,
        })?;
        let g = self.return_mode.blocks_per_group();
        let n_groups = BLOCKS / g;
        let rate_deg_s = f64::from(self.motor_rpm) * 6.0;
        let mut out = Vec::new();
        let mut cand: Vec<Candidate> = Vec::with_capacity(3);
        for grp in 0..n_groups {
            let behind = i64::try_from(n_groups - 1 - grp).unwrap_or(0);
            let start_ns = -GROUP_STEP_NS * behind;
            let Some(first_block) = self.blocks.get(grp * g) else {
                continue;
            };
            for ch in 0..CHANNELS {
                let channel = (ch + 1) as u8; // ch < 32
                let (Some(elevation_rad), Some(az_off_rad)) = (
                    angles.elevation_rad(channel),
                    angles.azimuth_offset_rad(channel),
                ) else {
                    continue;
                };
                cand.clear();
                for k in 0..g {
                    let Some(blk) = self.blocks.get(grp * g + k) else {
                        continue;
                    };
                    let Some(c) = blk.channels.get(ch) else {
                        continue;
                    };
                    if c.distance_raw == 0 {
                        continue;
                    }
                    let Some(kind) = self.return_mode.block_kind(grp * g + k) else {
                        continue;
                    };
                    let idx = kind_index(kind);
                    match cand.iter_mut().find(|x| x.raw == c.distance_raw) {
                        Some(x) => {
                            if let Some(f) = x.kinds.get_mut(idx) {
                                *f = true;
                            }
                            x.reflectivity = x.reflectivity.max(c.reflectivity);
                        }
                        None => {
                            let mut kinds = [false; 3];
                            if let Some(f) = kinds.get_mut(idx) {
                                *f = true;
                            }
                            cand.push(Candidate {
                                raw: c.distance_raw,
                                reflectivity: c.reflectivity,
                                kinds,
                            });
                        }
                    }
                }
                let range_m = |raw: u16| f64::from(u32::from(raw) * UNIT_MM) / 1000.0;
                cand.retain(|x| range_m(x.raw) >= min_range_m);
                cand.sort_unstable_by_key(|x| x.raw);
                let chan_ns = CHANNEL_BASE_NS + CHANNEL_STEP_NS * (ch % 16) as i64;
                let Some(ns) = t0.as_ns().checked_add(start_ns + chan_ns) else {
                    return Err(PacketError {
                        offset: self.offset,
                        reason: "packet time out of range",
                    });
                };
                let time = GpsTime::from_ns(ns);
                let az_deg = f64::from(first_block.azimuth_cdeg) * 0.01
                    + az_off_rad.to_degrees()
                    + rate_deg_s * (chan_ns as f64 * 1e-9);
                let mut azimuth_rad = az_deg.to_radians().rem_euclid(TAU);
                if azimuth_rad >= TAU {
                    azimuth_rad = 0.0; // rem_euclid can round up to TAU
                }
                let n = cand.len() as u8; // at most 3
                for (i, x) in cand.iter().enumerate() {
                    out.push(LidarReturn {
                        time,
                        range_m: range_m(x.raw),
                        azimuth_rad,
                        elevation_rad,
                        reflectivity: x.reflectivity,
                        channel,
                        return_number: (i + 1) as u8,
                        number_of_returns: n,
                        first: x.kinds.first().copied().unwrap_or(false),
                        last: x.kinds.get(1).copied().unwrap_or(false),
                        strongest: x.kinds.get(2).copied().unwrap_or(false),
                    });
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::packet::testutil::*;
    use super::super::packet::{Channel, ReturnMode};
    use super::super::{AngleTable, DEFAULT_MIN_RANGE_M};
    use super::*;
    use proptest::prelude::*;

    /// Allowed error of angle comparisons in tests, radians.
    const ANGLE_TOL_RAD: f64 = 1e-12;
    const T0_NS: i64 = (13_510 * 86_400 + 18) * 1_000_000_000; // 2017-01-01 00:00:00 UTC + 18 s

    fn flat() -> AngleTable {
        AngleTable::new([0; 32], [0; 32])
    }

    fn set(p: &mut Packet, block: usize, ch: usize, raw: u16, refl: u8) {
        p.blocks[block].channels[ch] = Channel {
            distance_raw: raw,
            reflectivity: refl,
        };
    }

    fn runs(v: &[LidarReturn]) -> Vec<&[LidarReturn]> {
        v.chunk_by(|a, b| a.time == b.time && a.channel == b.channel)
            .collect()
    }

    #[test]
    fn triple_all_equal_merges() {
        let mut p = blank(ReturnMode::TripleFirstLastStrongest);
        for (b, r) in [(0, 10), (1, 20), (2, 30)] {
            set(&mut p, b, 0, 2000, r);
        }
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        assert_eq!(r.len(), 1);
        let x = r[0];
        assert!(x.first && x.last && x.strongest);
        assert_eq!((x.return_number, x.number_of_returns), (1, 1));
        assert_eq!(x.reflectivity, 30);
        assert!((x.range_m - 10.0).abs() < 1e-12);
        assert_eq!(x.channel, 1);
    }

    #[test]
    fn triple_first_strongest_equal() {
        let mut p = blank(ReturnMode::TripleFirstLastStrongest);
        set(&mut p, 0, 3, 1000, 5);
        set(&mut p, 1, 3, 3000, 9);
        set(&mut p, 2, 3, 1000, 7);
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r[0].first && !r[0].last && r[0].strongest);
        assert_eq!(r[0].reflectivity, 7);
        assert!(!r[1].first && r[1].last && !r[1].strongest);
        assert_eq!(
            (
                r[0].return_number,
                r[1].return_number,
                r[1].number_of_returns
            ),
            (1, 2, 2)
        );
        assert!(r[0].range_m < r[1].range_m);
    }

    #[test]
    fn sorted_by_distance_even_if_blocks_are_not() {
        let mut p = blank(ReturnMode::TripleFirstLastStrongest);
        set(&mut p, 0, 0, 3000, 1);
        set(&mut p, 1, 0, 1000, 1);
        set(&mut p, 2, 0, 2000, 1);
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        let raw: Vec<f64> = r.iter().map(|x| x.range_m).collect();
        assert_eq!(raw.len(), 3);
        assert!(raw[0] < raw[1] && raw[1] < raw[2]);
        assert!(r[0].last && r[2].first);
    }

    #[test]
    fn min_range_filter() {
        let mut p = blank(ReturnMode::SingleFirst);
        set(&mut p, 0, 0, 99, 1); // 0.495 m
        set(&mut p, 0, 1, 101, 1); // 0.505 m
        set(&mut p, 0, 2, 0, 1); // no return
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].channel, 2);
        let all = p.returns(&flat(), 18, 0.0).unwrap();
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn near_return_dropped_but_far_kept() {
        let mut p = blank(ReturnMode::DualFirstLast);
        set(&mut p, 0, 0, 50, 1);
        set(&mut p, 1, 0, 4000, 1);
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].return_number, r[0].number_of_returns), (1, 1));
        assert!(r[0].last && !r[0].first);
    }

    #[test]
    fn timing_triple() {
        let mut p = blank(ReturnMode::TripleFirstLastStrongest);
        set(&mut p, 0, 16, 1000, 1); // group 0, channel 17 (bank offset 0)
        set(&mut p, 3, 0, 1000, 1); // group 1, channel 1
        set(&mut p, 3, 15, 1000, 1); // group 1, channel 16
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        let t: Vec<(u8, i64)> = r.iter().map(|x| (x.channel, x.time.as_ns())).collect();
        // output order: firing group, then channel
        assert_eq!(
            t,
            vec![
                (17, T0_NS - 50_000 + 6_000),
                (1, T0_NS + 6_000),
                (16, T0_NS + 6_000 + 2_888 * 15),
            ]
        );
    }

    #[test]
    fn timing_single_and_dual() {
        let mut p = blank(ReturnMode::SingleFirst);
        for b in 0..6 {
            set(&mut p, b, 0, 1000, 1);
        }
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        let ns: Vec<i64> = r.iter().map(|x| x.time.as_ns() - T0_NS - 6_000).collect();
        assert_eq!(ns, vec![-250_000, -200_000, -150_000, -100_000, -50_000, 0]);

        let mut p = blank(ReturnMode::DualFirstLast);
        for b in 0..6 {
            set(&mut p, b, 0, 1000 + b as u16, 1);
        }
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        let ns: Vec<i64> = r.iter().map(|x| x.time.as_ns() - T0_NS - 6_000).collect();
        assert_eq!(ns, vec![-100_000, -100_000, -50_000, -50_000, 0, 0]);
    }

    #[test]
    fn gpst_week_and_leap() {
        let mut p = blank(ReturnMode::SingleFirst);
        set(&mut p, 5, 0, 1000, 1);
        let r = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap();
        let (w, sow) = GpsTime::from_ns(r[0].time.as_ns() - 6_000).week_sow();
        assert_eq!(w, 1930);
        assert!((sow - 18.0).abs() < 1e-9);
    }

    #[test]
    fn azimuth_rotation_and_wrap() {
        let mut p = blank(ReturnMode::SingleFirst);
        p.motor_rpm = 600;
        set(&mut p, 5, 15, 1000, 1);
        p.blocks[5].azimuth_cdeg = 18_000;
        let table = AngleTable::new([0; 32], [250; 32]); // +0.25 deg offset
        let r = p.returns(&table, 18, DEFAULT_MIN_RANGE_M).unwrap();
        let t_s = (6_000 + 2_888 * 15) as f64 * 1e-9;
        let want = (180.0 + 0.25 + 3600.0 * t_s).to_radians();
        assert!((r[0].azimuth_rad - want).abs() < ANGLE_TOL_RAD);

        p.blocks[5].azimuth_cdeg = 35_999;
        let r = p.returns(&table, 18, DEFAULT_MIN_RANGE_M).unwrap();
        let want = (359.99 + 0.25 + 3600.0 * t_s - 360.0).to_radians();
        assert!((r[0].azimuth_rad - want).abs() < ANGLE_TOL_RAD);
        assert!((0.0..TAU).contains(&r[0].azimuth_rad));
    }

    #[test]
    fn elevation_from_table() {
        let mut p = blank(ReturnMode::SingleFirst);
        set(&mut p, 5, 4, 1000, 1);
        let mut el = [0; 32];
        el[4] = -20_800;
        let r = p
            .returns(&AngleTable::new(el, [0; 32]), 18, DEFAULT_MIN_RANGE_M)
            .unwrap();
        assert!((r[0].elevation_rad - (-20.8f64).to_radians()).abs() < ANGLE_TOL_RAD);
        assert_eq!(r[0].channel, 5);
    }

    #[test]
    fn invalid_utc_is_error() {
        let mut p = blank(ReturnMode::SingleFirst);
        p.utc.month = 13;
        p.offset = 42;
        let e = p.returns(&flat(), 18, DEFAULT_MIN_RANGE_M).unwrap_err();
        assert_eq!(e.offset, 42);
    }

    fn arb_packet() -> impl Strategy<Value = Packet> {
        (
            0usize..7,
            400u16..800,
            proptest::collection::vec(
                (
                    0usize..6,
                    0usize..32,
                    prop_oneof![Just(0u16), 1u16..300, Just(1000u16), Just(1001u16)],
                    any::<u8>(),
                ),
                0..120,
            ),
        )
            .prop_map(|(m, rpm, cells)| {
                let mut p = blank(ReturnMode::ALL[m]);
                p.motor_rpm = rpm;
                for (b, c, raw, refl) in cells {
                    set(&mut p, b, c, raw, refl);
                }
                p
            })
    }

    proptest! {
        #[test]
        fn returns_are_unique_and_ranked(p in arb_packet(), min in prop_oneof![Just(0.0), Just(0.5)]) {
            let v = p.returns(&flat(), 18, min).unwrap();
            let g = p.return_mode.blocks_per_group();
            prop_assert!(v.len() <= BLOCKS * CHANNELS);
            for run in runs(&v) {
                prop_assert!(run.len() <= g);
                for (i, x) in run.iter().enumerate() {
                    prop_assert_eq!(usize::from(x.return_number), i + 1);
                    prop_assert_eq!(usize::from(x.number_of_returns), run.len());
                    prop_assert!(x.range_m >= min);
                    prop_assert!(x.first || x.last || x.strongest);
                    if i > 0 {
                        prop_assert!(run[i - 1].range_m < x.range_m);
                    }
                }
            }
        }
    }
}
