//! The small cards over the open project: removal of a flight, the output folder, flight folders
//! by path, and the result of a flight.

use crate::view::pick::{Pick, browse_button, path_field};
use crate::{App, typed};
use eframe::egui::{self, RichText};
use rustation_gui::job::{JOINT_FAILED, JOINT_REPORT, KEPT, NOT_DELETED, STRIP_REPORT};
use rustation_gui::project::{CUT, Flight};
use rustation_gui::station::report_of;
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    Remove(usize),
    Output,
    Paste,
    Result(usize),
    /// What the last SBET run made, from `App::sbet_done`.
    SbetDone,
}

pub struct Card {
    pub sheet: Sheet,
    /// The first control still has to take the focus.
    fresh: bool,
}

/// The error and report of a flight.
/// A line about files a run left behind, in words; `None` for any other line.
fn kept_note(lang: Lang, line: &str) -> Option<String> {
    let kept = line.strip_prefix(KEPT);
    let kept = kept.map(|path| text::result_kept(lang, path));
    let strips = line.strip_prefix(STRIP_REPORT);
    let strips = strips.map(|path| text::strip_report_at(lang, path));
    let joint = line.strip_prefix(JOINT_REPORT);
    let joint = joint.map(|path| text::joint_report(lang, path));
    let none = line.strip_prefix(JOINT_FAILED);
    let none = none.map(|why| text::no_joint_report(lang, why));
    kept.or(strips).or(joint).or(none).or_else(|| {
        let path = line.strip_prefix(NOT_DELETED)?;
        Some(text::not_deleted(lang, path))
    })
}

fn result(ui: &mut egui::Ui, lang: Lang, f: &Flight) {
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
        if let Some(note) = kept_note(lang, line) {
            ui.strong(note);
        } else if line == CUT {
            ui.strong(Text::ReportCut.get(lang));
        } else {
            ui.monospace(line);
        }
    }
}

impl App {
    /// `from` gets the focus back when the card closes.
    pub(crate) fn open_card(&mut self, sheet: Sheet, from: egui::Id) {
        self.card = Some(Card { sheet, fresh: true });
        // only "Save" takes the field over: each card starts with what is stored
        if let Some(project) = &self.project {
            self.fields.output = project.output.to_string_lossy().into_owned();
        }
        self.return_focus = Some(from);
        // a run must not start with a half-typed value
        self.pending = None;
    }

    pub(crate) fn project_card(&mut self, ctx: &egui::Context) {
        let Some(mut card) = self.card.take() else {
            return;
        };
        let Some(project) = &self.project else {
            return;
        };
        let lang = self.settings.lang;
        let flight = match card.sheet {
            Sheet::Remove(i) | Sheet::Result(i) => match project.flights.get(i) {
                Some(f) => Some(f),
                None => return,
            },
            Sheet::Output | Sheet::Paste | Sheet::SbetDone => None,
        };
        let room = ctx.content_rect().size() - egui::Vec2::splat(2.0 * style::DIALOG_GAP);
        let size = match card.sheet {
            Sheet::Remove(_) => egui::vec2(style::CONFIRM_WIDTH, 0.0),
            Sheet::Output | Sheet::Paste | Sheet::SbetDone => {
                egui::vec2(style::NEW_PROJECT_WIDTH, 0.0)
            }
            Sheet::Result(_) => style::RESULT_SIZE.min(room),
        };
        let margin = style::PROGRESS_CARD_MARGIN;
        let fresh = std::mem::take(&mut card.fresh);
        let (mut done, mut cancel, mut browse) = (false, false, false);
        let mut report = None;
        let modal = egui::Modal::new(egui::Id::unique(("project card", &project.dir)))
            .backdrop_color(style::BACKDROP)
            .frame(style::dialog_frame(style::RADIUS_CARD, margin))
            .show(ctx, |ui| {
                ui.set_width(size.x - f32::from(margin.left + margin.right));
                ui.spacing_mut().item_spacing.y = style::PANEL_GAP;
                let title = |ui: &mut egui::Ui, text: &str| {
                    ui.label(RichText::new(text).size(style::FONT_DIALOG));
                };
                let buttons = egui::Layout::right_to_left(egui::Align::Min);
                match card.sheet {
                    Sheet::Remove(_) => {
                        let name = flight.map_or("", |f| f.name.as_str());
                        ui.label(text::confirm_remove(lang, name));
                        ui.with_layout(buttons, |ui| {
                            let label = text::remove_flight(lang, name);
                            done = style::danger_button(ui, &label).clicked();
                            let keep = ui.button(Text::Discard.get(lang));
                            if fresh {
                                keep.request_focus();
                            }
                            cancel = keep.clicked();
                        });
                    }
                    Sheet::Output => {
                        title(ui, Text::OutputSection.get(lang));
                        let label = Text::OutputFolder.get(lang);
                        let (field, pick) = path_field(ui, lang, label, &mut self.fields.output);
                        if fresh {
                            field.request_focus();
                        }
                        browse = pick;
                        done = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.with_layout(buttons, |ui| {
                            done |= style::primary_button(ui, Text::Save.get(lang)).clicked();
                            cancel = ui.button(Text::Discard.get(lang)).clicked();
                        });
                    }
                    Sheet::Paste => {
                        title(ui, Text::PasteSection.get(lang));
                        let label = ui.label(Text::FlightFolders.get(lang)).id;
                        let field = ui
                            .add(
                                egui::TextEdit::multiline(&mut self.fields.import)
                                    .desired_rows(style::IMPORT_ROWS)
                                    .desired_width(f32::INFINITY),
                            )
                            .labelled_by(label);
                        if fresh {
                            field.request_focus();
                        }
                        ui.label(RichText::new(Text::DropHint.get(lang)).color(style::MUTED));
                        ui.with_layout(buttons, |ui| {
                            done = style::primary_button(ui, Text::Add.get(lang)).clicked();
                            browse = browse_button(ui, lang, Text::FlightFolders.get(lang));
                            cancel = ui.button(Text::Discard.get(lang)).clicked();
                        });
                    }
                    Sheet::SbetDone => {
                        let failed = self.sbet_done.iter().filter(|o| o.1.is_err()).count();
                        let made = self.sbet_done.len() - failed;
                        let heading = if made > 0 {
                            Text::SbetDone
                        } else {
                            Text::SbetFailed
                        };
                        title(ui, heading.get(lang));
                        if self.sbet_done.len() > 1 {
                            ui.label(text::sbet_count(lang, made, failed));
                        }
                        egui::ScrollArea::vertical()
                            .max_height(style::RESULT_SIZE.y.min(room.y) / 2.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let several = self.sbet_done.len() > 1;
                                for (name, outcome) in &self.sbet_done {
                                    match outcome {
                                        Ok(path) if !several => {
                                            let file = path.file_name().unwrap_or_default();
                                            ui.strong(file.to_string_lossy());
                                        }
                                        Ok(_) => {}
                                        Err(error) => {
                                            let name = RichText::new(name).color(style::ERROR);
                                            ui.strong(name);
                                            for line in error {
                                                match kept_note(lang, line) {
                                                    Some(note) => ui.label(note),
                                                    None => ui.monospace(line),
                                                };
                                            }
                                        }
                                    }
                                }
                            });
                        if made > 0 {
                            ui.label(Text::UsedAtProcess.get(lang));
                        }
                        ui.with_layout(buttons, |ui| {
                            let close = ui.button(Text::Close.get(lang));
                            if fresh {
                                close.request_focus();
                            }
                            cancel = close.clicked();
                            // one report: of a single SBET
                            if let [(_, Ok(path))] = &self.sbet_done[..]
                                && ui.button(Text::OpenReport.get(lang)).clicked()
                            {
                                report = Some(report_of(path));
                            }
                        });
                    }
                    Sheet::Result(_) => {
                        if let Some(f) = flight {
                            title(ui, &text::result_of(lang, &f.name));
                            egui::ScrollArea::vertical()
                                .max_height(size.y - style::STRIP_FOOTER_HEIGHT - style::FONT_HOME)
                                .auto_shrink([false, true])
                                .show(ui, |ui| result(ui, lang, f));
                        }
                        ui.with_layout(buttons, |ui| {
                            let close = ui.button(Text::Close.get(lang));
                            if fresh {
                                close.request_focus();
                            }
                            cancel = close.clicked();
                        });
                    }
                }
            });
        cancel |= !modal.any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if let Some(report) = report {
            self.open_report(&report);
        }
        if browse {
            self.pick = Some(if card.sheet == Sheet::Output {
                Pick::Output
            } else {
                Pick::Import
            });
        }
        if cancel {
            // what was typed and not saved is dropped
            if let Some(project) = &self.project {
                self.fields.output = project.output.to_string_lossy().into_owned();
            }
            self.fields.import.clear();
        } else if done {
            match card.sheet {
                Sheet::Remove(i) => self.remove_flight(i),
                Sheet::Output => self.commit_output(),
                Sheet::Paste => {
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
                Sheet::Result(_) | Sheet::SbetDone => {}
            }
        } else {
            self.card = Some(card);
        }
        if cancel || done || browse {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustation_gui::project::Project;
    use std::path::Path;

    #[test]
    fn escape_drops_the_typed_output_folder() {
        let ctx = egui::Context::default();
        let project = Project {
            file: PathBuf::new(),
            moved: None,
            dir: PathBuf::new(),
            name: "p".to_owned(),
            output: Path::new("kept").to_owned(),
            options: Default::default(),
            flights: Vec::new(),
            selected: None,
        };
        let mut app = App {
            project: Some(project),
            ..Default::default()
        };
        app.open_card(Sheet::Output, egui::Id::NULL);
        app.fields.output = "typed".into();
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![], vec![escape]] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.project_card(ui.ctx()));
            out.textures_delta.clear();
        }
        assert!(app.card.is_none());
        assert_eq!(app.fields.output, "kept");
    }
}
