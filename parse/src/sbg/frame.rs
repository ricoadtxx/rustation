//! Streaming sbgECom frame reader with CRC check and resync.

use std::fmt;
use std::io::{self, Read};

const SYNC: [u8; 2] = [0xFF, 0x5A];
const ETX: u8 = 0x33;
/// Largest payload a frame may carry.
pub const MAX_PAYLOAD: usize = 4086;
const HEADER_LEN: usize = 6; // sync(2) msg class len(2)
const TRAILER_LEN: usize = 3; // crc(2) etx
const CHUNK: usize = 64 * 1024;

/// CRC-16 as used by sbgECom: reflected polynomial 0x8408, init 0, no final xor.
/// Computed over MSG..end of DATA.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0x8408
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// Error while reading frames.
#[derive(Debug)]
pub enum SbgError {
    /// The underlying reader failed.
    Io {
        /// Stream offset of the next byte the inner reader would have returned.
        /// Buffered bytes not yet parsed are counted in neither `valid_bytes` nor `skipped_bytes`.
        offset: u64,
        /// The I/O error.
        source: io::Error,
    },
}

impl fmt::Display for SbgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SbgError::Io { offset, source } => write!(f, "I/O error at offset {offset}: {source}"),
        }
    }
}

impl std::error::Error for SbgError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SbgError::Io { source, .. } => Some(source),
        }
    }
}

/// One valid frame (CRC and ETX checked).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Stream offset of the first sync byte.
    pub offset: u64,
    /// Message class (bit 7 set means extended frame).
    pub class: u8,
    /// Message id within the class.
    pub msg: u8,
    /// Payload bytes, without header and trailer.
    pub payload: Vec<u8>,
}

impl Frame {
    /// True when the class byte has bit 7 set.
    pub fn is_extended(&self) -> bool {
        self.class & 0x80 != 0
    }
}

/// Byte accounting for a read. `valid_bytes + skipped_bytes` equals the bytes consumed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReadStats {
    /// Frames returned.
    pub valid_frames: u64,
    /// Bytes inside valid frames.
    pub valid_bytes: u64,
    /// Bytes that belong to no valid frame.
    pub skipped_bytes: u64,
    /// Candidates rejected by CRC.
    pub crc_failures: u64,
    /// Candidates rejected by a missing ETX.
    pub etx_failures: u64,
    /// Candidates rejected because LEN > 4086.
    pub bad_length: u64,
    /// Set to 1 the first time a candidate frame ran past EOF.
    pub truncated: u64,
    /// Valid frames with the extended class bit.
    pub extended: u64,
}

/// Streaming frame reader; keeps a bounded buffer, never loads the whole input.
pub struct FrameReader<R: Read> {
    inner: R,
    buf: Vec<u8>,
    start: usize,
    /// Stream offset of `buf[start]`.
    offset: u64,
    eof: bool,
    failed: bool,
    stats: ReadStats,
}

impl<R: Read> FrameReader<R> {
    /// Wrap a reader.
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            buf: Vec::new(),
            start: 0,
            offset: 0,
            eof: false,
            failed: false,
            stats: ReadStats::default(),
        }
    }

    /// Statistics so far.
    pub fn stats(&self) -> &ReadStats {
        &self.stats
    }

    fn window(&self) -> &[u8] {
        self.buf.get(self.start..).unwrap_or_default()
    }

    /// Buffer at least `n` bytes; fewer is returned only at EOF.
    fn fill(&mut self, n: usize) -> Result<(), SbgError> {
        while self.window().len() < n && !self.eof {
            if self.start >= CHUNK {
                self.buf.drain(..self.start);
                self.start = 0;
            }
            let old = self.buf.len();
            self.buf.resize(old + CHUNK, 0);
            let res = self.inner.read(&mut self.buf[old..]);
            match res {
                Ok(0) => {
                    self.buf.truncate(old);
                    self.eof = true;
                }
                Ok(k) => self.buf.truncate(old + k),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => self.buf.truncate(old),
                Err(e) => {
                    self.buf.truncate(old);
                    return Err(SbgError::Io {
                        offset: self.offset + self.window().len() as u64,
                        source: e,
                    });
                }
            }
        }
        Ok(())
    }

    fn skip(&mut self, n: usize) {
        self.start += n;
        self.offset += n as u64;
        self.stats.skipped_bytes += n as u64;
    }

    /// Next valid frame, or `None` at EOF. Every input byte ends up in a valid frame
    /// or in `skipped_bytes`.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, SbgError> {
        loop {
            self.fill(2)?;
            let window = self.window();
            let Some(&last) = window.last().filter(|_| window.len() >= 2) else {
                let n = window.len();
                self.skip(n);
                return Ok(None);
            };
            let Some(i) = window.windows(2).position(|w| w == SYNC) else {
                // keep a trailing 0xFF: it may be the first sync byte
                let n = window.len() - usize::from(last == SYNC[0]);
                self.skip(n);
                continue;
            };
            self.skip(i);

            self.fill(HEADER_LEN)?;
            let &[_, _, msg, class, len_lo, len_hi, ..] = self.window() else {
                self.reject_truncated();
                continue;
            };
            let len = usize::from(u16::from_le_bytes([len_lo, len_hi]));
            if len > MAX_PAYLOAD {
                self.stats.bad_length += 1;
                self.skip(1);
                continue;
            }
            let total = HEADER_LEN + len + TRAILER_LEN;
            self.fill(total)?;
            let crc_pos = HEADER_LEN + len;
            let Some(&[crc_lo, crc_hi, etx]) = self
                .window()
                .get(crc_pos..total)
                .and_then(|t| <&[u8; 3]>::try_from(t).ok())
            else {
                self.reject_truncated();
                continue;
            };
            let w = self.window();
            let (Some(covered), Some(payload)) = (w.get(2..crc_pos), w.get(HEADER_LEN..crc_pos))
            else {
                self.reject_truncated();
                continue;
            };
            if crc16(covered) != u16::from_le_bytes([crc_lo, crc_hi]) {
                self.stats.crc_failures += 1;
                self.skip(1);
                continue;
            }
            if etx != ETX {
                self.stats.etx_failures += 1;
                self.skip(1);
                continue;
            }
            let frame = Frame {
                offset: self.offset,
                class,
                msg,
                payload: payload.to_vec(),
            };
            self.start += total;
            self.offset += total as u64;
            self.stats.valid_frames += 1;
            self.stats.valid_bytes += total as u64;
            if frame.is_extended() {
                self.stats.extended += 1;
            }
            return Ok(Some(frame));
        }
    }

    /// A candidate ran past EOF: count once, then keep scanning inside the tail
    /// in case the sync was a false positive hiding real frames.
    fn reject_truncated(&mut self) {
        self.stats.truncated = 1;
        self.skip(1);
    }
}

impl<R: Read> Iterator for FrameReader<R> {
    type Item = Result<Frame, SbgError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.next_frame() {
            Ok(Some(f)) => Some(Ok(f)),
            Ok(None) => None,
            Err(e) => {
                self.failed = true;
                Some(Err(e))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    pub(crate) fn encode_frame(msg: u8, class: u8, payload: &[u8]) -> Vec<u8> {
        let mut f = vec![0xFF, 0x5A, msg, class];
        f.extend_from_slice(&u16::try_from(payload.len()).unwrap().to_le_bytes());
        f.extend_from_slice(payload);
        let crc = crc16(&f[2..]);
        f.extend_from_slice(&crc.to_le_bytes());
        f.push(ETX);
        f
    }

    fn read_all(bytes: &[u8]) -> (Vec<Frame>, ReadStats) {
        let mut r = FrameReader::new(bytes);
        let mut v = Vec::new();
        while let Some(f) = r.next_frame().expect("slice read cannot fail") {
            v.push(f);
        }
        (v, r.stats().clone())
    }

    fn simple(i: u8) -> Vec<u8> {
        encode_frame(i, 0, &[1, 2, 3, i])
    }

    #[test]
    fn crc_check_value() {
        assert_eq!(crc16(b"123456789"), 0x2189);
    }

    #[test]
    fn garbage_between_frames() {
        let (a, b) = (simple(1), simple(2));
        let mut data = vec![1, 2, 3];
        data.extend(&a);
        data.extend([4, 5]);
        data.extend(&b);
        data.push(0xFF); // lone trailing sync byte
        let (frames, st) = read_all(&data);
        assert_eq!(frames.len(), 2);
        assert_eq!(st.skipped_bytes, 6);
        assert_eq!(st.valid_bytes as usize, a.len() + b.len());
        assert_eq!(frames[0].offset, 3);
        assert_eq!(frames[1].offset, (3 + a.len() + 2) as u64);
    }

    #[test]
    fn crc_flip_resyncs() {
        let mut bad = simple(1);
        let n = bad.len();
        bad[n - 3] ^= 0x01;
        let mut data = bad.clone();
        data.extend(simple(2));
        let (frames, st) = read_all(&data);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].msg, 2);
        assert_eq!(st.crc_failures, 1);
        assert_eq!(st.skipped_bytes as usize, bad.len());
    }

    #[test]
    fn bad_etx_resyncs() {
        let mut bad = simple(1);
        let n = bad.len();
        bad[n - 1] = 0x34;
        let mut data = bad.clone();
        data.extend(simple(2));
        let (frames, st) = read_all(&data);
        assert_eq!(frames.len(), 1);
        assert_eq!(st.etx_failures, 1);
        assert_eq!(st.crc_failures, 0);
        assert_eq!(st.skipped_bytes as usize, bad.len());
    }

    #[test]
    fn truncated_at_eof() {
        let f = simple(1);
        let cut = &f[..f.len() - 3];
        let (frames, st) = read_all(cut);
        assert!(frames.is_empty());
        assert_eq!(st.truncated, 1);
        assert_eq!(st.skipped_bytes as usize, cut.len());
        let (_, st) = read_all(&f[..4]);
        assert_eq!(st.truncated, 1);
    }

    #[test]
    fn length_too_big_resyncs() {
        let mut data = vec![0xFF, 0x5A, 9, 0];
        data.extend_from_slice(&4087u16.to_le_bytes());
        data.extend([0u8; 10]);
        data.extend(simple(2));
        let (frames, st) = read_all(&data);
        assert_eq!(frames.len(), 1);
        assert_eq!(st.bad_length, 1);
        assert_eq!(st.skipped_bytes, 16);
    }

    #[test]
    fn max_length_frame_ok() {
        let p = vec![0u8; MAX_PAYLOAD];
        let (frames, st) = read_all(&encode_frame(31, 0, &p));
        assert_eq!(frames.len(), 1);
        assert_eq!(st.skipped_bytes, 0);
    }

    #[test]
    fn extended_counted() {
        let (frames, st) = read_all(&encode_frame(1, 0x80, &[1, 2]));
        assert_eq!(frames.len(), 1);
        assert!(frames[0].is_extended());
        assert_eq!(st.extended, 1);
    }

    struct FailingReader(bool);
    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0 {
                return Err(io::Error::other("boom"));
            }
            self.0 = true;
            let f = simple(1);
            buf[..f.len()].copy_from_slice(&f);
            Ok(f.len())
        }
    }

    /// Returns at most 7 bytes per call, so frames straddle reads and the buffer drains.
    struct Trickle<'a>(&'a [u8]);
    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.0.len().min(buf.len()).min(7);
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn small_reads_across_chunk_boundary() {
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for i in 0..1300u32 {
            offsets.push(data.len() as u64);
            data.extend(encode_frame((i % 251) as u8, 0, &[i as u8; 100]));
        }
        assert!(data.len() > 2 * CHUNK);
        let mut r = FrameReader::new(Trickle(&data));
        let got: Vec<u64> = r.by_ref().map(|f| f.unwrap().offset).collect();
        assert_eq!(got, offsets);
        assert_eq!(r.stats().skipped_bytes, 0);
        assert_eq!(r.stats().valid_bytes, data.len() as u64);
    }

    #[test]
    fn iterator_stops_after_error() {
        let mut r = FrameReader::new(FailingReader(false));
        assert!(r.next().unwrap().is_ok());
        let e = r.next().unwrap().unwrap_err();
        assert!(e.to_string().contains("offset"));
        assert!(r.next().is_none());
        assert!(r.next().is_none());
    }

    proptest! {
        #[test]
        fn roundtrip(msg: u8, class in 0u8..0x80, payload in prop::collection::vec(any::<u8>(), 0..=MAX_PAYLOAD)) {
            let (frames, st) = read_all(&encode_frame(msg, class, &payload));
            prop_assert_eq!(frames, vec![Frame { offset: 0, class, msg, payload }]);
            prop_assert_eq!(st.skipped_bytes, 0);
        }

        #[test]
        fn arbitrary_bytes_account(data in prop::collection::vec(any::<u8>(), 0..20_000)) {
            let (_, st) = read_all(&data);
            prop_assert_eq!(st.valid_bytes + st.skipped_bytes, data.len() as u64);
        }

        #[test]
        fn corrupted_frames_account(
            frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 1..30),
            flips in prop::collection::vec((any::<prop::sample::Index>(), 1u8..=255), 0..20),
            cut in any::<prop::sample::Index>(),
        ) {
            let mut data: Vec<u8> = frames.iter().enumerate()
                .flat_map(|(i, p)| encode_frame(i as u8, 0, p)).collect();
            for (at, x) in flips {
                let i = at.index(data.len());
                data[i] ^= x;
            }
            data.truncate(cut.index(data.len() + 1));
            let (got, st) = read_all(&data);
            prop_assert_eq!(st.valid_bytes + st.skipped_bytes, data.len() as u64);
            prop_assert!(got.windows(2).all(|w| w[0].offset < w[1].offset));
        }

        #[test]
        fn frames_found_through_garbage(
            items in prop::collection::vec(
                (
                    any::<u8>(),
                    0u8..0x80,
                    prop::collection::vec(any::<u8>(), 0..200),
                    // no 0xFF: garbage cannot contain a sync
                    prop::collection::vec(0u8..0xFF, 0..50),
                ),
                0..20,
            )
        ) {
            let mut data = Vec::new();
            let mut expected = Vec::new();
            for (msg, class, payload, garbage) in items {
                data.extend(&garbage);
                expected.push(Frame { offset: data.len() as u64, class, msg, payload: payload.clone() });
                data.extend(encode_frame(msg, class, &payload));
            }
            let (frames, _) = read_all(&data);
            prop_assert_eq!(frames, expected);
        }
    }
}
