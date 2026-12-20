//! Reader for `.hesai` files: a 389-byte YellowScan header (holding the per-unit angle table),
//! then 820-byte Hesai XT32M2X packets back to back. See `SPEC.md` and
//! `docs/research/hesai.md`.
//!
//! The header is calibration and identifying data: only the angle table is read, and it is
//! never printed or logged ([`AngleTable`]'s `Debug` is redacted).

pub(crate) mod packet; // crate-visible for the summary tests
mod points;

use std::fmt;
use std::io::{self, Read};

pub use packet::{
    AngleTable, BLOCKS, Block, CHANNELS, Channel, DEFAULT_MIN_RANGE_M, HEADER_LEN, PACKET_LEN,
    Packet, PacketError, ReturnKind, ReturnMode,
};
pub use points::LidarReturn;

/// Error while reading a `.hesai` stream.
#[derive(Debug)]
pub enum HesaiError {
    /// The underlying reader failed.
    Io {
        /// Stream offset where the read was attempted.
        offset: u64,
        /// The I/O error.
        source: io::Error,
    },
    /// The stream ended inside the 389-byte header.
    ShortHeader {
        /// Bytes available.
        len: usize,
    },
}

impl fmt::Display for HesaiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { offset, source } => write!(f, "I/O error at offset {offset}: {source}"),
            Self::ShortHeader { len } => {
                write!(f, "file header needs {HEADER_LEN} bytes, found {len}")
            }
        }
    }
}

impl std::error::Error for HesaiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::ShortHeader { .. } => None,
        }
    }
}

/// Counters of a reading pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadStats {
    /// Valid packets returned.
    pub packets: u64,
    /// Complete 820-byte chunks that failed validation (skipped).
    pub bad_packets: u64,
    /// Bytes of an incomplete last chunk.
    pub truncated_bytes: u64,
    /// UDP sequence anomalies between consecutive valid packets: a wrapping difference other
    /// than 1. Zero or backward steps count here too.
    pub seq_gaps: u64,
    /// Packets missing per the sequence: a forward difference `d > 1` adds `d - 1`. Zero or
    /// backward steps add nothing.
    pub seq_lost: u64,
}

/// Streaming reader. Stride is fixed (820), so a bad packet is counted and skipped without
/// any resync.
pub struct HesaiReader<R: Read> {
    inner: R,
    angles: AngleTable,
    buf: [u8; PACKET_LEN],
    pos: u64,
    prev_seq: Option<u32>,
    stats: ReadStats,
    done: bool,
}

impl<R: Read> HesaiReader<R> {
    /// Read the header. Fails with `ShortHeader` when the stream has fewer than 389 bytes.
    pub fn new(mut inner: R) -> Result<Self, HesaiError> {
        let mut header = [0u8; HEADER_LEN];
        let len = fill(&mut inner, &mut header, 0)?;
        if len < HEADER_LEN {
            return Err(HesaiError::ShortHeader { len });
        }
        Ok(Self {
            inner,
            angles: AngleTable::from_header(&header),
            buf: [0; PACKET_LEN],
            pos: HEADER_LEN as u64,
            prev_seq: None,
            stats: ReadStats::default(),
            done: false,
        })
    }

    /// The per-unit angle table from the header.
    pub fn angles(&self) -> &AngleTable {
        &self.angles
    }

    /// Counters so far.
    pub fn stats(&self) -> &ReadStats {
        &self.stats
    }

    /// Next valid packet, `None` at end of stream. Invalid chunks and a truncated tail are
    /// counted in [`stats`](Self::stats).
    pub fn next_packet(&mut self) -> Result<Option<Packet>, HesaiError> {
        while !self.done {
            let n = fill(&mut self.inner, &mut self.buf, self.pos)?;
            if n < PACKET_LEN {
                self.done = true;
                self.stats.truncated_bytes = n as u64;
                return Ok(None);
            }
            let offset = self.pos;
            self.pos += PACKET_LEN as u64;
            match Packet::parse(&self.buf, offset) {
                Ok(p) => {
                    self.note_seq(p.udp_seq);
                    self.stats.packets += 1;
                    return Ok(Some(p));
                }
                Err(_) => self.stats.bad_packets += 1,
            }
        }
        Ok(None)
    }

    fn note_seq(&mut self, seq: u32) {
        if let Some(prev) = self.prev_seq {
            // wrapping difference read as signed: > 1 forward gap, <= 0 repeat or backward
            let d = seq.wrapping_sub(prev) as i32;
            if d != 1 {
                self.stats.seq_gaps += 1;
                if d > 1 {
                    self.stats.seq_lost += u64::from(d.unsigned_abs()) - 1;
                }
            }
        }
        self.prev_seq = Some(seq);
    }
}

/// Read until `buf` is full or EOF; returns the bytes read.
fn fill<R: Read>(r: &mut R, buf: &mut [u8], offset: u64) -> Result<usize, HesaiError> {
    let mut n = 0;
    while let Some(rest) = buf.get_mut(n..).filter(|s| !s.is_empty()) {
        match r.read(rest) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(source) => {
                return Err(HesaiError::Io {
                    offset: offset + n as u64,
                    source,
                });
            }
        }
    }
    Ok(n)
}

impl<R: Read> Iterator for HesaiReader<R> {
    type Item = Result<Packet, HesaiError>;

    /// Stops after the first error.
    fn next(&mut self) -> Option<Self::Item> {
        match self.next_packet() {
            Ok(p) => p.map(Ok),
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::packet::testutil::*;
    use super::*;
    use proptest::prelude::*;

    fn header() -> Vec<u8> {
        let mut h = vec![0u8; HEADER_LEN];
        for i in 0..32usize {
            let e = 19_500 - 1_300 * i as i32;
            h[133 + i * 8..137 + i * 8].copy_from_slice(&e.to_le_bytes());
            h[137 + i * 8..141 + i * 8].copy_from_slice(&(-(i as i32)).to_le_bytes());
        }
        h
    }

    fn file(seqs: &[u32]) -> Vec<u8> {
        let mut f = header();
        for &s in seqs {
            let mut p = blank(ReturnMode::TripleFirstLastStrongest);
            p.udp_seq = s;
            f.extend(encode(&p));
        }
        f
    }

    #[test]
    fn reads_header_table_and_packets() {
        let f = file(&[1, 2, 3]);
        let mut r = HesaiReader::new(&f[..]).unwrap();
        let tol = 1e-12;
        assert!((r.angles().elevation_rad(1).unwrap() - 19.5f64.to_radians()).abs() < tol);
        assert!((r.angles().elevation_rad(32).unwrap() - (-20.8f64).to_radians()).abs() < tol);
        assert!((r.angles().azimuth_offset_rad(3).unwrap() - (-0.002f64).to_radians()).abs() < tol);
        let p = r.next_packet().unwrap().unwrap();
        assert_eq!(p.offset, 389);
        assert_eq!(r.next_packet().unwrap().unwrap().offset, 389 + 820);
        assert!(r.next_packet().unwrap().is_some());
        assert!(r.next_packet().unwrap().is_none());
        assert_eq!(
            r.stats(),
            &ReadStats {
                packets: 3,
                ..ReadStats::default()
            }
        );
    }

    #[test]
    fn short_header() {
        let f = header();
        let e = HesaiReader::new(&f[..388]).err().unwrap();
        assert!(matches!(e, HesaiError::ShortHeader { len: 388 }));
        assert!(matches!(
            HesaiReader::new(&[][..]).err().unwrap(),
            HesaiError::ShortHeader { len: 0 }
        ));
    }

    #[test]
    fn truncated_tail_counted() {
        let mut f = file(&[1, 2]);
        f.extend([0u8; 100]);
        let mut r = HesaiReader::new(&f[..]).unwrap();
        assert_eq!(r.by_ref().count(), 2);
        assert_eq!(r.stats().truncated_bytes, 100);
        assert!(r.next_packet().unwrap().is_none());
    }

    #[test]
    fn bad_packet_skipped_and_counted() {
        let mut f = file(&[1, 2, 3]);
        f[389 + 820] = 0; // break SOP of the middle packet
        let mut r = HesaiReader::new(&f[..]).unwrap();
        let seqs: Vec<u32> = r.by_ref().map(|p| p.unwrap().udp_seq).collect();
        assert_eq!(seqs, vec![1, 3]);
        assert_eq!(r.stats().bad_packets, 1);
        assert_eq!(r.stats().packets, 2);
    }

    #[test]
    fn sequence_gaps() {
        let f = file(&[10, 11, 14, 14, 13, 14, u32::MAX, 0]);
        let mut r = HesaiReader::new(&f[..]).unwrap();
        assert_eq!(r.by_ref().count(), 8);
        let s = r.stats();
        // 10->11 ok; 11->14 gap lost 2; 14->14 gap; 14->13 gap; 13->14 ok;
        // 14->MAX forward by 2^32-15 as i32 is negative: gap; MAX->0 ok (wrap)
        assert_eq!((s.seq_gaps, s.seq_lost), (4, 2));
    }

    #[test]
    fn iterator_stops_after_error() {
        struct Failing(usize);
        impl Read for Failing {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if self.0 == 0 {
                    return Err(io::Error::other("boom"));
                }
                let n = buf.len().min(self.0);
                buf[..n].fill(0);
                self.0 -= n;
                Ok(n)
            }
        }
        let mut r = HesaiReader::new(Failing(HEADER_LEN)).unwrap();
        let first = r.next().unwrap();
        assert!(matches!(first, Err(HesaiError::Io { offset: 389, .. })));
        assert!(r.next().is_none());
    }

    proptest! {
        #[test]
        fn random_stream_never_panics(
            body in proptest::collection::vec(any::<u8>(), 0..3000),
            with_header in any::<bool>(),
        ) {
            let mut f = if with_header { header() } else { Vec::new() };
            f.extend(body);
            if let Ok(r) = HesaiReader::new(&f[..]) {
                let n = r.count();
                prop_assert!(n <= (f.len() - HEADER_LEN) / PACKET_LEN);
            }
        }
    }
}
