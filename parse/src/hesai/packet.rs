//! Hesai XT32M2X point-data packet (820 B payload UDP) and the per-unit angle table.
//! Layout: manual X03-en-260410 p. 40-47; see `docs/research/hesai.md`.

use std::fmt;

use rustation_time::{GpsTime, UtcDateTime};

/// YellowScan file header, bytes. Only the angle table inside it is exposed.
pub const HEADER_LEN: usize = 389;
/// One stored packet, bytes.
pub const PACKET_LEN: usize = 820;
/// Default near-range cut, meters (manual: minimum measuring range 0.5 m).
pub const DEFAULT_MIN_RANGE_M: f64 = 0.5;
/// Channels per block.
pub const CHANNELS: usize = 32;
/// Blocks per packet.
pub const BLOCKS: usize = 6;

/// Start of the angle table in the file header (elevation i32, azimuth offset i32 per channel).
const TABLE_START: usize = 133;
const BLOCK_LEN: usize = 130;
const BODY_START: usize = 12;

/// `N` bytes at `o`; zeros when out of range (callers validate the length first).
pub(crate) fn rd<const N: usize>(d: &[u8], o: usize) -> [u8; N] {
    o.checked_add(N)
        .and_then(|end| d.get(o..end))
        .and_then(|s| s.try_into().ok())
        .unwrap_or([0; N])
}

fn byte(d: &[u8], o: usize) -> u8 {
    d.get(o).copied().unwrap_or(0)
}

/// Per-unit calibration: elevation and azimuth offset per channel, in millidegrees.
/// Sensitive (unit-specific): `Debug` is redacted and the values are never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct AngleTable {
    elevation_mdeg: [i32; CHANNELS],
    azimuth_offset_mdeg: [i32; CHANNELS],
}

impl fmt::Debug for AngleTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AngleTable { .. }")
    }
}

fn mdeg_to_rad(m: i32) -> f64 {
    (f64::from(m) / 1000.0).to_radians()
}

impl AngleTable {
    /// Table from millidegree values, index 0 = channel 1.
    pub fn new(elevation_mdeg: [i32; CHANNELS], azimuth_offset_mdeg: [i32; CHANNELS]) -> Self {
        Self {
            elevation_mdeg,
            azimuth_offset_mdeg,
        }
    }

    /// Table from the 389-byte file header (bytes 133..389). Never touches the other bytes.
    pub(crate) fn from_header(h: &[u8]) -> Self {
        let at = |i: usize, k: usize| i32::from_le_bytes(rd(h, TABLE_START + i * 8 + k * 4));
        Self {
            elevation_mdeg: std::array::from_fn(|i| at(i, 0)),
            azimuth_offset_mdeg: std::array::from_fn(|i| at(i, 1)),
        }
    }

    /// Elevation of `channel` (1..=32) in radians; `None` outside that range.
    pub fn elevation_rad(&self, channel: u8) -> Option<f64> {
        let i = usize::from(channel).checked_sub(1)?;
        self.elevation_mdeg.get(i).map(|&m| mdeg_to_rad(m))
    }

    /// Azimuth offset of `channel` (1..=32) in radians; `None` outside that range.
    pub fn azimuth_offset_rad(&self, channel: u8) -> Option<f64> {
        let i = usize::from(channel).checked_sub(1)?;
        self.azimuth_offset_mdeg.get(i).map(|&m| mdeg_to_rad(m))
    }
}

/// Which return of a firing a block holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnKind {
    /// First (nearest in time) return.
    First,
    /// Last return.
    Last,
    /// Strongest return.
    Strongest,
}

/// Return mode, packet byte 802 (manual p. 44).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnMode {
    /// 0x33: first, six blocks.
    SingleFirst,
    /// 0x37: strongest.
    SingleStrongest,
    /// 0x38: last.
    SingleLast,
    /// 0x39: last, strongest alternating.
    DualLastStrongest,
    /// 0x3B: first, last alternating.
    DualFirstLast,
    /// 0x3C: first, strongest alternating.
    DualFirstStrongest,
    /// 0x3D: first, last, strongest repeating.
    TripleFirstLastStrongest,
}

impl ReturnMode {
    /// All seven modes.
    pub const ALL: [ReturnMode; 7] = [
        Self::SingleFirst,
        Self::SingleStrongest,
        Self::SingleLast,
        Self::DualLastStrongest,
        Self::DualFirstLast,
        Self::DualFirstStrongest,
        Self::TripleFirstLastStrongest,
    ];

    /// Mode for a packet byte; `None` when unknown.
    pub fn from_code(c: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code() == c)
    }

    /// The packet byte.
    pub fn code(self) -> u8 {
        match self {
            Self::SingleFirst => 0x33,
            Self::SingleStrongest => 0x37,
            Self::SingleLast => 0x38,
            Self::DualLastStrongest => 0x39,
            Self::DualFirstLast => 0x3B,
            Self::DualFirstStrongest => 0x3C,
            Self::TripleFirstLastStrongest => 0x3D,
        }
    }

    fn pattern(self) -> &'static [ReturnKind] {
        use ReturnKind::{First, Last, Strongest};
        match self {
            Self::SingleFirst => &[First],
            Self::SingleStrongest => &[Strongest],
            Self::SingleLast => &[Last],
            Self::DualLastStrongest => &[Last, Strongest],
            Self::DualFirstLast => &[First, Last],
            Self::DualFirstStrongest => &[First, Strongest],
            Self::TripleFirstLastStrongest => &[First, Last, Strongest],
        }
    }

    /// Blocks that share one firing (same azimuth): 1, 2 or 3.
    pub fn blocks_per_group(self) -> usize {
        self.pattern().len()
    }

    /// Kind of the return in block `block` (0..6); `None` for a larger index.
    pub fn block_kind(self, block: usize) -> Option<ReturnKind> {
        if block >= BLOCKS {
            return None;
        }
        let p = self.pattern();
        p.get(block % p.len()).copied()
    }
}

/// One channel sample: distance in 5 mm units (0 = no return) and reflectivity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Channel {
    /// Raw distance, units of 5 mm.
    pub distance_raw: u16,
    /// Reflectivity, 1 % per count.
    pub reflectivity: u8,
}

/// One block: azimuth in 0.01 deg and 32 channels (channel 1 first).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Block {
    /// Block azimuth, 0.01 deg.
    pub azimuth_cdeg: u16,
    /// Channels 1..=32.
    pub channels: [Channel; CHANNELS],
}

/// A validated packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    /// Byte offset of the packet in its stream.
    pub offset: u64,
    /// Return mode.
    pub return_mode: ReturnMode,
    /// Motor speed, rpm.
    pub motor_rpm: u16,
    /// Packet time as written (UTC per the manual; fractional part in whole microseconds).
    pub utc: UtcDateTime,
    /// UDP sequence number.
    pub udp_seq: u32,
    /// The six blocks.
    pub blocks: [Block; BLOCKS],
}

/// A packet that fails validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketError {
    /// Byte offset of the packet in its stream.
    pub offset: u64,
    /// What is wrong.
    pub reason: &'static str,
}

impl fmt::Display for PacketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bad packet at offset {}: {}", self.offset, self.reason)
    }
}

impl std::error::Error for PacketError {}

impl Packet {
    /// Parse one 820-byte packet. `offset` is only reported in errors and stored.
    pub fn parse(data: &[u8], offset: u64) -> Result<Packet, PacketError> {
        let err = |reason| PacketError { offset, reason };
        if data.len() != PACKET_LEN {
            return Err(err("packet length is not 820"));
        }
        if rd::<2>(data, 0) != [0xEE, 0xFF] {
            return Err(err("start of packet is not EE FF"));
        }
        if (byte(data, 2), byte(data, 3)) != (6, 1) {
            return Err(err("protocol version is not 6.1"));
        }
        if usize::from(byte(data, 6)) != CHANNELS {
            return Err(err("channel count is not 32"));
        }
        if usize::from(byte(data, 7)) != BLOCKS {
            return Err(err("block count is not 6"));
        }
        if byte(data, 9) != 5 {
            return Err(err("distance unit is not 5 mm"));
        }
        let return_mode =
            ReturnMode::from_code(byte(data, 802)).ok_or_else(|| err("unknown return mode"))?;
        let frac_us = u32::from_le_bytes(rd(data, 811));
        if frac_us > 999_999 {
            return Err(err("fractional second above 999999 us"));
        }
        let utc = UtcDateTime {
            year: 1900 + u16::from(byte(data, 805)),
            month: byte(data, 806),
            day: byte(data, 807),
            hour: byte(data, 808),
            minute: byte(data, 809),
            second: byte(data, 810),
            nanosecond: frac_us * 1000,
        };
        // reject impossible dates here so they count as bad packets; a valid but wrong date
        // (pre-lock virtual UTC, e.g. 2000-01-01) passes and must be filtered by time span later
        GpsTime::from_utc(&utc, 0).map_err(err)?;
        let blocks = std::array::from_fn(|b| {
            let o = BODY_START + b * BLOCK_LEN;
            Block {
                azimuth_cdeg: u16::from_le_bytes(rd(data, o)),
                channels: std::array::from_fn(|c| {
                    let co = o + 2 + c * 4;
                    Channel {
                        distance_raw: u16::from_le_bytes(rd(data, co)),
                        reflectivity: byte(data, co + 2),
                    }
                }),
            }
        });
        Ok(Packet {
            offset,
            return_mode,
            motor_rpm: u16::from_le_bytes(rd(data, 803)),
            utc,
            udp_seq: u32::from_le_bytes(rd(data, 816)),
            blocks,
        })
        .and_then(|p: Packet| {
            if p.blocks.iter().any(|b| b.azimuth_cdeg >= 36_000) {
                Err(err("block azimuth not below 360 deg"))
            } else {
                Ok(p)
            }
        })
    }
}

/// Test helpers: encode a `Packet` back to bytes.
#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    pub fn base_utc() -> UtcDateTime {
        UtcDateTime {
            year: 2017,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
        }
    }

    pub fn blank(mode: ReturnMode) -> Packet {
        Packet {
            offset: 0,
            return_mode: mode,
            motor_rpm: 600,
            utc: base_utc(),
            udp_seq: 0,
            blocks: [Block::default(); BLOCKS],
        }
    }

    pub fn encode(p: &Packet) -> Vec<u8> {
        let mut d = vec![0u8; PACKET_LEN];
        let mut put = |o: usize, b: &[u8]| {
            if let Some(s) = d.get_mut(o..o + b.len()) {
                s.copy_from_slice(b);
            }
        };
        put(0, &[0xEE, 0xFF, 6, 1]);
        put(6, &[32, 6]);
        put(9, &[5, 3, 1]);
        for (b, blk) in p.blocks.iter().enumerate() {
            let o = BODY_START + b * BLOCK_LEN;
            put(o, &blk.azimuth_cdeg.to_le_bytes());
            for (c, ch) in blk.channels.iter().enumerate() {
                let co = o + 2 + c * 4;
                put(co, &ch.distance_raw.to_le_bytes());
                put(co + 2, &[ch.reflectivity]);
            }
        }
        put(802, &[p.return_mode.code()]);
        put(803, &p.motor_rpm.to_le_bytes());
        let u = &p.utc;
        put(
            805,
            &[
                (u.year - 1900) as u8,
                u.month,
                u.day,
                u.hour,
                u.minute,
                u.second,
            ],
        );
        put(811, &(u.nanosecond / 1000).to_le_bytes());
        put(815, &[0x42]);
        put(816, &p.udp_seq.to_le_bytes());
        d
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn block_kinds() {
        use ReturnKind::{First as F, Last as L, Strongest as S};
        let cases: [(ReturnMode, [ReturnKind; 6], usize); 7] = [
            (ReturnMode::SingleFirst, [F; 6], 1),
            (ReturnMode::SingleStrongest, [S; 6], 1),
            (ReturnMode::SingleLast, [L; 6], 1),
            (ReturnMode::DualLastStrongest, [L, S, L, S, L, S], 2),
            (ReturnMode::DualFirstLast, [F, L, F, L, F, L], 2),
            (ReturnMode::DualFirstStrongest, [F, S, F, S, F, S], 2),
            (ReturnMode::TripleFirstLastStrongest, [F, L, S, F, L, S], 3),
        ];
        for (m, kinds, g) in cases {
            assert_eq!(m.blocks_per_group(), g);
            for (i, k) in kinds.iter().enumerate() {
                assert_eq!(m.block_kind(i), Some(*k), "{m:?} block {i}");
            }
            assert_eq!(m.block_kind(6), None);
            assert_eq!(ReturnMode::from_code(m.code()), Some(m));
        }
        assert_eq!(ReturnMode::from_code(0x00), None);
    }

    #[test]
    fn round_trip() {
        let mut p = blank(ReturnMode::TripleFirstLastStrongest);
        p.offset = 389;
        p.udp_seq = 0xDEAD_BEEF;
        p.motor_rpm = 599;
        p.utc.nanosecond = 123_456_000;
        p.blocks[4].azimuth_cdeg = 27_000;
        p.blocks[4].channels[31] = Channel {
            distance_raw: 2000,
            reflectivity: 77,
        };
        let q = Packet::parse(&encode(&p), 389).unwrap();
        assert_eq!(p, q);
    }

    /// Offsets written as literals from docs/research/hesai.md, independent of the constants.
    #[test]
    fn literal_offsets() {
        let mut b = encode(&blank(ReturnMode::TripleFirstLastStrongest));
        b[12 + 5 * 130..12 + 5 * 130 + 2].copy_from_slice(&12_345u16.to_le_bytes()); // block 6 azimuth
        b[12 + 2 + 31 * 4..12 + 2 + 31 * 4 + 2].copy_from_slice(&777u16.to_le_bytes()); // block 1 ch 32
        b[12 + 2 + 31 * 4 + 2] = 99;
        b[803..805].copy_from_slice(&601u16.to_le_bytes());
        b[805..811].copy_from_slice(&[126, 11, 26, 8, 44, 28]);
        b[811..815].copy_from_slice(&87_935u32.to_le_bytes());
        b[816..820].copy_from_slice(&0x0102_0304u32.to_le_bytes());
        let p = Packet::parse(&b, 0).unwrap();
        assert_eq!(p.blocks[5].azimuth_cdeg, 12_345);
        assert_eq!(p.blocks[0].channels[31].distance_raw, 777);
        assert_eq!(p.blocks[0].channels[31].reflectivity, 99);
        assert_eq!(p.motor_rpm, 601);
        assert_eq!((p.utc.year, p.utc.month, p.utc.day), (2026, 11, 26));
        assert_eq!((p.utc.hour, p.utc.minute, p.utc.second), (8, 44, 28));
        assert_eq!(p.utc.nanosecond, 87_935_000);
        assert_eq!(p.udp_seq, 0x0102_0304);
        let mut bad = b.clone();
        bad[806] = 13; // month
        assert!(Packet::parse(&bad, 0).is_err());
        let mut bad = b;
        bad[12..14].copy_from_slice(&36_000u16.to_le_bytes());
        assert!(Packet::parse(&bad, 0).is_err());
    }

    #[test]
    fn rejects_bad_fields() {
        let good = encode(&blank(ReturnMode::SingleFirst));
        assert!(Packet::parse(&good, 0).is_ok());
        let patch = |o: usize, v: &[u8]| {
            let mut d = good.clone();
            d[o..o + v.len()].copy_from_slice(v);
            d
        };
        let cases = [
            ("sop", patch(0, &[0xEE, 0x00])),
            ("major", patch(2, &[5])),
            ("minor", patch(3, &[2])),
            ("channels", patch(6, &[16])),
            ("blocks", patch(7, &[2])),
            ("unit", patch(9, &[10])),
            ("mode", patch(802, &[0x34])),
            ("frac", patch(811, &1_000_000u32.to_le_bytes())),
        ];
        for (name, d) in cases {
            let e = Packet::parse(&d, 77).unwrap_err();
            assert_eq!(e.offset, 77, "{name}");
        }
        assert!(Packet::parse(&good[..819], 0).is_err());
        let mut long = good.clone();
        long.push(0);
        assert!(Packet::parse(&long, 0).is_err());
        assert!(Packet::parse(&[], 0).is_err());
    }

    #[test]
    fn angle_table_redacted_and_ranged() {
        let t = AngleTable::new([1234; 32], [-5; 32]);
        assert_eq!(format!("{t:?}"), "AngleTable { .. }");
        assert_eq!(t.elevation_rad(0), None);
        assert_eq!(t.elevation_rad(33), None);
        assert!(t.elevation_rad(1).is_some());
        assert!(t.azimuth_offset_rad(32).is_some());
    }

    proptest! {
        #[test]
        fn random_bytes_never_panic(d in proptest::collection::vec(any::<u8>(), 0..1000)) {
            let _ = Packet::parse(&d, 0);
        }

        #[test]
        fn random_820_with_valid_head_never_panic(
            mut d in proptest::collection::vec(any::<u8>(), PACKET_LEN),
        ) {
            d[..4].copy_from_slice(&[0xEE, 0xFF, 6, 1]);
            d[6] = 32;
            d[7] = 6;
            d[9] = 5;
            let _ = Packet::parse(&d, 0);
        }
    }
}
