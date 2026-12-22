//! The home screen: the header with search, open and new, and the cards of the recent projects.

use crate::view::field;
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
        Stroke::NONE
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
        if self.new_form {
            ui.scope(|ui| {
                ui.set_max_width(style::HOME_FIELD_WIDTH);
                ui.spacing_mut().item_spacing.y = style::PANEL_GAP;
                self.new_project(ui);
            });
        }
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
                    self.toggle_new_form();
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

    pub(crate) fn toggle_new_form(&mut self) {
        self.past.add_checked = false;
        self.new_form = !self.new_form;
        if self.fields.location.is_empty() {
            self.fields.location = project::default_location();
        }
    }

    fn new_project(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        field(ui, Text::ProjectName.get(lang), &mut self.fields.name);
        let label = Text::ProjectLocation.get(lang);
        if path_field(ui, lang, label, &mut self.fields.location).1 {
            self.pick = Some(Pick::Location);
            ui.ctx().request_repaint();
        }
        let name = project::safe_name(&self.fields.name);
        let location = typed(&self.fields.location);
        let dir: Option<PathBuf> =
            (!name.is_empty() && !location.is_empty()).then(|| Path::new(location).join(name));
        if let Some(dir) = &dir {
            ui.label(RichText::new(dir.display().to_string()).color(style::MUTED));
        }
        if self.past.add_checked {
            ui.label(text::checked_flights(lang, self.past.chosen().len()));
        }
        if ui
            .add_enabled(dir.is_some(), egui::Button::new(Text::Create.get(lang)))
            .clicked()
            && let Some(dir) = dir
        {
            // taken before `show_project`, which drops the checks
            let add = if self.past.add_checked {
                self.past.chosen()
            } else {
                Vec::new()
            };
            self.show_project(Project::create(&dir, self.fields.name.trim()));
            if self.project.is_some() && !add.is_empty() {
                self.import(add);
            }
        }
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
            if style::primary_button(ui, Text::NewProject.get(lang)).clicked() {
                self.toggle_new_form();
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
