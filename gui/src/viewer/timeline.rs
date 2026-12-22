//! The segments of the loaded cloud along the time axis; one can be shown alone.
//!
//! Every segment is its own focusable widget, so egui gives Tab and arrow key navigation,
//! Enter and Space, and a screen reader name per segment.

use eframe::egui::{
    self, Align2, Color32, FontId, Key, Rect, RichText, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};
use rustation_geo::SegmentKind as TrackKind;
use rustation_time::GpsTime;

use super::cloud::{CLASS_COLORS, Info, Segment, SegmentKind};
use super::{Drag, Request, Viewer, color32};
use crate::edits::{self, Grip};
use crate::style;
use crate::text::{self, Lang, Text};
use crate::track::{self, Track, TrackSegment};

/// Horizontal extent of every segment in `0..width`, which stands for `axis.1` seconds from
/// `axis.0` on; segments in start order. True to time, except that each is at least `min` wide
/// and none overlaps the one before.
fn spans(segments: &[Segment], axis: (f32, f64), width: f32, min: f32) -> Vec<(f32, f32)> {
    let min = min.min(width / segments.len().max(1) as f32);
    let x = |t: f32| (f64::from(t - axis.0) / axis.1) as f32 * width;
    let mut next = 0.0;
    let mut out: Vec<(f32, f32)> = segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let x0 = x(s.start_s).max(next);
            // Lines of a merged file can overlap in time: the later one starts at its time.
            let end = segments
                .get(i + 1)
                .map_or(s.end_s, |n| s.end_s.min(n.start_s));
            next = x(end).max(x0 + min);
            (x0, next)
        })
        .collect();
    // Push back what was moved past the right end.
    let mut end = width;
    for (x0, x1) in out.iter_mut().rev() {
        *x1 = x1.min(end);
        *x0 = x0.min(*x1 - min);
        end = *x0;
    }
    out
}

/// Seconds from the first point to the last; never 0.
fn total_s(segments: &[Segment]) -> f64 {
    let first = segments.first().map_or(0.0, |s| s.start_s);
    let last = segments.iter().map(|s| s.end_s).fold(first, f32::max);
    f64::from(last - first).max(f64::EPSILON)
}

/// Seconds between axis labels, so that there are at most `max` intervals.
fn tick_step(total: f64, max: f64) -> f64 {
    const STEPS: [f64; 12] = [
        1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0,
    ];
    STEPS
        .into_iter()
        .find(|step| total / step <= max)
        .unwrap_or_else(|| (total / max / 3600.0).ceil() * 3600.0)
}

impl Viewer {
    /// Whether there is anything for [`Viewer::timeline`] to show.
    pub fn has_timeline(&mut self) -> bool {
        self.poll();
        self.track.as_ref().is_some_and(|t| !t.segments.is_empty())
            || self
                .scene
                .as_ref()
                .is_some_and(|s| !s.info.segments.is_empty())
    }

    /// The timeline, filling the available space.
    pub fn timeline(&mut self, ui: &mut Ui, lang: Lang) {
        let track = self.track.clone().filter(|t| !t.segments.is_empty());
        // the line whose range can be changed
        let line = track.as_ref().zip(self.selected).filter(|(t, i)| {
            let s = t.segments.get(*i);
            s.is_some_and(|s| s.kind == TrackKind::Survey && s.number > 0)
        });
        let bar = match (&track, &self.scene) {
            (Some(track), _) => Bar::of_track(lang, track),
            (_, Some(scene)) => Bar::of_cloud(lang, &scene.info),
            _ => return,
        };
        let (mut selected, mut playhead) = (self.selected, self.playhead);
        let mut drag = self.drag.filter(|d| Some(d.segment) == selected);
        let mut request = None;
        // A resizable panel takes the size of its content, so content that is a fraction of a
        // pixel too tall would grow it every frame. The scroll area has the panel's size.
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let range = line.map(|(track, segment)| Range {
                    track,
                    segment,
                    drag: &mut drag,
                    request: &mut request,
                });
                contents(ui, lang, &bar, &mut selected, &mut playhead, range)
            });
        self.drag = drag;
        if request.is_some() {
            self.request = request;
        }
        if selected != self.selected || playhead.total_cmp(&self.playhead).is_ne() {
            self.selected = selected;
            self.playhead = playhead;
            // The header was drawn with the old state.
            ui.ctx().request_repaint();
        }
    }
}

/// The survey line shown large, with the handles that change its range.
struct Range<'a> {
    track: &'a Track,
    /// Its index into the track's segments, with a duration.
    segment: usize,
    drag: &'a mut Option<Drag>,
    request: &'a mut Option<Request>,
}

/// Room around the line: a share of its duration, and at least seconds.
const ZOOM_MARGIN: (f64, f64) = (0.25, 5.0);

/// Keyboard step of a handle, and with Shift.
const KEY_STEP_NS: (i64, i64) = (100_000_000, 1_000_000_000);

impl Range<'_> {
    /// The part of the flight the bar shows, in seconds since its start.
    fn window(&self) -> (f64, f64) {
        if let Some(drag) = self.drag.as_ref() {
            return drag.window;
        }
        let s = &self.track.segments[self.segment];
        let since = |t| track::seconds(self.track.start(), t);
        let (a, b) = (since(s.t0), since(s.t1));
        let margin = ((b - a) * ZOOM_MARGIN.0).max(ZOOM_MARGIN.1);
        (
            (a - margin).max(0.0),
            (b + margin).min(self.track.duration_s()),
        )
    }

    /// Escape during a drag gives the line the range it had before.
    fn cancel(&mut self, ui: &Ui) {
        if self.drag.is_none()
            || !ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            return;
        }
        if let Some(drag) = self.drag.take() {
            self.ask(drag.from, true);
        }
    }

    /// Asks for `range`, if it is another one than shown or `done` ends a change.
    fn ask(&mut self, range: (GpsTime, GpsTime), done: bool) {
        let s = &self.track.segments[self.segment];
        if done || range != (s.t0, s.t1) {
            *self.request = Some(Request {
                segment: self.segment,
                range: Some(range),
                done,
            });
        }
    }

    /// Follows a drag of `grip`; `px_ns` is how many nanoseconds one pixel is.
    fn pointer(&mut self, ui: &Ui, response: &egui::Response, grip: Grip, px_ns: f64) {
        let s = self.track.segments[self.segment];
        if response.drag_started()
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            *self.drag = Some(Drag {
                segment: self.segment,
                grip,
                from: (s.t0, s.t1),
                press_x: press.x,
                window: self.window(),
            });
        }
        let Some(drag) = *self.drag else {
            return;
        };
        if drag.grip != grip || !(response.dragged() || response.drag_stopped()) {
            return;
        }
        let Some(pointer) = response
            .interact_pointer_pos()
            .or(ui.input(|i| i.pointer.latest_pos()))
        else {
            return;
        };
        let snaps: Vec<GpsTime> = self.track.auto.iter().flat_map(|s| [s.t0, s.t1]).collect();
        let range = edits::drag(
            grip,
            drag.from,
            (f64::from(pointer.x - drag.press_x) * px_ns) as i64,
            &snaps,
            (f64::from(style::RANGE_SNAP) * px_ns) as i64,
            edits::limits(self.track, self.segment),
        );
        self.ask(range, response.drag_stopped());
        if response.drag_stopped() {
            *self.drag = None;
        }
    }

    /// Arrows move a focused handle by 0.1 s, with Shift by 1 s.
    fn keys(&mut self, ui: &Ui, response: &egui::Response, grip: Grip) {
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        if !response.has_focus() {
            return;
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        let (presses, shift) = ui.input(|i| {
            let n = i.num_presses(Key::ArrowRight) as i64 - i.num_presses(Key::ArrowLeft) as i64;
            (n, i.modifiers.shift)
        });
        if presses == 0 {
            return;
        }
        let step = if shift { KEY_STEP_NS.1 } else { KEY_STEP_NS.0 };
        let s = self.track.segments[self.segment];
        let range = edits::drag(
            grip,
            (s.t0, s.t1),
            presses * step,
            &[],
            0,
            edits::limits(self.track, self.segment),
        );
        self.ask(range, true);
    }
}

/// What the bar shows: the segments of the track, or without one those of the cloud.
struct Bar {
    segments: Vec<Segment>,
    /// The index of each in the track or the cloud: what `selected` counts.
    index: Vec<usize>,
    /// Text inside each segment, if it fits.
    labels: Vec<Option<String>>,
    /// Tooltip and screen reader name of each.
    details: Vec<String>,
    fills: Vec<Color32>,
    /// GPST at time 0 of the axis, for the playhead; only a track has one.
    start: Option<GpsTime>,
    /// Where the bar begins, in the seconds of `segments`, and how many it shows.
    axis: (f32, f64),
}

fn fill(kind: SegmentKind, number: usize) -> Color32 {
    match kind {
        SegmentKind::Survey => color32(CLASS_COLORS[number % CLASS_COLORS.len()]),
        SegmentKind::Turn => style::TURN,
        SegmentKind::Transit => style::TRANSIT,
    }
}

impl Bar {
    fn of_cloud(lang: Lang, info: &Info) -> Self {
        let first = info.segments.first().map_or(0.0, |s| s.start_s);
        let detail = |s: &Segment| {
            let name = text::segment_name(lang, s.kind, s.line);
            let duration = f64::from(s.end_s - s.start_s);
            let start = f64::from(s.start_s - first);
            text::segment_detail(lang, &name, start, duration, s.points)
        };
        let number = |s: &Segment| {
            s.line
                .map_or(0, |l| info.lines.binary_search(&l).unwrap_or(0))
        };
        Self {
            axis: (first, total_s(&info.segments)),
            index: (0..info.segments.len()).collect(),
            segments: info.segments.clone(),
            labels: info
                .segments
                .iter()
                .map(|s| s.line.map(|l| l.to_string()))
                .collect(),
            details: info.segments.iter().map(detail).collect(),
            fills: info
                .segments
                .iter()
                .map(|s| fill(s.kind, number(s)))
                .collect(),
            start: None,
        }
    }

    fn of_track(lang: Lang, track: &Track) -> Self {
        let kind = |s: &TrackSegment| match s.kind {
            TrackKind::Survey => SegmentKind::Survey,
            TrackKind::Turn => SegmentKind::Turn,
            TrackKind::Transit => SegmentKind::Transit,
        };
        let since = |t| track::seconds(track.start(), t);
        let survey = |s: &TrackSegment| (s.kind == TrackKind::Survey).then_some(s.number);
        // those the edits left no room for are not on the bar
        let (index, shown): (Vec<usize>, Vec<&TrackSegment>) = track
            .segments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.number > 0)
            .unzip();
        Self {
            // the whole flight, whatever the segments cover
            axis: (0.0, track.duration_s().max(f64::EPSILON)),
            index,
            segments: shown
                .iter()
                .map(|s| Segment {
                    kind: kind(s),
                    line: survey(s),
                    start_s: since(s.t0) as f32,
                    end_s: since(s.t1) as f32,
                    points: 0,
                })
                .collect(),
            labels: shown
                .iter()
                .map(|s| survey(s).map(|n| text::track_name(s.kind, n)))
                .collect(),
            details: shown
                .iter()
                .map(|s| text::track_detail(lang, s, since(s.t0)))
                .collect(),
            fills: shown
                .iter()
                .map(|s| {
                    if s.skip {
                        style::TRACK_OTHER
                    } else {
                        fill(kind(s), usize::from(s.number.saturating_sub(1)))
                    }
                })
                .collect(),
            start: Some(track.start()),
        }
    }
}

/// The header, the bar with its axis, and the line about the isolated segment.
fn contents(
    ui: &mut Ui,
    lang: Lang,
    shown: &Bar,
    selected: &mut Option<usize>,
    playhead: &mut f64,
    mut range: Option<Range<'_>>,
) {
    let segments = &shown.segments;
    if segments.is_empty() {
        return;
    }
    let count = |kind| segments.iter().filter(|s| s.kind == kind).count();
    let id = ui.scope_id();
    let segment_id = |i: usize| id.with(("segment", i));
    let window = range.as_ref().map(Range::window);
    // before anything else takes the key
    if let Some(range) = &mut range {
        range.cancel(ui);
    }
    ui.horizontal_wrapped(|ui| {
        // Centres the texts on the button.
        ui.set_row_height(ui.spacing().interact_size.y);
        ui.label(
            RichText::new(Text::Timeline.get(lang))
                .size(style::FONT_CARD_TITLE)
                .strong(),
        );
        let counts = text::segment_counts(
            lang,
            count(SegmentKind::Survey),
            count(SegmentKind::Turn),
            count(SegmentKind::Transit),
        );
        ui.label(RichText::new(counts).color(style::MUTED));
        let button = egui::Button::new(Text::ShowAll.get(lang));
        if ui.add_enabled(selected.is_some(), button).clicked() {
            // The button is disabled now and would drop the keyboard focus.
            if let Some(i) = selected.take() {
                ui.memory_mut(|m| m.request_focus(segment_id(i)));
            }
        }
        if let Some(range) = &mut range {
            let s = range.track.segments[range.segment];
            ui.label(RichText::new(text::track_name(s.kind, s.number)).strong());
            ui.label(text::gps_range(lang, s.t0, s.t1));
            if s.edited {
                let marks = text::marks(lang, &s);
                let marks = marks.trim_start_matches(", ");
                ui.label(RichText::new(marks).color(style::WARN));
            }
            let auto = range.track.auto[range.segment];
            let changed = (s.t0, s.t1) != (auto.t0, auto.t1);
            let button = egui::Button::new(Text::ResetLine.get(lang));
            let room = edits::can_reset(range.track, range.segment);
            let response = ui.add_enabled(changed && room, button);
            if response
                .on_disabled_hover_text(if room { "" } else { Text::NoRoom.get(lang) })
                .clicked()
            {
                *range.request = Some(Request {
                    segment: range.segment,
                    range: None,
                    done: true,
                });
            }
        }
    });

    // Room below the bar for the axis and the line about the isolated segment.
    let row = ui.text_style_height(&egui::TextStyle::Small);
    // zoomed, the header says what is shown and the dimension line is above the bar
    let below = match window {
        Some(_) => row,
        None => row + ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y,
    };
    let above = window.map_or(0.0, |_| row);
    // Room around the bar for the outlines.
    let edge = 2.0 * style::FOCUS_WIDTH;
    let height = (ui.available_height() - below - above)
        .floor()
        .max(style::TIMELINE_BAR_MIN + 2.0 * edge);
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), above + height + row),
        Sense::hover(),
    );
    let bar = Rect::from_min_size(area.min + vec2(0.0, above), vec2(area.width(), height));
    let bar = bar.shrink(edge);
    // the seconds at both ends of the bar
    let (lo, hi) = window.unwrap_or((0.0, shown.axis.1));
    let span = (hi - lo).max(f64::EPSILON);
    let x_of = |t: f64| bar.left() + ((t - lo) / span) as f32 * bar.width();

    let mut outlines = Vec::new();
    let extents = match window {
        // true to time, cut at the ends of the bar
        Some(_) => segments
            .iter()
            .map(|s| {
                let at = |t: f32| x_of(f64::from(t).clamp(lo, hi)) - bar.left();
                (at(s.start_s), at(s.end_s))
            })
            .collect(),
        None => spans(
            segments,
            shown.axis,
            bar.width(),
            style::TIMELINE_SEGMENT_MIN,
        ),
    };
    if shown.start.is_some() {
        // shows where no segment covers the flight
        let strip = vec2(bar.width(), bar.height() * style::TIMELINE_TRANSIT_HEIGHT);
        let strip = Rect::from_center_size(bar.center(), strip);
        ui.painter().rect_filled(strip, 1.0, style::TRACK_OTHER);
    }
    for (k, (s, (x0, x1))) in segments.iter().zip(extents).enumerate() {
        if window.is_some() && (f64::from(s.end_s) <= lo || f64::from(s.start_s) >= hi) {
            continue;
        }
        let i = shown.index[k];
        let rect = Rect::from_x_y_ranges(bar.left() + x0..=bar.left() + x1, bar.y_range());
        // the line shown large can be dragged as a whole
        let movable = range.as_ref().is_some_and(|r| r.segment == i);
        let sense = if movable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let response = ui.interact(rect, segment_id(i), sense);
        if movable && let Some(range) = &mut range {
            range.pointer(
                ui,
                &response,
                Grip::Body,
                span * 1e9 / f64::from(bar.width()),
            );
        }
        if response.clicked() {
            // For Escape; a pointer click does not focus by itself.
            response.request_focus();
            *selected = (*selected != Some(i)).then_some(i);
        }
        if response.has_focus() {
            // Escape shows all and keeps the focus; with all shown it leaves the bar.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        escape: selected.is_some(),
                        ..Default::default()
                    },
                );
            });
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                *selected = None;
            }
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
        }
        let share = match s.kind {
            SegmentKind::Survey => 1.0,
            SegmentKind::Turn => style::TIMELINE_TURN_HEIGHT,
            SegmentKind::Transit => style::TIMELINE_TRANSIT_HEIGHT,
        };
        let fill = shown.fills[k];
        // A hairline between neighbours.
        let body = Rect::from_center_size(
            rect.center(),
            vec2((rect.width() - 1.0).max(1.0), rect.height() * share),
        );
        ui.painter().rect_filled(body, 1.0, fill);
        if let Some(label) = &shown.labels[k] {
            let galley = ui.painter().layout_no_wrap(
                label.clone(),
                FontId::proportional(style::FONT_SMALL),
                style::text_on(fill),
            );
            if galley.size().x <= body.width() {
                let at = body.center() - galley.size() / 2.0;
                ui.painter().galley(at, galley, style::text_on(fill));
            }
        }
        let label = shown.details[k].as_str();
        response.widget_info(|| {
            WidgetInfo::selected(Role::Button, ui.is_enabled(), *selected == Some(i), label)
        });
        if response.has_focus() {
            outlines.push((rect.expand(style::FOCUS_WIDTH), style::focus_stroke()));
        }
        if *selected == Some(i) {
            outlines.push((rect, Stroke::new(style::FOCUS_WIDTH, style::TEXT)));
        }
        response.on_hover_text(label);
    }
    // Over the neighbours.
    for (rect, stroke) in outlines {
        ui.painter()
            .rect_stroke(rect, 1.0, stroke, StrokeKind::Outside);
    }

    if let Some(range) = &mut range {
        handles(ui, lang, id, bar, &x_of, span, range);
    }

    let total = shown.axis.1;
    let step = tick_step(
        span,
        f64::from(bar.width() / style::TIMELINE_TICK_SPACE).max(1.0),
    );
    for k in (lo / step).ceil() as u32..=(hi / step) as u32 {
        let t = f64::from(k) * step;
        let x = x_of(t);
        let galley = ui.painter().layout_no_wrap(
            text::clock(t),
            FontId::proportional(style::FONT_SMALL),
            style::MUTED,
        );
        // Centred on its time, but inside the bar at the ends.
        let left = (x - galley.size().x / 2.0)
            .min(bar.right() - galley.size().x)
            .max(bar.left());
        let top = area.top() + above + height;
        ui.painter().galley(pos2(left, top), galley, style::MUTED);
        ui.painter().vline(
            x,
            Align2::CENTER_BOTTOM.pos_in_rect(&bar).y..=top,
            Stroke::new(1.0, style::FIELD_BORDER),
        );
    }

    if let Some(start) = shown.start {
        let axis = Rect::from_x_y_ranges(bar.x_range(), bar.bottom()..=area.bottom());
        let response = ui.interact(axis, id.with("playhead"), Sense::click_and_drag());
        playhead_input(ui, &response, bar, (lo, span), total, playhead);
        if (lo..=hi).contains(playhead) {
            let x = x_of(*playhead);
            ui.painter().vline(
                x,
                bar.top()..=area.bottom(),
                Stroke::new(1.0, style::PLAYHEAD),
            );
            let (h, y) = (style::PLAYHEAD_HANDLE, bar.bottom());
            ui.painter().add(Shape::convex_polygon(
                vec![
                    pos2(x, y),
                    pos2(x + h, y + 2.0 * h),
                    pos2(x - h, y + 2.0 * h),
                ],
                style::PLAYHEAD,
                Stroke::NONE,
            ));
        }
        if response.has_focus() {
            ui.painter()
                .rect_stroke(axis, 1.0, style::focus_stroke(), StrokeKind::Inside);
        }
        let label = text::playhead(lang, *playhead);
        response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *playhead, &label));
        let t = GpsTime::from_ns(start.as_ns() + (*playhead * 1e9) as i64);
        response.on_hover_text(format!("{label}\n{}", text::gps_time_of_day(lang, t)));
    }

    // a drag that ended elsewhere, for example with the window losing the pointer
    if let Some(range) = &mut range
        && range.drag.is_some()
        && !ui.input(|i| i.pointer.primary_down())
        && !range.request.is_some_and(|r| r.done)
    {
        let s = range.track.segments[range.segment];
        range.ask((s.t0, s.t1), true);
        *range.drag = None;
    }

    if window.is_none() {
        // Empty with all shown, so the bar does not move.
        let detail = selected
            .and_then(|i| shown.index.iter().position(|&n| n == i))
            .and_then(|k| shown.details.get(k));
        let line = detail.map_or_else(String::new, |d| text::showing(lang, d));
        ui.add(egui::Label::new(line).truncate());
    }
}

/// The handles at both ends of the line, and its dimension line above the bar.
fn handles(
    ui: &mut Ui,
    lang: Lang,
    id: egui::Id,
    bar: Rect,
    x_of: &impl Fn(f64) -> f32,
    span: f64,
    range: &mut Range<'_>,
) {
    let s = range.track.segments[range.segment];
    let name = text::track_name(s.kind, s.number);
    let since = |t| track::seconds(range.track.start(), t);
    let px_ns = span * 1e9 / f64::from(bar.width());
    let (x0, x1) = (x_of(since(s.t0)), x_of(since(s.t1)));
    let ends = [
        (
            Grip::Start,
            "start",
            x0,
            s.t0,
            text::line_start(lang, &name),
        ),
        (Grip::End, "end", x1, s.t1, text::line_end(lang, &name)),
    ];
    for (grip, key, x, t, label) in ends {
        let rect = Rect::from_center_size(
            pos2(x, bar.center().y),
            vec2(style::RANGE_HANDLE, bar.height()),
        );
        let response = ui.interact(rect, id.with(key), Sense::click_and_drag());
        range.pointer(ui, &response, grip, px_ns);
        range.keys(ui, &response, grip);
        ui.painter().rect_filled(rect, 2.0, style::ACCENT_TEXT);
        if response.has_focus() {
            ui.painter()
                .rect_stroke(rect, 2.0, style::focus_stroke(), StrokeKind::Outside);
        }
        let value = since(t);
        response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), value, &label));
        response
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(label);
    }
    // the dimension line: an arrow from end to end, broken by its label
    let y = bar.top() - ui.text_style_height(&egui::TextStyle::Small) / 2.0 - style::FOCUS_WIDTH;
    let stroke = Stroke::new(1.0, style::TEXT);
    let galley = ui.painter().layout_no_wrap(
        text::dimension(&s),
        FontId::proportional(style::FONT_SMALL),
        style::TEXT,
    );
    let middle = (x0 + x1) / 2.0;
    let half = galley.size().x / 2.0 + style::DIMENSION_ARROW;
    for (tip, inward) in [(x0, 1.0), (x1, -1.0)] {
        let head = style::DIMENSION_ARROW;
        ui.painter().hline(
            tip.min(middle - inward * half)..=tip.max(middle - inward * half),
            y,
            stroke,
        );
        ui.painter().add(Shape::convex_polygon(
            vec![
                pos2(tip, y),
                pos2(tip + inward * head, y - head / 2.0),
                pos2(tip + inward * head, y + head / 2.0),
            ],
            style::TEXT,
            Stroke::NONE,
        ));
    }
    let at = pos2(middle, y) - galley.size() / 2.0;
    ui.painter().galley(at, galley, style::TEXT);
}

/// A click or drag on the axis moves the playhead; arrows step 1 s, with Shift 10 s. The bar
/// shows `shown.1` seconds from `shown.0` on, of `total`.
fn playhead_input(
    ui: &Ui,
    response: &egui::Response,
    bar: Rect,
    shown: (f64, f64),
    total: f64,
    playhead: &mut f64,
) {
    if response.clicked() || response.drag_started() {
        response.request_focus();
    }
    if (response.clicked() || response.dragged())
        && let Some(p) = response.interact_pointer_pos()
    {
        let share = f64::from((p.x - bar.left()) / bar.width().max(1.0));
        *playhead = shown.0 + share.clamp(0.0, 1.0) * shown.1;
    }
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        let steps = ui.input(|i| {
            let n = i.num_presses(Key::ArrowRight) as f64 - i.num_presses(Key::ArrowLeft) as f64;
            n * if i.modifiers.shift { 10.0 } else { 1.0 }
        });
        *playhead += steps;
    }
    *playhead = playhead.clamp(0.0, total);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_gives_numbered_bars_and_a_playhead() {
        let traj = crate::track::tests::flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let bar = Bar::of_track(Lang::En, &Track::from_trajectory(&traj).unwrap());
        let labels: Vec<_> = bar.labels.iter().flatten().collect();
        assert_eq!(labels, ["J01", "J02"]);
        assert!(bar.start.is_some() && bar.details.len() == bar.segments.len());
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let (mut selected, mut playhead) = (None, 500.0);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            contents(ui, Lang::En, &bar, &mut selected, &mut playhead, None);
        });
        out.textures_delta.clear();
        // kept on the axis
        assert_eq!(playhead, 120.0);
    }

    fn segments(times: &[(f32, f32)]) -> Vec<Segment> {
        times
            .iter()
            .map(|&(start_s, end_s)| Segment {
                kind: SegmentKind::Turn,
                line: None,
                start_s,
                end_s,
                points: 1,
            })
            .collect()
    }

    fn check(extents: &[(f32, f32)], width: f32, min: f32) {
        let mut end = 0.0;
        for &(x0, x1) in extents {
            assert!(x0 >= end - 1e-3 && x1 - x0 >= min - 1e-3, "{extents:?}");
            end = x1;
        }
        assert!(end <= width + 1e-3, "{extents:?}");
    }

    #[test]
    fn spans_are_wide_enough_and_do_not_overlap() {
        let s = segments(&[(10.0, 50.0), (50.0, 50.1), (50.2, 90.0), (110.0, 110.0)]);
        let out = spans(&s, (10.0, total_s(&s)), 1000.0, 8.0);
        check(&out, 1000.0, 8.0);
        assert_eq!(out[0], (0.0, 400.0));
        assert_eq!(out[1], (400.0, 408.0));
        // the next one ends where its time says
        assert!((out[2].1 - 800.0).abs() < 1e-3);
        assert_eq!(out[3], (992.0, 1000.0));
        // overlapping lines of a merged file start at their own times
        let s = segments(&[(0.0, 90.0), (20.0, 30.0), (100.0, 100.0)]);
        assert_eq!(spans(&s, (0.0, 100.0), 1000.0, 8.0)[1], (200.0, 300.0));
        // a flight longer than its segments: they keep their place on it
        let s = segments(&[(20.0, 40.0)]);
        assert_eq!(spans(&s, (0.0, 80.0), 800.0, 8.0), [(200.0, 400.0)]);
        // more segments than the width can hold at the minimum
        let many: Vec<(f32, f32)> = (0..255).map(|i| (i as f32, i as f32)).collect();
        check(
            &spans(&segments(&many), (0.0, 254.0), 600.0, 8.0),
            600.0,
            600.0 / 255.0,
        );
        assert!(spans(&[], (0.0, 1.0), 100.0, 8.0).is_empty());
    }

    /// Three segments: line 1, a turn, line 2.
    fn info() -> Info {
        let mut list = segments(&[(0.0, 40.0), (45.0, 55.0), (60.0, 100.0)]);
        for (i, line) in [(0, 1), (2, 2)] {
            list[i].kind = SegmentKind::Survey;
            list[i].line = Some(line);
        }
        Info {
            origin: [0.0; 3],
            min: [0.0; 3],
            max: [0.0; 3],
            total: 3,
            shown: 3,
            has_color: false,
            height: (0.0, 0.0),
            intensity: (0.0, 0.0),
            lines: vec![1, 2],
            max_return: 1,
            segments: list,
            time_origin: None,
        }
    }

    #[test]
    fn keyboard_reaches_and_isolates_every_segment() {
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let bar = Bar::of_cloud(Lang::En, &info());
        let mut selected = None;
        let press = |selected: &mut Option<usize>, key| {
            let event = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            for events in [vec![event(true)], vec![event(false)], vec![]] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 150.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    contents(ui, Lang::En, &bar, selected, &mut 0.0, None);
                });
                // no renderer to take them
                out.textures_delta.clear();
            }
        };
        // "Show all" is disabled, so the first Tab lands on the first segment.
        press(&mut selected, Key::Tab);
        press(&mut selected, Key::Enter);
        assert_eq!(selected, Some(0));
        press(&mut selected, Key::ArrowRight);
        press(&mut selected, Key::Space);
        assert_eq!(selected, Some(1));
        press(&mut selected, Key::Escape);
        assert_eq!(selected, None);
        // Escape kept the focus
        press(&mut selected, Key::ArrowRight);
        press(&mut selected, Key::Enter);
        assert_eq!(selected, Some(2));
        // again: show all
        press(&mut selected, Key::Enter);
        assert_eq!(selected, None);
    }

    #[test]
    fn escape_during_a_drag_restores_the_range() {
        let traj = crate::track::tests::flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let track = Track::from_trajectory(&traj).unwrap();
        let bar = Bar::of_track(Lang::En, &track);
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let s = track.segments[0];
        let from = (s.t0, GpsTime::from_ns(s.t1.as_ns() - 1_000_000_000));
        let mut drag = Some(Drag {
            segment: 0,
            grip: Grip::End,
            from,
            press_x: 0.0,
            window: (0.0, 70.0),
        });
        let (mut selected, mut request) = (Some(0), None);
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let range = Range {
                track: &track,
                segment: 0,
                drag: &mut drag,
                request: &mut request,
            };
            contents(ui, Lang::En, &bar, &mut selected, &mut 0.0, Some(range));
        });
        out.textures_delta.clear();
        assert!(drag.is_none());
        let asked = Request {
            segment: 0,
            range: Some(from),
            done: true,
        };
        assert_eq!(request, Some(asked));
        // the line stays chosen
        assert_eq!(selected, Some(0));
    }

    #[test]
    fn arrows_on_a_handle_ask_for_a_new_range() {
        let traj = crate::track::tests::flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let track = Track::from_trajectory(&traj).unwrap();
        let bar = Bar::of_track(Lang::En, &track);
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let (mut selected, mut drag, mut request) = (Some(0), None, None);
        let mut frame = |events: Vec<egui::Event>, focus: bool, request: &mut Option<Request>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 150.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                // the handle of the end of the line
                if focus {
                    let id = ui.scope_id().with("end");
                    ui.memory_mut(|m| m.request_focus(id));
                }
                let range = Range {
                    track: &track,
                    segment: 0,
                    drag: &mut drag,
                    request,
                };
                contents(ui, Lang::En, &bar, &mut selected, &mut 0.0, Some(range));
            });
            out.textures_delta.clear();
        };
        frame(vec![], true, &mut request);
        frame(vec![], false, &mut request);
        assert_eq!(request, None);
        let left = egui::Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![left], false, &mut request);
        let s = track.segments[0];
        let end = GpsTime::from_ns(s.t1.as_ns() - KEY_STEP_NS.0);
        let asked = Request {
            segment: 0,
            range: Some((s.t0, end)),
            done: true,
        };
        assert_eq!(request, Some(asked));
    }

    #[test]
    fn ticks_fit() {
        assert_eq!(tick_step(100.0, 10.0), 10.0);
        assert_eq!(tick_step(1200.0, 9.0), 300.0);
        assert_eq!(tick_step(100_000.0, 5.0), 21_600.0);
        for total in [0.5, 7.0, 3599.0, 1e7] {
            assert!(total / tick_step(total, 4.0) <= 4.0);
        }
    }
}
