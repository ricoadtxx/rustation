//! Native file and folder dialogs (ADR-015). Drawing only stores a [`Pick`]; `logic` opens the
//! dialog, so no layout is ever blocked. A cancelled dialog changes nothing.

use crate::view::calibration::{calibration_field, default_calibration};
use crate::view::cards::Sheet;
use crate::view::sbet::Wizard;
use crate::{App, typed};
use eframe::egui::{self, Role, WidgetInfo};
use rfd::FileDialog;
use rustation_gui::calib_view::{Kind, mask_path, to_store};
use rustation_gui::options::{self, Field, Group, Values};
use rustation_gui::project::{EXTENSION, Project, default_location};
use rustation_gui::strip_report;
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use std::path::{Path, PathBuf};

/// The path a dialog was asked for.
#[derive(Clone, Copy)]
pub enum Pick {
    Import,
    Output,
    Location,
    OpenProject,
    Rtklib,
    /// A folder to search for past flights.
    DataFolder,
    /// Where exported clouds go.
    ExportTarget,
    /// A calibration file chosen in the settings.
    Calibration(Kind),
    /// Where to copy the report page of a flight's result.
    SaveReport(usize),
    /// A path option of the project, or of one flight's own settings.
    Option(Field, Option<usize>),
    /// The base file and the output folder of the SBET wizard.
    SbetBase,
    SbetOutput,
    /// The SBET file a flight is to use.
    LoadSbet(usize),
}

/// The "Browse..." button; its accessible name says which field it fills.
pub fn browse_button(ui: &mut egui::Ui, lang: Lang, field: &str) -> bool {
    let label = Text::Browse.get(lang);
    let response = ui.add(egui::Button::new(label).min_size(egui::vec2(style::BROWSE_WIDTH, 0.0)));
    let enabled = ui.is_enabled();
    response
        .widget_info(|| WidgetInfo::labeled(Role::Button, enabled, format!("{label}: {field}")));
    response.clicked()
}

/// A labelled path field with its "Browse..." button; `true` when that was pressed.
pub fn path_field(
    ui: &mut egui::Ui,
    lang: Lang,
    label: &str,
    value: &mut String,
) -> (egui::Response, bool) {
    let id = ui.label(label).id;
    ui.horizontal(|ui| {
        let width = ui.available_width() - style::BROWSE_WIDTH - ui.spacing().item_spacing.x;
        let response = ui
            .add(egui::TextEdit::singleline(value).desired_width(width))
            .labelled_by(id);
        (response, browse_button(ui, lang, label))
    })
    .inner
}

/// Where a dialog starts: the typed folder, or the one that holds it. Looks at the file system,
/// so only for a click.
fn start_dir(current: &str) -> Option<&Path> {
    let path = Path::new(typed(current));
    if !path.is_absolute() {
        return None;
    }
    [Some(path), path.parent()]
        .into_iter()
        .flatten()
        .find(|p| p.is_dir())
}

fn dialog(frame: &eframe::Frame, current: &str) -> FileDialog {
    let dialog = FileDialog::new().set_parent(frame);
    match start_dir(current) {
        Some(dir) => dialog.set_directory(dir),
        None => dialog,
    }
}

/// Name and extensions of the files a field takes, in both cases: Linux compares them exactly.
/// `None` for a folder.
fn filter(lang: Lang, field: Field) -> Option<(&'static str, Vec<String>)> {
    let list = |l: &[&str]| l.iter().map(|&s| s.to_owned()).collect::<Vec<_>>();
    let (name, extensions) = match field {
        // RINEX 2 names end in the year and "o"
        Field::BaseObs => {
            let mut all = list(&["obs", "rnx"]);
            all.extend((20..40).map(|year| format!("{year}o")));
            (Text::FilterRinex, all)
        }
        Field::Gcp => (Text::FilterGcp, list(&["txt", "csv"])),
        Field::SbetFile => (Text::FilterSbet, list(&["sbet", "out"])),
        Field::OrthoFile => (Text::FilterTiff, list(&["tif", "tiff"])),
        Field::OverrideFile => (Text::FilterYaml, list(&["yaml", "yml"])),
        Field::CalibFolder => (Text::FilterProfile, list(&["profile"])),
        Field::CameraFolder => (Text::FilterCamera, list(&["camera"])),
        _ => return None,
    };
    let upper: Vec<String> = extensions.iter().map(|e| e.to_uppercase()).collect();
    Some((name.get(lang), [extensions, upper].concat()))
}

/// The values `field` belongs to.
fn target(project: &mut Project, field: Field, scope: Option<usize>) -> Option<&mut Values> {
    let Some(flight) = scope.and_then(|i| project.flights.get_mut(i)) else {
        return Some(&mut project.options);
    };
    let own = match field.group() {
        Group::Trajectory => &mut flight.trajectory,
        Group::Color => &mut flight.color,
        _ => &mut flight.calib,
    };
    own.as_mut().map(|o| &mut o.values)
}

impl App {
    fn wizard(&mut self) -> Option<&mut Wizard> {
        self.dialog.as_mut()?.wizard.as_mut()
    }

    pub(crate) fn run_pick(&mut self, ctx: &egui::Context, frame: &eframe::Frame, pick: Pick) {
        match pick {
            Pick::Import => {
                let current = self.fields.import.lines().next().unwrap_or_default();
                if let Some(folders) = dialog(frame, current).pick_folders() {
                    // with the card open they join its list, which its button imports
                    if self.card.as_ref().is_some_and(|c| c.sheet == Sheet::Paste) {
                        for dir in folders {
                            if let Some(dir) = self.as_text(dir) {
                                let list = &mut self.fields.import;
                                if !list.is_empty() && !list.ends_with('\n') {
                                    list.push('\n');
                                }
                                list.push_str(&dir);
                            }
                        }
                    } else {
                        self.import(folders);
                    }
                }
            }
            Pick::Output => {
                if let Some(dir) = self.folder(frame, &self.fields.output.clone()) {
                    // the card's "Save" takes it over
                    self.fields.output = dir;
                }
            }
            Pick::Location => {
                if let Some(dir) = self.folder(frame, &self.fields.location.clone()) {
                    self.fields.location = dir;
                }
            }
            Pick::OpenProject => {
                // the old project file is a `.yaml`; other YAML files give the open error
                let name = Text::FilterProject.get(self.settings.lang);
                let dialog = dialog(frame, &default_location())
                    .add_filter(name, &[EXTENSION, "RSTN", "yaml"]);
                if let Some(file) = dialog.pick_file() {
                    self.show_project(Project::open(&file));
                }
            }
            Pick::Rtklib => {
                if let Some(dir) = self.folder(frame, &self.settings.rtklib.clone()) {
                    self.settings.rtklib = dir;
                    self.save_settings();
                }
            }
            Pick::ExportTarget => {
                if let Some(dir) = self.folder(frame, &self.export.target.clone()) {
                    self.export.target = dir;
                }
            }
            Pick::DataFolder => {
                for dir in dialog(frame, "").pick_folders().unwrap_or_default() {
                    if let Some(dir) = self.as_text(dir)
                        && !self.settings.data_folders.contains(&dir)
                    {
                        self.settings.data_folders.push(dir);
                        self.past.rescan();
                        self.save_settings();
                    }
                }
            }
            Pick::Calibration(kind) => self.pick_calibration(frame, kind),
            Pick::Option(field, scope) => self.pick_option(frame, field, scope),
            Pick::SaveReport(i) => self.save_report(frame, i),
            Pick::SbetBase => {
                let current = self.wizard().map(|w| w.base().to_owned());
                let Some(current) = current else { return };
                let picked = self.file(frame, Field::BaseObs, &current);
                if let Some(picked) = picked.and_then(|p| self.as_text(p))
                    && let Some(w) = self.wizard()
                {
                    w.picked_base(picked);
                }
            }
            Pick::SbetOutput => {
                let current = self.wizard().map(|w| w.output().to_owned());
                let Some(current) = current else { return };
                if let Some(dir) = self.folder(frame, &current)
                    && let Some(w) = self.wizard()
                {
                    w.picked_output(&dir);
                }
            }
            Pick::LoadSbet(i) => {
                let start = self.project.as_ref().and_then(|p| {
                    let own = p.effective(i);
                    let used = options::get(&own, Field::SbetFile);
                    let folder = p.flights.get(i)?.folder.clone();
                    let made = p.dir.join("sbet");
                    Some(match (used.is_empty(), made.is_dir()) {
                        (false, _) => used.to_owned(),
                        (true, true) => made.to_string_lossy().into_owned(),
                        (true, false) => folder.to_string_lossy().into_owned(),
                    })
                });
                let Some(start) = start else { return };
                let picked = self.file(frame, Field::SbetFile, &start);
                if let Some(picked) = picked.and_then(|p| self.as_text(p)) {
                    self.load_sbet(ctx, i, picked);
                }
            }
        }
    }

    /// The dialog asks before it replaces a file; the copy runs on its own thread.
    fn save_report(&mut self, frame: &eframe::Frame, i: usize) {
        let Some(from) = self.report_file(i) else {
            return;
        };
        let name = from
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        // an earlier version wrote HTML
        let (kind, extension) = if from.extension().is_some_and(|e| e == "html") {
            ("HTML", "html")
        } else {
            ("PDF", "pdf")
        };
        let to = dialog(frame, "")
            .set_file_name(name)
            .add_filter(kind, &[extension])
            .save_file();
        let Some(to) = to else {
            return;
        };
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let copied = strip_report::copy_report(&from, &to);
            let _ = send.send(copied.map_err(|e| format!("{}: {e}", to.display())));
        });
        self.saving = Some(receive);
    }

    fn folder(&mut self, frame: &eframe::Frame, current: &str) -> Option<String> {
        let dir = dialog(frame, current).pick_folder()?;
        self.as_text(dir)
    }

    /// Fields hold text: a name that is not Unicode is refused rather than altered.
    fn as_text(&mut self, path: PathBuf) -> Option<String> {
        match path.into_os_string().into_string() {
            Ok(s) => Some(s),
            Err(s) => {
                let shown = mask_path(&s.to_string_lossy());
                let detail = text::not_unicode(self.settings.lang, &shown);
                self.notice = Some((Text::PathError, detail));
                None
            }
        }
    }

    fn file(&self, frame: &eframe::Frame, field: Field, current: &str) -> Option<PathBuf> {
        let lang = self.settings.lang;
        match filter(lang, field) {
            // macOS merges all filters into one list, where "*" matches nothing
            Some(_) if cfg!(target_os = "macos") => dialog(frame, current).pick_file(),
            Some((name, extensions)) => {
                let mut dialog = dialog(frame, current).add_filter(name, &extensions);
                // the pipeline takes a calibration file only by its extension
                if !matches!(field, Field::CalibFolder | Field::CameraFolder) {
                    dialog = dialog.add_filter(Text::FilterAll.get(lang), &["*"]);
                }
                dialog.pick_file()
            }
            None => dialog(frame, current).pick_folder(),
        }
    }

    /// The picked file joins the list and, with a project, is the chosen one.
    fn pick_calibration(&mut self, frame: &eframe::Frame, kind: Kind) {
        let field = calibration_field(kind);
        let flight = self.project.as_ref().and_then(|p| {
            let i = self.selected.unwrap_or(0);
            p.flights
                .get(i)
                .map(|f| default_calibration(&f.folder, kind))
        });
        let current = self
            .project
            .as_ref()
            .map(|p| options::get(&p.options, field).to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| flight.as_ref()?.to_str().map(str::to_owned))
            .unwrap_or_default();
        let Some(picked) = self.file(frame, field, &current) else {
            return;
        };
        let Some(text) = self.as_text(picked.clone()) else {
            return;
        };
        let Some(state) = &mut self.dialog else {
            return;
        };
        let page = state.view(kind);
        // the flight's only own file stores nothing, as when its row is clicked
        let files = page.listed();
        let row = files.iter().position(|f| f.path == picked);
        let automatic = row.is_some_and(|i| to_store(files, i).is_none());
        if !page.extra.contains(&picked) {
            page.extra.push(picked);
            page.looked = None;
        }
        if let Some(project) = &mut self.project {
            if automatic {
                project.options.remove(&field);
            } else {
                project.options.insert(field, text);
            }
            self.stale = true;
        }
    }

    fn pick_option(&mut self, frame: &eframe::Frame, field: Field, scope: Option<usize>) {
        let Some(project) = &mut self.project else {
            return;
        };
        let Some(values) = target(project, field, scope) else {
            return;
        };
        let current = values.get(&field).cloned().unwrap_or_default();
        let picked = self.file(frame, field, &current);
        let Some(picked) = picked.and_then(|p| self.as_text(p)) else {
            return;
        };
        let Some(project) = &mut self.project else {
            return;
        };
        let Some(values) = target(project, field, scope) else {
            return;
        };
        values.insert(field, picked);
        if field == Field::Gcp
            && let Some(dialog) = &mut self.dialog
        {
            dialog.strips.gcp_picked();
        }
        self.stale = true;
        self.save_project();
    }
}
