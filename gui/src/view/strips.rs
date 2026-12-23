//! The strip adjustment dialog of the selected flight, and the dialog of its result.

use crate::App;
use crate::view::Form;
use crate::view::dialog::{Dialog, Kind};
use crate::view::pick::{Pick, path_field};
use eframe::egui::{self, Color32, RichText, Role, WidgetInfo};
use rustation_geo::SegmentKind;
use rustation_gui::edits;
use rustation_gui::job::{JOINT_REPORT, STRIP_REPORT, stored_report};
use rustation_gui::open;
use rustation_gui::options::{self, Field, Problem, get};
use rustation_gui::station::pdf_or_html;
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
    /// "Use strip adjustment" as shown; taken from the options when the dialog opens.
    adjust: Option<bool>,
    /// The method as shown (precise or not), likewise.
    precise: Option<bool>,
    gcp: Count,
}

/// The points of the GCP file, read on a thread: when the dialog opens, the box is ticked, a
/// file is picked or the field is left, and not while a name is being typed.
#[derive(Default)]
struct Count {
    /// The file was read since the last of those.
    read: bool,
    reading: Option<Receiver<Result<usize, Problem>>>,
    last: Option<Result<usize, Problem>>,
}

impl Count {
    /// The name changes: what was read belongs to another one.
    fn typing(&mut self) {
        *self = Self {
            read: true,
            ..Default::default()
        };
    }

    fn reread(&mut self) {
        self.read = false;
    }

    /// Starts a read that is due and takes one that is done; `wake` runs when it ends.
    fn poll(&mut self, path: &str, wake: impl FnOnce() + Send + 'static) {
        if !self.read {
            self.read = true;
            let (send, receive) = channel();
            let file = PathBuf::from(path);
            std::thread::spawn(move || {
                let _ = send.send(options::gcp_count(&file));
                wake();
            });
            self.reading = Some(receive);
        }
        if let Some(done) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.reading, self.last) = (None, Some(done));
        }
    }
}

impl State {
    /// A GCP file was picked: read it, also when it is the one already named.
    pub fn gcp_picked(&mut self) {
        self.gcp.reread();
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Close,
    Save,
    Run,
    Open,
    OpenJoint,
    SaveAs,
    Folder,
}

impl App {
    /// The strip report of the result of flight `i`: where its report line says, else beside
    /// the result, as earlier versions left it.
    pub(crate) fn report_file(&self, i: usize) -> Option<PathBuf> {
        let project = self.project.as_ref()?;
        let flight = project.flights.get(i)?;
        let name = &flight.name;
        let result = project.result_file(i)?;
        let key = STRIP_REPORT.trim_end_matches(": ");
        if let Some(line) = strip_report::value(&flight.report, key) {
            return Some(stored_report(&project.dir, line));
        }
        Some(pdf_or_html(
            result.with_file_name(format!("{name}_strip_report.pdf")),
            result.with_file_name(format!("{name}_report.html")),
        ))
    }

    /// The combined report of the flights that were solved together with flight `i`.
    fn joint_report_file(&self, i: usize) -> Option<PathBuf> {
        let project = self.project.as_ref()?;
        let report = &project.flights.get(i)?.report;
        let path = strip_report::value(report, JOINT_REPORT.trim_end_matches(": "));
        path.map(|line| stored_report(&project.dir, line))
    }

    fn open_strip_report(&mut self, report: &Path) {
        // the program wants the system's separators, and says nothing of a lost file
        let report: PathBuf = report.components().collect();
        let opened = if report.is_file() {
            open::path(&report)
        } else {
            Err(std::io::ErrorKind::NotFound.into())
        };
        if let Err(e) = opened {
            self.notice = Some((Text::ReportError, format!("{}: {e}", report.display())));
        }
    }

    /// The two dialogs about strip adjustment: a body that scrolls, and buttons below it.
    pub(crate) fn strips(&mut self, ctx: &egui::Context, mut dialog: Dialog) {
        let lang = self.settings.lang;
        let room = ctx.content_rect().size() - egui::Vec2::splat(2.0 * style::DIALOG_GAP);
        let size = dialog.kind.size(room);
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
                        let joint = dialog.flight.and_then(|i| self.joint_report_file(i));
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
                        let name = Text::OpenJointReport.get(lang);
                        if joint.is_some()
                            && style::small_button(ui, style::Icon::Report, name).clicked()
                        {
                            action = Some(Action::OpenJoint);
                        }
                    } else {
                        if ui.button(Text::Save.get(lang)).clicked() {
                            action = Some(Action::Save);
                        }
                        ui.add_enabled_ui(blocked.is_none(), |ui| {
                            let run = style::primary_button(ui, Text::Run.get(lang));
                            if run.on_hover_text(Text::RunSwitchesOn.get(lang)).clicked() {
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
        let (flight, shown) = (dialog.flight, dialog.strips.adjust);
        let precise = dialog.strips.precise;
        self.dialog = Some(dialog);
        let Some(action) = action else {
            return;
        };
        ctx.request_repaint();
        let report = flight.and_then(|i| self.report_file(i));
        match (action, flight, report) {
            (Action::Close, ..) => self.close_dialog(),
            (Action::Save | Action::Run, ..) => {
                // nothing is shown without a flight: the choice stays as it is
                let on = (action == Action::Run).then_some(true).or(shown);
                if let (Some(project), Some(on)) = (&mut self.project, on) {
                    options::set_adjust(&mut project.options, on);
                }
                if let (Some(project), Some(precise)) = (&mut self.project, precise) {
                    options::set_precise(&mut project.options, precise);
                }
                self.close_dialog();
                if action == Action::Run {
                    // runs when the look is back
                    self.pending = flight.map(crate::Pending::Again);
                }
            }
            (Action::Open, _, Some(report)) => self.open_strip_report(&report),
            (Action::OpenJoint, Some(i), _) => {
                if let Some(report) = self.joint_report_file(i) {
                    self.open_strip_report(&report);
                }
            }
            (Action::SaveAs, Some(i), _) => self.pick = Some(Pick::SaveReport(i)),
            (Action::Folder, Some(i), _) => {
                let result = self.project.as_ref().and_then(|p| p.result_file(i));
                if let Some(dir) = result.as_deref().and_then(Path::parent) {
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
        let flight = self.project.as_ref().zip(i).and_then(|(p, i)| {
            let solved = p.has_strip_result(i);
            Some((p.flights.get(i)?, solved))
        });
        ui.label(RichText::new(Text::Strips.get(lang)).size(style::FONT_DIALOG));
        let Some((name, folder, solved)) =
            flight.map(|(f, solved)| (f.name.clone(), f.folder.clone(), solved))
        else {
            ui.label(Text::NoFlights.get(lang));
            return Some(Text::NoFlights);
        };
        ui.strong(name);
        ui.small(Text::StripForProject.get(lang));

        let project = self.project.as_ref();
        let stored = project.is_some_and(|p| get(&p.options, Field::Adjust) == "yes");
        let on = dialog.strips.adjust.get_or_insert(stored);
        ui.checkbox(on, Text::UseAdjust.get(lang));
        let stored = project.is_some_and(|p| options::precise(&p.options));
        let precise = dialog.strips.precise.get_or_insert(stored);
        method_choice(ui, lang, *on, precise);
        if *on || solved {
            card(ui, |ui| {
                if *on {
                    ui.label(Text::CorrectionChosen.get(lang));
                }
                if solved {
                    ui.label(Text::CorrectionSaved.get(lang));
                }
                let button = egui::Button::new(Text::RemoveCorrection.get(lang));
                if ui.add_enabled(*on, button).clicked() {
                    *on = false;
                }
            });
        }

        if let Some((project, i)) = self.project.as_ref().zip(i) {
            // what "Run" would take, which switches the adjustment on
            let together = if *on { project.joint_on(i) } else { Vec::new() };
            if together.is_empty() {
                ui.small(Text::RunsThisOnly.get(lang));
            } else {
                card(ui, |ui| {
                    ui.label(Text::SolvedTogether.get(lang));
                    for j in together {
                        ui.label(&project.flights[j].name);
                    }
                    ui.small(Text::RunsAllAgain.get(lang));
                });
            }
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
                    _ => text::loading_track(lang, self.tracks.percent(folder)),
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
            // filled column by column, which is also the order of Tab
            let fits = (ui.available_width() / style::LINE_COLUMN) as usize;
            let columns = fits.clamp(1, 4);
            let rows = lines.len().div_ceil(columns).max(1);
            ui.columns(columns, |cells| {
                for (cell, chunk) in cells.iter_mut().zip(lines.chunks(rows)) {
                    for &(k, s) in chunk {
                        let mut on = !s.skip;
                        let name = text::track_name(s.kind, s.number);
                        let duration = text::duration_s(track::seconds(s.t0, s.t1));
                        let response = cell.checkbox(&mut on, format!("{name}  {duration}"));
                        let enabled = cell.is_enabled();
                        let accessible = text::process_line(lang, &name);
                        response.widget_info(|| {
                            WidgetInfo::selected(Role::CheckBox, enabled, on, &accessible)
                        });
                        if response.changed() {
                            changes.push((k, !on));
                        }
                    }
                }
            });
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
                    state.gcp.reread();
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
                if response.lost_focus() {
                    state.gcp.reread();
                }
                if response.changed() {
                    state.gcp.typing();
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
            let ctx = ui.ctx().clone();
            state.gcp.poll(&path, move || ctx.request_repaint());
            match state.gcp.last {
                None if state.gcp.reading.is_some() => {
                    ui.label(Text::ReadingGcp.get(lang));
                }
                // still being typed
                None => {}
                Some(Ok(n)) => {
                    ready = true;
                    ui.label(text::gcp_points(lang, n));
                }
                Some(Err(problem)) => {
                    let why = text::field_problem(lang, Field::Gcp, problem);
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
            .is_some_and(|t| edits::stale(t, f.used_lines.as_deref(), project.adjusts(i)));
        if project.outdated(i) || other_lines || f.earlier_result().is_some() {
            let note = Text::ResultOutdated.get(lang);
            ui.label(RichText::new(note).strong().color(style::WARN));
        }
        ui.label(RichText::new(Text::StripResult.get(lang)).size(style::FONT_DIALOG));
        ui.strong(&f.name);
        if let Some(n) = strip_report::value(&f.report, "adjust_flights").filter(|&n| n != "1") {
            ui.label(text::solved_together(lang, n));
        }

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
                    edits::processed(t, project.adjusts(i))
                        .into_iter()
                        .map(|(_, s)| text::track_name(s.kind, s.number))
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

/// The strip adjustment method, with a line on what the chosen one is for.
fn method_choice(ui: &mut egui::Ui, lang: Lang, enabled: bool, precise: &mut bool) {
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            let label = ui.label(text::field_label(lang, Field::AdjustMethod)).id;
            let name = |precise| if precise { Text::Precise } else { Text::Robust };
            egui::ComboBox::from_id_salt("adjust method")
                .selected_text(name(*precise).get(lang))
                .show_ui(ui, |ui| {
                    for value in [false, true] {
                        ui.selectable_value(precise, value, name(value).get(lang));
                    }
                })
                .response
                .labelled_by(label);
        });
        let note = if *precise {
            Text::NotePrecise
        } else {
            Text::NoteRobust
        };
        ui.small(note.get(lang));
    });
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

#[cfg(test)]
mod tests {
    use super::*;
    use rustation_gui::project::Project;

    fn read(count: &mut Count, path: &str) -> Option<Result<usize, Problem>> {
        count.poll(path, || {});
        while count.reading.is_some() {
            std::thread::yield_now();
            count.poll(path, || {});
        }
        count.last
    }

    #[test]
    fn the_gcp_file_is_read_on_events_only() {
        let file = std::env::temp_dir().join(format!("rustation-gcp-{}", std::process::id()));
        std::fs::write(&file, "ID X Y Z\nA 1 2 3\n").unwrap();
        let path = file.to_str().unwrap();
        let mut count = Count::default();
        assert_eq!(read(&mut count, path), Some(Ok(1)));
        std::fs::write(&file, "ID X Y Z\nA 1 2 3\nB 1 2 3\n").unwrap();
        // no event: not read again
        assert_eq!(read(&mut count, path), Some(Ok(1)));
        count.reread();
        assert_eq!(read(&mut count, path), Some(Ok(2)));
        count.typing();
        assert_eq!(read(&mut count, path), None);
        std::fs::remove_file(file).unwrap();
    }

    /// What the dialog says, as a screen reader gets it.
    fn said(app: &mut App, kind: Kind) -> Vec<String> {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.open_dialog(kind, egui::Id::NULL);
        let mut nodes = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    style::WINDOW_SIZE,
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.dialog(ui.ctx()));
            out.textures_delta.clear();
            if let Some(update) = out.platform_output.accesskit_update {
                nodes = update.nodes;
            }
        }
        let texts = nodes.iter().filter_map(|(_, n)| n.value().or(n.label()));
        texts.map(str::to_owned).collect()
    }

    #[test]
    fn the_strip_dialog_shows_the_method_in_both_languages() {
        let root = std::env::temp_dir().join(format!("rustation-method-ui-{}", std::process::id()));
        let mut project = Project::create(&root.join("p"), "p").unwrap();
        let folder = root.join("first");
        std::fs::create_dir_all(&folder).unwrap();
        for ext in ["sbg", "hesai", "ys"] {
            std::fs::write(folder.join(format!("a.{ext}")), "").unwrap();
        }
        project.add_flight(&folder).unwrap();
        for lang in [Lang::Id, Lang::En] {
            for (precise, name, note) in [
                (false, Text::Robust, Text::NoteRobust),
                (true, Text::Precise, Text::NotePrecise),
            ] {
                options::set_precise(&mut project.options, precise);
                let mut app = App {
                    project: Some(Project::create(&root.join("q"), "q").unwrap()),
                    selected: Some(0),
                    ..Default::default()
                };
                app.settings.lang = lang;
                let shown = app.project.as_mut().unwrap();
                shown.options = project.options.clone();
                shown.add_flight(&folder).unwrap();
                let texts = said(&mut app, Kind::Strips);
                let method = text::field_label(lang, Field::AdjustMethod);
                for want in [method, name.get(lang), note.get(lang)] {
                    assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
                }
                std::fs::remove_dir_all(root.join("q")).unwrap();
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_dialogs_name_the_flights_solved_together_and_offer_their_report() {
        let root = std::env::temp_dir().join(format!("rustation-joint-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut project = Project::create(&root.join("p"), "p").unwrap();
        for name in ["first", "second"] {
            let folder = root.join(name);
            std::fs::create_dir(&folder).unwrap();
            for ext in ["sbg", "hesai", "ys"] {
                std::fs::write(folder.join(format!("a.{ext}")), "").unwrap();
            }
            project.add_flight(&folder).unwrap();
        }
        let mut app = App {
            project: Some(project),
            selected: Some(0),
            ..Default::default()
        };
        let together = Text::SolvedTogether.get(Lang::default());
        let button = Text::OpenJointReport.get(Lang::default());
        let has = |texts: &[String], s: &str| texts.iter().any(|t| t == s);
        let off = said(&mut app, Kind::Strips);
        assert!(!has(&off, together) && !has(&off, "second"));
        options::set_adjust(&mut app.project.as_mut().unwrap().options, true);
        let on = said(&mut app, Kind::Strips);
        assert!(has(&on, together) && has(&on, "second"), "{on:?}");

        assert!(!has(&said(&mut app, Kind::StripResult), button));
        app.project.as_mut().unwrap().flights[0].report =
            vec!["adjust_flights: 2".into(), format!("{JOINT_REPORT}x.pdf")];
        let result = said(&mut app, Kind::StripResult);
        let count = text::solved_together(Lang::default(), "2");
        assert!(has(&result, button) && has(&result, &count), "{result:?}");

        // beside the cloud as before, unless the report line names a place
        let project = app.project.as_mut().unwrap();
        let beside = project.output.join("run").join("first_strip_report.pdf");
        project.flights[0].report = vec!["output: run".into()];
        assert_eq!(app.report_file(0), Some(beside));
        let moved = root.join("p").join("strip_adjustment").join("x.pdf");
        let project = app.project.as_mut().unwrap();
        project.flights[0]
            .report
            .push(format!("{STRIP_REPORT}{}", moved.display()));
        assert_eq!(app.report_file(0), Some(moved));
        std::fs::remove_dir_all(root).unwrap();
    }
}
