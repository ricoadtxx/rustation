//! What the user changed about the automatic segments of one flight: the range of a line, survey
//! line or transit, and which lines a run processes. No egui. Only times, no positions.
//!
//! An entry is found again by a time inside its automatic segment, not by a number.

use crate::project::{Project, State};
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
    /// Left out of strip adjustment runs.
    pub skip: bool,
    /// The user changed the range. Without it `start` and `end` are only as much of the
    /// automatic range as the neighbour lines leave, or come from an older project.
    pub ranged: bool,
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
        s.ranged =
            s.kind == SegmentKind::Survey && e.ranged && (e.start.is_some() || e.end.is_some());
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
        area: track.area,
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
            ranged: false,
        });
        edits.len() - 1
    });
    with(&mut edits[at]);
    if edits[at].empty() {
        edits.remove(at);
    }
}

type Span = (GpsTime, GpsTime);

/// `want` cut to the room segment `i` has between its neighbour lines, so that giving it that
/// range cuts no other line. `None` when less than [`MIN_LINE_NS`] would be left.
fn fit(shown: &Track, i: usize, want: Span) -> Option<Span> {
    let (lo, hi) = limits(shown, i);
    let (a, b) = (want.0.max(lo), want.1.min(hi));
    (b.as_ns() - a.as_ns() >= MIN_LINE_NS).then_some((a, b))
}

/// Whether there is room to make segment `i`, as shown, a survey line.
pub fn can_be_line(shown: &Track, i: usize) -> bool {
    let s = shown.segments.get(i);
    s.is_some_and(|s| fit(shown, i, (s.t0, s.t1)).is_some())
}

/// Whether there is room for segment `i`, as a line, in its automatic range.
pub fn can_reset(shown: &Track, i: usize) -> bool {
    let s = shown.auto.get(i);
    s.is_some_and(|s| fit(shown, i, (s.t0, s.t1)).is_some())
}

/// Whether [`revert`] can do anything with segment `i`: only a line needs room.
pub fn can_revert(shown: &Track, i: usize) -> bool {
    let s = shown.auto.get(i);
    s.is_some_and(|s| s.kind != SegmentKind::Survey) || can_reset(shown, i)
}

/// Sets the range of segment `i`, as the user's own; the one it shows is no change. `None`
/// gives it the automatic one back, as far as the other lines leave room. The automatic range
/// itself is no edit.
pub fn set_range(edits: &mut Vec<Edit>, shown: &Track, i: usize, range: Option<Span>) {
    let (Some(auto), Some(now)) = (shown.auto.get(i), shown.segments.get(i)) else {
        return;
    };
    let auto = (auto.t0, auto.t1);
    let (range, ranged) = match range {
        Some(range) if range == (now.t0, now.t1) => return,
        Some(range) => (range, true),
        None => match fit(shown, i, auto) {
            Some(range) => (range, false),
            None => return,
        },
    };
    let range = (range != auto).then_some(range);
    change(edits, &shown.auto, i, |e| {
        e.start = range.map(|r| r.0);
        e.end = range.map(|r| r.1);
        e.ranged = ranged && range.is_some();
    });
}

/// One step of a change of a range that began with the entries `before`: back at the range
/// segment `i` had then, they are `before` again.
pub fn step_range(
    edits: &mut Vec<Edit>,
    before: &[Edit],
    shown: &Track,
    i: usize,
    range: Option<Span>,
) {
    let was = apply(shown, before).segments.get(i).map(|s| (s.t0, s.t1));
    if range.is_some() && range == was {
        *edits = before.to_vec();
    } else {
        set_range(edits, shown, i, range);
    }
}

pub fn set_skip(edits: &mut Vec<Edit>, shown: &Track, i: usize, skip: bool) {
    change(edits, &shown.auto, i, |e| e.skip = skip);
}

/// Makes segment `i` a survey line, with its automatic range when the neighbour lines leave
/// room for it and else what they leave of the range shown, or takes it out of the lines. Neither
/// counts as a change of the range.
pub fn set_survey(edits: &mut Vec<Edit>, shown: &Track, i: usize, survey: bool) {
    let (Some(auto), Some(now)) = (shown.auto.get(i), shown.segments.get(i)) else {
        return;
    };
    let was = auto.kind == SegmentKind::Survey;
    let (kind, range) = if survey {
        let whole = fit(shown, i, (auto.t0, auto.t1));
        let Some(range) = whole.or_else(|| fit(shown, i, (now.t0, now.t1))) else {
            return;
        };
        let range = (range != (auto.t0, auto.t1)).then_some(range);
        ((!was).then_some(SegmentKind::Survey), range)
    } else {
        // a turn stays a turn when it is taken out of the lines again
        (was.then_some(SegmentKind::Transit), None)
    };
    change(edits, &shown.auto, i, |e| {
        e.kind = kind;
        e.start = range.map(|r| r.0);
        e.end = range.map(|r| r.1);
        e.ranged = false;
        e.skip = false;
    });
}

/// Everything about segment `i` back to automatic, as far as the other lines leave room. Without
/// room for a line nothing changes.
pub fn revert(edits: &mut Vec<Edit>, shown: &Track, i: usize) {
    let Some(auto) = shown.auto.get(i) else {
        return;
    };
    let line = auto.kind == SegmentKind::Survey;
    let want = (auto.t0, auto.t1);
    let range = if line {
        match fit(shown, i, want) {
            Some(range) => Some(range),
            None => return,
        }
    } else {
        None
    };
    if let Some(at) = find(edits, auto) {
        edits.remove(at);
    }
    if let Some(range) = range.filter(|&r| r != want) {
        change(edits, &shown.auto, i, |e| {
            (e.start, e.end) = (Some(range.0), Some(range.1));
        });
    }
}

/// Why a flight must not be processed: its chosen lines cannot be honoured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// The user changed lines and the trajectory is not there.
    NoTrack,
    /// No line is left to process.
    NoLine,
    /// Strip adjustment compares lines and only one is checked.
    OneLine,
}

/// The survey lines a run processes, with their index. With strip adjustment: those checked in
/// its dialog. Without: those whose range the user changed, or all when none was.
pub fn processed(track: &Track, adjust: bool) -> Vec<(usize, &TrackSegment)> {
    let mut lines: Vec<_> = track
        .segments
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == SegmentKind::Survey && s.t1 > s.t0)
        .collect();
    if adjust {
        lines.retain(|(_, s)| !s.skip);
    } else if lines.iter().any(|(_, s)| s.ranged) {
        lines.retain(|(_, s)| s.ranged);
    }
    lines
}

/// The `--lines` rows of a run; `None` lets the pipeline detect the lines. `track` has `edits`
/// applied.
pub fn run_lines(
    track: Option<&Track>,
    edits: &[Edit],
    adjust: bool,
) -> Result<Option<Vec<String>>, Blocked> {
    // without adjustment a check in its dialog changes nothing
    let none = edits
        .iter()
        .all(|e| !adjust && e.kind.is_none() && e.start.is_none() && e.end.is_none());
    let Some(track) = track else {
        return if none {
            Ok(None)
        } else {
            Err(Blocked::NoTrack)
        };
    };
    if none && !track.auto.iter().any(|s| s.kind == SegmentKind::Survey) {
        return Ok(None);
    }
    let rows = lines_rows(track, adjust);
    if rows.is_empty() {
        return Err(Blocked::NoLine);
    }
    if adjust && rows.len() < 2 {
        return Err(Blocked::OneLine);
    }
    Ok(Some(rows))
}

/// Whether a result made from the rows `used` is not of the lines a run would take now. Without
/// a record, the result was made from the automatic lines.
pub fn stale(track: &Track, used: Option<&[String]>, adjust: bool) -> bool {
    let now = lines_rows(track, adjust);
    match used {
        Some(used) => used != now,
        None => now != lines_rows(&apply(track, &[]), adjust),
    }
}

/// Why the finished result of flight `i` is no longer what a run would make: its settings, and
/// its lines. `track` has its edits applied.
pub fn changed(project: &Project, i: usize, track: Option<&Track>) -> [bool; 2] {
    let lines = project.flights.get(i).is_some_and(|f| {
        let used = f.used_lines.as_deref();
        f.state == State::Done && track.is_some_and(|t| stale(t, used, project.adjusts(i)))
    });
    [project.outdated(i), lines]
}

/// Seconds since 1980-01-06 with 9 decimals, from integer nanoseconds.
fn gps_seconds(t: GpsTime) -> String {
    let ns = t.as_ns();
    format!("{}.{:09}", ns / 1_000_000_000, ns % 1_000_000_000)
}

/// The rows of the `--lines` file: the [`processed`] lines in time order.
pub fn lines_rows(track: &Track, adjust: bool) -> Vec<String> {
    processed(track, adjust)
        .into_iter()
        .map(|(_, s)| format!("{} {}", gps_seconds(s.t0), gps_seconds(s.t1)))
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
        for (key, on) in [("skip", e.skip), ("ranged", e.ranged)] {
            if on {
                yaml::put(&mut h, key, Yaml::Boolean(true));
            }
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
        let flag = |key| match yaml::get(h, key) {
            None => Some(false),
            Some(v) => v.as_bool(),
        };
        Some(Edit {
            at: time("at")??,
            kind,
            start: time("start")?,
            end: time("end")?,
            skip: flag("skip")?,
            ranged: flag("ranged")?,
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
        assert_eq!(lines_rows(&shown, false).len(), 3);
    }

    #[test]
    fn a_changed_range_cuts_and_extends_the_neighbours() {
        let t = track();
        let i = lines(&t)[1];
        let auto = t.segments[i];
        let mut edits = Vec::new();
        let range = (secs(auto.t0, 5.0), secs(auto.t1, 8.0));
        set_range(&mut edits, &t, i, Some(range));
        let shown = apply(&t, &edits);
        let line = shown.segments[i];
        assert_eq!((line.t0, line.t1), range);
        assert!(line.edited && line.number == 2);
        assert_eq!(shown.segments[i - 1].t1, range.0);
        assert_eq!(shown.segments[i + 1].t0, range.1);
        contiguous(&shown);
        // over its neighbour: clamped to 1 ns before the next line
        let next = t.segments[lines(&t)[2]].t0;
        set_range(&mut edits, &t, i, Some((auto.t0, secs(next, 30.0))));
        let shown = apply(&t, &edits);
        assert!(shown.segments[lines(&t)[2]].t0 > shown.segments[i].t1);
        contiguous(&shown);
        set_range(&mut edits, &t, i, None);
        assert!(edits.is_empty());
        // dragged back to where it was: not an edit
        set_range(&mut edits, &t, i, Some(range));
        let shown = apply(&t, &edits);
        set_range(&mut edits, &shown, i, Some((auto.t0, auto.t1)));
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
        let shown = apply(&t, &edits);
        set_survey(&mut edits, &shown, turn, true);
        let shown = apply(&t, &edits);
        assert_eq!(shown.segments[turn].number, 2);
        assert_eq!(shown.segments[b].number, 3);
        assert_eq!(lines_rows(&shown, false).len(), 4);
        let shown = apply(&t, &edits);
        set_survey(&mut edits, &shown, turn, false);
        assert!(edits.is_empty());

        let shown = apply(&t, &edits);
        set_survey(&mut edits, &shown, a, false);
        set_skip(&mut edits, &t, c, true);
        let shown = apply(&t, &edits);
        assert_eq!(shown.segments[a].kind, Transit);
        assert_eq!(shown.segments[b].number, 1);
        assert!(shown.segments[c].skip && shown.segments[c].number == 2);
        assert_eq!(lines_rows(&shown, true).len(), 1);
        // the check counts only for strip adjustment
        assert_eq!(lines_rows(&shown, false).len(), 2);
        let shown = apply(&t, &edits);
        revert(&mut edits, &shown, a);
        set_skip(&mut edits, &t, c, false);
        assert!(edits.is_empty());
        // an entry outside every segment is ignored
        let lost = Edit {
            at: GpsTime::from_ns(1),
            kind: Some(Transit),
            start: None,
            end: None,
            skip: true,
            ranged: false,
        };
        assert_eq!(apply(&t, &[lost]).segments, *t.auto);
    }

    #[test]
    fn restoring_a_range_does_not_cut_the_line_that_took_its_place() {
        let t = track();
        let [a, b, _] = lines(&t)[..] else {
            panic!("three lines");
        };
        let mut edits = Vec::new();
        // line a gives up its end, line b takes it
        let first = t.segments[a];
        let early = (first.t0, secs(first.t1, -30.0));
        let shown = apply(&t, &edits);
        set_range(&mut edits, &shown, a, Some(early));
        let next = t.segments[b];
        let wide = (secs(first.t1, -20.0), next.t1);
        let shown = apply(&t, &edits);
        set_range(&mut edits, &shown, b, Some(wide));
        for action in [0, 1] {
            let shown = apply(&t, &edits);
            let mut after = edits.clone();
            if action == 0 {
                revert(&mut after, &shown, a);
            } else {
                set_range(&mut after, &shown, a, None);
            }
            let after = apply(&t, &after);
            assert_eq!(after.segments[b], shown.segments[b]);
            assert_eq!(after.segments[a].t1, plus(wide.0, -1));
        }
    }

    #[test]
    fn no_action_changes_another_line() {
        let t = track();
        let mut seed = 7_u64;
        let mut random = move |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % n
        };
        let is_line = |s: &TrackSegment| s.kind == Survey && s.number > 0;
        let mut edits = Vec::new();
        for step in 0..3000 {
            let shown = apply(&t, &edits);
            let i = random(t.auto.len() as u64) as usize;
            let s = shown.segments[i];
            match random(6) {
                0 => set_skip(&mut edits, &shown, i, random(2) == 0),
                1 if s.number > 0 => set_survey(&mut edits, &shown, i, true),
                2 if s.number > 0 => set_survey(&mut edits, &shown, i, false),
                3 => revert(&mut edits, &shown, i),
                4 => set_range(&mut edits, &shown, i, None),
                _ if is_line(&s) => {
                    let grip = [Grip::Start, Grip::End, Grip::Body][random(3) as usize];
                    let delta = (random(2_000) as i64 - 1_000) * 100_000_000;
                    let limits = limits(&shown, i);
                    let range = drag(grip, (s.t0, s.t1), delta, &[], 0, limits);
                    set_range(&mut edits, &shown, i, Some(range));
                }
                _ => {}
            }
            let after = apply(&t, &edits);
            for (k, (was, now)) in shown.segments.iter().zip(&after.segments).enumerate() {
                if k != i && is_line(was) {
                    assert!(is_line(now), "step {step}: line {k} gone");
                    assert_eq!((was.t0, was.t1), (now.t0, now.t1), "step {step}: line {k}");
                }
            }
            let mut free = t.start().as_ns();
            for s in after.segments.iter().filter(|s| is_line(s)) {
                assert!(s.t0.as_ns() >= free, "step {step}: overlap");
                assert!(s.t1.as_ns() - s.t0.as_ns() >= MIN_LINE_NS, "step {step}");
                free = s.t1.as_ns() + 1;
            }
        }
    }

    #[test]
    fn without_adjustment_only_changed_ranges_narrow_the_run() {
        let t = track();
        let [a, b, c] = lines(&t)[..] else {
            panic!("three lines");
        };
        let chosen = |t: &Track, adjust| -> Vec<usize> {
            processed(t, adjust).into_iter().map(|(i, _)| i).collect()
        };
        let all = lines_rows(&t, false);
        let mut edits = Vec::new();
        assert_eq!(chosen(&t, false), [a, b, c]);
        assert!(!stale(&t, None, false) && !stale(&t, None, true));
        // one range changed: only that line; adjustment ignores this rule
        let auto = t.segments[b];
        set_range(&mut edits, &t, b, Some((secs(auto.t0, 5.0), auto.t1)));
        let one = apply(&t, &edits);
        assert_eq!(chosen(&one, false), [b]);
        assert_eq!(chosen(&one, true), [a, b, c]);
        assert!(stale(&one, None, false) && stale(&one, Some(&all), false));
        assert!(!stale(&one, Some(&lines_rows(&one, false)), false));
        // the other mode takes other lines
        assert!(stale(&one, Some(&lines_rows(&one, false)), true));
        // changed and reset: all again
        set_range(&mut edits, &one, b, None);
        assert!(edits.is_empty());
        // a turn made a line, and a line taken out and put back, changed no range
        let turn = a + 1;
        set_survey(&mut edits, &t, turn, true);
        let made = apply(&t, &edits);
        assert_eq!(chosen(&made, false), [a, turn, b, c]);
        set_survey(&mut edits, &made, b, false);
        let out = apply(&t, &edits);
        assert_eq!(chosen(&out, false), [a, turn, c]);
        set_survey(&mut edits, &out, b, true);
        assert_eq!(chosen(&apply(&t, &edits), false), [a, turn, b, c]);
    }

    #[test]
    fn a_line_trimmed_by_its_neighbour_did_not_change() {
        let t = track();
        let [a, b, _] = lines(&t)[..] else {
            panic!("three lines");
        };
        let mut edits = Vec::new();
        let end = t.segments[a].t1;
        // a takes less, b takes the room, a is put back as far as it goes
        set_range(
            &mut edits,
            &t,
            a,
            Some((t.segments[a].t0, secs(end, -30.0))),
        );
        let shown = apply(&t, &edits);
        set_range(
            &mut edits,
            &shown,
            b,
            Some((secs(end, -20.0), t.segments[b].t1)),
        );
        let shown = apply(&t, &edits);
        set_range(&mut edits, &shown, a, None);
        let back = apply(&t, &edits);
        assert_eq!(back.segments[a].t1, plus(secs(end, -20.0), -1));
        let chosen: Vec<_> = processed(&back, false).iter().map(|l| l.0).collect();
        assert_eq!(chosen, [b]);
        // nor does touching it without moving it
        let range = (back.segments[a].t0, back.segments[a].t1);
        let kept = edits.clone();
        set_range(&mut edits, &back, a, Some(range));
        assert_eq!(edits, kept);
        // an arrow at the limit
        let limit = limits(&back, a);
        let pushed = drag(Grip::End, range, MIN_LINE_NS, &[], 0, limit);
        set_range(&mut edits, &back, a, Some(pushed));
        assert_eq!(edits, kept);
    }

    #[test]
    fn a_change_that_ends_where_it_began_leaves_the_entries_as_they_were() {
        let t = track();
        let [a, b, _] = lines(&t)[..] else {
            panic!("three lines");
        };
        let mut edits = Vec::new();
        let end = t.segments[a].t1;
        let cut = (t.segments[a].t0, secs(end, -30.0));
        set_range(&mut edits, &t, a, Some(cut));
        let take = (secs(end, -20.0), t.segments[b].t1);
        let shown = apply(&t, &edits);
        set_range(&mut edits, &shown, b, Some(take));
        let shown = apply(&t, &edits);
        set_range(&mut edits, &shown, a, None);
        // a is trimmed by b and not changed, b is changed
        for (i, ranged) in [(a, false), (b, true)] {
            let before = edits.clone();
            let shown = apply(&t, &before);
            let was = (shown.segments[i].t0, shown.segments[i].t1);
            let mut now = before.clone();
            let moved = (secs(was.0, 3.0), was.1);
            step_range(&mut now, &before, &shown, i, Some(moved));
            assert!(apply(&t, &now).segments[i].ranged);
            // dragged back, or Escape
            let shown = apply(&t, &now);
            step_range(&mut now, &before, &shown, i, Some(was));
            assert_eq!(now, before);
            assert_eq!(apply(&t, &now).segments[i].ranged, ranged);
        }
    }

    #[test]
    fn a_turn_made_a_line_next_to_a_shortened_line_takes_its_own_range() {
        let t = track();
        let a = lines(&t)[0];
        let turn = a + 1;
        let auto = t.segments[a];
        let mut edits = Vec::new();
        set_range(&mut edits, &t, a, Some((auto.t0, secs(auto.t1, -10.0))));
        let shown = apply(&t, &edits);
        // the turn is shown from where the line ends now
        assert!(shown.segments[turn].t0 < t.segments[turn].t0);
        set_survey(&mut edits, &shown, turn, true);
        let made = apply(&t, &edits);
        let (now, own) = (made.segments[turn], t.segments[turn]);
        // 1 ns stays free before the next line
        assert_eq!((now.t0, now.t1), (own.t0, plus(own.t1, -1)));
        assert!(!now.ranged);
        let chosen: Vec<_> = processed(&made, false).iter().map(|l| l.0).collect();
        assert_eq!(chosen, [a]);
    }

    #[test]
    fn an_entry_of_an_older_project_narrows_no_run() {
        let t = track();
        let auto = t.segments[lines(&t)[1]];
        let text = format!(
            "[{{at: {}, kind: survey, start: {}, end: {}}}]",
            (auto.t0.as_ns() + auto.t1.as_ns()) / 2,
            secs(auto.t0, 5.0).as_ns(),
            auto.t1.as_ns()
        );
        let docs = yaml_rust2::YamlLoader::load_from_str(&text).unwrap();
        let edits = from_yaml(&docs[0]).unwrap();
        let shown = apply(&t, &edits);
        assert_eq!(processed(&shown, false).len(), 3);
    }

    #[test]
    fn a_run_without_the_chosen_lines_is_refused() {
        let t = track();
        let [a, b, _] = lines(&t)[..] else {
            panic!("three lines");
        };
        let mut edits = Vec::new();
        assert_eq!(run_lines(None, &edits, false), Ok(None));
        set_skip(&mut edits, &t, a, true);
        assert_eq!(run_lines(None, &edits, false), Ok(None));
        assert_eq!(run_lines(None, &edits, true), Err(Blocked::NoTrack));
        let shown = apply(&t, &edits);
        assert_eq!(
            run_lines(Some(&shown), &edits, false),
            Ok(Some(lines_rows(&t, false)))
        );
        assert!(!stale(&shown, None, false));
        assert!(stale(&shown, None, true));
        // two lines are left: enough for an adjustment, one is not
        assert!(run_lines(Some(&shown), &edits, true).is_ok());
        set_skip(&mut edits, &t, b, true);
        let one = apply(&t, &edits);
        assert_eq!(run_lines(Some(&one), &edits, true), Err(Blocked::OneLine));
        assert!(run_lines(Some(&one), &edits, false).is_ok());
        for i in lines(&t) {
            let shown = apply(&t, &edits);
            set_survey(&mut edits, &shown, i, false);
        }
        let shown = apply(&t, &edits);
        assert_eq!(run_lines(Some(&shown), &edits, false), Err(Blocked::NoLine));
        // a flight without any line of its own is left to the pipeline
        let none = Track::from_trajectory(&flight(&[(5.0, 0.0, 0.0)])).unwrap();
        assert!(none.auto.iter().all(|s| s.kind != Survey));
        assert_eq!(run_lines(Some(&none), &[], true), Ok(None));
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
            ranged: true,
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
