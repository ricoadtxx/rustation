//! Synthetic flight and base files, for the tests of the library and of the application.

use rustation_parse::sbg::{MSG_EKF_EULER, MSG_EKF_NAV, MSG_UTC_TIME, crc16};

/// A `.sbg` of four seconds at a made-up place (10 N, 20 E), 2026-01-05 00:00 UTC.
pub fn sbg() -> Vec<u8> {
    let frame = |msg: u8, payload: &[u8]| {
        let mut f = vec![0xFF, 0x5A, msg, 0];
        f.extend((payload.len() as u16).to_le_bytes());
        f.extend(payload);
        f.extend(crc16(&f[2..]).to_le_bytes());
        f.push(0x33);
        f
    };
    let mut out = Vec::new();
    for s in 0..5u32 {
        let us = (s * 1_000_000).to_le_bytes();
        let mut utc = us.to_vec();
        // clock valid, UTC accurate, a time reference
        utc.extend(0x00a7u16.to_le_bytes());
        utc.extend(2026u16.to_le_bytes());
        utc.extend([1, 5, 0, 0, s as u8]);
        utc.extend(0u32.to_le_bytes());
        utc.extend(((86_400 + 18 + s) * 1000).to_le_bytes());
        utc.extend([0; 12]);
        out.extend(frame(MSG_UTC_TIME, &utc));
        let mut nav = us.to_vec();
        nav.extend([0; 24]);
        for v in [10.0f64, 20.0, 100.0] {
            nav.extend(v.to_le_bytes());
        }
        nav.extend([0; 16]);
        // full navigation mode
        nav.extend(4u32.to_le_bytes());
        out.extend(frame(MSG_EKF_NAV, &nav));
        let mut euler = us.to_vec();
        euler.extend([0; 24]);
        euler.extend(4u32.to_le_bytes());
        out.extend(frame(MSG_EKF_EULER, &euler));
    }
    out
}

/// Observations over two days around the flight of [`sbg`], antenna 1.5 m.
pub fn rinex(ecef: [f64; 3]) -> String {
    let line = |body: String, label: &str| format!("{body:<60}{label}\n");
    let xyz = ecef.map(|v| format!("{v:14.4}")).concat();
    line("STATION 1".into(), "MARKER NAME")
        + &line(xyz, "APPROX POSITION XYZ")
        + &line(
            format!("{:14.4}{:14.4}{:14.4}", 1.5, 0.0, 0.0),
            "ANTENNA: DELTA H/E/N",
        )
        + &line(String::new(), "END OF HEADER")
        + "> 2026 01 04 00 00  0.0000000  0  0\n"
        + "> 2026 01 06 00 00  0.0000000  0  0\n"
}
