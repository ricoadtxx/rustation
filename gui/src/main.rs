//! The egui view over the library. See `SPEC.md`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod view;

use eframe::egui;
use rustation_gui::job::{self, Batch, KEPT, NOT_DELETED, Spawner, Wake};
use rustation_gui::options::{self, Group, Values};
use rustation_gui::probe::{self, Files, Found};
use rustation_gui::project::{AddError, CUT, FILE_NAME, Flight, Issue, Own, Project, State};
use rustation_gui::settings::Settings;
use rustation_gui::text::{self, Lang, Text};
use rustation_gui::yaml::FileError;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use view::{Form, calibration, field, processing, trajectory};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 700.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        Text::AppName.get(Lang::default()),
        options,
        Box::new(|_| Ok(Box::new(App::new()))),
    )
}

/// The pages of one group of settings. Returns whether to save.
fn pages(ui: &mut egui::Ui, lang: Lang, group: Group, values: &mut Values, files: &Files) -> bool {
    let mut form = Form::new(lang, values, files);
    match group {
        Group::Trajectory => {
            trajectory::payload(ui, &mut form);
            trajectory::base(ui, &mut form);
            trajectory::summary(ui, &form);
        }
        Group::Calibration => {
            calibration::general(ui, &mut form);
            calibration::lidar(ui, &mut form);
            calibration::camera(ui, &mut form);
        }
        Group::Processing => processing::adjustment(ui, &mut form),
    }
    form.save
}

/// Trajectory and calibration of one flight, when they differ from the project's.
fn flight_settings(
    ui: &mut egui::Ui,
    lang: Lang,
    project: &Values,
    files: &Files,
    flight: &mut Flight,
) -> bool {
    let mut save = false;
    for (group, own, label) in [
        (
            Group::Trajectory,
            &mut flight.trajectory,
            text::own_trajectory(lang, &flight.name),
        ),
        (
            Group::Calibration,
            &mut flight.calib,
            text::own_calibration(lang, &flight.name),
        ),
    ] {
        let mut on = own.as_ref().is_some_and(|o| o.on);
        if ui.checkbox(&mut on, label).changed() {
            // starts as a copy of the project's settings; unticking keeps what was typed
            let own = own.get_or_insert_with(|| {
                let same = project.iter().filter(|(f, _)| f.group() == group);
                Own {
                    on,
                    values: same.map(|(f, v)| (*f, v.clone())).collect(),
                }
            });
            own.on = on;
            save = true;
        }
        if let Some(own) = own.as_mut().filter(|o| o.on) {
            ui.indent(group as u8, |ui| {
                save |= pages(ui, lang, group, &mut own.values, files)
            });
        }
    }
    save
}

/// Text fields; kept as typed until a button uses them.
#[derive(Default)]
struct Fields {
    name: String,
    folder: String,
    open: String,
    output: String,
    import: String,
}

#[derive(Default)]
struct App {
    settings: Settings,
    settings_path: Option<PathBuf>,
    project: Option<Project>,
    batch: Option<Batch>,
    fields: Fields,
    /// Translated title and details (English for errors of the file system and pipeline).
    notice: Option<(Text, String)>,
    /// The flight whose removal waits for a yes.
    confirm_remove: Option<usize>,
    confirm_close: bool,
    closing: bool,
    /// What was last found on disk, and the look that is under way.
    files: Files,
    leftovers: Vec<String>,
    looking: Option<Receiver<Found>>,
    /// Something changed that makes a new look due.
    stale: bool,
    /// "Process" was pressed (`Some(flight)`: that one again) and waits for the look.
    pending: Option<Option<usize>>,
}

/// A path as typed or pasted (Explorer's "Copy as path" adds quotes).
fn typed(s: &str) -> &str {
    s.trim().trim_matches('"')
}

fn state_text(state: State) -> Text {
    match state {
        State::NotStarted => Text::StateNotStarted,
        State::Running => Text::StateRunning,
        State::Done => Text::StateDone,
        State::Failed => Text::StateFailed,
        State::Cancelled => Text::StateCancelled,
        State::Interrupted => Text::StateInterrupted,
    }
}

impl App {
    fn new() -> Self {
        let mut app = Self {
            settings_path: Settings::default_path(),
            ..Default::default()
        };
        if let Some(path) = &app.settings_path {
            match Settings::load(path) {
                Ok(s) => app.settings = s,
                Err(e) => app.notice = Some((Text::SettingsError, e.to_string())),
            }
        }
        app
    }

    fn save_settings(&mut self) {
        if let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            self.notice = Some((Text::SettingsError, e.to_string()));
        }
    }

    fn save_project(&mut self) {
        if let Some(Err(e)) = self.project.as_ref().map(Project::save) {
            let detail = text::file_error(self.settings.lang, &e);
            self.notice = Some((Text::ProjectError, detail));
        }
    }

    /// Takes over the output folder field, if it holds a full path.
    fn commit_output(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        let output = Path::new(typed(&self.fields.output));
        if output.is_absolute() {
            if output != project.output {
                project.output = output.to_owned();
                self.stale = true;
                self.save_project();
            }
        } else {
            self.notice = Some((Text::PathError, typed(&self.fields.output).to_owned()));
            self.fields.output = project.output.to_string_lossy().into_owned();
        }
    }

    /// Drops what belongs to the previous project.
    fn forget(&mut self) {
        self.files.clear();
        self.leftovers.clear();
        self.looking = None;
        self.pending = None;
    }

    fn show_project(&mut self, project: Result<Project, FileError>) {
        match project {
            Ok(p) => {
                // before saving the settings, which may set a notice of its own
                self.notice = None;
                self.confirm_remove = None;
                self.settings.remember(&p.dir.to_string_lossy());
                self.save_settings();
                self.fields = Fields {
                    output: p.output.to_string_lossy().into_owned(),
                    ..Default::default()
                };
                self.project = Some(p);
                self.forget();
                self.stale = true;
            }
            Err(e) => {
                let detail = text::file_error(self.settings.lang, &e);
                self.notice = Some((Text::ProjectError, detail));
            }
        }
    }

    fn import(&mut self, folders: Vec<PathBuf>) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        let mut refused = Vec::new();
        for folder in folders {
            let shown = folder.display().to_string();
            match project.add_flight(&folder) {
                Ok(()) => {}
                Err(AddError::Duplicate) => refused.push(text::duplicate(lang, &shown)),
                Err(AddError::NotFolder) => refused.push(text::not_a_folder(lang, &shown)),
                Err(AddError::NotAbsolute) => refused.push(text::not_full_path(lang, &shown)),
                Err(AddError::NotUnicode) => refused.push(text::not_unicode(lang, &shown)),
            }
        }
        self.notice = (!refused.is_empty()).then(|| (Text::ImportError, refused.join("\n")));
        self.stale = true;
        self.save_project();
    }

    fn dropped(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if paths.is_empty() || self.batch.is_some() {
            return;
        }
        if self.project.is_some() {
            self.import(paths);
        } else if let Some(dir) = paths.first() {
            if dir.join(FILE_NAME).is_file() {
                self.show_project(Project::open(dir));
            } else {
                self.fields.folder = dir.to_string_lossy().into_owned();
            }
        }
    }

    /// Processes every waiting flight, or `again` one finished flight.
    fn process(&mut self, ctx: &egui::Context, again: Option<usize>) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        let wanted = again.map_or_else(|| Batch::waiting(project), |i| vec![i]);
        let mut incomplete = Vec::new();
        for i in wanted {
            let values = project.effective(i);
            let Some(files) = probe::problems(&values, &self.files) else {
                // changed since the look: look again first
                self.pending = Some(again);
                self.stale = true;
                return;
            };
            let name = &project.flights[i].name;
            let problems = options::check(&values).into_iter().chain(files);
            incomplete.extend(
                problems.map(|(f, p)| format!("{name}: {}", text::field_problem(lang, f, p))),
            );
        }
        if !incomplete.is_empty() {
            self.notice = Some((Text::SettingsIncomplete, incomplete.join("\n")));
            return;
        }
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
        let rtklib = typed(&self.settings.rtklib).to_owned();
        let ctx = ctx.clone();
        let spawn: Spawner = Box::new(move |args| job::command(&cli, &rtklib, args));
        let wake: Wake = Arc::new(move || ctx.request_repaint());
        let batch = match again {
            Some(i) => Batch::again(project, i, spawn, wake),
            None => Batch::new(project, spawn, wake),
        };
        if batch.is_finished() {
            self.notice = Some((Text::NothingToDo, String::new()));
        } else {
            self.notice = None;
            self.confirm_remove = None;
            self.batch = Some(batch);
        }
    }

    fn top(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.horizontal(|ui| {
            ui.heading(Text::AppName.get(lang));
            ui.separator();
            ui.label(Text::Language.get(lang));
            let a = ui.radio_value(
                &mut self.settings.lang,
                Lang::Id,
                Text::Indonesian.get(lang),
            );
            let b = ui.radio_value(&mut self.settings.lang, Lang::En, Text::English.get(lang));
            if a.changed() || b.changed() {
                self.save_settings();
            }
        });
        egui::CollapsingHeader::new(Text::Settings.get(lang))
            .id_salt("settings")
            .show(ui, |ui| {
                if field(ui, Text::RtklibFolder.get(lang), &mut self.settings.rtklib).lost_focus() {
                    self.save_settings();
                }
            });
        if let Some((title, detail)) = &self.notice {
            ui.separator();
            ui.strong(title.get(lang));
            if !detail.is_empty() {
                ui.label(detail);
            }
            if ui.button(Text::Dismiss.get(lang)).clicked() {
                self.notice = None;
            }
        }
        ui.separator();
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.heading(Text::NewProject.get(lang));
        field(ui, Text::ProjectName.get(lang), &mut self.fields.name);
        field(ui, Text::ProjectFolder.get(lang), &mut self.fields.folder);
        ui.label(Text::DropHint.get(lang));
        let ready = !self.fields.name.trim().is_empty() && !typed(&self.fields.folder).is_empty();
        if ui
            .add_enabled(ready, egui::Button::new(Text::Create.get(lang)))
            .clicked()
        {
            let dir = Path::new(typed(&self.fields.folder));
            self.show_project(Project::create(dir, self.fields.name.trim()));
        }
        ui.separator();
        ui.heading(Text::OpenProject.get(lang));
        field(ui, Text::FolderToOpen.get(lang), &mut self.fields.open);
        if ui.button(Text::Open.get(lang)).clicked() {
            let dir = PathBuf::from(typed(&self.fields.open));
            self.show_project(Project::open(&dir));
        }
        ui.separator();
        ui.heading(Text::Recent.get(lang));
        if self.settings.recent.is_empty() {
            ui.label(Text::NoRecent.get(lang));
        }
        let mut open = None;
        for dir in &self.settings.recent {
            if ui.button(dir).clicked() {
                open = Some(PathBuf::from(dir));
            }
        }
        if let Some(dir) = open {
            self.show_project(Project::open(&dir));
        }
    }

    fn project_view(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.heading(&project.name);
            close = ui.button(Text::CloseProject.get(lang)).clicked();
        });
        ui.label(project.dir.display().to_string());
        let commit = field(ui, Text::OutputFolder.get(lang), &mut self.fields.output).lost_focus();
        if self.batch.is_none() && !self.leftovers.is_empty() {
            ui.label(Text::Leftovers.get(lang));
            for name in &self.leftovers {
                ui.monospace(name);
            }
        }
        let mut save = false;
        for (group, title) in [
            (Group::Trajectory, Text::Trajectory),
            (Group::Calibration, Text::Calibration),
            (Group::Processing, Text::Options),
        ] {
            egui::CollapsingHeader::new(title.get(lang))
                .id_salt(group as u8)
                .show(ui, |ui| {
                    save |= pages(ui, lang, group, &mut project.options, &self.files);
                });
        }
        ui.separator();
        ui.heading(Text::Import.get(lang));
        let label = ui.label(Text::FlightFolders.get(lang)).id;
        ui.add(
            egui::TextEdit::multiline(&mut self.fields.import)
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label);
        ui.label(Text::DropHint.get(lang));
        let add = ui.button(Text::Add.get(lang)).clicked();
        ui.separator();
        ui.heading(Text::Flights.get(lang));
        let process = ui
            .add_enabled(
                !project.flights.is_empty() && self.pending.is_none(),
                egui::Button::new(Text::ProcessAll.get(lang)),
            )
            .clicked();
        if self.pending.is_some() {
            ui.label(Text::CheckingFiles.get(lang));
        }
        if project.flights.is_empty() {
            ui.label(Text::NoFlights.get(lang));
        }
        let outdated: Vec<bool> = (0..project.flights.len())
            .map(|i| project.outdated(i))
            .collect();
        let (mut remove, mut again) = (None, None);
        for (i, f) in project.flights.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.strong(&f.name);
                    ui.label(f.folder.display().to_string());
                    ui.label(text::status(lang, state_text(f.state)));
                    for issue in &f.issues {
                        ui.label(match *issue {
                            Issue::Unreadable => text::folder_unreadable(lang),
                            Issue::Missing(kind) => text::file_missing(lang, kind),
                            Issue::Multiple(kind) => text::file_multiple(lang, kind),
                        });
                    }
                    if outdated[i] {
                        ui.label(Text::Outdated.get(lang));
                        if ui.button(text::process_again(lang, &f.name)).clicked() {
                            again = Some(i);
                        }
                    }
                    if !f.report.is_empty() || !f.error.is_empty() {
                        egui::CollapsingHeader::new(text::result_of(lang, &f.name))
                            .id_salt("result")
                            .default_open(!f.error.is_empty())
                            .show(ui, |ui| {
                                if !f.error.is_empty() {
                                    ui.strong(Text::Failure.get(lang));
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
                    save |= flight_settings(ui, lang, &project.options, &self.files, f);
                    if self.confirm_remove == Some(i) {
                        ui.strong(text::confirm_remove(lang, &f.name));
                        ui.horizontal(|ui| {
                            if ui.button(text::remove_flight(lang, &f.name)).clicked() {
                                remove = Some(i);
                            }
                            if ui.button(Text::KeepFlight.get(lang)).clicked() {
                                self.confirm_remove = None;
                            }
                        });
                    } else if ui.button(text::remove_flight(lang, &f.name)).clicked() {
                        self.confirm_remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            project.flights.remove(i);
            self.confirm_remove = None;
            // the waiting index would point at another flight
            self.pending = None;
            save = true;
        }
        if save {
            self.stale = true;
            self.save_project();
        }
        if commit {
            self.commit_output();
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
        if process || again.is_some() {
            // runs when the look is back
            self.pending = Some(again);
            self.stale = true;
        }
        if close {
            self.forget();
            self.project = None;
            self.confirm_remove = None;
        }
    }

    fn overlay(&mut self, ctx: &egui::Context) {
        let lang = self.settings.lang;
        let Some(batch) = &mut self.batch else {
            return;
        };
        egui::Modal::new(egui::Id::unique("progress")).show(ctx, |ui| {
            ui.set_width(420.0);
            if self.confirm_close {
                ui.label(Text::ConfirmClose.get(lang));
                ui.horizontal(|ui| {
                    if ui.button(Text::KeepRunning.get(lang)).clicked() {
                        self.confirm_close = false;
                    }
                    if ui.button(Text::StopAndClose.get(lang)).clicked() {
                        self.confirm_close = false;
                        self.closing = true;
                        batch.cancel();
                        ctx.request_repaint();
                    }
                });
                return;
            }
            ui.heading(Text::Processing.get(lang));
            let (i, n) = batch.position();
            ui.label(text::flight_of(lang, i, n));
            if let (Some(k), Some(p)) = (batch.flight(), &self.project) {
                ui.label(&p.flights[k].name);
            }
            ui.label(text::elapsed(lang, batch.elapsed().as_secs()));
            match batch.step() {
                (1, 2) => ui.label(Text::StepTrajectory.get(lang)),
                _ => ui.label(Text::StepCloud.get(lang)),
            };
            ui.add(match batch.progress() {
                Some(p) => egui::ProgressBar::new(p / 100.0).show_percentage(),
                None => egui::ProgressBar::new(0.0)
                    .animate(true)
                    .text(Text::Working.get(lang)),
            });
            if batch.cancelling() {
                ui.label(Text::Cancelling.get(lang));
            } else if ui.button(Text::Cancel.get(lang)).clicked() {
                batch.cancel();
                ctx.request_repaint();
            }
        });
    }
}

impl eframe::App for App {
    // Closing with the cursor still in a field must not lose what was typed there.
    fn on_exit(&mut self) {
        if self.project.is_some() {
            self.commit_output();
            self.save_project();
        }
        self.save_settings();
    }

    // Also runs while the window is minimized, so the queue keeps moving.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let (Some(batch), Some(project)) = (&mut self.batch, &mut self.project) {
            if let Err(e) = batch.tick(project) {
                let detail = text::file_error(self.settings.lang, &e);
                self.notice = Some((Text::ProjectError, detail));
            }
            if batch.is_finished() {
                self.batch = None;
                self.stale = true;
                self.confirm_close = false;
                if self.closing {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            } else {
                // For the elapsed time.
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        if let Some(found) = self.looking.as_ref().and_then(|r| r.try_recv().ok()) {
            self.looking = None;
            self.files = found.files;
            self.leftovers = found.leftovers;
            if !self.stale
                && let Some(again) = self.pending.take()
            {
                self.process(ctx, again);
            }
            ctx.request_repaint();
        }
        if self.stale
            && let Some(project) = &self.project
        {
            self.stale = false;
            let ctx = ctx.clone();
            self.looking = Some(probe::spawn(
                project,
                Arc::new(move || ctx.request_repaint()),
            ));
        }
        if self.batch.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.confirm_close = true;
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.dropped(&ctx);
        egui::CentralPanel::default().show(ui, |ui| {
            // Locks the keyboard out too; the modal alone blocks the pointer.
            if self.batch.is_some() {
                ui.disable();
            }
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    self.top(ui);
                    if self.project.is_some() {
                        self.project_view(ui);
                    } else {
                        self.home(ui);
                    }
                });
        });
        self.overlay(&ctx);
    }
}
