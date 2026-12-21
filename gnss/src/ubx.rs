use std::io::{Read, Write};

use rustation_parse::sbg::{FrameReader, Message, decode};

use crate::error::GnssError;

/// What `extract_ubx` copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UbxStats {
    /// GPS1_RAW frames found.
    pub frames: u64,
    /// UBX bytes written.
    pub bytes: u64,
}

/// Concatenate the GPS1_RAW payloads of a `.sbg` stream, in file order: the receiver's UBX stream.
/// Frames that fail the CRC are skipped by the frame reader and counted there, not here.
pub fn extract_ubx<R: Read, W: Write>(sbg: R, mut out: W) -> Result<UbxStats, GnssError> {
    let mut reader = FrameReader::new(sbg);
    let mut stats = UbxStats {
        frames: 0,
        bytes: 0,
    };
    while let Some(frame) = reader.next_frame().map_err(GnssError::Sbg)? {
        // a payload of the wrong size is not a GPS1_RAW we can trust: skip it like other frames
        if let Ok(Message::Gps1Raw(raw)) = decode(&frame) {
            out.write_all(raw).map_err(GnssError::Stream)?;
            stats.frames += 1;
            stats.bytes += raw.len() as u64;
        }
    }
    out.flush().map_err(GnssError::Stream)?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustation_parse::sbg::{MSG_EKF_NAV, MSG_GPS1_RAW, crc16};

    fn frame(msg: u8, payload: &[u8]) -> Vec<u8> {
        let mut f = vec![0xFF, 0x5A, msg, 0];
        f.extend_from_slice(&u16::try_from(payload.len()).unwrap().to_le_bytes());
        f.extend_from_slice(payload);
        let crc = crc16(&f[2..]);
        f.extend_from_slice(&crc.to_le_bytes());
        f.push(0x33);
        f
    }

    #[test]
    fn gps_raw_in_order_others_ignored() {
        let mut sbg = Vec::new();
        sbg.extend(frame(MSG_GPS1_RAW, &[0xB5, 0x62, 1]));
        sbg.extend(frame(MSG_EKF_NAV, &[9; 72]));
        sbg.extend_from_slice(&[0, 1, 2]); // garbage between frames
        sbg.extend(frame(MSG_GPS1_RAW, &[2, 3]));
        sbg.extend(frame(MSG_GPS1_RAW, &[]));
        let mut out = Vec::new();
        let st = extract_ubx(&sbg[..], &mut out).unwrap();
        assert_eq!(out, [0xB5, 0x62, 1, 2, 3]);
        assert_eq!(
            st,
            UbxStats {
                frames: 3,
                bytes: 5
            }
        );
    }

    #[test]
    fn empty_input_gives_empty_output() {
        let mut out = Vec::new();
        let st = extract_ubx(&[][..], &mut out).unwrap();
        assert!(out.is_empty() && st.frames == 0);
    }
}
