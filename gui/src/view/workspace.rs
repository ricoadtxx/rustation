//! The open project: the panel with the tree of its flights, and the 3D viewer beside it.

use crate::view::pick::{Pick, browse_button, path_field};
use crate::{App, typed};
use eframe::egui::{self, Color32, RichText, Role, WidgetInfo};
use rustation_geo::SegmentKind;
use rustation_gui::job::{KEPT, NOT_DELETED};
use rustation_gui::project::{CUT, Flight, Issue, State};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use rustation_gui::track::{self, Load, Track, TrackSegment};
use rustation_gui::viewer::Viewer;
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// The survey lines of the selected flight, and its turns and transits in a group. Returns the
/// segment that was clicked, and whether Escape was pressed on one.
fn lines(
    ui: &mut egui::Ui,
    lang: Lang,
    track: &Track,
    active: Option<usize>,
) -> (Option<usize>, bool) {
    let (mut clicked, mut escape) = (None, false);
    let mut row = |ui: &mut egui::Ui, i: usize, s: &TrackSegment| {
        let label = format!(
            "{}   {}",
            text::track_name(s.kind, s.number),
            text::duration_s(track::seconds(s.t0, s.t1))
        );
        let response = ui.selectable_label(active == Some(i), label);
        if response.clicked() {
            clicked = Some(i);
        }
        escape |= response.has_focus() && ui.input(|k| k.key_pressed(egui::Key::Escape));
        response.on_hover_text(text::track_tip(s));
    };
    let of = |survey: bool| {
        track
            .segments
            .iter()
            .enumerate()
            .filter(move |(_, s)| (s.kind == SegmentKind::Survey) == survey)
    };
    ui.indent("lines", |ui| {
        for (i, s) in of(true) {
            row(ui, i, s);
        }
        let others = of(false).count();
        if others > 0 {
            egui::CollapsingHeader::new(text::transit_group(lang, others))
                .id_salt("transit")
                .show(ui, |ui| {
                    for (i, s) in of(false) {
                        row(ui, i, s);
                    }
                });
        }
    });
    (clicked, escape)
}

impl App {
    /// Keeps a flight selected while the project has one: the last one, else the first.
    pub(crate) fn sync_selection(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        if self.selected.is_none_or(|i| i >= project.flights.len()) {
            let last = project.selected.as_deref();
            self.selected = last
                .and_then(|name| project.flights.iter().position(|f| f.name == name))
                .or((!project.flights.is_empty()).then_some(0));
        }
        project.selected = self
            .selected
            .and_then(|i| project.flights.get(i))
            .map(|f| f.name.clone());
    }

    /// Gives the viewer the selected flight, its track and the rows of the info card.
    pub(crate) fn show_track(&mut self) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let flight = self
            .project
            .as_ref()
            .zip(self.selected)
            .and_then(|(p, i)| p.flights.get(i));
        let track = flight.and_then(|f| self.tracks.track(&f.folder));
        viewer.set_flight(flight.map(|f| f.folder.as_path()), track.clone());
        let rows = flight.map_or_else(Vec::new, |f| {
            text::info_rows(
                self.settings.lang,
                &f.name,
                track.as_deref(),
                &f.report,
                viewer.points().map(|p| p.0),
                self.results.get(&f.folder).copied(),
            )
        });
        viewer.set_info(rows);
    }

    /// Shows `dir` in the file manager of the system.
    fn open_folder(&mut self, dir: &Path) {
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        // explorer only takes the system's separators
        let dir: PathBuf = dir.components().collect();
        let done = if dir.is_dir() {
            Command::new(program).arg(&dir).spawn().map(drop)
        } else {
            Err(std::io::ErrorKind::NotFound.into())
        };
        if let Err(e) = done {
            self.notice = Some((Text::FolderError, format!("{}: {e}", dir.display())));
        }
    }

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
        ui.separator();
        ui.label(RichText::new(Text::Flights.get(lang)).size(style::FONT_CARD_TITLE));
        if project.flights.is_empty() {
            ui.label(Text::NoFlights.get(lang));
        }
        let outdated: Vec<bool> = (0..project.flights.len())
            .map(|i| project.outdated(i))
            .collect();
        let (mut remove, mut again, mut open) = (None, None, None);
        let (mut clicked, mut escape) = (None, false);
        let active = self.viewer.as_ref().and_then(Viewer::active);
        for (i, f) in project.flights.iter().enumerate() {
            ui.push_id(i, |ui| {
                let selected = self.selected == Some(i);
                let result_file = project.result_file(i);
                let row = egui::Layout::right_to_left(egui::Align::Center);
                let height = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                ui.allocate_ui_with_layout(height, row, |ui| {
                    let more = ui.add(egui::Button::new("...").small());
                    let enabled = ui.is_enabled();
                    let menu = text::menu_of(lang, &f.name);
                    more.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &menu));
                    egui::Popup::menu(&more).show(|ui| {
                        if let Some(file) = &result_file
                            && ui.button(Text::OpenResultFolder.get(lang)).clicked()
                        {
                            open = file.parent().map(Path::to_path_buf);
                        }
                        if ui.button(Text::RemoveFromList.get(lang)).clicked() {
                            self.confirm_remove = Some(i);
                        }
                    });
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let name = RichText::new(&f.name);
                        let name = if selected { name.strong() } else { name };
                        let button = egui::Button::selectable(selected, name).truncate();
                        let response = ui.add(button);
                        if response.clicked() {
                            self.selected = Some(i);
                            // a click also retries a load that failed
                            self.tracks.retry(&f.folder);
                            if self.viewer.as_ref().is_some_and(Viewer::failed) {
                                self.shown = None;
                            }
                        }
                        response.on_hover_text(f.folder.display().to_string());
                    });
                });
                let (state, color) = state_text(f.state);
                ui.label(
                    RichText::new(text::status(lang, state))
                        .small()
                        .color(color),
                );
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
                if self.confirm_remove == Some(i) {
                    ui.strong(text::confirm_remove(lang, &f.name));
                    if style::danger_button(ui, &text::remove_flight(lang, &f.name)).clicked() {
                        remove = Some(i);
                    }
                    if ui.button(Text::KeepFlight.get(lang)).clicked() {
                        self.confirm_remove = None;
                    }
                }
                if selected {
                    match self.tracks.get(&f.folder) {
                        Some(Load::Ready(t)) => (clicked, escape) = lines(ui, lang, t, active),
                        Some(Load::Failed(e)) => {
                            let error = text::track_error(lang, e);
                            ui.label(RichText::new(error).color(style::ERROR));
                        }
                        _ => {
                            ui.label(Text::LoadingTrack.get(lang));
                        }
                    }
                }
                result(ui, lang, f);
            });
        }
        ui.separator();
        let (mut commit, mut browse_output) = (false, false);
        egui::CollapsingHeader::new(Text::OutputSection.get(lang))
            .id_salt("output")
            .show(ui, |ui| {
                let label = Text::OutputFolder.get(lang);
                let (output, browse) = path_field(ui, lang, label, &mut self.fields.output);
                commit = output.lost_focus();
                browse_output = browse;
            });
        let (mut browse_import, mut add) = (false, false);
        egui::CollapsingHeader::new(Text::PasteSection.get(lang))
            .id_salt("paste")
            .show(ui, |ui| {
                let label = ui.label(Text::FlightFolders.get(lang)).id;
                ui.add(
                    egui::TextEdit::multiline(&mut self.fields.import)
                        .desired_rows(style::IMPORT_ROWS)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(label);
                ui.label(RichText::new(Text::DropHint.get(lang)).small());
                ui.horizontal(|ui| {
                    let name = Text::FlightFolders.get(lang);
                    browse_import = browse_button(ui, lang, name);
                    add = ui.button(Text::Add.get(lang)).clicked();
                });
            });
        if self.batch.is_none() && !self.leftovers.is_empty() {
            ui.label(RichText::new(Text::Leftovers.get(lang)).color(style::WARN));
            for name in &self.leftovers {
                ui.monospace(name);
            }
        }
        if let Some(viewer) = &mut self.viewer {
            if let Some(segment) = clicked {
                viewer.toggle(segment);
                ui.ctx().request_repaint();
            }
            if escape {
                viewer.show_all();
                ui.ctx().request_repaint();
            }
        }
        if let Some(dir) = open {
            self.open_folder(&dir);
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
