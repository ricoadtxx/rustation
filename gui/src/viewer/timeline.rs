//! The timeline below the view. With a trajectory: the time axis of the flight with the playhead,
//! and for the active survey line its range, which can be dragged. Without one: the segments of
//! the loaded cloud along the time axis, one of which can be shown alone.
//!
//! Everything that can be clicked or dragged is a focusable widget, so egui gives Tab navigation,
//! Enter and Space, and a screen reader name for each.

use eframe::egui::{
    self, Align2, Color32, FontId, Key, Rect, RichText, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};
use rustation_geo::SegmentKind as TrackKind;
use rustation_time::GpsTime;

use super::cloud::{CLASS_COLORS, Info, Segment, SegmentKind};
use super::{Drag, Request, Viewer, color32};
use crate::edits::{self, Grip};
use crate::style::{self, Icon};
use crate::text::{self, Lang, Text};
use crate::track::{self, Track};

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
        let cloud = match (&track, &self.scene) {
            (None, Some(scene)) => Some(Bar::of_cloud(lang, &scene.info)),
            (None, None) => return,
            _ => None,
        };
        // the line whose range can be changed
        let line = track.as_ref().zip(self.selected).filter(|(t, i)| {
            let s = t.segments.get(*i);
            s.is_some_and(|s| s.kind == TrackKind::Survey && s.number > 0)
        });
        let (mut selected, mut playhead) = (self.selected, self.playhead);
        let mut snap = self.snap;
        let mut drag = self.drag.filter(|d| Some(d.segment) == selected);
        let mut request = None;
        // A resizable panel takes the size of its content, so content that is a fraction of a
        // pixel too tall would grow it every frame. The scroll area has the panel's size.
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                if let Some(bar) = &cloud {
                    cloud_contents(ui, lang, bar, &mut selected);
                } else if let Some(t) = &track {
                    let range = line.map(|(track, segment)| Range {
                        track,
                        segment,
                        snap: &mut snap,
                        drag: &mut drag,
                        request: &mut request,
                    });
                    track_contents(ui, lang, t, &mut selected, &mut playhead, range);
                }
            });
        // a release nothing saw (the window was locked) must not leave a drag behind
        self.drag = drag.filter(|_| ui.input(|i| i.pointer.any_down()));
        if request.is_some() {
            self.request = request;
        }
        if selected != self.selected
            || snap != self.snap
            || playhead.total_cmp(&self.playhead).is_ne()
        {
            self.selected = selected;
            self.playhead = playhead;
            self.snap = snap;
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
    /// Whether dragged ends go to the borders of the survey lines.
    snap: &'a mut bool,
    drag: &'a mut Option<Drag>,
    request: &'a mut Option<Request>,
}

/// Room around the line: a share of its duration, and at least seconds.
const ZOOM_MARGIN: (f64, f64) = (0.25, 20.0);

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

    /// Where the automatic survey lines begin and end; none with snapping off.
    fn borders(&self) -> Vec<GpsTime> {
        if !*self.snap {
            return Vec::new();
        }
        let lines = self
            .track
            .auto
            .iter()
            .filter(|s| s.kind == TrackKind::Survey);
        lines.flat_map(|s| [s.t0, s.t1]).collect()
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
        let snaps = self.borders();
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
                    escape: true,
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
        }
    }
}

/// The title of the panel and the "show all" icon, which needs a shown segment.
fn title(ui: &mut Ui, lang: Lang, counts: &str, selected: &mut Option<usize>) -> bool {
    ui.set_min_height(style::VIEW_BUTTON);
    ui.label(
        RichText::new(Text::Timeline.get(lang))
            .size(style::FONT_CARD_TITLE)
            .strong(),
    )
    .on_hover_text(counts);
    let show_all = ui.add_enabled_ui(selected.is_some(), |ui| {
        style::view_button(ui, Icon::Fit, Text::ShowAll.get(lang), false)
    });
    show_all.inner.clicked()
}

/// The segments of a cloud without a trajectory: header, bar, axis and the shown segment.
fn cloud_contents(ui: &mut Ui, lang: Lang, shown: &Bar, selected: &mut Option<usize>) {
    let segments = &shown.segments;
    if segments.is_empty() {
        return;
    }
    let count = |kind| segments.iter().filter(|s| s.kind == kind).count();
    let counts = text::segment_counts(
        lang,
        count(SegmentKind::Survey),
        count(SegmentKind::Turn),
        count(SegmentKind::Transit),
    );
    let id = ui.scope_id();
    let segment_id = |i: usize| id.with(("segment", i));
    ui.horizontal(|ui| {
        // The button is disabled after the click and would drop the keyboard focus.
        if title(ui, lang, &counts, selected)
            && let Some(i) = selected.take()
        {
            ui.memory_mut(|m| m.request_focus(segment_id(i)));
        }
        let counts = RichText::new(&counts).color(style::MUTED);
        ui.add(egui::Label::new(counts).truncate());
    });

    // Room below the bar for the axis and the line about the isolated segment.
    let row = ui.text_style_height(&egui::TextStyle::Small);
    let below = row + ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
    // Room around the bar for the outlines.
    let edge = 2.0 * style::FOCUS_WIDTH;
    let height = (ui.available_height() - below)
        .floor()
        .max(style::TIMELINE_BAR_MIN + 2.0 * edge);
    let (area, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height + row), Sense::hover());
    let bar = Rect::from_min_size(area.min, vec2(area.width(), height)).shrink(edge);
    let extents = spans(
        segments,
        shown.axis,
        bar.width(),
        style::TIMELINE_SEGMENT_MIN,
    );
    let mut outlines = Vec::new();
    for (k, (s, (x0, x1))) in segments.iter().zip(extents).enumerate() {
        let i = shown.index[k];
        let rect = Rect::from_x_y_ranges(bar.left() + x0..=bar.left() + x1, bar.y_range());
        let response = ui.interact(rect, segment_id(i), Sense::click());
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

    let total = shown.axis.1;
    let step = tick_step(
        total,
        f64::from(bar.width() / style::TIMELINE_TICK_SPACE).max(1.0),
    );
    let x_of = |t: f64| bar.left() + (t / total) as f32 * bar.width();
    for k in 0..=(total / step) as u32 {
        let t = f64::from(k) * step;
        tick(ui, bar, x_of(t), area.top() + height, text::clock(t));
    }

    // Empty with all shown, so the bar does not move.
    let detail = selected
        .and_then(|i| shown.index.iter().position(|&n| n == i))
        .and_then(|k| shown.details.get(k));
    let line = detail.map_or_else(String::new, |d| text::showing(lang, d));
    ui.add(egui::Label::new(line).truncate());
}

/// A label of the time axis: centred on `x`, but inside the bar at the ends.
fn tick(ui: &Ui, bar: Rect, x: f32, top: f32, label: String) {
    let galley =
        ui.painter()
            .layout_no_wrap(label, FontId::proportional(style::FONT_SMALL), style::MUTED);
    let left = (x - galley.size().x / 2.0)
        .min(bar.right() - galley.size().x)
        .max(bar.left());
    ui.painter().galley(pos2(left, top), galley, style::MUTED);
    ui.painter().vline(
        x,
        Align2::CENTER_BOTTOM.pos_in_rect(&bar).y..=top,
        Stroke::new(1.0, style::FIELD_BORDER),
    );
}

/// The header, the time axis with the playhead, and the range of the active line.
fn track_contents(
    ui: &mut Ui,
    lang: Lang,
    track: &Track,
    selected: &mut Option<usize>,
    playhead: &mut f64,
    mut range: Option<Range<'_>>,
) {
    let count = |kind| {
        let of = |s: &&track::TrackSegment| s.kind == kind && s.number > 0;
        track.segments.iter().filter(of).count()
    };
    let counts = text::segment_counts(
        lang,
        count(TrackKind::Survey),
        count(TrackKind::Turn),
        count(TrackKind::Transit),
    );
    let id = ui.scope_id();
    let window = range.as_ref().map(Range::window);
    // before anything else takes the key
    if let Some(range) = &mut range {
        range.cancel(ui);
    }
    ui.horizontal(|ui| {
        if title(ui, lang, &counts, selected) {
            *selected = None;
            ui.memory_mut(|m| m.request_focus(id.with("playhead")));
        }
        let Some(range) = &mut range else {
            let hint = RichText::new(Text::TimelineHint.get(lang)).color(style::MUTED);
            ui.add(egui::Label::new(hint).truncate())
                .on_hover_text(&counts);
            return;
        };
        let s = range.track.segments[range.segment];
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let auto = range.track.auto[range.segment];
            let changed = (s.t0, s.t1) != (auto.t0, auto.t1);
            let room = edits::can_reset(range.track, range.segment);
            let reset = ui.add_enabled_ui(changed && room, |ui| {
                style::view_button(ui, Icon::Undo, Text::ResetLine.get(lang), false)
            });
            if reset
                .inner
                .on_disabled_hover_text(if room { "" } else { Text::NoRoom.get(lang) })
                .clicked()
            {
                *range.request = Some(Request {
                    segment: range.segment,
                    range: None,
                    done: true,
                });
            }
            let name = Text::SnapToLines.get(lang);
            if style::view_button(ui, Icon::Snap, name, *range.snap).clicked() {
                *range.snap = !*range.snap;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if s.edited {
                    let header = text::line_header(&s);
                    ui.label(header);
                    let mark = RichText::new(Text::Edited.get(lang)).color(style::EDITED);
                    ui.add(egui::Label::new(mark).truncate());
                } else {
                    ui.add(egui::Label::new(text::line_header(&s)).truncate());
                }
            });
        });
    });

    // the dimension line above the bar, the axis below it
    let row = ui.text_style_height(&egui::TextStyle::Small);
    let edge = 2.0 * style::FOCUS_WIDTH;
    let height = (ui.available_height() - 2.0 * row)
        .floor()
        .max(style::TIMELINE_BAR_MIN + 2.0 * edge);
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), row + height + row),
        Sense::hover(),
    );
    let bar = Rect::from_min_size(area.min + vec2(0.0, row), vec2(area.width(), height));
    let bar = bar.shrink(edge);
    let total = track.duration_s();
    // the seconds at both ends of the bar
    let (lo, hi) = window.unwrap_or((0.0, total));
    let span = (hi - lo).max(f64::EPSILON);
    let x_of = |t: f64| bar.left() + ((t - lo) / span) as f32 * bar.width();
    ui.painter()
        .rect_filled(bar, style::RADIUS_BUTTON, style::SIDEBAR);

    // under the range, which takes the pointer where the two meet
    let plot = Rect::from_x_y_ranges(bar.x_range(), bar.top()..=area.bottom());
    let playhead_response = ui.interact(plot, id.with("playhead"), Sense::click_and_drag());
    playhead_input(ui, &playhead_response, bar, (lo, span), total, playhead);

    // hh:mm:ss of the GPS day, on round values of it
    let start = track.start();
    let day_s = start.week_sow().1.rem_euclid(86_400.0);
    let step = tick_step(
        span,
        f64::from(bar.width() / style::TIMELINE_TICK_SPACE).max(1.0),
    );
    let mut k = ((day_s + lo) / step).ceil();
    while k * step - day_s <= hi {
        let label = text::hms((k * step).rem_euclid(86_400.0));
        tick(ui, bar, x_of(k * step - day_s), bar.bottom() + edge, label);
        k += 1.0;
    }

    if let Some(range) = &mut range {
        line_range(ui, lang, id, bar, (lo, span), range, selected, playhead);
    }

    if (lo..=hi).contains(playhead) {
        let x = x_of(*playhead);
        ui.painter().vline(
            x,
            bar.top()..=bar.bottom(),
            Stroke::new(style::TRACK_WIDTH, style::PLAYHEAD),
        );
        let (h, y) = (style::PLAYHEAD_HANDLE, bar.bottom());
        ui.painter().add(Shape::convex_polygon(
            vec![pos2(x, y - 2.0 * h), pos2(x + h, y), pos2(x - h, y)],
            style::PLAYHEAD,
            Stroke::NONE,
        ));
    }
    if playhead_response.has_focus() {
        ui.painter()
            .rect_stroke(plot, 1.0, style::focus_stroke(), StrokeKind::Inside);
    }
    let label = text::playhead(lang, *playhead);
    playhead_response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *playhead, &label));
    let t = GpsTime::from_ns(start.as_ns() + (*playhead * 1e9) as i64);
    playhead_response.on_hover_text(format!("{label}\n{}", text::gps_time_of_day(lang, t)));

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
}

/// The region over the range of the active line, its two edges and its dimension line, and the
/// borders of the survey lines that an end snaps to. `shown` is the first second on the bar and
/// how many it shows.
#[allow(clippy::too_many_arguments)]
fn line_range(
    ui: &mut Ui,
    lang: Lang,
    id: egui::Id,
    bar: Rect,
    shown: (f64, f64),
    range: &mut Range<'_>,
    selected: &mut Option<usize>,
    playhead: &mut f64,
) {
    let s = range.track.segments[range.segment];
    let name = text::track_name(s.kind, s.number);
    let start = range.track.start();
    let since = |t| track::seconds(start, t);
    let (lo, span) = shown;
    let x_of = |t: f64| bar.left() + ((t - lo) / span) as f32 * bar.width();
    let px_ns = span * 1e9 / f64::from(bar.width());
    let (x0, x1) = (x_of(since(s.t0)), x_of(since(s.t1)));
    let color = if s.ranged {
        style::EDITED
    } else {
        style::ACCENT_TEXT
    };

    for t in range.borders() {
        let x = x_of(since(t));
        if bar.x_range().contains(x) {
            ui.painter().extend(Shape::dashed_line(
                &[pos2(x, bar.top()), pos2(x, bar.bottom())],
                Stroke::new(1.0, style::FIELD_BORDER),
                style::DIMENSION_ARROW,
                style::DIMENSION_ARROW,
            ));
        }
    }

    let region = Rect::from_x_y_ranges(x0..=x1, bar.y_range()).intersect(bar);
    let body = ui.interact(region, id.with("body"), Sense::click_and_drag());
    range.pointer(ui, &body, Grip::Body, px_ns);
    range.keys(ui, &body, Grip::Body);
    if body.clicked()
        && let Some(p) = body.interact_pointer_pos()
    {
        *playhead = lo + f64::from((p.x - bar.left()) / bar.width().max(1.0)) * span;
    }
    if body.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        *selected = None;
    }
    let fill = color.gamma_multiply(style::RANGE_FILL);
    ui.painter().rect_filled(region, 0.0, fill);
    if body.has_focus() {
        ui.painter()
            .rect_stroke(region, 0.0, style::focus_stroke(), StrokeKind::Inside);
    }
    let detail = text::track_detail(lang, &s, since(s.t0));
    body.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), true, &detail));
    body.on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(text::track_tip(&s));

    let ends = [
        (
            Grip::Start,
            "start",
            x0,
            s.t0,
            1.0,
            text::line_start(lang, &name),
        ),
        (
            Grip::End,
            "end",
            x1,
            s.t1,
            -1.0,
            text::line_end(lang, &name),
        ),
    ];
    for (grip, key, x, t, inward, label) in ends {
        let rect = Rect::from_center_size(
            pos2(x, bar.center().y),
            vec2(style::RANGE_HANDLE, bar.height()),
        );
        let response = ui.interact(rect, id.with(key), Sense::click_and_drag());
        range.pointer(ui, &response, grip, px_ns);
        range.keys(ui, &response, grip);
        if response.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            *selected = None;
        }
        // the edge and its mark, which points into the range
        ui.painter()
            .vline(x, bar.y_range(), Stroke::new(style::FOCUS_WIDTH, color));
        let (size, y) = (style::RANGE_HANDLE, bar.center().y);
        ui.painter().add(Shape::convex_polygon(
            vec![
                pos2(x, y - size),
                pos2(x + inward * size, y),
                pos2(x, y + size),
            ],
            color,
            Stroke::NONE,
        ));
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
    let stroke = Stroke::new(1.0, color);
    let galley = ui.painter().layout_no_wrap(
        text::dimension(&s),
        FontId::proportional(style::FONT_SMALL),
        color,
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
            color,
            Stroke::NONE,
        ));
    }
    let at = pos2(middle, y) - galley.size() / 2.0;
    ui.painter().galley(at, galley, color);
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
    fn the_axis_keeps_the_playhead_in_the_flight() {
        let traj = crate::track::tests::flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let track = Track::from_trajectory(&traj).unwrap();
        let ctx = egui::Context::default();
        style::apply(&ctx);
        ctx.enable_accesskit();
        let (mut selected, mut playhead) = (None, 500.0);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            track_contents(ui, Lang::En, &track, &mut selected, &mut playhead, None);
        });
        out.textures_delta.clear();
        assert_eq!(playhead, 120.0);
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        for name in [
            Text::ShowAll.get(Lang::En),
            &text::playhead(Lang::En, 120.0),
        ] {
            assert!(nodes.iter().any(|(_, n)| n.label() == Some(name)), "{name}");
        }
    }

    #[test]
    fn the_view_of_a_line_has_a_margin_and_snapping_can_be_off() {
        let traj = crate::track::tests::flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let track = Track::from_trajectory(&traj).unwrap();
        let (mut snap, mut drag, mut request) = (true, None, None);
        let range = Range {
            track: &track,
            segment: 0,
            snap: &mut snap,
            drag: &mut drag,
            request: &mut request,
        };
        let s = track.segments[0];
        let (a, b) = (
            track::seconds(track.start(), s.t0),
            track::seconds(track.start(), s.t1),
        );
        // at least 20 s to each side, cut to the flight
        assert_eq!(
            range.window(),
            ((a - 20.0).max(0.0), (b + 20.0).min(track.duration_s()))
        );
        assert!(range.borders().contains(&s.t1));
        *range.snap = false;
        assert!(range.borders().is_empty());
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
                    cloud_contents(ui, Lang::En, &bar, selected);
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
        let (mut selected, mut request, mut snap) = (Some(0), None, true);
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
                snap: &mut snap,
                drag: &mut drag,
                request: &mut request,
            };
            track_contents(ui, Lang::En, &track, &mut selected, &mut 0.0, Some(range));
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
    fn escape_on_a_focused_handle_shows_all() {
        let traj = crate::track::tests::flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let track = Track::from_trajectory(&traj).unwrap();
        let ctx = egui::Context::default();
        style::apply(&ctx);
        ctx.enable_accesskit();
        let name = text::track_name(TrackKind::Survey, 1);
        let label = text::line_start(Lang::En, &name);
        let (mut selected, mut snap, mut drag, mut request) = (Some(0), true, None, None);
        let mut handle = None;
        for step in 0..4 {
            let events = match (step, handle) {
                (1, Some(node)) => vec![egui::Event::AccessKitActionRequest(
                    egui::accesskit::ActionRequest {
                        action: egui::accesskit::Action::Focus,
                        target_tree: egui::accesskit::TreeId::ROOT,
                        target_node: node,
                        data: None,
                    },
                )],
                (3, _) => vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                _ => Vec::new(),
            };
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let range = Range {
                    track: &track,
                    segment: 0,
                    snap: &mut snap,
                    drag: &mut drag,
                    request: &mut request,
                };
                track_contents(ui, Lang::En, &track, &mut selected, &mut 0.0, Some(range));
            });
            out.textures_delta.clear();
            if let Some(update) = out.platform_output.accesskit_update {
                let found = update.nodes.iter().find(|n| n.1.label() == Some(&label));
                handle = found.map(|n| n.0).or(handle);
            }
        }
        assert_eq!(selected, None);
    }

    #[test]
    fn arrows_on_a_handle_ask_for_a_new_range() {
        let traj = crate::track::tests::flight(&[(60.0, 0.0, 5.0), (60.0, 180.0, 5.0)]);
        let track = Track::from_trajectory(&traj).unwrap();
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let (mut selected, mut drag, mut request) = (Some(0), None, None);
        let mut snap = true;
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
                    snap: &mut snap,
                    drag: &mut drag,
                    request,
                };
                track_contents(ui, Lang::En, &track, &mut selected, &mut 0.0, Some(range));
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
