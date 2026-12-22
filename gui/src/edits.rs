//! What the user changed about the automatic segments of one flight: the range of a line, survey
//! line or transit, and whether a line is processed. No egui. Only times, no positions.
//!
//! An entry is found again by a time inside its automatic segment, not by a number.

use std::sync::Arc;

use rustation_geo::SegmentKind;
use rustation_time::GpsTime;
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;

use crate::track::{Track, TrackSegment};
use crate::yaml;

/// Shortest range a line can be given.
pub const MIN_LINE_NS: i64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    /// The middle of the automatic segment.
    pub at: GpsTime,
    /// `Survey` or `Transit`, when not the automatic one.
    pub kind: Option<SegmentKind>,
    pub start: Option<GpsTime>,
    pub end: Option<GpsTime>,
    /// Not processed.
    pub skip: bool,
}

impl Edit {
    fn empty(&self) -> bool {
        self.kind.is_none() && self.start.is_none() && self.end.is_none() && !self.skip
    }
}

fn plus(t: GpsTime, ns: i64) -> GpsTime {
    GpsTime::from_ns(t.as_ns().saturating_add(ns))
}

/// Where in `edits` the entry of automatic segment `s` is.
fn find(edits: &[Edit], s: &TrackSegment) -> Option<usize> {
    edits.iter().position(|e| s.t0 <= e.at && e.at < s.t1)
}

/// The segments shown: one per automatic segment, at the same index. A segment that an edit
/// left no room for has no duration (and number 0). Survey lines are J1.. in time order and
/// never overlap; turns and transits fill what is between them.
pub fn apply(track: &Track, edits: &[Edit]) -> Track {
    let (first, last) = (track.start(), track.end());
    let mut segments: Vec<TrackSegment> = track.auto.to_vec();
    for s in &mut segments {
        let Some(e) = find(edits, s).map(|i| edits[i]) else {
            continue;
        };
        s.kind = e.kind.unwrap_or(s.kind);
        s.edited = e.kind.is_some() || e.start.is_some() || e.end.is_some();
        s.skip = e.skip && s.kind == SegmentKind::Survey;
        if s.kind == SegmentKind::Survey {
            s.t0 = e.start.unwrap_or(s.t0);
            s.t1 = e.end.unwrap_or(s.t1);
        }
    }
    // the lines first: each starts after the one before it, as the lines file needs
    let mut free = first;
    for s in segments
        .iter_mut()
        .filter(|s| s.kind == SegmentKind::Survey)
    {
        s.t0 = s.t0.max(free).min(last);
        s.t1 = s.t1.min(last).max(s.t0);
        free = plus(s.t1, 1);
    }
    // then each run of other segments between two lines
    let mut i = 0;
    while i < segments.len() {
        if segments[i].kind == SegmentKind::Survey {
            i += 1;
            continue;
        }
        let end = (i..segments.len())
            .find(|&k| segments[k].kind == SegmentKind::Survey)
            .unwrap_or(segments.len());
        let a = i.checked_sub(1).map_or(first, |k| segments[k].t1);
        let b = segments.get(end).map_or(last, |s| s.t0).max(a);
        for (k, s) in segments.iter_mut().enumerate().take(end).skip(i) {
            s.t0 = if k == i { a } else { s.t0.max(a).min(b) };
            s.t1 = if k + 1 == end { b } else { s.t1.max(a).min(b) };
            s.t1 = s.t1.max(s.t0);
        }
        i = end;
    }
    let (mut lines, mut others) = (0u16, 0u16);
    for s in &mut segments {
        let number = if s.kind == SegmentKind::Survey {
            &mut lines
        } else {
            &mut others
        };
        s.number = if s.t1 > s.t0 {
            *number = number.saturating_add(1);
            *number
        } else {
            0
        };
        s.length_m = track.length_between(s.t0, s.t1);
    }
    Track {
        epsg: track.epsg,
        points: Arc::clone(&track.points),
        auto: Arc::clone(&track.auto),
        segments,
    }
}

/// Changes the entry of automatic segment `i`, and drops it when nothing is left of it.
fn change(edits: &mut Vec<Edit>, auto: &[TrackSegment], i: usize, with: impl FnOnce(&mut Edit)) {
    let Some(s) = auto.get(i) else {
        return;
    };
    let at = find(edits, s).unwrap_or_else(|| {
        let middle = s.t0.as_ns() + (s.t1.as_ns() - s.t0.as_ns()) / 2;
        edits.push(Edit {
            at: GpsTime::from_ns(middle),
            kind: None,
            start: None,
            end: None,
            skip: false,
        });
        edits.len() - 1
    });
    with(&mut edits[at]);
    if edits[at].empty() {
        edits.remove(at);
    }
}

/// Sets the range of segment `i`; `None`, or the automatic range, gives that one back.
pub fn set_range(
    edits: &mut Vec<Edit>,
    auto: &[TrackSegment],
    i: usize,
    range: Option<(GpsTime, GpsTime)>,
) {
    let range = range.filter(|&r| auto.get(i).is_some_and(|s| r != (s.t0, s.t1)));
    change(edits, auto, i, |e| {
        e.start = range.map(|r| r.0);
        e.end = range.map(|r| r.1);
    });
}

pub fn set_skip(edits: &mut Vec<Edit>, auto: &[TrackSegment], i: usize, skip: bool) {
    change(edits, auto, i, |e| e.skip = skip);
}

/// Makes segment `i` a survey line, or takes it out of them.
pub fn set_survey(edits: &mut Vec<Edit>, auto: &[TrackSegment], i: usize, survey: bool) {
    let Some(was) = auto.get(i).map(|s| s.kind == SegmentKind::Survey) else {
        return;
    };
    let kind = if survey {
        SegmentKind::Survey
    } else {
        SegmentKind::Transit
    };
    change(edits, auto, i, |e| {
        // a turn stays a turn when it is taken out of the lines again
        e.kind = (survey != was).then_some(kind);
        (e.start, e.end, e.skip) = (None, None, false);
    });
}

/// Everything about segment `i` back to automatic.
pub fn revert(edits: &mut Vec<Edit>, auto: &[TrackSegment], i: usize) {
    if let Some(at) = auto.get(i).and_then(|s| find(edits, s)) {
        edits.remove(at);
    }
}

/// Seconds since 1980-01-06 with 9 decimals, from integer nanoseconds.
fn gps_seconds(t: GpsTime) -> String {
    let ns = t.as_ns();
    format!("{}.{:09}", ns / 1_000_000_000, ns % 1_000_000_000)
}

/// The rows of the `--lines` file: the processed survey lines in time order.
pub fn lines_rows(track: &Track) -> Vec<String> {
    track
        .segments
        .iter()
        .filter(|s| s.kind == SegmentKind::Survey && !s.skip && s.t1 > s.t0)
        .map(|s| format!("{} {}", gps_seconds(s.t0), gps_seconds(s.t1)))
        .collect()
}

/// The range the line at `i` can use: between its neighbour lines, within the flight.
pub fn limits(track: &Track, i: usize) -> (GpsTime, GpsTime) {
    let line = |s: &&TrackSegment| s.kind == SegmentKind::Survey && s.t1 > s.t0;
    let before = track.segments.iter().take(i).rev().find(line);
    let after = track.segments.iter().skip(i + 1).find(line);
    (
        before.map_or(track.start(), |s| plus(s.t1, 1)),
        after.map_or(track.end(), |s| plus(s.t0, -1)),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Start,
    End,
    Body,
}

/// The range after moving `grip` of `from` by `delta_ns`. An end within `snap_ns` of one of
/// `snaps` goes there (the ends of `from` do not attract). The result stays in `limits` and is at
/// least [`MIN_LINE_NS`] long; moving the whole keeps its duration.
pub fn drag(
    grip: Grip,
    from: (GpsTime, GpsTime),
    delta_ns: i64,
    snaps: &[GpsTime],
    snap_ns: i64,
    limits: (GpsTime, GpsTime),
) -> (GpsTime, GpsTime) {
    let (lo, hi) = (limits.0.as_ns(), limits.1.as_ns());
    let (a, b) = (from.0.as_ns(), from.1.as_ns());
    // how far `t` is from the boundary that attracts it
    let pull = |t: i64| {
        snaps
            .iter()
            .filter(|&&s| s != from.0 && s != from.1)
            .map(|s| s.as_ns() - t)
            .filter(|d| d.abs() <= snap_ns)
            .min_by_key(|d| d.abs())
    };
    let snap = |t: i64| t + pull(t).unwrap_or(0);
    let (start, end) = match grip {
        Grip::Start => {
            let start = snap(a.saturating_add(delta_ns));
            (start.min(b - MIN_LINE_NS).max(lo), b)
        }
        Grip::End => {
            let end = snap(b.saturating_add(delta_ns));
            (a, end.max(a + MIN_LINE_NS).min(hi))
        }
        Grip::Body => {
            let start = a.saturating_add(delta_ns);
            let length = b - a;
            let nearest = [pull(start), pull(start.saturating_add(length))]
                .into_iter()
                .flatten()
                .min_by_key(|d| d.abs());
            let start = start.saturating_add(nearest.unwrap_or(0));
            let start = start.min(hi - length).max(lo);
            (start, start + length)
        }
    };
    (GpsTime::from_ns(start), GpsTime::from_ns(end))
}

const SURVEY: &str = "survey";
const TRANSIT: &str = "transit";

pub(crate) fn to_yaml(edits: &[Edit]) -> Yaml {
    let entry = |e: &Edit| {
        let mut h = Hash::new();
        yaml::put(&mut h, "at", Yaml::Integer(e.at.as_ns()));
        if let Some(kind) = e.kind {
            let kind = if kind == SegmentKind::Survey {
                SURVEY
            } else {
                TRANSIT
            };
            yaml::put(&mut h, "kind", yaml::string(kind));
        }
        for (key, t) in [("start", e.start), ("end", e.end)] {
            if let Some(t) = t {
                yaml::put(&mut h, key, Yaml::Integer(t.as_ns()));
            }
        }
        if e.skip {
            yaml::put(&mut h, "skip", Yaml::Boolean(true));
        }
        Yaml::Hash(h)
    };
    Yaml::Array(edits.iter().map(entry).collect())
}

/// `None` for anything [`to_yaml`] would not write.
pub(crate) fn from_yaml(list: &Yaml) -> Option<Vec<Edit>> {
    let entry = |item: &Yaml| {
        let h = item.as_hash()?;
        let time = |key| match yaml::get(h, key) {
            None => Some(None),
            Some(v) => v.as_i64().map(|ns| Some(GpsTime::from_ns(ns))),
        };
        let kind = match yaml::get(h, "kind") {
            None => None,
            Some(v) if v.as_str() == Some(SURVEY) => Some(SegmentKind::Survey),
            Some(v) if v.as_str() == Some(TRANSIT) => Some(SegmentKind::Transit),
            Some(_) => return None,
        };
        let skip = match yaml::get(h, "skip") {
            None => false,
            Some(v) => v.as_bool()?,
        };
        Some(Edit {
            at: time("at")??,
            kind,
            start: time("start")?,
            end: time("end")?,
            skip,
        })
    };
    list.as_vec()?.iter().map(entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::tests::flight;
    use SegmentKind::{Survey, Transit};

    fn track() -> Track {
        let legs = [
            (60.0, 0.0, 5.0),
            (20.0, 90.0, 5.0),
            (60.0, 180.0, 5.0),
            (20.0, 90.0, 5.0),
            (60.0, 0.0, 5.0),
        ];
        Track::from_trajectory(&flight(&legs)).unwrap()
    }

    fn lines(t: &Track) -> Vec<usize> {
        (0..t.segments.len())
            .filter(|&i| t.segments[i].kind == Survey && t.segments[i].number > 0)
            .collect()
    }

    fn contiguous(t: &Track) {
        for w in t.segments.windows(2) {
            // lines can be 1 ns apart
            assert!((0..=1).contains(&(w[1].t0.as_ns() - w[0].t1.as_ns())));
        }
    }

    fn secs(t: GpsTime, s: f64) -> GpsTime {
        plus(t, (s * 1e9) as i64)
    }

    #[test]
    fn without_edits_the_segments_are_the_automatic_ones() {
        let t = track();
        assert_eq!(lines(&t).len(), 3);
        let shown = apply(&t, &[]);
        assert_eq!(shown.segments, *t.auto);
        assert_eq!(lines_rows(&shown).len(), 3);
    }

    #[test]
    fn a_changed_range_cuts_and_extends_the_neighbours() {
        let t = track();
        let i = lines(&t)[1];
        let auto = t.segments[i];
        let mut edits = Vec::new();
        let range = (secs(auto.t0, 5.0), secs(auto.t1, 8.0));
        set_range(&mut edits, &t.auto, i, Some(range));
        let shown = apply(&t, &edits);
        let line = shown.segments[i];
        assert_eq!((line.t0, line.t1), range);
        assert!(line.edited && line.number == 2);
        assert_eq!(shown.segments[i - 1].t1, range.0);
        assert_eq!(shown.segments[i + 1].t0, range.1);
        contiguous(&shown);
        // over its neighbour: clamped to 1 ns before the next line
        let next = t.segments[lines(&t)[2]].t0;
        set_range(&mut edits, &t.auto, i, Some((auto.t0, secs(next, 30.0))));
        let shown = apply(&t, &edits);
        assert!(shown.segments[lines(&t)[2]].t0 > shown.segments[i].t1);
        contiguous(&shown);
        set_range(&mut edits, &t.auto, i, None);
        assert!(edits.is_empty());
        // dragged back to where it was: not an edit
        set_range(&mut edits, &t.auto, i, Some(range));
        set_range(&mut edits, &t.auto, i, Some((auto.t0, auto.t1)));
        assert!(edits.is_empty());
    }

    #[test]
    fn reclassified_and_skipped_segments_renumber_the_lines() {
        let t = track();
        let [a, b, c] = lines(&t)[..] else {
            panic!("three lines");
        };
        let turn = a + 1;
        let mut edits = Vec::new();
        set_survey(&mut edits, &t.auto, turn, true);
        let shown = apply(&t, &edits);
        assert_eq!(shown.segments[turn].number, 2);
        assert_eq!(shown.segments[b].number, 3);
        assert_eq!(lines_rows(&shown).len(), 4);
        set_survey(&mut edits, &t.auto, turn, false);
        assert!(edits.is_empty());

        set_survey(&mut edits, &t.auto, a, false);
        set_skip(&mut edits, &t.auto, c, true);
        let shown = apply(&t, &edits);
        assert_eq!(shown.segments[a].kind, Transit);
        assert_eq!(shown.segments[b].number, 1);
        assert!(shown.segments[c].skip && shown.segments[c].number == 2);
        assert_eq!(lines_rows(&shown).len(), 1);
        revert(&mut edits, &t.auto, a);
        set_skip(&mut edits, &t.auto, c, false);
        assert!(edits.is_empty());
        // an entry outside every segment is ignored
        let lost = Edit {
            at: GpsTime::from_ns(1),
            kind: Some(Transit),
            start: None,
            end: None,
            skip: true,
        };
        assert_eq!(apply(&t, &[lost]).segments, *t.auto);
    }

    #[test]
    fn rows_are_exact_nanoseconds() {
        let at = GpsTime::from_ns(1_450_000_000_000_000_007);
        assert_eq!(gps_seconds(at), "1450000000.000000007");
    }

    #[test]
    fn yaml_keeps_every_nanosecond() {
        let edits = vec![Edit {
            at: GpsTime::from_ns(1_450_000_000_123_456_789),
            kind: Some(Survey),
            start: Some(GpsTime::from_ns(1_450_000_000_000_000_001)),
            end: None,
            skip: true,
        }];
        assert_eq!(from_yaml(&to_yaml(&edits)), Some(edits));
        assert_eq!(from_yaml(&Yaml::Array(vec![Yaml::Integer(1)])), None);
    }

    #[test]
    fn drags_clamp_snap_and_keep_duration() {
        let s = |v: f64| GpsTime::from_ns((v * 1e9) as i64);
        let from = (s(20.0), s(60.0));
        let limits = (s(10.0), s(100.0));
        let snaps = [s(20.0), s(30.0), s(60.0), s(75.0)];
        let go = |grip, delta: f64| {
            let delta = (delta * 1e9) as i64;
            let (a, b) = drag(grip, from, delta, &snaps, 500_000_000, limits);
            (a.as_ns() as f64 / 1e9, b.as_ns() as f64 / 1e9)
        };
        // its own edges do not hold it
        assert_eq!(go(Grip::Start, 0.2), (20.2, 60.0));
        assert_eq!(go(Grip::Start, 9.7), (30.0, 60.0));
        assert_eq!(go(Grip::Start, -30.0), (10.0, 60.0));
        assert_eq!(go(Grip::Start, 90.0), (59.0, 60.0));
        assert_eq!(go(Grip::End, -90.0), (20.0, 21.0));
        assert_eq!(go(Grip::End, 90.0), (20.0, 100.0));
        assert_eq!(go(Grip::Body, 10.2), (30.0, 70.0));
        assert_eq!(go(Grip::Body, 15.3), (35.0, 75.0));
        assert_eq!(go(Grip::Body, 90.0), (60.0, 100.0));
        assert_eq!(go(Grip::Body, -90.0), (10.0, 50.0));
    }
}
