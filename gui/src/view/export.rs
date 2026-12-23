//! The export dialog and its progress: finished results as LAS or LAZ in a chosen folder.

use crate::view::pick::{Pick, path_field};
use crate::{App, typed};
use eframe::egui::{self, RichText};
use rustation_gui::job::{self, Export, ExportItem, Outcome, Spawner, Wake};
use rustation_gui::project::{Project, State, safe_name};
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
    merge: bool,
    merged_name: String,
    run: Option<Export>,
}

impl ExportForm {
    pub fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| !r.is_finished())
    }

    fn ticked(&self, results: &[(&str, PathBuf)]) -> usize {
        results
            .iter()
            .filter(|(name, _)| !self.skipped.contains(*name))
            .count()
    }

    /// One file for all ticked flights; needs at least two of them.
    fn merging(&self, results: &[(&str, PathBuf)]) -> bool {
        self.merge && self.ticked(results) >= 2
    }

    fn name_valid(&self) -> bool {
        !self.merged_name.is_empty() && safe_name(&self.merged_name) == self.merged_name
    }

    /// What to write; nothing without a full target folder, or when merging without a valid name.
    fn items(&self, results: Vec<(&str, PathBuf)>) -> Vec<ExportItem> {
        let target = PathBuf::from(typed(&self.target));
        if !target.is_absolute() {
            return Vec::new();
        }
        let extension = if self.laz { "laz" } else { "las" };
        let merging = self.merging(&results);
        let ticked = results
            .into_iter()
            .filter(|(name, _)| !self.skipped.contains(*name));
        if merging {
            if !self.name_valid() {
                return Vec::new();
            }
            return vec![ExportItem {
                name: self.merged_name.clone(),
                sources: ticked.map(|(_, source)| source).collect(),
                target: target.join(format!("{}.{extension}", self.merged_name)),
            }];
        }
        ticked
            .map(|(name, source)| ExportItem {
                name: name.to_owned(),
                sources: vec![source],
                target: target.join(format!("{name}.{extension}")),
            })
            .collect()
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
        let two = form.ticked(&results) >= 2;
        let mut merge = form.merge && two;
        let check = egui::Checkbox::new(&mut merge, Text::MergeIntoOne.get(lang));
        if ui.add_enabled(two, check).changed() {
            form.merge = merge;
            if merge && form.merged_name.is_empty() {
                form.merged_name = format!("{}_merged", safe_name(&project.name));
            }
        }
        if merge {
            let id = ui.label(Text::MergedName.get(lang)).id;
            ui.text_edit_singleline(&mut form.merged_name)
                .labelled_by(id);
            if !form.name_valid() {
                ui.label(RichText::new(Text::MergedNameInvalid.get(lang)).color(style::ERROR));
            }
            ui.label(RichText::new(Text::NoteMerge.get(lang)).color(style::MUTED));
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

    /// The ticked results with their targets, see [`ExportForm::items`].
    fn export_items(&self) -> Vec<ExportItem> {
        match &self.project {
            Some(project) => self.export.items(exportable(project, &self.looks)),
            None => Vec::new(),
        }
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
        style::progress(ui, run.progress(), Text::Working.get(lang));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_needs_two_ticked_flights_and_a_valid_name() {
        let folder = std::env::temp_dir();
        let results = || vec![("a", folder.join("a.laz")), ("b", folder.join("b.laz"))];
        let mut form = ExportForm {
            target: folder.join("out").display().to_string(),
            laz: true,
            ..Default::default()
        };
        assert_eq!(form.items(results()).len(), 2);
        form.merge = true;
        for bad in ["", "a/b", "x.", " x", "nul"] {
            form.merged_name = bad.into();
            assert!(form.items(results()).is_empty(), "{bad:?}");
        }
        form.merged_name = "p_merged".into();
        let items = form.items(results());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "p_merged");
        assert_eq!(
            items[0].sources,
            [folder.join("a.laz"), folder.join("b.laz")]
        );
        assert_eq!(items[0].target, folder.join("out").join("p_merged.laz"));
        // one ticked flight is exported alone, whatever the name field holds
        form.skipped.insert("a".into());
        form.merged_name.clear();
        let items = form.items(results());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].sources, [folder.join("b.laz")]);
    }
}
