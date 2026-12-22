//! The home screen: search, open, new, and the recent projects.

use crate::view::field;
use crate::{App, typed};
use eframe::egui::{self, RichText};
use rustation_gui::project::Project;
use rustation_gui::style;
use rustation_gui::text::{self, Text};
use std::path::{Path, PathBuf};

/// Which of the two forms of the home screen is open.
#[derive(Clone, Copy, PartialEq)]
pub enum HomeForm {
    Open,
    New,
}

/// The last part of a path, which tells the cards apart without repeating the whole of it.
fn folder_name(dir: &str) -> &str {
    Path::new(dir)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(dir)
}

impl App {
    pub(crate) fn home(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.spacing_mut().item_spacing.y = style::HOME_GAP;
        ui.label(RichText::new(Text::AppName.get(lang)).size(style::FONT_HOME));
        ui.scope(|ui| {
            ui.set_max_width(style::HOME_FIELD_WIDTH);
            field(ui, Text::SearchProjects.get(lang), &mut self.search);
        });
        ui.horizontal(|ui| {
            let open = self.home_form == Some(HomeForm::Open);
            if ui
                .add(
                    egui::Button::selectable(open, Text::OpenProject.get(lang))
                        .frame_when_inactive(true),
                )
                .clicked()
            {
                self.home_form = (!open).then_some(HomeForm::Open);
            }
            if style::primary_button(ui, Text::NewProject.get(lang)).clicked() {
                self.home_form = (self.home_form != Some(HomeForm::New)).then_some(HomeForm::New);
            }
        });
        if self.home_form.is_some() {
            ui.scope(|ui| {
                ui.set_max_width(style::HOME_FIELD_WIDTH);
                ui.spacing_mut().item_spacing.y = style::PANEL_GAP;
                self.home_form(ui);
            });
        }
        ui.label(Text::DropHint.get(lang));
        ui.separator();
        self.recent(ui);
    }

    fn home_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        match self.home_form {
            Some(HomeForm::New) => {
                field(ui, Text::ProjectName.get(lang), &mut self.fields.name);
                field(ui, Text::ProjectFolder.get(lang), &mut self.fields.folder);
                let ready =
                    !self.fields.name.trim().is_empty() && !typed(&self.fields.folder).is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new(Text::Create.get(lang)))
                    .clicked()
                {
                    let dir = Path::new(typed(&self.fields.folder));
                    self.show_project(Project::create(dir, self.fields.name.trim()));
                }
            }
            Some(HomeForm::Open) => {
                field(ui, Text::FolderToOpen.get(lang), &mut self.fields.open);
                if ui.button(Text::Open.get(lang)).clicked() {
                    let dir = PathBuf::from(typed(&self.fields.open));
                    self.show_project(Project::open(&dir));
                }
            }
            None => {}
        }
    }

    fn recent(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.label(RichText::new(Text::Recent.get(lang)).size(style::FONT_SECTION));
        if self.settings.recent.is_empty() {
            ui.label(Text::NoRecent.get(lang));
            return;
        }
        let search = self.search.trim().to_lowercase();
        let shown: Vec<&String> = self
            .settings
            .recent
            .iter()
            .filter(|dir| {
                let name = self.cards.get(*dir).and_then(Option::as_ref);
                dir.to_lowercase().contains(&search)
                    || name.is_some_and(|(n, _)| n.to_lowercase().contains(&search))
            })
            .collect();
        if shown.is_empty() {
            ui.label(Text::NoMatch.get(lang));
        }
        let outer = style::HOME_CARD_WIDTH + style::HOME_GAP;
        let columns = (((ui.available_width() + style::HOME_GAP) / outer) as usize).max(1);
        let (mut open, mut remove) = (None, None);
        for row in shown.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = style::HOME_GAP;
                for &dir in row {
                    ui.push_id(dir, |ui| {
                        style::card().show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(style::HOME_CARD_WIDTH - style::CARD_MARGIN.sum().x);
                                ui.spacing_mut().item_spacing.y = style::CARD_GAP;
                                let title = |text: &str| {
                                    RichText::new(text).size(style::FONT_CARD_TITLE).strong()
                                };
                                let card = self.cards.get(dir);
                                match card {
                                    Some(Some((name, flights))) => {
                                        ui.label(title(name));
                                        ui.label(text::flight_count(lang, *flights));
                                    }
                                    Some(None) => {
                                        ui.label(
                                            title(Text::ProjectUnreadable.get(lang))
                                                .color(style::WARN),
                                        );
                                    }
                                    None => {
                                        ui.label(title(Text::ReadingProject.get(lang)));
                                    }
                                }
                                ui.label(RichText::new(dir).small().color(style::MUTED));
                                let read = card.and_then(Option::as_ref);
                                let name = read.map_or_else(|| folder_name(dir), |(n, _)| n);
                                if ui.button(text::open_named(lang, name)).clicked() {
                                    open = Some(PathBuf::from(dir));
                                }
                                if read.is_none()
                                    && ui.button(text::remove_recent(lang, name)).clicked()
                                {
                                    remove = Some(dir.clone());
                                }
                            });
                        });
                    });
                }
            });
        }
        if let Some(dir) = remove {
            // only the list entry; nothing on disk is touched
            self.settings.recent.retain(|d| *d != dir);
            self.save_settings();
        }
        if let Some(dir) = open {
            self.show_project(Project::open(&dir));
        }
    }
}
