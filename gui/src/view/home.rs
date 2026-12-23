//! The home screen: the header with search, open and new, and the cards of the recent projects.

use crate::view::pick::{Pick, path_field};
use crate::{App, typed};
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Color32, FontId, RichText, Role, Sense, Stroke, StrokeKind, WidgetInfo};
use rustation_gui::probe::Card;
use rustation_gui::project::{self, Project};
use rustation_gui::style::{self, Icon};
use rustation_gui::text::{self, Lang, Text};
use std::path::{Path, PathBuf};

/// The last part of a path, which tells the cards apart without repeating the whole of it.
fn folder_name(dir: &str) -> &str {
    Path::new(dir)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(dir)
}

/// The state of the "new project" card; what is typed stays in the window's fields.
pub struct NewProject {
    /// The name field still has to take the focus.
    fresh: bool,
    /// Why the last try to create failed.
    error: Option<String>,
}

/// What was asked of a card.
enum Action {
    Open,
    Remove,
}

fn menu(ui: &mut egui::Ui, lang: Lang, action: &mut Option<Action>) {
    if ui.button(Text::Open.get(lang)).clicked() {
        *action = Some(Action::Open);
    }
    if ui.button(text::remove_recent(lang)).clicked() {
        *action = Some(Action::Remove);
    }
}

/// Draws `text` at `pos` within `width`, cut with an ellipsis after `rows` lines.
fn line(
    ui: &egui::Ui,
    pos: egui::Pos2,
    width: f32,
    rows: usize,
    text: &str,
    size: f32,
    color: Color32,
) {
    let mut job = LayoutJob::simple(text.to_owned(), FontId::proportional(size), color, width);
    job.wrap = TextWrapping {
        max_width: width,
        max_rows: rows,
        break_anywhere: rows == 1,
        ..Default::default()
    };
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos, galley, color);
}

/// The path, with its middle left out as far as needed to fit `width`.
pub(crate) fn fitted(ui: &egui::Ui, path: &str, width: f32) -> String {
    let fits = |s: &str| {
        let font = FontId::proportional(style::FONT_SMALL);
        let galley = ui
            .painter()
            .layout_no_wrap(s.to_owned(), font, style::MUTED);
        galley.size().x <= width
    };
    if fits(path) {
        return path.to_owned();
    }
    // the most characters that fit
    let (mut low, mut high) = (0, path.chars().count());
    while low + 1 < high {
        let mid = usize::midpoint(low, high);
        if fits(&text::elide_middle(path, mid)) {
            low = mid;
        } else {
            high = mid;
        }
    }
    text::elide_middle(path, low)
}

/// One project: the whole card opens it, the menu (right click or "...") also removes it.
fn card(ui: &mut egui::Ui, lang: Lang, dir: &str, read: Option<&Card>) -> Option<Action> {
    let size = egui::vec2(style::HOME_CARD_WIDTH, style::HOME_CARD_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (name, detail, changed) = match read {
        Some(Ok(s)) => (
            s.name.clone(),
            text::flight_count(lang, s.flights.len()),
            s.changed.map(|at| text::changed(lang, at)),
        ),
        Some(Err(e)) => (
            folder_name(dir).to_owned(),
            Text::ProjectUnreadable.get(lang).to_owned(),
            Some(text::file_error(lang, e)),
        ),
        None => (
            folder_name(dir).to_owned(),
            Text::ReadingProject.get(lang).to_owned(),
            None,
        ),
    };
    let failed = matches!(read, Some(Err(_)));
    let spoken = [
        Some(text::open_named(lang, &name)),
        Some(detail.clone()),
        changed.clone(),
        Some(dir.to_owned()),
    ];
    let spoken = spoken.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &spoken));

    let stroke = if response.has_focus() {
        style::focus_stroke()
    } else if response.hovered() {
        Stroke::new(1.0, style::ACCENT_TEXT)
    } else {
        Stroke::new(1.0, style::BORDER)
    };
    let fill = if response.hovered() {
        style::SELECTED
    } else {
        style::RAISED
    };
    ui.painter()
        .rect(rect, style::RADIUS_CARD, fill, stroke, StrokeKind::Inside);
    let inner = rect - style::CARD_MARGIN;
    let tile = egui::Rect::from_min_size(inner.min, egui::Vec2::splat(style::CARD_TILE));
    ui.painter()
        .rect_filled(tile, style::RADIUS_BUTTON, style::SIDEBAR);
    let icon = egui::Rect::from_center_size(tile.center(), egui::Vec2::splat(style::RAIL_ICON));
    style::paint_icon(ui, Icon::Folder, icon, style::ACCENT_TEXT);
    let left = tile.right() + style::CARD_GAP;
    let width = inner.right() - left;
    line(
        ui,
        egui::pos2(left, inner.top()),
        width - style::CARD_MENU.x,
        1,
        &name,
        style::FONT_CARD_TITLE,
        style::TEXT,
    );
    let second = egui::pos2(left, inner.top() + style::CARD_TILE / 2.0 + 2.0);
    let color = if failed { style::ERROR } else { style::MUTED };
    line(ui, second, width, 1, &detail, style::FONT_SMALL, color);
    let rule = tile.bottom() + style::CARD_GAP;
    ui.painter()
        .hline(inner.x_range(), rule, Stroke::new(1.0, style::BORDER));
    let below = egui::pos2(inner.left(), rule + style::CARD_GAP);
    if let Some(changed) = &changed {
        let rows = if failed { style::CARD_REASON_ROWS } else { 1 };
        line(
            ui,
            below,
            inner.width(),
            rows,
            changed,
            style::FONT_SMALL,
            color,
        );
    }
    // an unreadable project needs the room for its reason, which names the folder
    if !failed {
        let bottom = egui::pos2(inner.left(), inner.bottom() - style::FONT_SMALL - 2.0);
        let path = fitted(ui, dir, inner.width());
        line(
            ui,
            bottom,
            inner.width(),
            1,
            &path,
            style::FONT_SMALL,
            style::MUTED,
        );
    }

    let mut action = response.clicked().then_some(Action::Open);
    let response = response.on_hover_text(if failed {
        changed.as_deref().unwrap_or(dir)
    } else {
        dir
    });
    response.context_menu(|ui| menu(ui, lang, &mut action));
    let corner = egui::Rect::from_min_size(
        egui::pos2(inner.right() - style::CARD_MENU.x, inner.top()),
        style::CARD_MENU,
    );
    let more = ui.put(
        corner,
        egui::Button::new("...")
            .small()
            .wrap_mode(egui::TextWrapMode::Extend),
    );
    more.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text::menu_of(lang, &name)));
    egui::Popup::menu(&more).show(|ui| menu(ui, lang, &mut action));
    action
}

impl App {
    pub(crate) fn home(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = style::HOME_GAP;
        self.header(ui);
        self.tabs(ui);
        ui.separator();
        if self.past.shown {
            self.past_flights(ui);
        } else if self.settings.recent.is_empty() {
            self.no_projects(ui);
        } else {
            self.recent(ui);
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let count = self.settings.recent.len();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(Text::Projects.get(lang)).size(style::FONT_HOME));
                ui.label(RichText::new(text::saved_projects(lang, count)).color(style::MUTED));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // one primary button per screen: the empty state has its own
                let new = if count == 0 {
                    ui.button(Text::NewProject.get(lang))
                } else {
                    style::primary_button(ui, Text::NewProject.get(lang))
                };
                if new.clicked() {
                    self.open_new_project(Some(new.id));
                }
                if ui.button(Text::OpenProject.get(lang)).clicked() {
                    self.pick = Some(Pick::OpenProject);
                    ui.ctx().request_repaint();
                }
                let label = if self.past.shown {
                    Text::SearchFlights
                } else {
                    Text::SearchProjects
                }
                .get(lang);
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(label)
                        .desired_width(style::SEARCH_WIDTH),
                );
                ui.ctx()
                    .accesskit_node_builder(search.id, |node| node.set_label(label));
            });
        });
        ui.label(RichText::new(Text::DropHint.get(lang)).color(style::MUTED));
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.horizontal(|ui| {
            for (past, name) in [(false, Text::Projects), (true, Text::PastFlights)] {
                let on = self.past.shown == past;
                let name = name.get(lang);
                let response = ui.add(egui::Button::selectable(on, name));
                let enabled = ui.is_enabled();
                response.widget_info(|| WidgetInfo::selected(Role::Tab, enabled, on, name));
                if response.clicked() && !on {
                    self.past.leave();
                    self.past.shown = past;
                }
            }
        });
    }

    /// Opens the card; `from` gets the focus back when it closes.
    pub(crate) fn open_new_project(&mut self, from: Option<egui::Id>) {
        self.past.add_checked = false;
        if self.fields.location.is_empty() {
            self.fields.location = project::default_location();
        }
        self.return_focus = from;
        self.new_form = Some(NewProject {
            fresh: true,
            error: None,
        });
    }

    pub(crate) fn new_project_card(&mut self, ctx: &egui::Context) {
        let Some(mut card) = self.new_form.take() else {
            return;
        };
        let lang = self.settings.lang;
        let name = project::safe_name(&self.fields.name);
        let location = typed(&self.fields.location);
        let dir: Option<PathBuf> =
            (!name.is_empty() && !location.is_empty()).then(|| Path::new(location).join(name));
        let margin = style::PROGRESS_CARD_MARGIN;
        let (mut create, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("new project"))
            .backdrop_color(style::BACKDROP)
            .frame(style::dialog_frame(style::RADIUS_CARD, margin))
            .show(ctx, |ui| {
                ui.set_width(style::NEW_PROJECT_WIDTH - f32::from(margin.left + margin.right));
                ui.spacing_mut().item_spacing.y = style::PANEL_GAP;
                ui.label(RichText::new(Text::NewProject.get(lang)).size(style::FONT_DIALOG));
                let label = ui.label(Text::ProjectName.get(lang)).id;
                let edit = egui::TextEdit::singleline(&mut self.fields.name)
                    .hint_text(Text::ProjectNameHint.get(lang))
                    .desired_width(f32::INFINITY);
                let name = ui.add(edit).labelled_by(label);
                if std::mem::take(&mut card.fresh) {
                    name.request_focus();
                }
                let field = Text::ProjectLocation.get(lang);
                let (place, browse) = path_field(ui, lang, field, &mut self.fields.location);
                if browse {
                    self.pick = Some(Pick::Location);
                    ui.ctx().request_repaint();
                }
                if name.changed() || place.changed() {
                    card.error = None;
                }
                // Enter on a button presses that button; in a field it creates
                create = (name.lost_focus() || place.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if let Some(dir) = &dir {
                    let shown = text::project_folder(lang, &dir.display().to_string());
                    ui.label(RichText::new(shown).color(style::MUTED));
                }
                if let Some(error) = &card.error {
                    ui.label(RichText::new(error).color(style::ERROR));
                }
                if self.past.add_checked {
                    ui.label(text::checked_flights(lang, self.past.chosen().len()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    let ready = dir.is_some();
                    let button = ui.add_enabled_ui(ready, |ui| {
                        style::primary_button(ui, Text::Create.get(lang))
                    });
                    create |= button.inner.clicked();
                    cancel = ui.button(Text::Discard.get(lang)).clicked();
                });
            });
        cancel |= !modal.any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if cancel {
            self.fields.name.clear();
            self.fields.location.clear();
            self.past.add_checked = false;
            ctx.request_repaint();
            return;
        }
        if let Some(dir) = dir.filter(|_| create) {
            match Project::create(&dir, self.fields.name.trim()) {
                Ok(project) => {
                    // taken before `show_project`, which drops the checks
                    let add = if self.past.add_checked {
                        self.past.chosen()
                    } else {
                        Vec::new()
                    };
                    self.show_project(Ok(project));
                    if !add.is_empty() {
                        self.import(add);
                    }
                    ctx.request_repaint();
                    return;
                }
                Err(e) => {
                    card.error = Some(text::file_error(lang, &e));
                    ctx.request_repaint();
                }
            }
        }
        self.new_form = Some(card);
    }

    fn no_projects(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.vertical_centered(|ui| {
            ui.add_space(style::EMPTY_TOP);
            let size = egui::Vec2::splat(style::EMPTY_ICON);
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            style::paint_icon(ui, Icon::Folder, area, style::MUTED);
            ui.label(RichText::new(Text::NoProjects.get(lang)).size(style::FONT_DIALOG));
            ui.label(RichText::new(Text::NoProjectsHint.get(lang)).color(style::MUTED));
            let new = style::primary_button(ui, Text::NewProject.get(lang));
            if new.clicked() {
                self.open_new_project(Some(new.id));
            }
        });
    }

    fn recent(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let search = self.search.trim().to_lowercase();
        let shown: Vec<&String> = self
            .settings
            .recent
            .iter()
            .filter(|dir| {
                let read = self.cards.get(*dir).and_then(|c| c.as_ref().ok());
                dir.to_lowercase().contains(&search)
                    || read.is_some_and(|s| s.name.to_lowercase().contains(&search))
            })
            .collect();
        if shown.is_empty() {
            ui.label(Text::NoMatch.get(lang));
        }
        let outer = style::HOME_CARD_WIDTH + style::HOME_GAP;
        let columns = (((ui.available_width() + style::HOME_GAP) / outer) as usize).max(1);
        let mut chosen = None;
        for row in shown.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = style::HOME_GAP;
                for &dir in row {
                    ui.push_id(dir, |ui| {
                        if let Some(action) = card(ui, lang, dir, self.cards.get(dir)) {
                            chosen = Some((dir.clone(), action));
                        }
                    });
                }
            });
        }
        match chosen {
            Some((dir, Action::Open)) => self.show_project(Project::open(Path::new(&dir))),
            // only the list entry; nothing on disk is touched
            Some((dir, Action::Remove)) => {
                self.settings.recent.retain(|d| *d != dir);
                self.save_settings();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_project_card_is_named_and_escape_drops_what_was_typed() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::default();
        app.open_new_project(None);
        app.fields.name = "a".into();
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.new_project_card(ui.ctx()));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap().nodes
        };
        frame(&mut app, vec![]);
        let nodes = frame(&mut app, vec![]);
        let lang = Lang::default();
        for name in [Text::Create, Text::Discard] {
            assert!(nodes.iter().any(|(_, n)| n.label() == Some(name.get(lang))));
        }
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, vec![escape]);
        assert!(app.new_form.is_none() && app.fields.name.is_empty());
    }
}
