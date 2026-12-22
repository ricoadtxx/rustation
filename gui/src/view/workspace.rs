//! The open project: the panel with its flights, and the 3D viewer beside it.

use crate::view::pick::{Pick, browse_button, path_field};
use crate::{App, typed};
use eframe::egui::{self, Color32, RichText};
use rustation_gui::job::{KEPT, NOT_DELETED};
use rustation_gui::project::{CUT, Flight, Issue, State};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use rustation_gui::viewer::Viewer;
use std::path::PathBuf;

fn state_text(state: State) -> (Text, Color32) {
    match state {
        State::NotStarted => (Text::StateNotStarted, style::MUTED),
        State::Running => (Text::StateRunning, style::ACCENT_TEXT),
        State::Done => (Text::StateDone, style::OK),
        State::Failed => (Text::StateFailed, style::ERROR),
        State::Cancelled => (Text::StateCancelled, style::WARN),
        State::Interrupted => (Text::StateInterrupted, style::WARN),
    }
}

/// The error and report of a flight.
fn result(ui: &mut egui::Ui, lang: Lang, f: &Flight) {
    if f.report.is_empty() && f.error.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(text::result_of(lang, &f.name))
        .id_salt("result")
        .default_open(!f.error.is_empty())
        .show(ui, |ui| {
            if !f.error.is_empty() {
                ui.label(
                    RichText::new(Text::Failure.get(lang))
                        .strong()
                        .color(style::ERROR),
                );
                for line in &f.error {
                    ui.monospace(line);
                }
            }
            if let Some(name) = f.earlier_result() {
                ui.strong(text::earlier_result(lang, name));
            }
            for line in &f.report {
                if let Some(path) = line.strip_prefix(KEPT) {
                    ui.strong(text::result_kept(lang, path));
                } else if let Some(path) = line.strip_prefix(NOT_DELETED) {
                    ui.strong(text::not_deleted(lang, path));
                } else if line == CUT {
                    ui.strong(Text::ReportCut.get(lang));
                } else {
                    ui.monospace(line);
                }
            }
        });
}

impl App {
    pub(crate) fn project_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let mut process = None;
        let bottom = egui::Frame::new().inner_margin(egui::Margin {
            top: style::PANEL_MARGIN.top,
            ..Default::default()
        });
        egui::Panel::bottom("process").frame(bottom).show(ui, |ui| {
            if self.pending.is_some() {
                ui.label(Text::CheckingFiles.get(lang));
            }
            let ready = self.project.as_ref().is_some_and(|p| !p.flights.is_empty())
                && self.pending.is_none();
            ui.add_enabled_ui(ready, |ui| {
                let button = style::process_button(ui, Text::ProcessAll.get(lang));
                process = button.clicked().then_some(button.id);
            });
        });
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                // egui keeps the undo history per id: not to be shared between projects
                let dir = self.project.as_ref().map(|p| p.dir.clone());
                ui.push_id(dir, |ui| self.project_contents(ui));
            });
        if process.is_some() {
            // runs when the look is back
            self.pending = Some(None);
            self.return_focus = process;
            self.stale = true;
        }
    }

    fn project_contents(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        ui.label(
            RichText::new(&project.name)
                .size(style::FONT_SECTION)
                .strong(),
        );
        ui.label(
            RichText::new(project.dir.display().to_string())
                .small()
                .color(style::MUTED),
        );
        let label = Text::OutputFolder.get(lang);
        let (output, browse_output) = path_field(ui, lang, label, &mut self.fields.output);
        let commit = output.lost_focus();
        ui.separator();
        ui.label(RichText::new(Text::Flights.get(lang)).size(style::FONT_CARD_TITLE));
        if project.flights.is_empty() {
            ui.label(Text::NoFlights.get(lang));
        }
        let outdated: Vec<bool> = (0..project.flights.len())
            .map(|i| project.outdated(i))
            .collect();
        let (mut remove, mut again) = (None, None);
        for (i, f) in project.flights.iter().enumerate() {
            ui.push_id(i, |ui| {
                style::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let selected = self.selected == Some(i);
                    let name = egui::Button::selectable(selected, RichText::new(&f.name).strong())
                        .frame_when_inactive(true)
                        .wrap();
                    if ui.add(name).clicked() {
                        self.selected = Some(i);
                        // a click also retries a load that failed
                        if self.viewer.as_ref().is_some_and(Viewer::failed) {
                            self.shown = None;
                        }
                    }
                    ui.label(
                        RichText::new(f.folder.display().to_string())
                            .small()
                            .color(style::MUTED),
                    );
                    let (state, color) = state_text(f.state);
                    ui.label(RichText::new(text::status(lang, state)).color(color));
                    for issue in &f.issues {
                        let problem = match *issue {
                            Issue::Unreadable => text::folder_unreadable(lang),
                            Issue::Missing(kind) => text::file_missing(lang, kind),
                            Issue::Multiple(kind) => text::file_multiple(lang, kind),
                        };
                        ui.label(RichText::new(problem).color(style::WARN));
                    }
                    if outdated[i] {
                        ui.label(RichText::new(Text::Outdated.get(lang)).color(style::WARN));
                        let button = ui.button(text::process_again(lang, &f.name));
                        if button.clicked() {
                            again = Some((i, button.id));
                        }
                    }
                    result(ui, lang, f);
                    if self.confirm_remove == Some(i) {
                        ui.strong(text::confirm_remove(lang, &f.name));
                        if style::danger_button(ui, &text::remove_flight(lang, &f.name)).clicked() {
                            remove = Some(i);
                        }
                        if ui.button(Text::KeepFlight.get(lang)).clicked() {
                            self.confirm_remove = None;
                        }
                    } else if ui.button(text::remove_flight(lang, &f.name)).clicked() {
                        self.confirm_remove = Some(i);
                    }
                });
            });
        }
        ui.separator();
        let label = ui.label(Text::FlightFolders.get(lang)).id;
        ui.add(
            egui::TextEdit::multiline(&mut self.fields.import)
                .desired_rows(style::IMPORT_ROWS)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label);
        ui.label(RichText::new(Text::DropHint.get(lang)).small());
        let (browse_import, add) = ui
            .horizontal(|ui| {
                let name = Text::FlightFolders.get(lang);
                (
                    browse_button(ui, lang, name),
                    ui.button(Text::Add.get(lang)).clicked(),
                )
            })
            .inner;
        if self.batch.is_none() && !self.leftovers.is_empty() {
            ui.label(RichText::new(Text::Leftovers.get(lang)).color(style::WARN));
            for name in &self.leftovers {
                ui.monospace(name);
            }
        }
        if let Some(i) = remove {
            self.remove_flight(i);
        }
        if commit {
            self.commit_output();
        }
        if browse_output || browse_import {
            self.pick = Some(if browse_output {
                Pick::Output
            } else {
                Pick::Import
            });
            ui.ctx().request_repaint();
        }
        if add {
            let folders = self
                .fields
                .import
                .lines()
                .map(typed)
                .filter(|l| !l.is_empty())
                .map(PathBuf::from)
                .collect();
            self.fields.import.clear();
            self.import(folders);
        }
        if let Some((i, button)) = again {
            self.pending = Some(Some(i));
            self.return_focus = Some(button);
            self.stale = true;
        }
    }

    fn remove_flight(&mut self, i: usize) {
        let Some(project) = &mut self.project else {
            return;
        };
        project.flights.remove(i);
        self.selected = match self.selected {
            Some(s) if s == i => None,
            Some(s) if s > i => Some(s - 1),
            s => s,
        };
        self.confirm_remove = None;
        // the waiting index would point at another flight
        self.pending = None;
        self.stale = true;
        self.save_project();
    }

    /// Loads the selected flight's result when it is another file than the one shown.
    pub(crate) fn show_result(&mut self, ctx: &egui::Context) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let wanted = self
            .project
            .as_ref()
            .zip(self.selected)
            .and_then(|(p, i)| p.result_file(i));
        if wanted == self.shown {
            return;
        }
        match &wanted {
            Some(path) => viewer.load(ctx, path.clone()),
            None => viewer.clear(),
        }
        self.shown = wanted;
    }
}
