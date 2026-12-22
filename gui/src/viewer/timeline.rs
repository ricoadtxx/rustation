//! The segments of the loaded cloud along the time axis; one can be shown alone.
//!
//! Every segment is its own focusable widget, so egui gives Tab and arrow key navigation,
//! Enter and Space, and a screen reader name per segment.

use eframe::egui::{
    self, Align2, FontId, Key, Rect, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};

use super::cloud::{CLASS_COLORS, Info, Segment, SegmentKind};
use super::{Viewer, color32};
use crate::style;
use crate::text::{self, Lang, Text};

/// Horizontal extent of every segment in `0..width`, for segments in start order. True to
/// time, except that each is at least `min` wide and none overlaps the one before.
fn spans(segments: &[Segment], width: f32, min: f32) -> Vec<(f32, f32)> {
    let Some(first) = segments.first() else {
        return Vec::new();
    };
    let total = total_s(segments);
    let min = min.min(width / segments.len() as f32);
    let x = |t: f32| (f64::from(t - first.start_s) / total) as f32 * width;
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
        self.scene
            .as_ref()
            .is_some_and(|s| !s.info.segments.is_empty())
    }

    /// The timeline, filling the available space.
    pub fn timeline(&mut self, ui: &mut Ui, lang: Lang) {
        let Some(scene) = &self.scene else {
            return;
        };
        let mut selected = self.selected;
        // A resizable panel takes the size of its content, so content that is a fraction of a
        // pixel too tall would grow it every frame. The scroll area has the panel's size.
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| contents(ui, lang, &scene.info, &mut selected));
        if selected != self.selected {
            self.selected = selected;
            // The header was drawn with the old state.
            ui.ctx().request_repaint();
        }
    }
}

/// The header, the bar with its axis, and the line about the isolated segment.
fn contents(ui: &mut Ui, lang: Lang, info: &Info, selected: &mut Option<usize>) {
    let segments = &info.segments;
    let Some(first) = segments.first() else {
        return;
    };
    let count = |kind| segments.iter().filter(|s| s.kind == kind).count();
    let start = |s: &Segment| f64::from(s.start_s - first.start_s);
    let detail = |s: &Segment| {
        let name = text::segment_name(lang, s.kind, s.line);
        let duration = f64::from(s.end_s - s.start_s);
        text::segment_detail(lang, &name, start(s), duration, s.points)
    };
    let id = ui.scope_id();
    let segment_id = |i: usize| id.with(("segment", i));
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

    let mut outlines = Vec::new();
    let extents = spans(segments, bar.width(), style::TIMELINE_SEGMENT_MIN);
    for (i, (s, (x0, x1))) in segments.iter().zip(extents).enumerate() {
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
        let (share, fill) = match (s.kind, s.line) {
            (SegmentKind::Survey, Some(line)) => {
                let n = info.lines.binary_search(&line).unwrap_or(0);
                (1.0, color32(CLASS_COLORS[n % CLASS_COLORS.len()]))
            }
            (SegmentKind::Turn, _) => (style::TIMELINE_TURN_HEIGHT, style::TURN),
            _ => (style::TIMELINE_TRANSIT_HEIGHT, style::TRANSIT),
        };
        // A hairline between neighbours.
        let body = Rect::from_center_size(
            rect.center(),
            vec2((rect.width() - 1.0).max(1.0), rect.height() * share),
        );
        ui.painter().rect_filled(body, 1.0, fill);
        if let Some(line) = s.line {
            let galley = ui.painter().layout_no_wrap(
                line.to_string(),
                FontId::proportional(style::FONT_SMALL),
                style::text_on(fill),
            );
            if galley.size().x + 2.0 <= body.width() {
                let at = body.center() - galley.size() / 2.0;
                ui.painter().galley(at, galley, style::text_on(fill));
            }
        }
        let label = detail(s);
        response.widget_info(|| {
            WidgetInfo::selected(Role::Button, ui.is_enabled(), *selected == Some(i), &label)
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

    let total = total_s(segments);
    let step = tick_step(
        total,
        f64::from(bar.width() / style::TIMELINE_TICK_SPACE).max(1.0),
    );
    for k in 0..=(total / step) as u32 {
        let t = f64::from(k) * step;
        let x = bar.left() + (t / total) as f32 * bar.width();
        let galley = ui.painter().layout_no_wrap(
            text::clock(t),
            FontId::proportional(style::FONT_SMALL),
            style::MUTED,
        );
        // Centred on its time, but inside the bar at the ends.
        let left = (x - galley.size().x / 2.0)
            .min(bar.right() - galley.size().x)
            .max(bar.left());
        let top = area.top() + height;
        ui.painter().galley(pos2(left, top), galley, style::MUTED);
        ui.painter().vline(
            x,
            Align2::CENTER_BOTTOM.pos_in_rect(&bar).y..=top,
            Stroke::new(1.0, style::FIELD_BORDER),
        );
    }

    // Empty with all shown, so the bar does not move.
    let shown = selected.and_then(|i| segments.get(i));
    let line = shown.map_or_else(String::new, |s| text::showing(lang, &detail(s)));
    ui.add(egui::Label::new(line).truncate());
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let out = spans(&s, 1000.0, 8.0);
        check(&out, 1000.0, 8.0);
        assert_eq!(out[0], (0.0, 400.0));
        assert_eq!(out[1], (400.0, 408.0));
        // the next one ends where its time says
        assert!((out[2].1 - 800.0).abs() < 1e-3);
        assert_eq!(out[3], (992.0, 1000.0));
        // overlapping lines of a merged file start at their own times
        let s = segments(&[(0.0, 90.0), (20.0, 30.0), (100.0, 100.0)]);
        assert_eq!(spans(&s, 1000.0, 8.0)[1], (200.0, 300.0));
        // more segments than the width can hold at the minimum
        let many: Vec<(f32, f32)> = (0..255).map(|i| (i as f32, i as f32)).collect();
        check(&spans(&segments(&many), 600.0, 8.0), 600.0, 600.0 / 255.0);
        assert!(spans(&[], 100.0, 8.0).is_empty());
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
        }
    }

    #[test]
    fn keyboard_reaches_and_isolates_every_segment() {
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let info = info();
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
                    contents(ui, Lang::En, &info, selected);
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
    fn ticks_fit() {
        assert_eq!(tick_step(100.0, 10.0), 10.0);
        assert_eq!(tick_step(1200.0, 9.0), 300.0);
        assert_eq!(tick_step(100_000.0, 5.0), 21_600.0);
        for total in [0.5, 7.0, 3599.0, 1e7] {
            assert!(total / tick_step(total, 4.0) <= 4.0);
        }
    }
}
