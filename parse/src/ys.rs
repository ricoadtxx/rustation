//! Header of a YellowScan `.ys` file: magic, version, tag inventory and the GNSS antenna lever arm.
//!
//! Layout: `YS-FILE\0` (8 B), version u16 LE, then records `00 | tag u8 | len u16 LE | value`
//! for as long as the next byte is `0x00`. The first other byte starts the body.
//!
//! Reading the body: seek to [`YsHeader::body_offset`] and wrap the file in
//! [`crate::sbg::FrameReader`]. The body is an sbgECom stream interleaved with 10 B `01 07`
//! status records; the reader counts those as skipped bytes and does not decode them.
//!
//! Sensitive data: text tags hold serial numbers and are never exposed (only `(tag, len)`).
//! The lever arm is exposed as a typed value, but its `Debug` is redacted and it must never be
//! printed or logged. Frame assumption: same convention as SBG `leverArmPrimary` (IMU body
//! frame), to be confirmed in the INS step. The three angles stored after it in tag 0x0C are
//! not exposed.

use std::fmt;

/// File magic.
pub const MAGIC: &[u8; 8] = b"YS-FILE\0";
/// Tag holding the GNSS antenna lever arm (6 x f64 LE; the first three are metres).
pub const GNSS_LEVER_ARM_TAG: u8 = 0x0C;
const LEVER_ARM_TAG_LEN: u16 = 48;
const PREAMBLE_LEN: usize = 10;

/// GNSS antenna lever arm in metres (assumed IMU body frame, see module docs).
#[derive(Clone, Copy, PartialEq)]
pub struct GnssLeverArm {
    /// x, y, z in metres. Sensitive: never print or log.
    pub xyz_m: [f64; 3],
}

impl fmt::Debug for GnssLeverArm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GnssLeverArm { .. }")
    }
}

/// Parsed `.ys` header. Text tag values are not kept.
#[derive(Debug, Clone, PartialEq)]
pub struct YsHeader {
    /// Format version (u16 after the magic).
    pub version: u16,
    /// Inventory of header records in file order: (tag, value length).
    pub tags: Vec<(u8, u16)>,
    /// Lever arm from tag 0x0C, if present.
    pub gnss_lever_arm: Option<GnssLeverArm>,
    /// File offset of the first body byte.
    pub body_offset: u64,
}

/// Header parse error. `offset` is the byte position in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YsError {
    /// Byte offset of the problem.
    pub offset: u64,
    /// Short description; never contains header values.
    pub reason: &'static str,
}

impl fmt::Display for YsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            ".ys header error at offset {}: {}",
            self.offset, self.reason
        )
    }
}

impl std::error::Error for YsError {}

fn err(offset: usize, reason: &'static str) -> YsError {
    YsError {
        offset: offset as u64,
        reason,
    }
}

fn lever_arm(value: &[u8], offset: usize) -> Result<GnssLeverArm, YsError> {
    let mut xyz_m = [0.0; 3];
    let (chunks, _) = value.as_chunks::<8>();
    for (dst, chunk) in xyz_m.iter_mut().zip(chunks) {
        *dst = f64::from_le_bytes(*chunk);
    }
    if !xyz_m.iter().all(|v| v.is_finite()) {
        return Err(err(offset, "non-finite lever arm"));
    }
    Ok(GnssLeverArm { xyz_m })
}

impl YsHeader {
    /// Parse the header from the start of the file. 64 KiB is plenty.
    pub fn parse(bytes: &[u8]) -> Result<YsHeader, YsError> {
        let magic = bytes.get(..MAGIC.len());
        if magic != Some(&MAGIC[..]) {
            return Err(err(0, "bad magic"));
        }
        let version = bytes
            .get(MAGIC.len()..PREAMBLE_LEN)
            .and_then(|v| <[u8; 2]>::try_from(v).ok())
            .map(u16::from_le_bytes)
            .ok_or_else(|| err(MAGIC.len(), "truncated preamble"))?;

        let mut pos = PREAMBLE_LEN;
        let mut tags = Vec::new();
        let mut gnss_lever_arm = None;
        while bytes.get(pos) == Some(&0) {
            let head = bytes
                .get(pos + 1..pos + 4)
                .ok_or_else(|| err(pos, "truncated record header"))?;
            let (tag, len) = match *head {
                [tag, lo, hi] => (tag, u16::from_le_bytes([lo, hi])),
                _ => return Err(err(pos, "truncated record header")),
            };
            let start = pos + 4;
            let value = bytes
                .get(start..start + usize::from(len))
                .ok_or_else(|| err(pos, "truncated record value"))?;
            if tag == GNSS_LEVER_ARM_TAG {
                if gnss_lever_arm.is_some() {
                    return Err(err(pos, "duplicate lever arm tag"));
                }
                if len != LEVER_ARM_TAG_LEN {
                    return Err(err(pos, "lever arm tag has wrong length"));
                }
                gnss_lever_arm = Some(lever_arm(value, pos)?);
            }
            tags.push((tag, len));
            pos = start + usize::from(len);
        }
        Ok(YsHeader {
            version,
            tags,
            gnss_lever_arm,
            body_offset: pos as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn encode(version: u16, records: &[(u8, Vec<u8>)], body: &[u8]) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(version.to_le_bytes());
        for (tag, value) in records {
            out.push(0);
            out.push(*tag);
            out.extend((value.len() as u16).to_le_bytes());
            out.extend(value);
        }
        out.extend(body);
        out
    }

    fn arm_value(xyz: [f64; 3]) -> Vec<u8> {
        let mut v: Vec<u8> = xyz.iter().flat_map(|x| x.to_le_bytes()).collect();
        v.extend([0u8; 24]); // angles, ignored
        v
    }

    #[test]
    fn parses_tags_and_lever_arm() {
        let recs = vec![
            (0x00, b"abc".to_vec()),
            (GNSS_LEVER_ARM_TAG, arm_value([0.25, -0.5, 1.75])),
            (0x17, vec![10]),
        ];
        let h = YsHeader::parse(&encode(1, &recs, &[0x01, 0x07])).unwrap();
        assert_eq!(h.version, 1);
        assert_eq!(h.tags, vec![(0x00, 3), (0x0C, 48), (0x17, 1)]);
        assert_eq!(h.gnss_lever_arm.unwrap().xyz_m, [0.25, -0.5, 1.75]);
        assert_eq!(h.body_offset, 10 + 4 + 3 + 4 + 48 + 4 + 1);
    }

    #[test]
    fn no_lever_arm_is_none() {
        let h = YsHeader::parse(&encode(1, &[(0x05, vec![1, 2])], &[0xFF])).unwrap();
        assert!(h.gnss_lever_arm.is_none());
    }

    #[test]
    fn body_marker_ff_or_01_or_end() {
        for body in [&[0x01u8][..], &[0xFF][..], &[][..]] {
            let bytes = encode(1, &[(0x05, vec![9])], body);
            let h = YsHeader::parse(&bytes).unwrap();
            assert_eq!(h.body_offset, bytes.len() as u64 - body.len() as u64);
        }
        let h = YsHeader::parse(&encode(2, &[], &[])).unwrap();
        assert_eq!(h.body_offset, 10);
        assert!(h.tags.is_empty());
    }

    #[test]
    fn rejects_bad_magic_and_short() {
        let mut b = encode(1, &[], &[]);
        b[0] = b'X';
        assert_eq!(YsHeader::parse(&b).unwrap_err().reason, "bad magic");
        assert!(YsHeader::parse(&[]).is_err());
        assert!(YsHeader::parse(&MAGIC[..]).is_err());
    }

    #[test]
    fn rejects_truncated_record() {
        let full = encode(1, &[(0x05, vec![1, 2, 3, 4])], &[]);
        for cut in 11..full.len() {
            assert!(YsHeader::parse(&full[..cut]).is_err(), "cut {cut}");
        }
    }

    #[test]
    fn rejects_bad_lever_arm() {
        let wrong_len = encode(1, &[(GNSS_LEVER_ARM_TAG, vec![0; 24])], &[]);
        assert!(YsHeader::parse(&wrong_len).is_err());
        let nan = encode(
            1,
            &[(GNSS_LEVER_ARM_TAG, arm_value([0.0, f64::NAN, 0.0]))],
            &[],
        );
        assert_eq!(
            YsHeader::parse(&nan).unwrap_err().reason,
            "non-finite lever arm"
        );
        let dup = encode(
            1,
            &[
                (GNSS_LEVER_ARM_TAG, arm_value([0.0; 3])),
                (GNSS_LEVER_ARM_TAG, arm_value([0.0; 3])),
            ],
            &[],
        );
        assert_eq!(
            YsHeader::parse(&dup).unwrap_err().reason,
            "duplicate lever arm tag"
        );
    }

    #[test]
    fn debug_is_redacted() {
        let a = GnssLeverArm {
            xyz_m: [1.2345, 2.0, 3.0],
        };
        assert_eq!(format!("{a:?}"), "GnssLeverArm { .. }");
        let h = YsHeader::parse(&encode(
            1,
            &[(GNSS_LEVER_ARM_TAG, arm_value([1.2345, 0.0, 0.0]))],
            &[],
        ))
        .unwrap();
        assert!(!format!("{h:?}").contains("1.2345"));
    }

    proptest! {
        #[test]
        fn random_bytes_never_panic(d in proptest::collection::vec(any::<u8>(), 0..600)) {
            let _ = YsHeader::parse(&d);
        }

        #[test]
        fn random_records_with_magic_never_panic(
            d in proptest::collection::vec(prop_oneof![Just(0u8), any::<u8>()], 0..600),
        ) {
            let mut b = MAGIC.to_vec();
            b.extend([1, 0]);
            b.extend(d);
            let _ = YsHeader::parse(&b);
        }

        #[test]
        fn roundtrip(
            version in any::<u16>(),
            recs in proptest::collection::vec(
                (any::<u8>().prop_filter("not lever arm", |t| *t != GNSS_LEVER_ARM_TAG),
                 proptest::collection::vec(any::<u8>(), 0..40)),
                0..20,
            ),
            marker in prop_oneof![Just(0x01u8), Just(0xFF)],
        ) {
            let bytes = encode(version, &recs, &[marker, 0, 0]);
            let h = YsHeader::parse(&bytes).unwrap();
            prop_assert_eq!(h.version, version);
            let want: Vec<(u8, u16)> = recs.iter().map(|(t, v)| (*t, v.len() as u16)).collect();
            prop_assert_eq!(h.tags, want);
            prop_assert_eq!(h.body_offset, bytes.len() as u64 - 3);
            prop_assert!(h.gnss_lever_arm.is_none());
        }
    }
}
