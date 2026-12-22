//! Survey lines from the EKF trajectory: straight, fast stretches of flight.
//!
//! Sensitive data: only times leave this module; `Debug` of `SurveyLine` shows times.
use rustation_time::GpsTime;

use crate::frame::{Ecef, Ned, Rot, Vec3};
use crate::tolerance::{
    LINE_HEADING_RAD, LINE_MIN_DURATION_S, LINE_MIN_SPEED_MPS, LINE_PARALLEL_RAD, MAX_GAP_NS,
};
use crate::trajectory::Trajectory;
use crate::wgs84::ecef_to_geodetic;

/// Velocity is the position change over the first sample at least this far ahead, seconds. Method
/// constant (smooths 50 Hz EKF noise), not a tolerance.
const LINE_VELOCITY_BASE_S: f64 = 1.0;
const NS_PER_S: f64 = 1e9;

/// One survey line: first and last sample time of a straight stretch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurveyLine {
    pub t0: GpsTime,
    pub t1: GpsTime,
}

impl SurveyLine {
    /// Normalised time in the line: -0.5 at the start, +0.5 at the end (linear outside).
    /// 0 for a line without duration (never produced by `survey_lines`, which keeps lines >= 20 s).
    pub fn tau(&self, t: GpsTime) -> f64 {
        let span = self.t1.as_ns() - self.t0.as_ns();
        if span <= 0 {
            return 0.0;
        }
        (t.as_ns() - self.t0.as_ns()) as f64 / span as f64 - 0.5
    }
}

/// North and east velocity (m/s) at each sample; `None` when no sample lies at least 1 s ahead, or
/// the stretch to it holds a gap longer than `MAX_GAP_NS`.
fn velocities(traj: &Trajectory) -> Vec<Option<(f64, f64)>> {
    let s = traj.samples();
    // bad_before[k] = number of gaps > MAX_GAP_NS among the pairs (0,1)..(k-1,k)
    let mut bad_before = Vec::with_capacity(s.len());
    let mut bad = 0usize;
    for (k, w) in s.iter().enumerate() {
        if k > 0 && w.t.as_ns() - s[k - 1].t.as_ns() > MAX_GAP_NS {
            bad += 1;
        }
        bad_before.push(bad);
    }
    let base_ns = (LINE_VELOCITY_BASE_S * NS_PER_S) as i64;
    let mut j = 0;
    s.iter()
        .enumerate()
        .map(|(i, a)| {
            j = j.max(i);
            while s
                .get(j)
                .is_some_and(|b| b.t.as_ns() - a.t.as_ns() < base_ns)
            {
                j += 1;
            }
            let b = s.get(j)?;
            if bad_before.get(j)? != bad_before.get(i)? {
                return None;
            }
            let dt = (b.t.as_ns() - a.t.as_ns()) as f64 / NS_PER_S;
            let g = ecef_to_geodetic(&a.position);
            // R_ne^T maps ECEF to NED: the Rot<Ne,Ecef> inverse
            let v: Vec3<Ned> = Rot::<Ned, Ecef>::at(g.lat_rad, g.lon_rad).inverse()
                * Vec3::new(
                    (b.position.x() - a.position.x()) / dt,
                    (b.position.y() - a.position.y()) / dt,
                    (b.position.z() - a.position.z()) / dt,
                );
            Some((v.x(), v.y()))
        })
        .collect()
}

/// What the aircraft does during a `FlightSegment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    Survey,
    Turn,
    Transit,
}

/// One piece of the flight; consecutive segments share their boundary time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlightSegment {
    pub t0: GpsTime,
    pub t1: GpsTime,
    pub kind: SegmentKind,
}

/// The whole span of a trajectory cut into survey lines (exactly `survey_lines`), turns (between two
/// straight stretches) and transit (other straight stretches, and everything before the first and
/// after the last one). No segment has zero length, so a single-sample trajectory gives none.
pub fn flight_segments(traj: &Trajectory) -> Vec<FlightSegment> {
    let survey = survey_lines(traj);
    let (mut at, end) = traj.span();
    let mut out = Vec::new();
    let mut push = |t1: GpsTime, kind: SegmentKind| {
        if t1 > at {
            out.push(FlightSegment { t0: at, t1, kind });
            at = t1;
        }
    };
    for (i, (line, _)) in segments(traj).iter().enumerate() {
        push(
            line.t0,
            if i == 0 {
                SegmentKind::Transit
            } else {
                SegmentKind::Turn
            },
        );
        let kind = if survey.contains(line) {
            SegmentKind::Survey
        } else {
            SegmentKind::Transit
        };
        push(line.t1, kind);
    }
    push(end, SegmentKind::Transit);
    out
}

struct Segment {
    t0: GpsTime,
    t_last: GpsTime,
    /// Sum of unit heading vectors (north, east): points along the mean heading.
    sum: (f64, f64),
}

/// Survey lines of a trajectory, in time order: the straight segments (see `segments`) parallel to the
/// flight's main axis within `LINE_PARALLEL_RAD`. The main axis is the segment heading whose
/// parallel segments (out-and-back counts as parallel) hold the most flight time, ties to the
/// earliest; transit and cross legs off that axis are dropped. A mode, not a mean: a flight with two
/// blocks at right angles would average to a meaningless axis.
///
/// shortcut: one axis per flight, so lines of a second block at another angle are dropped; upgrade
/// to per-block axes when such flights must be adjusted as a whole.
pub fn survey_lines(traj: &Trajectory) -> Vec<SurveyLine> {
    let segs = segments(traj);
    let dur = |l: &SurveyLine| l.t1.as_ns() - l.t0.as_ns();
    let support = |axis: f64| -> i64 {
        segs.iter()
            .filter(|(_, h)| parallel(*h, axis))
            .map(|(l, _)| dur(l))
            .sum()
    };
    let mut best: Option<(f64, i64)> = None;
    for &(_, h) in &segs {
        let s = support(h);
        if best.is_none_or(|(_, b)| s > b) {
            best = Some((h, s));
        }
    }
    let Some((mode, _)) = best else {
        return Vec::new();
    };
    // refine: duration-weighted axial mean of the mode's parallel segments, so an edge segment of the
    // cluster does not shift the window
    let (mut sx, mut sy) = (0.0, 0.0);
    for (l, h) in segs.iter().filter(|(_, h)| parallel(*h, mode)) {
        let w = dur(l) as f64;
        sx += w * (2.0 * h).cos();
        sy += w * (2.0 * h).sin();
    }
    let axis = sy.atan2(sx) / 2.0;
    segs.into_iter()
        .filter(|(_, h)| parallel(*h, axis))
        .map(|(l, _)| l)
        .collect()
}

/// Whether two headings (radians) lie on the same axis within `LINE_PARALLEL_RAD`, either direction.
fn parallel(a: f64, b: f64) -> bool {
    let d = 2.0 * (a - b);
    // axial difference in [0, pi/2]
    d.sin().atan2(d.cos()).abs() / 2.0 <= LINE_PARALLEL_RAD
}

/// Straight segments of a trajectory with their mean heading (radians from north to east), in time
/// order, single pass.
///
/// A line starts at a sample with horizontal speed >= `LINE_MIN_SPEED_MPS` and ends when the speed
/// drops below it, the heading differs from the line's mean heading by more than `LINE_HEADING_RAD`,
/// or the trajectory has a gap longer than `MAX_GAP_NS`. After a heading break the next line starts at
/// that same sample. Segments shorter than `LINE_MIN_DURATION_S` are dropped. Heading is measured
/// from north towards east.
fn segments(traj: &Trajectory) -> Vec<(SurveyLine, f64)> {
    let s = traj.samples();
    let mut lines = Vec::new();
    let mut seg: Option<Segment> = None;
    let close = |seg: &mut Option<Segment>, lines: &mut Vec<(SurveyLine, f64)>| {
        if let Some(g) = seg.take()
            && (g.t_last.as_ns() - g.t0.as_ns()) as f64 / NS_PER_S >= LINE_MIN_DURATION_S
        {
            let line = SurveyLine {
                t0: g.t0,
                t1: g.t_last,
            };
            lines.push((line, g.sum.1.atan2(g.sum.0)));
        }
    };
    for (i, v) in velocities(traj).into_iter().enumerate() {
        let Some(sample) = s.get(i) else { break };
        let fast = v.filter(|&(n, e)| n.hypot(e) >= LINE_MIN_SPEED_MPS);
        let Some((n, e)) = fast else {
            close(&mut seg, &mut lines);
            continue;
        };
        let speed = n.hypot(e);
        let u = (n / speed, e / speed);
        // a gap needs no check here: `velocities` is None just before it, which closes the line
        if let Some(g) = &seg {
            // angle between u and the mean direction, atan2(cross, dot): no wraparound
            let cross = g.sum.0 * u.1 - g.sum.1 * u.0;
            let dot = g.sum.0 * u.0 + g.sum.1 * u.1;
            if cross.atan2(dot).abs() > LINE_HEADING_RAD {
                close(&mut seg, &mut lines);
            }
        }
        let g = seg.get_or_insert(Segment {
            t0: sample.t,
            t_last: sample.t,
            sum: (0.0, 0.0),
        });
        g.sum = (g.sum.0 + u.0, g.sum.1 + u.1);
        g.t_last = sample.t;
    }
    close(&mut seg, &mut lines);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Body;
    use crate::trajectory::Sample;
    use crate::wgs84::Geodetic;

    const STEP_MS: i64 = 20;
    // synthetic place, not a real flight
    const LAT0: f64 = 10.0;
    const LON0: f64 = 20.0;
    const EARTH_R: f64 = 6.371e6;

    /// 50 Hz trajectory from legs (seconds, heading degrees from north, speed m/s), flat-earth.
    fn traj(legs: &[(f64, f64, f64)]) -> Trajectory {
        let (mut n, mut e, mut ms) = (0.0_f64, 0.0_f64, 0_i64);
        let mut out = Vec::new();
        let mut push = |n: f64, e: f64, ms: i64| {
            let g = Geodetic {
                lat_rad: LAT0.to_radians() + n / EARTH_R,
                lon_rad: LON0.to_radians() + e / (EARTH_R * LAT0.to_radians().cos()),
                h_m: 100.0,
            };
            out.push(Sample {
                t: GpsTime::from_ns(1_000_000_000_000_000_000 + ms * 1_000_000),
                position: g.to_ecef(),
                attitude: Rot::<Body, Ned>::from_rpy(0.0, 0.0, 0.0),
            });
        };
        push(n, e, ms);
        for &(secs, head_deg, speed) in legs {
            let (sh, ch) = head_deg.to_radians().sin_cos();
            for _ in 0..(secs * 1000.0) as i64 / STEP_MS {
                n += speed * ch * STEP_MS as f64 / 1e3;
                e += speed * sh * STEP_MS as f64 / 1e3;
                ms += STEP_MS;
                push(n, e, ms);
            }
        }
        Trajectory::from_samples(out).unwrap()
    }

    fn secs(l: &SurveyLine) -> (f64, f64) {
        let t0 = 1_000_000_000_000_000_000_i64;
        (
            (l.t0.as_ns() - t0) as f64 / 1e9,
            (l.t1.as_ns() - t0) as f64 / 1e9,
        )
    }

    #[test]
    fn east_heading_is_plus_90_degrees() {
        let v = velocities(&traj(&[(5.0, 90.0, 5.0)]));
        let (n, e) = v[10].unwrap();
        assert!(n.abs() < 0.05 && (e - 5.0).abs() < 0.05);
        assert!((e.atan2(n).to_degrees() - 90.0).abs() < 1.0);
        let (n, e) = velocities(&traj(&[(5.0, 0.0, 5.0)]))[10].unwrap();
        assert!((n - 5.0).abs() < 0.05 && e.abs() < 0.05);
    }

    #[test]
    fn out_and_back_gives_two_lines() {
        // the last second of a trajectory has no forward velocity, so a line ends up to 1 s early
        let lines = survey_lines(&traj(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]));
        assert_eq!(lines.len(), 2);
        let (a, b) = (secs(&lines[0]), secs(&lines[1]));
        assert!(a.0.abs() < 1e-9 && (a.1 - 60.0).abs() < 1.0, "{a:?}");
        assert!(
            (b.0 - 60.0).abs() < 1.0 && (b.1 - 120.0).abs() < 1.5,
            "{b:?}"
        );
    }

    #[test]
    fn standing_still_or_slow_gives_none() {
        assert!(survey_lines(&traj(&[(60.0, 0.0, 0.0)])).is_empty());
        assert!(survey_lines(&traj(&[(60.0, 0.0, 2.0)])).is_empty());
    }

    #[test]
    fn short_line_is_dropped() {
        assert!(survey_lines(&traj(&[(15.0, 0.0, 5.0)])).is_empty());
        let lines = survey_lines(&traj(&[
            (10.0, 0.0, 0.0),
            (30.0, 0.0, 5.0),
            (10.0, 0.0, 0.0),
        ]));
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn gentle_drift_stays_one_line() {
        // 40 s at 0 deg then 40 s at 5 deg: stays within 10 degrees of the mean
        assert_eq!(
            survey_lines(&traj(&[(40.0, 0.0, 5.0), (40.0, 5.0, 5.0)])).len(),
            1
        );
    }

    #[test]
    fn heading_step_splits_or_ends_the_line() {
        // 15 degree step: both parts long enough, two lines; the second starts at the break
        let segs = segments(&traj(&[(40.0, 0.0, 5.0), (40.0, 15.0, 5.0)]));
        assert_eq!(segs.len(), 2);
        assert!(segs[1].0.t0 > segs[0].0.t1);
        // remainder of 15 s is dropped: one segment
        assert_eq!(
            segments(&traj(&[(40.0, 0.0, 5.0), (15.0, 15.0, 5.0)])).len(),
            1
        );
        // heading across north (358 -> 2 degrees) is a 4 degree change, not 356
        assert_eq!(
            survey_lines(&traj(&[(40.0, 358.0, 5.0), (40.0, 2.0, 5.0)])).len(),
            1
        );
    }

    #[test]
    fn legs_off_the_main_axis_are_dropped() {
        // three out-and-back survey legs (N/S), a cross leg (E) and a transit 8 degrees off the axis
        let lines = survey_lines(&traj(&[
            (60.0, 0.0, 5.0),
            (40.0, 90.0, 5.0),
            (60.0, 180.0, 5.0),
            (40.0, 188.0, 0.0),
            (30.0, 188.0, 5.0),
            (30.0, 0.0, 0.0),
            (60.0, 0.0, 5.0),
        ]));
        assert_eq!(lines.len(), 3);
        // a second block at right angles with less flight time does not move the axis
        let lines = survey_lines(&traj(&[
            (60.0, 0.0, 5.0),
            (60.0, 180.0, 5.0),
            (60.0, 0.0, 5.0),
            (50.0, 90.0, 5.0),
            (50.0, 270.0, 5.0),
        ]));
        assert_eq!(lines.len(), 3);
        // the transit leg (heading 188, 8 degrees off) is a segment but not a survey line
        let segs = segments(&traj(&[(60.0, 0.0, 5.0), (30.0, 188.0, 5.0)]));
        assert_eq!(segs.len(), 2);
        assert!((segs[1].1.to_degrees().rem_euclid(360.0) - 188.0).abs() < 1.0);
    }

    #[test]
    fn parallel_is_axial_across_the_wrap() {
        let d = |x: f64| x.to_radians();
        assert!(parallel(d(358.0), d(2.0)));
        assert!(parallel(d(358.0), d(182.0)));
        assert!(parallel(0.0, std::f64::consts::PI));
        assert!(!parallel(0.0, d(6.0)));
        assert!(!parallel(0.0, std::f64::consts::FRAC_PI_2));
        assert!(survey_lines(&traj(&[(60.0, 0.0, 0.0)])).is_empty());
    }

    fn check_cover(t: &Trajectory) -> Vec<FlightSegment> {
        let segs = flight_segments(t);
        let (start, end) = t.span();
        assert_eq!(segs.first().map(|s| s.t0), (start < end).then_some(start));
        assert_eq!(segs.last().map(|s| s.t1), (start < end).then_some(end));
        assert!(segs.iter().all(|s| s.t0 < s.t1));
        assert!(segs.windows(2).all(|w| w[0].t1 == w[1].t0));
        let survey: Vec<SurveyLine> = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::Survey)
            .map(|s| SurveyLine { t0: s.t0, t1: s.t1 })
            .collect();
        assert_eq!(survey, survey_lines(t));
        segs
    }

    #[test]
    fn segments_name_survey_turn_and_transit() {
        use SegmentKind::{Survey, Transit, Turn};
        let segs = check_cover(&traj(&[
            (10.0, 0.0, 0.0),
            (60.0, 0.0, 5.0),
            (10.0, 90.0, 5.0),
            (60.0, 180.0, 5.0),
            (10.0, 0.0, 0.0),
            (30.0, 120.0, 5.0),
            (10.0, 0.0, 0.0),
        ]));
        let kinds: Vec<SegmentKind> = segs.iter().map(|s| s.kind).collect();
        // the last straight stretch is off the main axis: transit
        assert_eq!(
            kinds,
            [Transit, Survey, Turn, Survey, Turn, Transit, Transit]
        );
    }

    #[test]
    fn no_straight_stretch_is_one_transit_and_one_sample_is_nothing() {
        let segs = check_cover(&traj(&[(60.0, 0.0, 0.0)]));
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].kind, SegmentKind::Transit);
        assert!(check_cover(&traj(&[])).is_empty());
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(32))]
        #[test]
        fn segments_cover_the_span_in_order(
            legs in proptest::collection::vec((0.0..50.0_f64, 0.0..360.0_f64, 0.0..8.0_f64), 0..6)
        ) {
            check_cover(&traj(&legs));
        }
    }

    #[test]
    fn gap_ends_a_line() {
        let a = traj(&[(40.0, 0.0, 5.0)]);
        let mut s = a.samples().to_vec();
        // second copy of the same samples shifted 10 s later: 10 s gap, same heading continues
        let shifted: Vec<Sample> = a
            .samples()
            .iter()
            .map(|x| Sample {
                t: GpsTime::from_ns(x.t.as_ns() + 50_000_000_000),
                ..*x
            })
            .collect();
        s.extend(shifted);
        assert_eq!(survey_lines(&Trajectory::from_samples(s).unwrap()).len(), 2);
    }
}
