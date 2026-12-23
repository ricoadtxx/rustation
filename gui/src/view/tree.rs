//! One row of the project tree: indentation, chevron or icon, the name cut to the
//! width that is left, then the status and the "more" icon that opens the row's menu.

use eframe::egui::{
    self, Color32, Popup, Rect, Response, RichText, Role, Sense, StrokeKind, TextStyle, Ui,
    WidgetInfo, WidgetText, pos2, vec2,
};
use rustation_gui::style::{self, Icon};

pub struct Row<'a> {
    /// Levels of indentation.
    pub level: u8,
    /// `Some(open)`: the row folds what is below it.
    pub chevron: Option<bool>,
    pub icon: Option<(Icon, Color32)>,
    pub text: RichText,
    /// The screen reader name.
    pub name: &'a str,
    pub tip: &'a str,
    pub selected: bool,
    /// Drawing, colour and words.
    pub status: Option<(Icon, Color32, &'a str)>,
}

impl<'a> Row<'a> {
    pub fn new(level: u8, name: &'a str, text: RichText) -> Self {
        Self {
            level,
            chevron: None,
            icon: None,
            text,
            name,
            tip: "",
            selected: false,
            status: None,
        }
    }
}

fn square(center: egui::Pos2, side: f32) -> Rect {
    Rect::from_center_size(center, egui::Vec2::splat(side))
}

/// The name of a row's "more" button and the entries of its menu.
pub type Menu<'a> = (&'a str, &'a mut dyn FnMut(&mut Ui));

/// Draws the row over the full width. With `menu`, the name of the "more" button, the row has a
/// menu on the right click and on that button. Returns the name: a click on it is a click on
/// the row.
pub fn show(ui: &mut Ui, row: Row<'_>, menu: Option<Menu<'_>>) -> Response {
    let width = (ui.available_width() - style::TREE_SCROLL).max(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, style::TREE_ROW), Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    let enabled = ui.is_enabled();
    let y = rect.center().y;
    let fill = if row.selected {
        style::SELECTED
    } else if hovered {
        style::RAISED
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, style::RADIUS_BUTTON, fill);
    let mut x = rect.left() + f32::from(row.level) * style::TREE_INDENT;
    let mut next = |side: f32| {
        let at = pos2(x + side / 2.0, y);
        x += side + style::TREE_GAP * 4.0;
        at
    };
    let small = style::TREE_ICON;
    if let Some(open) = row.chevron {
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        style::paint_icon(ui, icon, square(next(small), small * 0.8), style::MUTED);
    }
    if let Some((icon, color)) = row.icon {
        style::paint_icon(ui, icon, square(next(small), small), color);
    }
    let ends = f32::from(u8::from(row.status.is_some()) + u8::from(menu.is_some()));
    let left = x.min(rect.right());
    let right = (rect.right() - ends * style::TREE_END).max(left);
    let area = Rect::from_x_y_ranges(left..=right, rect.y_range());
    let name = ui.interact(area, ui.scope_id().with("name"), Sense::click());
    let selected = row.selected;
    name.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, row.name));
    if name.gained_focus() {
        name.scroll_to_me(None);
    }
    let galley = WidgetText::from(row.text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (area.width() - style::TREE_GAP).max(0.0),
        TextStyle::Body,
    );
    let at = pos2(left, y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, style::TEXT);
    if name.has_focus() {
        ui.painter().rect_stroke(
            rect,
            style::RADIUS_BUTTON,
            style::focus_stroke(),
            StrokeKind::Inside,
        );
    }
    let name = if row.tip.is_empty() {
        name
    } else {
        name.on_hover_text(row.tip)
    };
    let mut x = right;
    if let Some((icon, color, words)) = row.status {
        let area = square(pos2(x + style::TREE_END / 2.0, y), style::TREE_END);
        let response = ui.interact(area, ui.scope_id().with("status"), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, enabled, words));
        style::paint_icon(ui, icon, square(area.center(), small), color);
        response.on_hover_text(words);
        x += style::TREE_END;
    }
    if let Some((label, add)) = menu {
        name.context_menu(&mut *add);
        let area = square(pos2(x + style::TREE_END / 2.0, y), style::TREE_END);
        let more = ui.interact(area, ui.scope_id().with("more"), Sense::click());
        more.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
        let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&more));
        if hovered || selected || open || more.has_focus() {
            if more.hovered() {
                ui.painter()
                    .rect_filled(area, style::RADIUS_BUTTON, style::SIDEBAR);
            }
            style::paint_icon(ui, Icon::More, square(area.center(), small), style::TEXT);
        }
        if more.has_focus() {
            ui.painter().rect_stroke(
                area,
                style::RADIUS_BUTTON,
                style::focus_stroke(),
                StrokeKind::Inside,
            );
        }
        let more = more.on_hover_text(label);
        Popup::menu(&more).show(add);
    }
    name
}

/// Whether Escape was pressed on the focused `row` while `active`, something to leave with it.
/// Without the filter egui takes the focus away before the row sees the key.
pub fn escaped(ui: &Ui, row: &Response, active: bool) -> bool {
    if !active || !row.has_focus() {
        return false;
    }
    ui.memory_mut(|m| {
        let filter = egui::EventFilter {
            escape: true,
            ..Default::default()
        };
        m.set_focus_lock_filter(row.id, filter);
    });
    ui.input(|i| i.key_pressed(egui::Key::Escape))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_reaches_a_focused_row() {
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut left = false;
        for (frame, events) in [vec![], vec![], vec![escape]].into_iter().enumerate() {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let row = show(ui, Row::new(0, "J01", RichText::new("J01")), None);
                if frame == 0 {
                    row.request_focus();
                }
                left |= escaped(ui, &row, true);
            });
            out.textures_delta.clear();
        }
        assert!(left);
    }

    #[test]
    fn a_long_name_does_not_widen_a_row_and_its_icons_are_named() {
        let ctx = egui::Context::default();
        style::apply(&ctx);
        ctx.enable_accesskit();
        let long = "penerbangan".repeat(30);
        let mut widths = (0.0, 0.0);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.allocate_ui(vec2(206.0, 100.0), |ui| {
                ui.set_width(206.0);
                let mut row = Row::new(1, &long, RichText::new(&long));
                row.status = Some((Icon::Done, style::OK, "Status: done"));
                show(ui, row, Some(("Menu: a", &mut |_| {})));
                widths = (ui.min_rect().width(), 206.0);
            });
        });
        out.textures_delta.clear();
        assert!(widths.0 <= widths.1 + 0.5, "{widths:?}");
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        for name in ["Status: done", "Menu: a", long.as_str()] {
            assert!(nodes.iter().any(|(_, n)| n.label() == Some(name)), "{name}");
        }
    }
}
