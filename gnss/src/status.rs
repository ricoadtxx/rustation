//! Reader of the RTKLIB solution status file (`out-outstat=residual`): `$SAT` lines only.
//! Layout: `rtkoutstat` in `src/rtkpos.c` of rtklibexplorer/RTKLIB v2.5.1.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};

use rustation_time::GpsTime;

use crate::error::GnssError;
use crate::sat::SatId;

/// The status file `rnx2rtkp` writes next to a `.pos`: the same path plus `.stat`.
pub fn stat_path(pos: &Path) -> PathBuf {
    let mut p = pos.as_os_str().to_owned();
    p.push(".stat");
    PathBuf::from(p)
}

/// One satellite and frequency at one solution epoch, both passes of a combined solution merged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SatStatus {
    /// Solution epoch, GPST, to the millisecond as printed.
    pub t: GpsTime,
    /// Satellite.
    pub sat: SatId,
    /// Frequency, 1-based (1 = L1).
    pub freq: u8,
    /// Azimuth from north through east, radians.
    pub az_rad: f64,
    /// Elevation, radians.
    pub el_rad: f64,
    /// Valid data (`vsat`) in either pass.
    pub used: bool,
    /// In either pass: ambiguity fixed or held (`fix` 2 or 3) on valid data, at an epoch that
    /// pass solved as fix.
    pub fixed: bool,
}

/// Week and seconds of week as printed; 604800.000 (a rounded end of week) is the next week.
fn parse_time(week: &str, tow: &str) -> Result<GpsTime, &'static str> {
    let week: i64 = week.parse().map_err(|_| "week not readable")?;
    let tow_ms = (tow.parse::<f64>().map_err(|_| "number not readable")? * 1e3).round();
    if !(0.0..=604_800_000.0).contains(&tow_ms) || !(0..10_000).contains(&week) {
        return Err("time out of range");
    }
    Ok(GpsTime::from_week_tow_ms(week, tow_ms as u32))
}

/// Epoch of a `$POS,week,tow,stat,...` line and whether its solution is fix (`stat` 1). The
/// position fields that follow are never parsed.
fn parse_pos(line: &str) -> Result<(GpsTime, bool), &'static str> {
    let mut f = line.trim_end().split(',').skip(1);
    let mut field = || f.next().ok_or("too few fields");
    let t = parse_time(field()?, field()?)?;
    let stat: u8 = field()?.parse().map_err(|_| "status not readable")?;
    Ok((t, stat == 1))
}

/// `$SAT,week,tow,sat,frq,az,el,resp,resc,vsat,snr,fix,...`; fields after `fix` are ignored.
/// `fixed` still needs the pass's `$POS` line.
fn parse_sat(line: &str) -> Result<SatStatus, &'static str> {
    let f: Vec<&str> = line.trim_end().split(',').collect();
    let field = |k: usize| f.get(k).copied().ok_or("too few fields");
    let num = |k: usize| {
        field(k)?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or("number not readable")
    };
    let t = parse_time(field(1)?, field(2)?)?;
    let sat = SatId::parse(field(3)?.as_bytes()).ok_or("satellite not readable")?;
    let freq: u8 = field(4)?.parse().map_err(|_| "frequency not readable")?;
    let (az, el) = (num(5)?, num(6)?);
    if freq == 0 || !(-360.0..=360.0).contains(&az) || !(-90.0..=90.0).contains(&el) {
        return Err("value out of range");
    }
    let used = match field(9)? {
        "0" => false,
        "1" => true,
        _ => return Err("valid flag not 0 or 1"),
    };
    let fix: u8 = field(11)?.parse().map_err(|_| "fix flag not readable")?;
    Ok(SatStatus {
        t,
        sat,
        freq,
        az_rad: az.to_radians(),
        el_rad: el.to_radians(),
        used,
        // on a float epoch `fix` 2 only says ambiguity resolution tried the satellite
        fixed: used && matches!(fix, 2 | 3),
    })
}

/// One entry per (time, satellite, frequency), sorted in that order. A combined solution writes
/// the forward pass and then the backward pass: azimuth and elevation come from the line seen
/// first, `used` and `fixed` are true if either pass says so. `fixed` needs the `$POS` line before
/// it to be of the same epoch with solution status fix. Other line kinds are skipped. Errors name
/// the line number only.
pub fn read_status<R: BufRead>(r: R) -> Result<Vec<SatStatus>, GnssError> {
    let mut merged = BTreeMap::new();
    let mut solution: Option<(GpsTime, bool)> = None;
    for (i, line) in r.split(b'\n').enumerate() {
        let bad = |reason| GnssError::Status {
            line: i + 1,
            reason,
        };
        let line = line.map_err(|_| bad("unreadable line"))?;
        if line.starts_with(b"$POS,") {
            solution = Some(parse_pos(&String::from_utf8_lossy(&line)).map_err(bad)?);
            continue;
        }
        if !line.starts_with(b"$SAT,") {
            continue;
        }
        let mut s = parse_sat(&String::from_utf8_lossy(&line)).map_err(bad)?;
        s.fixed &= solution == Some((s.t, true));
        merged
            .entry((s.t.as_ns(), s.sat, s.freq))
            .and_modify(|m: &mut SatStatus| {
                m.used |= s.used;
                m.fixed |= s.fixed;
            })
            .or_insert(s);
    }
    Ok(merged.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sat(tow: &str, sat: &str, frq: u8, az: f64, vsat: u8, fix: u8) -> String {
        format!(
            "$SAT,2449,{tow},{sat},{frq},{az:.1},45.0,0.1000,0.0010,{vsat},40,{fix},0,5,0,0,0,0.00,0.000000,0.00000\r\n"
        )
    }

    fn pos(tow: &str, stat: u8) -> String {
        format!("$POS,2449,{tow},{stat},1.0,2.0,3.0,0,0,0\r\n")
    }

    #[test]
    fn fixed_needs_a_fix_solution_and_valid_data_in_the_same_pass() {
        let l = |tow, vsat| sat(tow, "G05", 1, 1.0, vsat, 2);
        let fixed = |text: String| read_status(text.as_bytes()).unwrap()[0].fixed;
        assert!(fixed(pos("10.000", 1) + &l("10.000", 1)));
        assert!(!fixed(pos("10.000", 2) + &l("10.000", 1)));
        assert!(!fixed(pos("10.000", 1) + &l("10.000", 0)));
        assert!(!fixed(l("10.000", 1)));
        assert!(!fixed(pos("9.000", 1) + &l("10.000", 1)));
        // one pass fix on unused data, the other used at a float epoch
        let passes = [
            pos("10.000", 1),
            l("10.000", 0),
            pos("10.000", 2),
            l("10.000", 1),
        ];
        assert!(!fixed(passes.concat()));
        let passes = [
            pos("10.000", 2),
            l("10.000", 1),
            pos("10.000", 1),
            l("10.000", 1),
        ];
        assert!(fixed(passes.concat()));
        for bad in [
            "$POS,2449,10.000\n",
            "$POS,2449,10.000,x,1.0\n",
            "$POS,a,1.0,1\n",
        ] {
            let e = read_status(bad.as_bytes()).unwrap_err();
            assert!(matches!(e, GnssError::Status { line: 1, .. }), "{e}");
        }
    }

    #[test]
    fn rounded_end_of_week_is_the_next_week() {
        let text = pos("604800.000", 1) + &sat("604800.000", "G05", 1, 1.0, 1, 2);
        let s = read_status(text.as_bytes()).unwrap();
        assert_eq!(s[0].t, GpsTime::from_week_tow_ms(2450, 0));
        assert!(s[0].fixed);
        let late = sat("604800.001", "G05", 1, 1.0, 1, 2);
        assert!(read_status(late.as_bytes()).is_err());
    }

    #[test]
    fn merges_forward_and_backward_passes() {
        // synthetic; forward: 10.0 then 11.0, backward: 11.0 then 10.0
        let text = [
            pos("10.000", 1),
            sat("10.000", "R12", 1, 90.0, 0, 1),
            sat("10.000", "G05", 2, 10.0, 1, 1),
            sat("10.000", "G05", 1, 10.0, 1, 0),
            "$CLK,2449,10.000,1,1,0.0\n".to_owned(),
            pos("11.000", 1),
            sat("11.000", "G05", 1, 11.0, 0, 0),
            sat("11.000", "G05", 1, 99.0, 1, 3),
            pos("10.000", 1),
            sat("10.000", "R12", 1, 99.0, 1, 2),
            sat("10.000", "G05", 1, 99.0, 0, 0),
        ]
        .concat();
        let s = read_status(text.as_bytes()).unwrap();
        let got: Vec<_> = s
            .iter()
            .map(|e| {
                let az = e.az_rad.to_degrees().round() as i32;
                (
                    e.t.week_sow().1 as u32,
                    e.sat.to_string(),
                    e.freq,
                    az,
                    e.used,
                    e.fixed,
                )
            })
            .collect();
        let want = [
            (10, "G05", 1, 10, true, false),
            (10, "G05", 2, 10, true, false),
            (10, "R12", 1, 90, true, true),
            (11, "G05", 1, 11, true, true),
        ]
        .map(|(t, s, f, a, u, x)| (t, s.to_owned(), f, a, u, x));
        assert_eq!(got, want);
        assert!((s[0].el_rad - std::f64::consts::FRAC_PI_4).abs() < 1e-15);
    }

    #[test]
    fn bad_line_reports_number_only() {
        let good = sat("10.000", "G05", 1, 1.0, 1, 2);
        for bad in [
            good.replace("G05", "xx7"),
            good.replace("45.0", "secret"),
            good.replace("45.0", "91.0"),
            good.replace("10.000", "-1.0"),
            "$SAT,2449,1.0,G01\n".to_owned(),
        ] {
            let e = read_status(format!("$CLK,x\n{bad}").as_bytes()).unwrap_err();
            assert!(matches!(e, GnssError::Status { line: 2, .. }), "{e}");
            assert!(!e.to_string().contains("secret"));
        }
        assert!(
            read_status("$CLK,\u{fffd}\ngarbage\n".as_bytes())
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            stat_path(Path::new("a/solution.pos")),
            Path::new("a/solution.pos.stat")
        );
    }

    proptest! {
        #[test]
        fn arbitrary_bytes_never_panic(
            head in prop::sample::select(vec!["", "$SAT,", "$SAT,2449,1.0,G05,1,", "$POS,", "$POS,2449,1.0,"]),
            tail in prop::collection::vec(any::<u8>(), 0..300),
        ) {
            let _ = read_status(&[head.as_bytes(), &tail].concat()[..]);
        }
    }
}
