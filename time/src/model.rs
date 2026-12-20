//! UTC date handling and the device clock to GPST model.

use std::fmt;

use crate::tolerance::{
    CLOCK_MAX_OUTLIER_PERCENT, CLOCK_TIE_RESIDUAL_NS, LEAP_INTEGER_TOLERANCE_NS,
};
use crate::{GpsTime, NS_PER_MS, NS_PER_S, WEEK_NS};

/// Days from 1970-01-01 to the GPS epoch 1980-01-06.
const GPS_EPOCH_DAYS_FROM_UNIX: i64 = 3657;
/// Largest plausible GPST - UTC, seconds (sanity bound; real value is 18 s since 2017).
const MAX_LEAP_S: i64 = 60;

/// UTC calendar date and time as reported by the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtcDateTime {
    /// Year, 1980 or later.
    pub year: u16,
    /// Month 1..=12.
    pub month: u8,
    /// Day of month.
    pub day: u8,
    /// Hour 0..=23.
    pub hour: u8,
    /// Minute 0..=59.
    pub minute: u8,
    /// Second 0..=60 (60 is a leap second).
    pub second: u8,
    /// Nanosecond 0..1e9.
    pub nanosecond: u32,
}

fn is_leap_year(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

fn days_in_month(y: i64, m: u8) -> u8 {
    match m {
        2 if is_leap_year(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1..=12).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl UtcDateTime {
    /// UTC nanoseconds since the GPS epoch, counted as `days*86400 + h*3600 + m*60 + s`
    /// (no leap seconds inserted). `second = 60` therefore lands on the value of the next
    /// second: the leap-second instant.
    fn epoch_ns(&self) -> Result<i64, &'static str> {
        let year = i64::from(self.year);
        // upper bound keeps i64 nanoseconds far from overflow on corrupt input
        if !(1980..=2200).contains(&self.year) {
            return Err("year not in 1980..=2200");
        }
        if !(1..=12).contains(&self.month) {
            return Err("month not in 1..=12");
        }
        if self.day < 1 || self.day > days_in_month(year, self.month) {
            return Err("day not valid for the month");
        }
        if self.hour >= 24 {
            return Err("hour not in 0..=23");
        }
        if self.minute >= 60 {
            return Err("minute not in 0..=59");
        }
        if self.second > 60 {
            return Err("second not in 0..=60");
        }
        if i64::from(self.nanosecond) >= NS_PER_S {
            return Err("nanosecond not below 1e9");
        }
        let days = days_from_civil(year, i64::from(self.month), i64::from(self.day))
            - GPS_EPOCH_DAYS_FROM_UNIX;
        let secs = days * 86_400
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second);
        Ok(secs * NS_PER_S + i64::from(self.nanosecond))
    }
}

impl GpsTime {
    /// GPST of a UTC date and time: UTC + `leap_seconds` (GPST - UTC). Err when the date is invalid.
    pub fn from_utc(utc: &UtcDateTime, leap_seconds: i64) -> Result<GpsTime, &'static str> {
        let ns = utc.epoch_ns()?;
        leap_seconds
            .checked_mul(NS_PER_S)
            .and_then(|l| ns.checked_add(l))
            .map(GpsTime::from_ns)
            .ok_or("leap seconds out of range")
    }
}

/// One pairing of device time with the device's own UTC and GPS time of week.
/// Only points that passed the status check belong here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TiePoint {
    /// Unwrapped device time, microseconds.
    pub device_us: u64,
    /// UTC at that instant.
    pub utc: UtcDateTime,
    /// GPS time of week at that instant, milliseconds.
    pub gps_tow_ms: u32,
}

/// Why a fit failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeError {
    /// No tie points given.
    NoTiePoints,
    /// More outliers than `CLOCK_MAX_OUTLIER_PERCENT` allows (drift, bad clock).
    TooManyOutliers {
        /// Tie points within tolerance.
        used: usize,
        /// Tie points rejected.
        outliers: usize,
    },
    /// GPST - UTC is not a whole number of seconds, is out of range, or differs between points.
    InconsistentLeap {
        /// Device time of the offending point, microseconds.
        device_us: u64,
        /// GPST - UTC found, nanoseconds.
        leap_ns: i64,
    },
    /// A tie point holds an impossible date, time, or TOW.
    InvalidUtc {
        /// Device time of the offending point, microseconds.
        device_us: u64,
        /// What is wrong.
        reason: &'static str,
    },
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTiePoints => write!(f, "no time tie points"),
            Self::TooManyOutliers { used, outliers } => write!(
                f,
                "too many outlier tie points: {outliers} rejected, {used} used"
            ),
            Self::InconsistentLeap { device_us, leap_ns } => write!(
                f,
                "inconsistent leap seconds at device time {device_us} us: GPST - UTC = {leap_ns} ns"
            ),
            Self::InvalidUtc { device_us, reason } => {
                write!(
                    f,
                    "invalid UTC tie point at device time {device_us} us: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for TimeError {}

/// Result summary of [`ClockModel::fit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FitReport {
    /// Tie points given.
    pub tie_points: usize,
    /// Tie points within tolerance.
    pub used: usize,
    /// Tie points rejected.
    pub outliers: usize,
    /// Largest |residual| over the used points, nanoseconds.
    pub max_abs_residual_ns: i64,
    /// GPST - UTC, whole seconds, common to all points.
    pub leap_seconds: i64,
}

/// Device microseconds to GPST: `gps = device_us * 1000 + offset`, rate fixed at 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockModel {
    offset_ns: i64,
    report: FitReport,
}

/// Full GPST (ns since GPS epoch) of a tie point and its whole-second leap.
/// GPST of a tie point and the GPST - UTC difference in ns (not yet checked).
fn gps_and_leap(t: &TiePoint) -> Result<(i64, i64), TimeError> {
    let bad = |reason| TimeError::InvalidUtc {
        device_us: t.device_us,
        reason,
    };
    let u = t.utc.epoch_ns().map_err(bad)?;
    if i64::from(t.gps_tow_ms) * NS_PER_MS >= WEEK_NS {
        return Err(bad("GPS time of week not below 604800000 ms"));
    }
    let tow_ns = i64::from(t.gps_tow_ms) * NS_PER_MS;
    let w0 = u.div_euclid(WEEK_NS);
    // pick the week that puts GPST nearest to UTC (they differ by seconds, far below half a week)
    let g = (w0 - 1..=w0 + 1)
        .map(|w| w * WEEK_NS + tow_ns)
        .min_by_key(|g| g.abs_diff(u))
        .unwrap_or(u);
    Ok((g, g - u))
}

/// Whole seconds nearest to `ns`.
fn round_s(ns: i64) -> i64 {
    (ns + NS_PER_S / 2).div_euclid(NS_PER_S)
}

/// True when `outliers` out of `total` is more than the allowed share.
fn too_many(outliers: usize, total: usize) -> bool {
    outliers.saturating_mul(100) > total.saturating_mul(CLOCK_MAX_OUTLIER_PERCENT)
}

impl ClockModel {
    /// Fit the offset from tie points: median of `GPST - device time`, then reject points
    /// whose residual exceeds `CLOCK_TIE_RESIDUAL_NS`. The GPS week is chosen per point as the
    /// one nearest to the UTC date, so no leap-second table is needed.
    pub fn fit(ties: &[TiePoint]) -> Result<Self, TimeError> {
        if ties.is_empty() {
            return Err(TimeError::NoTiePoints);
        }
        // A tie that cannot be converted counts as an outlier; it only fails the fit when no
        // tie is valid, so one corrupted UTC_TIME never sinks a flight.
        let mut offsets = Vec::with_capacity(ties.len());
        let mut leaps_ns = Vec::with_capacity(ties.len());
        let mut first_err = None;
        for t in ties {
            let point = gps_and_leap(t).and_then(|(g, leap_ns)| {
                i64::try_from(t.device_us)
                    .ok()
                    .and_then(|d| d.checked_mul(1000))
                    .and_then(|dev_ns| g.checked_sub(dev_ns))
                    .map(|o| (o, leap_ns))
                    .ok_or(TimeError::InvalidUtc {
                        device_us: t.device_us,
                        reason: "device time out of range",
                    })
            });
            match point {
                Ok((o, leap_ns)) => {
                    offsets.push(o);
                    leaps_ns.push(leap_ns);
                }
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        if offsets.is_empty() {
            return Err(first_err.unwrap_or(TimeError::NoTiePoints));
        }
        // lower middle element for even counts: deterministic
        let median = |v: &[i64]| {
            let mut s = v.to_vec();
            s.sort_unstable();
            s.get((s.len() - 1) / 2)
                .copied()
                .ok_or(TimeError::NoTiePoints)
        };
        let leap = median(&leaps_ns.iter().map(|&l| round_s(l)).collect::<Vec<_>>())?;
        // shortcut: a leap second inside the flight fails the fit when more than 1% of ties carry
        // the other value; fewer are dropped as outliers. Handle it if real data ever has one.
        let other_leap = leaps_ns.iter().position(|&l| round_s(l) != leap);
        let n_other = leaps_ns.iter().filter(|&&l| round_s(l) != leap).count();
        if !(0..=MAX_LEAP_S).contains(&leap) || too_many(n_other, ties.len()) {
            let i = other_leap.unwrap_or(0);
            return Err(TimeError::InconsistentLeap {
                device_us: ties.get(i).map_or(0, |t| t.device_us),
                leap_ns: leaps_ns.get(i).copied().unwrap_or(leap * NS_PER_S),
            });
        }
        let offset_ns = median(&offsets)?;
        let mut used = 0usize;
        let mut max_abs = 0i64;
        for (o, l) in offsets.iter().zip(&leaps_ns) {
            let r = i64::try_from(o.abs_diff(offset_ns)).unwrap_or(i64::MAX);
            // a tie is used only if its leap is the whole-second value and its clock residual is small
            if (l - leap * NS_PER_S).abs() <= LEAP_INTEGER_TOLERANCE_NS
                && r <= CLOCK_TIE_RESIDUAL_NS
            {
                used += 1;
                max_abs = max_abs.max(r);
            }
        }
        let outliers = ties.len() - used;
        if too_many(outliers, ties.len()) {
            return Err(TimeError::TooManyOutliers { used, outliers });
        }
        Ok(Self {
            offset_ns,
            report: FitReport {
                tie_points: ties.len(),
                used,
                outliers,
                max_abs_residual_ns: max_abs,
                leap_seconds: leap,
            },
        })
    }

    /// GPST of a device time (unwrapped, microseconds). Saturates outside the `i64` range.
    pub fn gps(&self, device_us: u64) -> GpsTime {
        let dev_ns = i64::try_from(device_us)
            .unwrap_or(i64::MAX)
            .saturating_mul(1000);
        GpsTime::from_ns(dev_ns.saturating_add(self.offset_ns))
    }

    /// Fit summary.
    pub fn report(&self) -> &FitReport {
        &self.report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Inverse of `days_from_civil`.
    fn civil_from_days(z: i64) -> (i64, u8, u8) {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        (y, m as u8, d as u8)
    }

    /// Tie whose GPST is `g` ns, with `leap` s between GPST and UTC and `tow_err_ms` added to TOW.
    fn tie(device_us: u64, g: i64, leap: i64, tow_err_ms: i64) -> TiePoint {
        let u = g - leap * NS_PER_S;
        let secs = u.div_euclid(NS_PER_S);
        let days = secs.div_euclid(86_400) + GPS_EPOCH_DAYS_FROM_UNIX;
        let sod = secs.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        TiePoint {
            device_us,
            utc: UtcDateTime {
                year: y as u16,
                month: m,
                day: d,
                hour: (sod / 3600) as u8,
                minute: (sod % 3600 / 60) as u8,
                second: (sod % 60) as u8,
                nanosecond: u.rem_euclid(NS_PER_S) as u32,
            },
            gps_tow_ms: ((g.rem_euclid(WEEK_NS) / NS_PER_MS + tow_err_ms) as u32),
        }
    }

    fn series(base_g: i64, leap: i64, n: i64) -> Vec<TiePoint> {
        (0..n)
            .map(|i| tie(1_000_000 * i as u64, base_g + i * NS_PER_S, leap, 0))
            .collect()
    }

    fn day_g(y: u16, m: u8, d: u8, leap: i64) -> i64 {
        (days_from_civil(i64::from(y), i64::from(m), i64::from(d)) - GPS_EPOCH_DAYS_FROM_UNIX)
            * 86_400
            * NS_PER_S
            + leap * NS_PER_S
    }

    #[test]
    fn epoch() {
        let t = TiePoint {
            device_us: 0,
            utc: UtcDateTime {
                year: 1980,
                month: 1,
                day: 6,
                hour: 0,
                minute: 0,
                second: 0,
                nanosecond: 0,
            },
            gps_tow_ms: 0,
        };
        let m = ClockModel::fit(&[t]).unwrap();
        assert_eq!(m.gps(0), GpsTime::from_ns(0));
        assert_eq!(m.report().leap_seconds, 0);
        assert_eq!(m.gps(0).week_sow(), (0, 0.0));
    }

    #[test]
    fn known_leaps() {
        for (y, mo, d, leap) in [(2026, 11, 26, 18), (2010, 6, 15, 15)] {
            let g = day_g(y, mo, d, leap) + 3600 * NS_PER_S;
            let m = ClockModel::fit(&series(g, leap, 5)).unwrap();
            assert_eq!(m.report().leap_seconds, leap);
            assert_eq!(m.gps(2_000_000).as_ns(), g + 2 * NS_PER_S);
        }
    }

    #[test]
    fn hand_checked_2017() {
        let t = TiePoint {
            device_us: 7_000_000,
            utc: UtcDateTime {
                year: 2017,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
                nanosecond: 0,
            },
            gps_tow_ms: 18_000,
        };
        let m = ClockModel::fit(&[t]).unwrap();
        assert_eq!(m.report().leap_seconds, 18);
        assert_eq!(m.gps(7_000_000), GpsTime::from_week_tow_ms(1930, 18_000));
    }

    #[test]
    fn from_utc_2017() {
        let mut u = UtcDateTime {
            year: 2017,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
        };
        assert_eq!(
            GpsTime::from_utc(&u, 18),
            Ok(GpsTime::from_week_tow_ms(1930, 18_000))
        );
        u.month = 13;
        assert!(GpsTime::from_utc(&u, 18).is_err());
    }

    #[test]
    fn week_rollover() {
        // 2017-01-07 is a Saturday; +18 s crosses into GPS week 1931
        let t = TiePoint {
            device_us: 0,
            utc: UtcDateTime {
                year: 2017,
                month: 1,
                day: 7,
                hour: 23,
                minute: 59,
                second: 50,
                nanosecond: 0,
            },
            gps_tow_ms: 8_000,
        };
        let m = ClockModel::fit(&[t]).unwrap();
        assert_eq!(m.report().leap_seconds, 18);
        assert_eq!(m.gps(0), GpsTime::from_week_tow_ms(1931, 8_000));
    }

    #[test]
    fn second_60_accepted() {
        // 2016-12-31 23:59:60 UTC = GPS 2017-01-01 00:00:17 (week 1930, TOW 17 s), leap 17 there
        let t = TiePoint {
            device_us: 0,
            utc: UtcDateTime {
                year: 2016,
                month: 12,
                day: 31,
                hour: 23,
                minute: 59,
                second: 60,
                nanosecond: 0,
            },
            gps_tow_ms: 17_000,
        };
        let m = ClockModel::fit(&[t]).unwrap();
        assert_eq!(m.report().leap_seconds, 17);
        assert_eq!(m.gps(0), GpsTime::from_week_tow_ms(1930, 17_000));
    }

    #[test]
    fn outlier_is_dropped() {
        let base = day_g(2026, 12, 19, 18) + 9_000 * NS_PER_S;
        let mut ties = series(base, 18, 200);
        ties.push(tie(200_000_000, base + 200 * NS_PER_S, 18, 1));
        let m = ClockModel::fit(&ties).unwrap();
        let r = m.report();
        assert_eq!((r.tie_points, r.used, r.outliers), (201, 200, 1));
        assert_eq!(r.max_abs_residual_ns, 0);
        for i in 0..200 {
            assert_eq!(m.gps(i as u64 * 1_000_000).as_ns(), base + i * NS_PER_S);
        }
    }

    #[test]
    fn large_tow_glitch_is_outlier_even_first() {
        let base = day_g(2026, 12, 19, 18) + 9_000 * NS_PER_S;
        for err_ms in [5, -300] {
            let mut ties = vec![tie(0, base, 18, err_ms)];
            ties.extend(series(base, 18, 200).into_iter().skip(1));
            ties.push(tie(200_000_000, base + 200 * NS_PER_S, 18, 0));
            let m = ClockModel::fit(&ties).unwrap();
            let r = m.report();
            assert_eq!((r.used, r.outliers, r.leap_seconds), (200, 1, 18));
            assert_eq!(m.gps(0).as_ns(), base);
        }
    }

    #[test]
    fn invalid_tie_among_good_is_outlier() {
        let base = day_g(2026, 12, 19, 18) + 9_000 * NS_PER_S;
        let mut ties = series(base, 18, 200);
        let mut bad = tie(200_000_000, base + 200 * NS_PER_S, 18, 0);
        bad.utc.month = 13;
        ties.insert(0, bad);
        let r = ClockModel::fit(&ties).unwrap().report().clone();
        assert_eq!((r.tie_points, r.used, r.outliers), (201, 200, 1));
    }

    #[test]
    fn drift_fails() {
        let base = day_g(2026, 12, 19, 18);
        let ties: Vec<_> = (0..2000)
            .map(|i| tie(1_000_010 * i as u64, base + i * NS_PER_S, 18, 0))
            .collect();
        assert!(matches!(
            ClockModel::fit(&ties),
            Err(TimeError::TooManyOutliers { .. })
        ));
    }

    #[test]
    fn mixed_leap_fails() {
        let base = day_g(2017, 1, 1, 18) + 3600 * NS_PER_S;
        let mut ties = series(base, 18, 3);
        ties.push(tie(3_000_000, base + 3 * NS_PER_S, 17, 0));
        assert!(matches!(
            ClockModel::fit(&ties),
            Err(TimeError::InconsistentLeap {
                device_us: 3_000_000,
                ..
            })
        ));
    }

    #[test]
    fn empty_and_invalid() {
        assert_eq!(ClockModel::fit(&[]), Err(TimeError::NoTiePoints));
        let good = tie(5, day_g(2026, 12, 19, 18), 18, 0);
        let mut cases = Vec::new();
        let mut t = good;
        t.utc.month = 13;
        cases.push(t);
        let mut t = good;
        t.utc.month = 4;
        t.utc.day = 31;
        cases.push(t);
        let mut t = good;
        t.utc.year = 2023;
        t.utc.month = 2;
        t.utc.day = 29;
        cases.push(t);
        let mut t = good;
        t.gps_tow_ms = 604_800_000;
        cases.push(t);
        let mut t = good;
        t.utc.year = u16::MAX;
        cases.push(t);
        for t in cases {
            assert!(
                matches!(
                    ClockModel::fit(&[t]),
                    Err(TimeError::InvalidUtc { device_us: 5, .. })
                ),
                "{t:?}"
            );
        }
        let mut leap_day = good;
        leap_day.utc = UtcDateTime {
            year: 2024,
            month: 2,
            day: 29,
            ..good.utc
        };
        assert!(leap_day.utc.epoch_ns().is_ok());
    }

    proptest! {
        #[test]
        fn fit_reproduces_clean_ties(
            week in 100i64..3000,
            tow0_ms in 0i64..500_000_000,
            dev0 in 0u64..(1 << 40),
            n in 100usize..500,
            bad in proptest::collection::vec((0usize..500, proptest::bool::ANY), 0..5),
        ) {
            let g0 = week * WEEK_NS + tow0_ms * NS_PER_MS;
            let mut flagged = vec![false; n];
            let mut errs = vec![0i64; n];
            for (i, up) in bad.into_iter().take(n / 100) {
                let i = i % n;
                flagged[i] = true;
                errs[i] = if up { 1 } else { -1 };
            }
            let ties: Vec<_> = (0..n)
                .map(|i| {
                    let k = i as i64;
                    tie(dev0 + 1_000_000 * i as u64, g0 + k * NS_PER_S, 18, errs[i])
                })
                .collect();
            let outliers = flagged.iter().filter(|f| **f).count();
            let m = ClockModel::fit(&ties).unwrap();
            prop_assert_eq!(m.report().outliers, outliers);
            prop_assert_eq!(m.report().used, n - outliers);
            for (i, t) in ties.iter().enumerate() {
                if !flagged[i] {
                    prop_assert_eq!(m.gps(t.device_us).as_ns(), g0 + i as i64 * NS_PER_S);
                }
            }
        }
    }
}
