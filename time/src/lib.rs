//! GPST time type and device clock model. See `SPEC.md`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod model;
pub mod tolerance;

pub use model::{ClockModel, FitReport, TiePoint, TimeError, UtcDateTime};

const NS_PER_MS: i64 = 1_000_000;
const NS_PER_S: i64 = 1_000_000_000;
/// Nanoseconds in one GPS week.
pub(crate) const WEEK_NS: i64 = 604_800 * NS_PER_S;

/// GPS time: nanoseconds since 1980-01-06 00:00:00 GPST. Never wraps, so it is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GpsTime(i64);

impl GpsTime {
    /// From nanoseconds since the GPS epoch.
    pub fn from_ns(ns: i64) -> Self {
        Self(ns)
    }

    /// Nanoseconds since the GPS epoch.
    pub fn as_ns(self) -> i64 {
        self.0
    }

    /// From GPS week number and time of week in milliseconds. Saturates on absurd weeks.
    pub fn from_week_tow_ms(week: i64, tow_ms: u32) -> Self {
        Self(
            week.saturating_mul(WEEK_NS)
                .saturating_add(i64::from(tow_ms) * NS_PER_MS),
        )
    }

    /// GPS week and seconds of week (in `[0, 604800)`). The `f64` is for I/O boundaries only.
    pub fn week_sow(self) -> (i64, f64) {
        let sow_ns = self.0.rem_euclid(WEEK_NS);
        (self.0.div_euclid(WEEK_NS), sow_ns as f64 / NS_PER_S as f64)
    }
}

/// Device timestamp: microseconds since power-on, wraps at 2^32 (about 71.6 min), so it has
/// no ordering; use `wrapping_sub` for differences. Not converted to GPST here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeviceTimeUs(pub u32);

/// Unwraps the 32-bit device time into a monotonic `u64` of microseconds. Feed it every
/// timestamp in file order.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeviceClock {
    last: Option<u64>,
}

impl DeviceClock {
    /// New clock; the first value fed is taken as-is.
    pub fn new() -> Self {
        Self::default()
    }

    /// Unwrap `t`: the `u64` with the same low 32 bits nearest to the previous result
    /// (signed wrapping difference, half-range rule). Small backward steps (messages slightly
    /// out of order) stay backward. A backward step that would go below 0 returns `t` as-is
    /// and does not move the reference, so later messages still unwrap correctly.
    /// Precondition: consecutive values fed are less than 2^31 µs (~35.8 min) apart.
    pub fn unwrap(&mut self, t: DeviceTimeUs) -> u64 {
        let Some(last) = self.last else {
            self.last = Some(u64::from(t.0));
            return u64::from(t.0);
        };
        // truncation to the low 32 bits is the point of the wrapping difference
        let diff = t.0.wrapping_sub(last as u32) as i32;
        match last.checked_add_signed(i64::from(diff)) {
            Some(v) => {
                self.last = Some(v);
                v
            }
            None => u64::from(t.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Allowed error of `week_sow` against `tow_ms / 1000`, seconds.
    const SOW_TOL_S: f64 = 1e-9;

    #[test]
    fn epoch_is_zero() {
        let t = GpsTime::from_week_tow_ms(0, 0);
        assert_eq!(t, GpsTime::from_ns(0));
        assert_eq!(t.week_sow(), (0, 0.0));
    }

    #[test]
    fn week_1930() {
        let t = GpsTime::from_week_tow_ms(1930, 18_000);
        assert_eq!(t.as_ns(), (13_510 * 86_400 + 18) * NS_PER_S);
    }

    #[test]
    fn negative_time_floors() {
        let (w, sow) = GpsTime::from_ns(-NS_PER_S).week_sow();
        assert_eq!(w, -1);
        assert!((sow - 604_799.0).abs() < SOW_TOL_S);
    }

    #[test]
    fn clock_crosses_wrap() {
        let mut c = DeviceClock::new();
        assert_eq!(
            c.unwrap(DeviceTimeUs(u32::MAX - 10)),
            u64::from(u32::MAX) - 10
        );
        assert_eq!(c.unwrap(DeviceTimeUs(5)), (1 << 32) + 5);
        assert_eq!(c.unwrap(DeviceTimeUs(1_000)), (1 << 32) + 1_000);
    }

    #[test]
    fn clock_small_backward_step() {
        let mut c = DeviceClock::new();
        assert_eq!(
            c.unwrap(DeviceTimeUs(u32::MAX - 100)),
            u64::from(u32::MAX) - 100
        );
        assert_eq!(c.unwrap(DeviceTimeUs(10)), (1 << 32) + 10);
        // earlier than the last value, still before the wrap: no extra wrap added
        assert_eq!(
            c.unwrap(DeviceTimeUs(u32::MAX - 5)),
            u64::from(u32::MAX) - 5
        );
        assert_eq!(c.unwrap(DeviceTimeUs(20)), (1 << 32) + 20);
    }

    #[test]
    fn clock_never_below_zero() {
        let mut c = DeviceClock::new();
        assert_eq!(c.unwrap(DeviceTimeUs(5)), 5);
        // -10 from 5 would be negative: stays in epoch 0
        assert_eq!(
            c.unwrap(DeviceTimeUs(u32::MAX - 4)),
            u64::from(u32::MAX) - 4
        );
        // the reference stays at 5: the next message is not pushed into the next epoch
        assert_eq!(c.unwrap(DeviceTimeUs(20)), 20);
    }

    proptest! {
        #[test]
        fn unwrap_reproduces(
            start in 0u64..(1 << 32),
            steps in proptest::collection::vec(
                prop_oneof![9 => 1i64..(1 << 31), 1 => -999i64..0],
                1..200,
            ),
        ) {
            let mut c = DeviceClock::new();
            let mut x = start;
            prop_assert_eq!(c.unwrap(DeviceTimeUs(x as u32)), x);
            for s in steps {
                x = x.checked_add_signed(s).unwrap_or(x);
                prop_assert_eq!(c.unwrap(DeviceTimeUs(x as u32)), x);
            }
        }

        #[test]
        fn week_tow_roundtrip(week in 0i64..5000, tow_ms in 0u32..604_800_000) {
            let (w, sow) = GpsTime::from_week_tow_ms(week, tow_ms).week_sow();
            prop_assert_eq!(w, week);
            prop_assert!((sow - f64::from(tow_ms) / 1000.0).abs() <= SOW_TOL_S);
        }
    }
}
