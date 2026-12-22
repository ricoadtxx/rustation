//! The export dialog and its progress: finished results as LAS or LAZ in a chosen folder.

use crate::view::pick::{Pick, path_field};
use crate::{App, typed};
use eframe::egui::{self, RichText};
use rustation_gui::job::{self, Export, ExportItem, Outcome, Spawner, Wake};
use rustation_gui::project::{Project, State};
use rustation_gui::station::Looks;
use rustation_gui::style;
use rustation_gui::text::{self, Text};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

/// The choices of the dialog, and the export.
#[derive(Default)]
pub struct ExportForm {
    /// Flights that were unticked; all others are exported.
    skipped: BTreeSet<String>,
    laz: bool,
    pub target: String,
    overwrite: bool,
    run: Option<Export>,
}

impl ExportForm {
    pub fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| !r.is_finished())
    }
}

/// Finished flights whose result was there at the last look: (name, result file).
fn exportable<'a>(project: &'a Project, looks: &Looks) -> Vec<(&'a str, PathBuf)> {
    project
        .flights
        .iter()
        .enumerate()
        .filter(|(_, f)| f.state == State::Done)
        .filter_map(|(i, f)| {
            let path = project.result_file(i)?;
            looks.outputs.get(&path)?.cloud.as_ref()?;
            Some((f.name.as_str(), path))
        })
        .collect()
}

impl App {
    pub(crate) fn tick_export(&mut self, ctx: &egui::Context) {
        if !self.export.running() {
            return;
        }
        let Some(run) = &mut self.export.run else {
            return;
        };
        run.tick();
        if run.is_finished() {
            self.confirm_close = false;
            if self.closing {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }

    pub(crate) fn export_page(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let Some(project) = &self.project else {
            return;
        };
        ui.label(RichText::new(Text::Export.get(lang)).size(style::FONT_DIALOG));
        ui.label(Text::NoteExport.get(lang));
        let results = exportable(project, &self.looks);
        ui.label(Text::ExportFlights.get(lang));
        if results.is_empty() {
            ui.label(Text::NothingToExport.get(lang));
        }
        let form = &mut self.export;
        for &(name, _) in &results {
            let mut on = !form.skipped.contains(name);
            if ui.checkbox(&mut on, name).changed() {
                if on {
                    form.skipped.remove(name);
                } else {
                    form.skipped.insert(name.to_owned());
                }
            }
        }
        ui.label(Text::ExportFormat.get(lang));
        ui.radio_value(&mut form.laz, false, Text::FormatLas.get(lang));
        ui.radio_value(&mut form.laz, true, Text::FormatLaz.get(lang));
        let label = Text::TargetFolder.get(lang);
        let (_, browse) = path_field(ui, lang, label, &mut form.target);
        if browse {
            self.pick = Some(Pick::ExportTarget);
            ui.ctx().request_repaint();
        }
        ui.checkbox(&mut form.overwrite, Text::Overwrite.get(lang));
        let target = PathBuf::from(typed(&form.target));
        if !form.target.is_empty() && !target.is_absolute() {
            ui.label(RichText::new(Text::PathError.get(lang)).color(style::ERROR));
        }
        if let Some(run) = &form.run {
            ui.separator();
            for (name, outcome) in &run.results {
                match outcome {
                    Outcome::Done(bytes) => ui.label(text::export_done(lang, name, *bytes)),
                    Outcome::Failed(why) => ui.label(
                        RichText::new(text::export_failed(lang, name, why)).color(style::ERROR),
                    ),
                    Outcome::SameFile => {
                        ui.label(RichText::new(text::export_same(lang, name)).color(style::ERROR))
                    }
                    Outcome::Cancelled => ui.label(text::export_cancelled(lang, name)),
                };
            }
        }
    }

    /// "Export" in the footer of the dialog.
    pub(crate) fn export_button(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let items = self.export_items();
        let start = ui
            .add_enabled_ui(!items.is_empty(), |ui| {
                style::primary_button(ui, Text::ExportStart.get(lang))
            })
            .inner
            .clicked();
        if start {
            self.start_export(ui.ctx(), items);
        }
    }

    /// The ticked results with their targets; none without a full target folder.
    fn export_items(&self) -> Vec<ExportItem> {
        let form = &self.export;
        let target = PathBuf::from(typed(&form.target));
        let Some(project) = self.project.as_ref().filter(|_| target.is_absolute()) else {
            return Vec::new();
        };
        let extension = if form.laz { "laz" } else { "las" };
        exportable(project, &self.looks)
            .into_iter()
            .filter(|(name, _)| !form.skipped.contains(*name))
            .map(|(name, source)| ExportItem {
                name: name.to_owned(),
                source,
                target: target.join(format!("{name}.{extension}")),
            })
            .collect()
    }

    fn start_export(&mut self, ctx: &egui::Context, items: Vec<ExportItem>) {
        let cli = match job::cli_beside_exe() {
            Ok(p) if p.is_file() => p,
            Ok(p) => {
                self.notice = Some((Text::NoPipeline, p.display().to_string()));
                return;
            }
            Err(e) => {
                self.notice = Some((Text::NoPipeline, e.to_string()));
                return;
            }
        };
        let spawn: Spawner = Box::new(move |args| job::command(&cli, "", args));
        let repaint = ctx.clone();
        let wake: Wake = Arc::new(move || repaint.request_repaint());
        self.notice = None;
        self.export.run = Some(Export::new(items, self.export.overwrite, spawn, wake));
        ctx.request_repaint();
    }

    /// The contents of the progress card while an export runs.
    pub(crate) fn export_progress(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let Some(run) = &mut self.export.run else {
            return;
        };
        // The card takes the focus, so the keyboard starts on the safe choice.
        let take_focus = |ui: &egui::Ui, r: &egui::Response| {
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
        };
        if self.confirm_close {
            ui.label(Text::ConfirmCloseExport.get(lang));
            ui.horizontal(|ui| {
                let keep = ui.button(Text::KeepExporting.get(lang));
                take_focus(ui, &keep);
                if keep.clicked() {
                    self.confirm_close = false;
                }
                if style::danger_button(ui, Text::StopAndClose.get(lang)).clicked() {
                    self.confirm_close = false;
                    self.closing = true;
                    run.cancel();
                    ui.ctx().request_repaint();
                }
            });
            return;
        }
        ui.label(RichText::new(Text::Exporting.get(lang)).size(style::FONT_DIALOG));
        let (i, n) = run.position();
        ui.label(text::flight_of(lang, i.min(n), n));
        if let Some(name) = run.name() {
            ui.strong(name);
        }
        ui.add(
            match run.progress() {
                Some(p) => egui::ProgressBar::new(p / 100.0).show_percentage(),
                None => egui::ProgressBar::new(0.0)
                    .animate(true)
                    .text(Text::Working.get(lang)),
            }
            .fill(style::ACCENT),
        );
        if run.cancelling() {
            ui.label(Text::Cancelling.get(lang));
        } else {
            let cancel = ui.button(Text::Cancel.get(lang));
            take_focus(ui, &cancel);
            if cancel.clicked() {
                run.cancel();
                ui.ctx().request_repaint();
            }
        }
    }
}
