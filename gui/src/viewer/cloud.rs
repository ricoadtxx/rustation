//! CPU side of the viewer: loading, packing into the vertex format, ranges and colours.
//! No GPU and no egui context needed.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rustation_lasio::{Cloud, CloudPoint, LasioError, read_cloud};
use rustation_time::GpsTime;

/// Like a relief map, at 10 equal steps, low to high: blue lowland, green, yellow, brown, white
/// tops. Chosen for this project. The lowest colour stays visible on the black view.
pub const HEIGHT_RAMP: [[u8; 3]; 10] = [
    [0x34, 0x58, 0xb4],
    [0x2f, 0x86, 0xbe],
    [0x2f, 0xa3, 0x8c],
    [0x4f, 0xae, 0x57],
    [0x97, 0xc2, 0x4f],
    [0xe3, 0xd3, 0x5a],
    [0xd9, 0xa0, 0x47],
    [0xb0, 0x70, 0x3a],
    [0xcf, 0xae, 0x94],
    [0xf7, 0xf4, 0xef],
];

/// Okabe and Ito colour-blind-safe set, with violet in place of black for the dark view: grey is for turns
/// and transits.
/// Used for flight lines and return numbers, cycled.
pub const CLASS_COLORS: [[u8; 3]; 8] = [
    [0xe6, 0x9f, 0x00],
    [0x56, 0xb4, 0xe9],
    [0x00, 0x9e, 0x73],
    [0xf0, 0xe4, 0x42],
    [0x00, 0x72, 0xb2],
    [0xd5, 0x5e, 0x00],
    [0xcc, 0x79, 0xa7],
    [0xb3, 0x9d, 0xff],
];

/// Darkest and brightest grey of the intensity mode; black would vanish on the background.
pub const INTENSITY_GREY: [u8; 2] = [0x30, 0xff];

/// One GPU point, 24 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// Metres from the cloud origin.
    pub pos: [f32; 3],
    /// Intensity in bits 0..16, segment index in 16..24, return number in 24..28, flight line
    /// colour slot in 28..31.
    pub attr: u32,
    pub rgba: [u8; 4],
    /// [`CloudPoint::time_s`], for isolating a stretch of the track.
    pub time_s: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Height,
    Intensity,
    FlightLine,
    ReturnNumber,
    Rgb,
}

impl ColorMode {
    /// The mode to draw: the user's choice if the cloud supports it, else the default.
    pub fn resolve(chosen: Option<Self>, has_color: bool) -> Self {
        match chosen {
            Some(Self::Rgb) | None if has_color => Self::Rgb,
            Some(Self::Rgb) | None => Self::Height,
            Some(mode) => mode,
        }
    }
}

/// What the widget keeps of a cloud after the points went to the GPU.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub origin: [f64; 3],
    /// Header bounds relative to `origin`.
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub total: u64,
    pub shown: usize,
    pub has_color: bool,
    /// 1st and 99th percentile of z relative to `origin`.
    pub height: (f32, f32),
    pub intensity: (f32, f32),
    /// Flight line numbers, ascending; the n-th gets colour `n % 8`.
    pub lines: Vec<u16>,
    pub max_return: u8,
    /// In time order. Empty without GPS time or with more than [`MAX_SEGMENTS`].
    pub segments: Vec<Segment>,
    /// GPS time of `time_s == 0`, see [`Cloud::time_origin`].
    pub time_origin: Option<GpsTime>,
}

/// The segment index has 8 bits.
pub const MAX_SEGMENTS: usize = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    Survey,
    Turn,
    Transit,
}

/// A stretch of the flight. Times are [`CloudPoint::time_s`]; `points` counts the shown ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub kind: SegmentKind,
    pub line: Option<u16>,
    pub start_s: f32,
    pub end_s: f32,
    pub points: usize,
}

#[derive(Clone, Copy)]
struct Span {
    start: f32,
    end: f32,
    points: usize,
}

impl Span {
    const EMPTY: Self = Self {
        start: f32::INFINITY,
        end: f32::NEG_INFINITY,
        points: 0,
    };

    fn add(&mut self, t: f32) {
        self.start = self.start.min(t);
        self.end = self.end.max(t);
        self.points += 1;
    }
}

/// The segments, and the segment index of every point in order (all 0 without segments).
/// `lines` are the line numbers present, ascending.
fn segment(points: &[CloudPoint], lines: &[u16]) -> (Vec<Segment>, Vec<u8>) {
    let mut all = Span::EMPTY;
    let mut place = vec![0u16; usize::from(u16::MAX) + 1];
    for (i, &l) in lines.iter().enumerate() {
        place[usize::from(l)] = i as u16;
    }
    // One span per line number, then one per gap between the survey line starts.
    let mut spans = vec![Span::EMPTY; lines.len()];
    for p in points {
        all.add(p.time_s);
        if p.flight_line != 0 {
            spans[usize::from(place[usize::from(p.flight_line)])].add(p.time_s);
        }
    }
    let mut starts: Vec<f32> = spans
        .iter()
        .filter(|s| s.points > 0)
        .map(|s| s.start)
        .collect();
    starts.sort_unstable_by(f32::total_cmp);
    let span_of = |p: &CloudPoint| {
        if p.flight_line != 0 {
            usize::from(place[usize::from(p.flight_line)])
        } else {
            // A line starts at its first point, so one of the same rounded time came before it.
            lines.len() + starts.partition_point(|&s| s < p.time_s)
        }
    };
    spans.resize(lines.len() + starts.len() + 1, Span::EMPTY);
    for p in points.iter().filter(|p| p.flight_line == 0) {
        spans[span_of(p)].add(p.time_s);
    }

    let mut list: Vec<(Segment, usize)> = spans
        .iter()
        .enumerate()
        .filter(|(_, s)| s.points > 0)
        .map(|(i, s)| {
            let line = lines.get(i).copied();
            let kind = match i.checked_sub(lines.len()) {
                None => SegmentKind::Survey,
                Some(gap) if gap == 0 || gap == starts.len() => SegmentKind::Transit,
                Some(_) => SegmentKind::Turn,
            };
            let segment = Segment {
                kind,
                line,
                start_s: s.start,
                end_s: s.end,
                points: s.points,
            };
            (segment, i)
        })
        .collect();
    // All at one time (no GPS time) says nothing about the order.
    if all.end <= all.start || list.len() > MAX_SEGMENTS {
        return (Vec::new(), vec![0; points.len()]);
    }
    list.sort_by(|(a, _), (b, _)| {
        a.start_s
            .total_cmp(&b.start_s)
            .then((a.line.is_none(), a.line).cmp(&(b.line.is_none(), b.line)))
    });
    let mut index = vec![0u8; spans.len()];
    for (n, &(_, span)) in list.iter().enumerate() {
        index[span] = n as u8;
    }
    let of_point = points.iter().map(|p| index[span_of(p)]).collect();
    (list.into_iter().map(|(s, _)| s).collect(), of_point)
}

/// 1st and 99th percentile (nearest rank). Reorders `values`; `(0, 0)` when empty.
pub fn percentile_range(values: &mut [f32]) -> (f32, f32) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let mut at = |fraction: f64| {
        let rank = (fraction * (values.len() - 1) as f64).round() as usize;
        *values.select_nth_unstable_by(rank, f32::total_cmp).1
    };
    (at(0.01), at(0.99))
}

pub fn pack(cloud: Cloud) -> (Info, Vec<Vertex>) {
    let mut present = vec![false; usize::from(u16::MAX) + 1];
    for p in &cloud.points {
        present[usize::from(p.flight_line)] = true;
    }
    let lines: Vec<u16> = (0..=u16::MAX)
        .filter(|&l| present[usize::from(l)])
        .collect();
    let mut slot = vec![0u8; present.len()];
    for (i, &l) in lines.iter().enumerate() {
        slot[usize::from(l)] = (i % CLASS_COLORS.len()) as u8;
    }

    let mut scratch: Vec<f32> = cloud.points.iter().map(|p| p.pos[2]).collect();
    let height = percentile_range(&mut scratch);
    scratch.clear();
    scratch.extend(cloud.points.iter().map(|p| f32::from(p.intensity)));
    let intensity = percentile_range(&mut scratch);
    drop(scratch);

    let (segments, of_point) = segment(&cloud.points, &lines);

    let info = Info {
        origin: cloud.origin,
        min: std::array::from_fn(|i| cloud.min[i] - cloud.origin[i]),
        max: std::array::from_fn(|i| cloud.max[i] - cloud.origin[i]),
        total: cloud.total,
        shown: cloud.points.len(),
        has_color: cloud.has_color,
        height,
        intensity,
        max_return: cloud
            .points
            .iter()
            .map(|p| p.return_number)
            .max()
            .unwrap_or(0),
        lines,
        segments,
        time_origin: cloud.time_origin,
    };
    // Some programs store 8-bit colour in the 16-bit LAS fields.
    let wide = cloud.points.iter().any(|p| p.rgb.iter().any(|&c| c > 255));
    let shift = if wide { 8 } else { 0 };
    let vertices = cloud
        .points
        .into_iter()
        .zip(of_point)
        .map(|(p, segment)| {
            // The screen shows the high byte of 16-bit colour.
            let [r, g, b] = p.rgb.map(|c| (c >> shift) as u8);
            Vertex {
                pos: p.pos,
                attr: u32::from(p.intensity)
                    | u32::from(segment) << 16
                    // LAS return numbers end at 15.
                    | u32::from(p.return_number.min(15)) << 24
                    | u32::from(slot[usize::from(p.flight_line)]) << 28,
                rgba: [r, g, b, 255],
                time_s: p.time_s,
            }
        })
        .collect();
    (info, vertices)
}

/// Reads and packs a file. `progress` gets 0..=1000; setting `cancel` stops the read.
pub fn load_points(
    path: &Path,
    max_points: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u32),
) -> Result<(Info, Vec<Vertex>), LasioError> {
    let cloud = read_cloud(path, max_points, &mut |done, total| {
        let permille = u128::from(done) * 1000 / u128::from(total.max(1));
        progress(permille.min(1000) as u32);
        !cancel.load(Ordering::Relaxed)
    })?;
    Ok(pack(cloud))
}

#[cfg(test)]
mod tests {
    use rustation_lasio::CloudPoint;

    use super::*;

    #[test]
    fn percentiles() {
        let mut values: Vec<f32> = (0..=1000).rev().map(|v| v as f32).collect();
        assert_eq!(percentile_range(&mut values), (10.0, 990.0));
        assert_eq!(percentile_range(&mut [5.0; 40]), (5.0, 5.0));
        assert_eq!(percentile_range(&mut [-3.0]), (-3.0, -3.0));
        assert_eq!(percentile_range(&mut []), (0.0, 0.0));
    }

    #[test]
    fn height_colours_are_visible_and_differ_from_their_neighbours() {
        let light = |c: [u8; 3]| {
            0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2])
        };
        assert!(HEIGHT_RAMP.iter().all(|&c| light(c) > 80.0));
        for w in HEIGHT_RAMP.windows(2) {
            let step: i32 = (0..3)
                .map(|i| (i32::from(w[0][i]) - i32::from(w[1][i])).abs())
                .sum();
            assert!(step > 60, "{w:?}");
        }
    }

    #[test]
    fn color_mode_fallback() {
        use ColorMode::*;
        assert_eq!(ColorMode::resolve(None, true), Rgb);
        assert_eq!(ColorMode::resolve(None, false), Height);
        assert_eq!(ColorMode::resolve(Some(Rgb), false), Height);
        assert_eq!(ColorMode::resolve(Some(Intensity), true), Intensity);
        assert_eq!(ColorMode::resolve(Some(Rgb), true), Rgb);
    }

    #[test]
    fn eight_bit_colour_uses_the_low_byte() {
        let cloud = |rgb| Cloud {
            origin: [0.0; 3],
            min: [0.0; 3],
            max: [0.0; 3],
            total: 1,
            has_color: true,
            time_origin: None,
            points: vec![CloudPoint {
                pos: [0.0; 3],
                time_s: 0.0,
                intensity: 0,
                return_number: 1,
                flight_line: 1,
                rgb,
            }],
        };
        assert_eq!(pack(cloud([255, 100, 1])).1[0].rgba, [255, 100, 1, 255]);
        assert_eq!(pack(cloud([256, 100, 1])).1[0].rgba, [1, 0, 0, 255]);
    }

    #[test]
    fn pack_keeps_attributes() {
        let point = |line, z| CloudPoint {
            pos: [1.0, 2.0, z],
            time_s: 0.0,
            intensity: 700,
            return_number: 2,
            flight_line: line,
            rgb: [0xff00, 0x1234, 0],
        };
        let (info, vertices) = pack(Cloud {
            origin: [10.0, 20.0, 30.0],
            min: [9.0, 19.0, 29.0],
            max: [11.0, 21.0, 31.0],
            total: 9,
            has_color: true,
            time_origin: None,
            points: vec![point(40, -1.0), point(7, 1.0)],
        });
        assert_eq!(info.lines, [7, 40]);
        assert_eq!((info.min, info.max), ([-1.0; 3], [1.0; 3]));
        assert_eq!((info.shown, info.total, info.max_return), (2, 9, 2));
        assert_eq!(info.height, (-1.0, 1.0));
        // no GPS time: no segments, segment index 0
        assert!(info.segments.is_empty());
        assert_eq!(vertices[0].attr, 700 | 2 << 24 | 1 << 28);
        assert_eq!(vertices[1].attr, 700 | 2 << 24);
        assert_eq!(vertices[0].rgba, [0xff, 0x12, 0, 255]);
        assert_eq!(size_of::<Vertex>(), 24);
        assert_eq!(vertices[0].time_s, 0.0);
    }

    /// Packs points given as `(line, time)`.
    fn packed(points: &[(u16, f32)]) -> (Info, Vec<Vertex>) {
        pack(Cloud {
            origin: [0.0; 3],
            min: [0.0; 3],
            max: [0.0; 3],
            total: points.len() as u64,
            has_color: false,
            time_origin: None,
            points: points
                .iter()
                .map(|&(flight_line, time_s)| CloudPoint {
                    pos: [0.0; 3],
                    time_s,
                    intensity: u16::MAX,
                    return_number: 15,
                    flight_line,
                    rgb: [0; 3],
                })
                .collect(),
        })
    }

    fn segment_of(v: &Vertex) -> u32 {
        v.attr >> 16 & 0xff
    }

    #[test]
    fn segments_of_lines_turns_and_transits() {
        use SegmentKind::*;
        // not in time order; line 2 is flown before line 1
        let points = [
            (1, 40.0),
            (0, 55.0),
            (2, 10.0),
            (0, 0.0),
            (0, 25.0),
            (2, 20.0),
            (0, 30.0),
            (1, 50.0),
            (0, 5.0),
        ];
        let (info, vertices) = packed(&points);
        let seg = |kind, line, start_s, end_s, points| Segment {
            kind,
            line,
            start_s,
            end_s,
            points,
        };
        assert_eq!(
            info.segments,
            [
                seg(Transit, None, 0.0, 5.0, 2),
                seg(Survey, Some(2), 10.0, 20.0, 2),
                seg(Turn, None, 25.0, 30.0, 2),
                seg(Survey, Some(1), 40.0, 50.0, 2),
                seg(Transit, None, 55.0, 55.0, 1),
            ]
        );
        let index: Vec<u32> = vertices.iter().map(segment_of).collect();
        assert_eq!(index, [3, 4, 1, 0, 2, 1, 2, 3, 0]);
        // every field at its largest survives the packing
        for v in &vertices {
            assert_eq!((v.attr & 0xffff, v.attr >> 24 & 15), (0xffff, 15));
        }
        // lines [0, 1, 2]: line 2 has colour slot 2
        assert_eq!(vertices[2].attr >> 28, 2);
        let again = packed(&points);
        assert_eq!(again.0, info);
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&again.1),
            bytemuck::cast_slice::<_, u8>(&vertices)
        );
    }

    #[test]
    fn a_line_point_before_a_gap_point_of_the_same_time() {
        let (info, _) = packed(&[(1, 1.0), (0, 1.0), (1, 2.0)]);
        let kinds: Vec<_> = info.segments.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [SegmentKind::Survey, SegmentKind::Transit]);
    }

    #[test]
    fn a_gap_point_rounded_to_the_line_start_stays_before_the_line() {
        let (info, _) = packed(&[(0, 1.0), (0, 5.0), (1, 5.0), (1, 9.0), (0, 12.0), (2, 20.0)]);
        let spans: Vec<_> = info.segments.iter().map(|s| (s.start_s, s.end_s)).collect();
        assert_eq!(spans, [(1.0, 5.0), (5.0, 9.0), (12.0, 12.0), (20.0, 20.0)]);
    }

    #[test]
    fn without_a_survey_line_there_is_one_transit() {
        let (info, _) = packed(&[(0, 3.0), (0, 1.0)]);
        assert_eq!(info.segments.len(), 1);
        let s = info.segments[0];
        assert_eq!(
            (s.kind, s.start_s, s.end_s),
            (SegmentKind::Transit, 1.0, 3.0)
        );
    }

    #[test]
    fn no_segments_without_time_or_with_too_many() {
        assert!(packed(&[]).0.segments.is_empty());
        assert!(packed(&[(1, 0.0)]).0.segments.is_empty());
        assert!(packed(&[(1, 0.0), (2, 0.0)]).0.segments.is_empty());
        let lines = |n: u16| -> Vec<(u16, f32)> { (1..=n).map(|l| (l, f32::from(l))).collect() };
        let (info, vertices) = packed(&lines(255));
        assert_eq!(info.segments.len(), 255);
        assert_eq!(segment_of(&vertices[254]), 254);
        let (info, vertices) = packed(&lines(256));
        assert!(info.segments.is_empty());
        assert!(vertices.iter().all(|v| segment_of(v) == 0));
    }
}
