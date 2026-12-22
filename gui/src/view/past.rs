//! The "past flights" tab of the home screen.

use crate::App;
use crate::view::home::fitted;
use crate::view::pick::Pick;
use eframe::egui::{self, RichText, Role, WidgetInfo};
use rustation_gui::flights::{
    Entry, MAX_VISITED, Scan, checked_folders, matches, membership, target_label,
};
use rustation_gui::project::Project;
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Default)]
pub struct Past {
    /// Whether this tab of the home screen is the one shown.
    pub shown: bool,
    scan: Option<Scan>,
    checked: BTreeSet<PathBuf>,
    /// Whether the project made with the "new project" form gets the checked flights.
    pub add_checked: bool,
    /// The recent projects of each flight folder; `None` until made from the cards.
    members: Option<BTreeMap<PathBuf, Vec<String>>>,
}

impl Past {
    /// Drops the scan; the next time the tab is drawn a new one starts.
    pub fn rescan(&mut self) {
        self.scan = None;
    }

    pub fn cards_changed(&mut self) {
        self.members = None;
    }

    /// The checked flights of the list, in its order.
    pub fn chosen(&self) -> Vec<PathBuf> {
        let list = self.scan.as_ref().map(|s| &s.flights[..]);
        checked_folders(list.unwrap_or_default(), &self.checked)
    }

    /// The tab is left: the scan and the checks are dropped.
    pub fn leave(&mut self) {
        self.shown = false;
        self.rescan();
        self.checked.clear();
        self.add_checked = false;
        self.cards_changed();
    }
}

enum Target {
    Existing(String),
    New,
}

/// Widths of the columns: check, name, date, size, SBET, LAS, projects.
fn columns(ui: &egui::Ui) -> [f32; 7] {
    let fixed = style::PAST_CHECK_WIDTH
        + style::PAST_DATE_WIDTH
        + style::PAST_SIZE_WIDTH
        + 2.0 * style::PAST_FLAG_WIDTH;
    let spacing = 6.0 * ui.spacing().item_spacing.x + ui.spacing().scroll.allocated_width();
    let rest = (ui.available_width() - fixed - spacing).max(0.0);
    let name = rest * style::PAST_NAME_SHARE;
    [
        style::PAST_CHECK_WIDTH,
        name,
        style::PAST_DATE_WIDTH,
        style::PAST_SIZE_WIDTH,
        style::PAST_FLAG_WIDTH,
        style::PAST_FLAG_WIDTH,
        rest - name,
    ]
}

/// One cell of fixed width; a text that does not fit is cut.
fn cell(ui: &mut egui::Ui, width: f32, text: impl Into<egui::WidgetText>) -> egui::Response {
    let size = egui::vec2(width, ui.spacing().interact_size.y);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_width(width);
        ui.add(egui::Label::new(text).truncate())
    })
    .inner
}

fn row(
    ui: &mut egui::Ui,
    lang: Lang,
    widths: [f32; 7],
    e: &Entry,
    projects: &[String],
    checked: &mut BTreeSet<PathBuf>,
) {
    let [check, name, date, size, sbet, las, in_projects] = widths;
    let flag = |on| if on { Text::Yes.get(lang) } else { "-" };
    let when = text::flight_time(e.date);
    ui.horizontal(|ui| {
        let mut on = checked.contains(&e.folder);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let box_size = egui::vec2(check, ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(box_size, layout, |ui| {
            ui.set_min_width(check);
            let response = ui.checkbox(&mut on, "");
            let enabled = ui.is_enabled();
            let spoken = format!("{}, {when}", e.name);
            response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, &spoken));
            if response.changed() {
                if on {
                    checked.insert(e.folder.clone());
                } else {
                    checked.remove(&e.folder);
                }
            }
        });
        let path = e.folder.display().to_string();
        cell(ui, name, &e.name).on_hover_text(path);
        cell(ui, date, when.as_str());
        cell(ui, size, text::size(e.bytes));
        cell(ui, sbet, flag(e.sbet));
        cell(ui, las, flag(e.las));
        let all = projects.join(", ");
        let shown = cell(ui, in_projects, all.as_str());
        if !all.is_empty() {
            shown.on_hover_text(all.as_str());
        }
    });
}

impl App {
    pub(crate) fn past_flights(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        self.data_folders(ui);
        if self.settings.data_folders.is_empty() {
            ui.label(RichText::new(Text::NoDataFolder.get(lang)).size(style::FONT_DIALOG));
            ui.label(RichText::new(Text::NoDataFolderHint.get(lang)).color(style::MUTED));
            return;
        }
        let ctx = ui.ctx().clone();
        let roots = &self.settings.data_folders;
        let scan = self
            .past
            .scan
            .get_or_insert_with(|| Scan::start(roots, Arc::new(move || ctx.request_repaint())));
        scan.poll();
        if scan.running {
            ui.label(Text::Scanning.get(lang));
        }
        if scan.capped {
            let note = text::scan_capped(lang, MAX_VISITED);
            ui.label(RichText::new(note).color(style::WARN));
        }
        if scan.flights.is_empty() {
            if !scan.running {
                ui.label(Text::NoFlightFound.get(lang));
            }
            return;
        }
        // the recent projects that could be read
        let readable: Vec<(&String, &str, &[PathBuf])> = self
            .settings
            .recent
            .iter()
            .filter_map(|dir| {
                let card = self.cards.get(dir)?.as_ref().ok()?;
                Some((dir, card.name.as_str(), &card.flights[..]))
            })
            .collect();
        let members = self.past.members.get_or_insert_with(|| {
            membership(readable.iter().map(|&(_, name, folders)| (name, folders)))
        });
        let chosen = checked_folders(&scan.flights, &self.past.checked);
        let mut target = None;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!chosen.is_empty(), |ui| {
                ui.menu_button(Text::AddToProject.get(lang), |ui| {
                    for (dir, name, _) in &readable {
                        let names = readable.iter().map(|&(_, name, _)| name);
                        let full = target_label(name, dir, names);
                        let shown = text::elide_middle(&full, style::MENU_LABEL_CHARS);
                        let button = ui.button(shown).on_hover_text(dir.as_str());
                        let enabled = ui.is_enabled();
                        button.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &full));
                        if button.clicked() {
                            target = Some(Target::Existing((*dir).clone()));
                        }
                    }
                    ui.separator();
                    if ui.button(Text::NewProject.get(lang)).clicked() {
                        target = Some(Target::New);
                    }
                });
            });
            ui.label(text::checked_flights(lang, chosen.len()));
        });
        let rows: Vec<(&Entry, &[String])> = scan
            .flights
            .iter()
            .filter_map(|e| {
                let projects = members.get(&e.key).map_or(&[][..], Vec::as_slice);
                matches(e, projects, &self.search).then_some((e, projects))
            })
            .collect();
        if rows.is_empty() {
            ui.label(Text::NoFlightMatch.get(lang));
        } else {
            let widths = columns(ui);
            ui.horizontal(|ui| {
                use Text::*;
                let heads = [
                    ColumnFlight,
                    ColumnDate,
                    ColumnSize,
                    ColumnSbet,
                    ColumnLas,
                    ColumnProjects,
                ];
                cell(ui, widths[0], "");
                for (head, width) in heads.into_iter().zip(&widths[1..]) {
                    cell(ui, *width, RichText::new(head.get(lang)).strong());
                }
            });
            let height = ui.spacing().interact_size.y;
            let checked = &mut self.past.checked;
            egui::ScrollArea::vertical()
                .id_salt("past flights")
                .auto_shrink(false)
                .max_height(ui.available_height().max(style::PAST_LIST_MIN_HEIGHT))
                .show_rows(ui, height, rows.len(), |ui, shown| {
                    for (e, projects) in &rows[shown] {
                        ui.push_id(&e.folder, |ui| {
                            row(ui, lang, widths, e, projects, checked);
                        });
                    }
                });
        }
        match target {
            Some(Target::Existing(dir)) => {
                // `show_project` drops the checks
                self.show_project(Project::open(Path::new(&dir)));
                if self.project.is_some() {
                    self.import(chosen);
                }
            }
            Some(Target::New) => {
                if !self.new_form {
                    self.toggle_new_form();
                }
                self.past.add_checked = true;
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }

    /// The list of data folders with its buttons.
    fn data_folders(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.horizontal(|ui| {
            let add = Text::AddDataFolder.get(lang);
            if ui.button(add).clicked() {
                self.pick = Some(Pick::DataFolder);
                ui.ctx().request_repaint();
            }
            if !self.settings.data_folders.is_empty() && ui.button(Text::Rescan.get(lang)).clicked()
            {
                self.past.rescan();
            }
        });
        let mut remove = None;
        for (i, folder) in self.settings.data_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                let button = ui.small_button(Text::RemoveFromList.get(lang));
                let enabled = ui.is_enabled();
                let name = text::remove_data_folder(lang, folder);
                button.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
                if button.clicked() {
                    remove = Some(i);
                }
                let shown = fitted(ui, folder, ui.available_width());
                ui.label(shown).on_hover_text(folder);
            });
        }
        // only the list entry; nothing on disk is touched
        if let Some(i) = remove {
            self.settings.data_folders.remove(i);
            self.past.rescan();
            self.save_settings();
        }
    }
}
