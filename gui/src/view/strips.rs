//! The strip adjustment dialog of the selected flight, and the dialog of its result.

use crate::App;
use crate::view::Form;
use crate::view::dialog::{Dialog, Kind};
use crate::view::pick::{Pick, path_field};
use eframe::egui::{self, Color32, RichText, Role, WidgetInfo};
use rustation_geo::SegmentKind;
use rustation_gui::edits;
use rustation_gui::options::{self, Field, Problem, get};
use rustation_gui::strip_report::{self, Change, Verdict};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use rustation_gui::track::{self, Load};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// What the strip dialog remembers while it is open.
#[derive(Default)]
pub struct State {
    /// The GCP box is ticked, also while no file is named.
    gcp_on: bool,
    /// The file of an unticked box, to give back.
    kept: String,
    /// The points of the named file, read on a thread.
    count: Option<(String, Count)>,
}

enum Count {
    Reading(Receiver<Result<usize, Problem>>),
    Done(Result<usize, Problem>),
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Close,
    Save,
    Run,
    Open,
    SaveAs,
    Folder,
}

impl App {
    /// The report page that lies beside the result of flight `i`.
    pub(crate) fn report_file(&self, i: usize) -> Option<PathBuf> {
        let project = self.project.as_ref()?;
        let name = &project.flights.get(i)?.name;
        let result = project.result_file(i)?;
        Some(result.with_file_name(format!("{name}_report.html")))
    }

    /// The two dialogs about strip adjustment: a body that scrolls, and buttons below it.
    pub(crate) fn strips(&mut self, ctx: &egui::Context, mut dialog: Dialog) {
        let lang = self.settings.lang;
        let room = ctx.content_rect().size() - egui::Vec2::splat(2.0 * style::DIALOG_GAP);
        let size = dialog.kind.size().min(room);
        let result = dialog.kind == Kind::StripResult;
        let mut action = None;
        let modal = egui::Modal::new(egui::Id::unique("dialog"))
            .backdrop_color(style::BACKDROP)
            .frame(style::dialog_frame(style::RADIUS_CARD, egui::Margin::ZERO))
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let (body, footer) =
                    rect.split_top_bottom_at_y(rect.bottom() - style::STRIP_FOOTER_HEIGHT);
                let part = |ui: &mut egui::Ui, id: &str, rect: egui::Rect| {
                    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
                    child.set_clip_rect(rect.intersect(ui.clip_rect()));
                    child
                };
                let mut blocked = None;
                let mut ui_body = part(ui, "body", body - style::DIALOG_BAR_MARGIN);
                egui::ScrollArea::vertical()
                    .id_salt(("strips", result))
                    .auto_shrink(false)
                    .show(&mut ui_body, |ui| {
                        self.notice(ui);
                        if result {
                            self.result_body(ui, dialog.flight);
                        } else {
                            blocked = self.strip_body(ui, &mut dialog);
                        }
                    });
                let mut ui_footer = part(ui, "footer", footer - style::DIALOG_BAR_MARGIN);
                if let Some(why) = blocked {
                    ui_footer.label(RichText::new(why.get(lang)).small().color(style::WARN));
                }
                ui_footer.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = ui.button(Text::Close.get(lang));
                    if std::mem::take(&mut dialog.fresh) {
                        close.request_focus();
                    }
                    if close.clicked() {
                        action = Some(Action::Close);
                    }
                    if result {
                        let file = dialog.flight.and_then(|i| self.report_file(i));
                        for (name, does) in [
                            (Text::OpenResultFolder, Action::Folder),
                            (Text::SaveReportAs, Action::SaveAs),
                            (Text::OpenReport, Action::Open),
                        ] {
                            let button = egui::Button::new(name.get(lang));
                            if ui.add_enabled(file.is_some(), button).clicked() {
                                action = Some(does);
                            }
                        }
                    } else {
                        if ui.button(Text::Save.get(lang)).clicked() {
                            action = Some(Action::Save);
                        }
                        ui.add_enabled_ui(blocked.is_none(), |ui| {
                            if style::primary_button(ui, Text::Run.get(lang)).clicked() {
                                action = Some(Action::Run);
                            }
                        });
                    }
                });
            });
        if !modal.any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            action = Some(Action::Close);
        }
        let flight = dialog.flight;
        self.dialog = Some(dialog);
        let Some(action) = action else {
            return;
        };
        ctx.request_repaint();
        let report = flight.and_then(|i| self.report_file(i));
        match (action, flight, report) {
            (Action::Close, ..) => self.close_dialog(),
            (Action::Save | Action::Run, ..) => {
                if let Some(project) = &mut self.project {
                    project.options.insert(Field::Adjust, "yes".into());
                }
                self.close_dialog();
                if action == Action::Run {
                    // runs when the look is back
                    self.pending = flight.map(Some);
                }
            }
            (Action::Open, _, Some(report)) => {
                if let Err(e) = open_default(&report) {
                    self.notice = Some((Text::ReportError, format!("{}: {e}", report.display())));
                }
            }
            (Action::SaveAs, Some(i), _) => self.pick = Some(Pick::SaveReport(i)),
            (Action::Folder, _, Some(report)) => {
                if let Some(dir) = report.parent() {
                    self.open_folder(dir);
                }
            }
            _ => {}
        }
    }

    /// Returns why "Run" is not possible.
    fn strip_body(&mut self, ui: &mut egui::Ui, dialog: &mut Dialog) -> Option<Text> {
        let lang = self.settings.lang;
        let i = dialog.flight;
        let flight = self
            .project
            .as_ref()
            .zip(i)
            .and_then(|(p, i)| p.flights.get(i));
        ui.label(RichText::new(Text::Strips.get(lang)).size(style::FONT_DIALOG));
        let Some((name, folder, solved)) = flight.map(|f| {
            let solved = strip_report::has_result(&f.report);
            (f.name.clone(), f.folder.clone(), solved)
        }) else {
            ui.label(Text::NoFlights.get(lang));
            return Some(Text::NoFlights);
        };
        ui.strong(name);
        ui.small(Text::StripForProject.get(lang));

        let chosen = self
            .project
            .as_ref()
            .is_some_and(|p| get(&p.options, Field::Adjust) == "yes");
        if chosen || solved {
            card(ui, |ui| {
                if chosen {
                    ui.label(Text::CorrectionChosen.get(lang));
                }
                if solved {
                    ui.label(Text::CorrectionSaved.get(lang));
                }
                let button = egui::Button::new(Text::RemoveCorrection.get(lang));
                if ui.add_enabled(chosen, button).clicked()
                    && let Some(project) = &mut self.project
                {
                    project.options.remove(&Field::Adjust);
                    self.stale = true;
                    self.save_project();
                }
            });
        }

        let lines = i.and_then(|i| self.lines_card(ui, i, &folder));
        let gcp_ready = self.gcp_card(ui, &mut dialog.strips);

        card(ui, |ui| {
            let Some(project) = &mut self.project else {
                return;
            };
            let mut form = Form::new(lang, &mut project.options, &self.files);
            form.input(ui, Field::ScanAngle);
            form.note(ui, Text::NoteScan);
            let save = form.save;
            if save {
                self.stale = true;
                self.save_project();
            }
        });
        ui.small(Text::NoteAdjust.get(lang));
        ui.small(Text::StripRunsWithProcessing.get(lang));

        if self.batch.is_some() {
            Some(Text::Processing)
        } else if self.tracks.loading() {
            Some(Text::WaitTracks)
        } else if self.pending.is_some() {
            Some(Text::CheckingFiles)
        } else if lines.is_some_and(|n| n < 2) {
            Some(Text::StripNeedTwo)
        } else if !gcp_ready {
            Some(Text::StripGcpNotReady)
        } else {
            None
        }
    }

    /// The checkboxes of the tree. Returns how many lines are checked, `None` without a track.
    fn lines_card(&mut self, ui: &mut egui::Ui, i: usize, folder: &Path) -> Option<usize> {
        let lang = self.settings.lang;
        let track = self.edited_track(i);
        let mut changes = Vec::new();
        let mut chosen = None;
        card(ui, |ui| {
            ui.strong(Text::FlightLines.get(lang));
            let Some(track) = &track else {
                let why = match self.tracks.get(folder) {
                    Some(Load::Failed(e)) => {
                        ui.label(Text::LinesFromPipeline.get(lang));
                        text::track_error(lang, e)
                    }
                    _ => Text::LoadingTrack.get(lang).to_owned(),
                };
                ui.label(why);
                return;
            };
            let lines: Vec<_> = track
                .segments
                .iter()
                .enumerate()
                .filter(|(_, s)| s.kind == SegmentKind::Survey && s.number > 0)
                .collect();
            let count = lines.iter().filter(|(_, s)| !s.skip).count();
            chosen = Some(count);
            ui.horizontal_wrapped(|ui| {
                for (name, skip) in [(Text::SelectAll, false), (Text::SelectNone, true)] {
                    if ui.button(name.get(lang)).clicked() {
                        changes.extend(lines.iter().map(|&(k, _)| (k, skip)));
                    }
                }
                ui.label(text::lines_selected(lang, count, lines.len()));
            });
            for &(k, s) in &lines {
                let mut on = !s.skip;
                let name = text::track_name(s.kind, s.number);
                let duration = text::duration_s(track::seconds(s.t0, s.t1));
                let label = format!("{name}   {duration}");
                let response = ui.checkbox(&mut on, label);
                let enabled = ui.is_enabled();
                let accessible = text::process_line(lang, &name);
                response
                    .widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, &accessible));
                if response.changed() {
                    changes.push((k, !on));
                }
            }
            ui.small(Text::StripSharedLines.get(lang));
        });
        if let Some(track) = track
            && !changes.is_empty()
            && let Some(flight) = self.project.as_mut().and_then(|p| p.flights.get_mut(i))
        {
            for (k, skip) in changes {
                edits::set_skip(&mut flight.edits, &track, k, skip);
            }
            self.save_project();
        }
        chosen
    }

    /// The optional GCP file. Returns whether a run can go on with it.
    fn gcp_card(&mut self, ui: &mut egui::Ui, state: &mut State) -> bool {
        let lang = self.settings.lang;
        let mut ready = true;
        card(ui, |ui| {
            let Some(project) = &mut self.project else {
                return;
            };
            let mut path = get(&project.options, Field::Gcp).to_owned();
            let mut save = false;
            let mut on = state.gcp_on || !path.is_empty();
            if ui.checkbox(&mut on, Text::UseGcp.get(lang)).changed() {
                if on {
                    path = std::mem::take(&mut state.kept);
                } else {
                    state.kept = std::mem::take(&mut path);
                }
                save = true;
            }
            state.gcp_on = on;
            if on {
                let label = text::field_label(lang, Field::Gcp);
                let (response, browse) = path_field(ui, lang, label, &mut path);
                save |= response.lost_focus();
                if response.changed() {
                    project.options.insert(Field::Gcp, path.clone());
                }
                if browse {
                    self.pick = Some(Pick::Option(Field::Gcp, None));
                    ui.ctx().request_repaint();
                }
                ui.small(Text::NoteGcp.get(lang));
            }
            if save {
                project.options.insert(Field::Gcp, path.clone());
                self.stale = true;
                self.save_project();
            }
            if !on {
                return;
            }
            ready = false;
            if path.is_empty() {
                return;
            }
            if state.count.as_ref().is_none_or(|c| c.0 != path) {
                let (send, receive) = channel();
                let (file, ctx) = (path.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let _ = send.send(options::gcp_count(Path::new(&file)));
                    ctx.request_repaint();
                });
                state.count = Some((path.clone(), Count::Reading(receive)));
            }
            let Some((_, count)) = &mut state.count else {
                return;
            };
            if let Count::Reading(receive) = count
                && let Ok(done) = receive.try_recv()
            {
                *count = Count::Done(done);
            }
            match count {
                Count::Reading(_) => {
                    ui.label(Text::ReadingGcp.get(lang));
                }
                Count::Done(Ok(n)) => {
                    ready = true;
                    ui.label(text::gcp_points(lang, *n));
                }
                Count::Done(Err(problem)) => {
                    let why = text::field_problem(lang, Field::Gcp, *problem);
                    ui.label(RichText::new(why).color(style::ERROR));
                }
            }
        });
        ready
    }

    fn result_body(&mut self, ui: &mut egui::Ui, flight: Option<usize>) {
        let lang = self.settings.lang;
        let Some(i) = flight else {
            return;
        };
        let track = self.edited_track(i);
        let Some(project) = &self.project else {
            return;
        };
        let Some(f) = project.flights.get(i) else {
            return;
        };
        let other_lines = track
            .as_ref()
            .is_some_and(|t| edits::stale(t, f.used_lines.as_deref()));
        if project.outdated(i) || other_lines || f.earlier_result().is_some() {
            let note = Text::ResultOutdated.get(lang);
            ui.label(RichText::new(note).strong().color(style::WARN));
        }
        ui.label(RichText::new(Text::StripResult.get(lang)).size(style::FONT_DIALOG));
        ui.strong(&f.name);

        let summary = strip_report::summary(&f.report);
        ui.horizontal_wrapped(|ui| {
            tile(ui, lang, Text::KpiMean, summary.mean_abs);
            tile(ui, lang, Text::KpiRmse, summary.rmse);
            if let Some(gcp) = summary.gcp {
                tile(ui, lang, Text::KpiGcp, gcp);
            }
        });
        if strip_report::value(&f.report, "adjust_gcp_used").is_some_and(|n| n != "0") {
            ui.small(Text::GcpTied.get(lang));
        }

        // the k-th processed line has the name it has in the tree while the lines still match
        let names: Vec<String> =
            track
                .as_ref()
                .filter(|_| !other_lines)
                .map_or_else(Vec::new, |t| {
                    t.segments
                        .iter()
                        .filter(|s| s.kind == SegmentKind::Survey && !s.skip && s.number > 0)
                        .map(|s| text::track_name(s.kind, s.number))
                        .collect()
                });
        ui.add_space(style::PANEL_GAP);
        egui::Grid::new("strip rows")
            .striped(true)
            .num_columns(3)
            .show(ui, |ui| {
                for head in [Text::Figure, Text::Before, Text::After] {
                    ui.strong(head.get(lang));
                }
                ui.end_row();
                let none = Text::NoValue.get(lang);
                for row in strip_report::rows(&f.report) {
                    ui.label(text::strip_item(lang, row.item, &names));
                    ui.label(row.before.as_deref().unwrap_or(none));
                    ui.label(row.after.as_deref().unwrap_or(none));
                    ui.end_row();
                }
            });
    }
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    style::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// One figure before and after, with the change in words and colour.
fn tile(ui: &mut egui::Ui, lang: Lang, title: Text, change: Change) {
    let color = match change.verdict() {
        Some(Verdict::Better) => style::OK,
        Some(Verdict::Worse) => style::ERROR,
        _ => Color32::PLACEHOLDER,
    };
    style::card().show(ui, |ui| {
        ui.set_width(style::KPI_WIDTH);
        ui.vertical(|ui| {
            ui.small(title.get(lang));
            ui.label(RichText::new(text::before_after(lang, change)).size(style::FONT_SECTION));
            let words = text::verdict(lang, change);
            let words = RichText::new(words);
            let words = if color == Color32::PLACEHOLDER {
                words.color(style::MUTED)
            } else {
                words.color(color)
            };
            ui.label(words);
        });
    });
}

/// Opens a file or folder with the program the system has for it.
pub(crate) fn open_default(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        // shortcut: explorer reads a comma as a separator; ShellExecute if such a path turns up
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    // explorer only takes the system's separators
    let path: PathBuf = path.components().collect();
    if !path.exists() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(drop)
}
