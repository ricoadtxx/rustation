//! The open project: the panel with the tree of its flights, and the 3D viewer beside it.

use crate::App;
use crate::view::cards::Sheet;
use crate::view::dialog::Kind;
use crate::view::pick::Pick;
use crate::view::tree::{self, Row};
use eframe::egui::{self, Color32, RichText};
use rustation_geo::SegmentKind;
use rustation_gui::edits;
use rustation_gui::open;
use rustation_gui::options::{self, Field};
use rustation_gui::project::{Issue, State};
use rustation_gui::station;
use rustation_gui::style::{self, Icon};
use rustation_gui::text::{self, Lang, Text};
use rustation_gui::track::{self, Apart, Load, Track, TrackSegment};
use rustation_gui::viewer::{Viewer, Wanted, track_stroke};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn status_icon(state: State) -> (Icon, Text, Color32) {
    match state {
        State::NotStarted => (Icon::NotStarted, Text::StateNotStarted, style::MUTED),
        State::Running => (Icon::Running, Text::StateRunning, style::ACCENT_TEXT),
        State::Done => (Icon::Done, Text::StateDone, style::OK),
        State::Failed => (Icon::Failed, Text::StateFailed, style::ERROR),
        State::Cancelled => (Icon::Cancelled, Text::StateCancelled, style::WARN),
        State::Interrupted => (Icon::Interrupted, Text::StateInterrupted, style::WARN),
    }
}

/// What the tree of a flight's segments asks for.
#[derive(Clone, Copy)]
enum Action {
    Show(usize),
    ShowAll,
    /// Forgets what was changed about the lines of the selected flight.
    Forget,
    Survey(usize, bool),
    Revert(usize),
}

/// The menu of a segment: make it a line or a transit, or forget the changes.
fn segment_menu(
    ui: &mut egui::Ui,
    lang: Lang,
    i: usize,
    track: &Track,
    s: &TrackSegment,
    out: &mut Option<Action>,
) {
    let survey = s.kind == SegmentKind::Survey;
    let name = if survey {
        Text::MakeTransit
    } else {
        Text::MakeSurvey
    };
    // taking a line out needs no room
    let room = survey || edits::can_be_line(track, i);
    let button = ui.add_enabled(room, egui::Button::new(name.get(lang)));
    if button
        .on_disabled_hover_text(Text::NoRoom.get(lang))
        .clicked()
    {
        *out = Some(Action::Survey(i, !survey));
        ui.close();
    }
    if s.edited {
        let button = egui::Button::new(Text::BackToAuto.get(lang));
        let button = ui.add_enabled(edits::can_revert(track, i), button);
        if button
            .on_disabled_hover_text(Text::NoRoom.get(lang))
            .clicked()
        {
            *out = Some(Action::Revert(i));
            ui.close();
        }
    }
}

/// The survey lines of the selected flight, and its turns and transits in a group.
/// With `adjust` a run takes other lines, see [`edits::processed`].
fn lines(
    ui: &mut egui::Ui,
    lang: Lang,
    track: &Track,
    adjust: bool,
    active: Option<usize>,
) -> Option<Action> {
    let mut out = None;
    let taken = edits::processed(track, adjust);
    let row = |ui: &mut egui::Ui, level, i: usize, s: &TrackSegment, out: &mut Option<Action>| {
        ui.push_id(("segment", i), |ui| {
            let name = text::track_name(s.kind, s.number);
            let (mut spoken, mut tip) = (name.clone(), text::track_tip(s));
            let mut shown = RichText::new(&name);
            // the colour of the line in the 3D view
            let mut color = track_stroke(Some(s), taken.iter().any(|t| t.0 == i)).color;
            if s.kind != SegmentKind::Survey {
                shown = shown.color(style::MUTED);
                color = style::MUTED;
            }
            if s.edited {
                shown = shown.italics().color(style::EDITED);
                spoken = format!("{spoken}, {}", Text::Edited.get(lang));
                tip = format!("{tip} \u{b7} {}", Text::Edited.get(lang));
            }
            if active == Some(i) {
                shown = shown.strong();
            }
            let menu = text::menu_of(lang, &name);
            let mut entries = |ui: &mut egui::Ui| segment_menu(ui, lang, i, track, s, out);
            let mut line = Row::new(level, &spoken, shown);
            line.icon = Some((Icon::Line, color));
            line.tip = &tip;
            line.selected = active == Some(i);
            let response = tree::show(ui, line, Some((&menu, &mut entries)));
            if response.clicked() {
                *out = Some(Action::Show(i));
            }
            if tree::escaped(ui, &response, active.is_some()) {
                *out = Some(Action::ShowAll);
            }
        });
    };
    let of = |survey: bool| {
        track
            .segments
            .iter()
            .enumerate()
            .filter(move |(_, s)| s.number > 0 && (s.kind == SegmentKind::Survey) == survey)
    };
    for (i, s) in of(true) {
        row(ui, 2, i, s, &mut out);
    }
    let others = of(false).count();
    if others > 0 {
        ui.push_id("transit", |ui| {
            let id = ui.make_persistent_id("open");
            let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
            let name = text::transit_group(lang, others);
            let mut group = Row::new(2, &name, RichText::new(&name).color(style::MUTED));
            group.chevron = Some(open);
            let response = tree::show(ui, group, None);
            if tree::escaped(ui, &response, active.is_some()) {
                out = Some(Action::ShowAll);
            }
            if response.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
                ui.ctx().request_repaint();
            }
            if open {
                for (i, s) in of(false) {
                    row(ui, 3, i, s, &mut out);
                }
            }
        });
    }
    out
}

/// What the panel was asked to do, besides the tree of segments.
enum Ask {
    Card(Sheet, egui::Id),
    Open(PathBuf),
    Again(usize, egui::Id),
    Strips(usize, egui::Id),
    LoadSbet(usize),
    UseSbg(usize),
    Report(PathBuf),
}

/// `add` below a row, `level` steps in.
fn below(ui: &mut egui::Ui, level: u8, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(f32::from(level) * style::TREE_INDENT);
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - style::TREE_SCROLL).max(0.0));
            ui.spacing_mut().item_spacing = egui::Vec2::splat(style::INFO_ROW_GAP);
            add(ui);
        });
    });
}

fn warning(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().color(style::WARN));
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

    /// The UTM zone of the view and the flights whose results it shows.
    fn view_flights(&self) -> (Option<u32>, Vec<usize>) {
        let Some((project, i)) = self.project.as_ref().zip(self.selected) else {
            return (None, Vec::new());
        };
        let track = project.flights.get(i);
        let track = track.and_then(|f| self.tracks.track(&f.folder));
        project.drawn_flights(i, track.map(|t| t.epsg))
    }

    /// Gives the viewer the selected flight, its track, those of the other flights in its zone,
    /// and the rows of the info card.
    pub(crate) fn show_track(&mut self) {
        let zone = self.view_flights().0;
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let flight = self
            .project
            .as_ref()
            .zip(self.selected)
            .and_then(|(p, i)| p.flights.get(i));
        let track = flight.and_then(|f| self.tracks.edited(&f.folder, &f.edits, f.epsg()));
        let mut others = Vec::new();
        for (i, f) in self
            .project
            .iter()
            .flat_map(|p| p.flights.iter().enumerate())
        {
            if self.selected != Some(i) {
                let other = self.tracks.edited(&f.folder, &f.edits, f.epsg());
                others.extend(other.filter(|t| Some(t.epsg) == zone));
            }
        }
        viewer.set_flight(flight.map(|f| f.folder.as_path()), track.clone(), others);
        let adjust = self.project.as_ref().zip(self.selected);
        viewer.set_adjust(adjust.is_some_and(|(p, i)| p.adjusts(i)));
        let trajectory = self
            .project
            .as_ref()
            .zip(self.selected)
            .map(|(p, i)| text::trajectory_name(self.settings.lang, &p.effective(i)))
            .unwrap_or_default();
        let rows = flight.map_or_else(Vec::new, |f| {
            text::info_rows(
                self.settings.lang,
                &f.name,
                &trajectory,
                track.as_deref(),
                &f.report,
                viewer.flight_points(),
                self.results.get(&f.folder).copied(),
            )
        });
        viewer.set_info(rows);
    }

    /// What a run takes of the selected flight's lines, in words, with the flight's name.
    fn lines_note(&mut self) -> Option<String> {
        let i = self.selected?;
        let project = self.project.as_ref()?;
        let (adjust, flight) = (project.adjusts(i), project.flights.get(i)?);
        let (name, done) = (flight.name.clone(), flight.state == State::Done);
        let track = self.edited_track(i)?;
        let all = track
            .segments
            .iter()
            .filter(|s| s.kind == SegmentKind::Survey && s.number > 0)
            .count();
        let names: Vec<String> = edits::processed(&track, adjust)
            .into_iter()
            .map(|(_, s)| text::track_name(s.kind, s.number))
            .collect();
        let lang = self.settings.lang;
        (all > 0).then(|| text::processed_lines(lang, &name, &names, all, adjust, done))
    }

    /// Shows `dir` in the file manager of the system.
    pub(crate) fn open_folder(&mut self, dir: &Path) {
        let done = if dir.is_dir() {
            open::path(dir)
        } else {
            Err(std::io::ErrorKind::NotFound.into())
        };
        if let Err(e) = done {
            self.notice = Some((Text::FolderError, format!("{}: {e}", dir.display())));
        }
    }

    pub(crate) fn open_report(&mut self, report: &Path) {
        let done = if report.is_file() {
            open::path(report)
        } else {
            Err(std::io::ErrorKind::NotFound.into())
        };
        if let Err(e) = done {
            self.notice = Some((Text::OpenError, format!("{}: {e}", report.display())));
        }
    }

    pub(crate) fn project_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let mut process = None;
        let mut tip = Text::ProcessTip.get(lang).to_owned();
        if let Some(note) = self.lines_note() {
            tip = format!("{tip}\n{note}");
        }
        let bottom = egui::Frame::new().inner_margin(egui::Margin {
            top: style::PANEL_MARGIN.top,
            ..Default::default()
        });
        egui::Panel::bottom("process").frame(bottom).show(ui, |ui| {
            let loading = self.tracks.loading();
            if loading {
                ui.label(Text::WaitTracks.get(lang));
            } else if self.pending.is_some() {
                ui.label(Text::CheckingFiles.get(lang));
            }
            let ready = self.project.as_ref().is_some_and(|p| !p.flights.is_empty())
                && self.pending.is_none()
                && !loading;
            ui.add_enabled_ui(ready, |ui| {
                let button = style::process_button(ui, Text::Process.get(lang));
                process = button.clicked().then_some(button.id);
                button.on_hover_text(tip);
            });
        });
        ui.label(RichText::new(Text::Projects.get(lang)).size(style::FONT_CARD_TITLE));
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                // egui keeps what it knows of a widget per id: not to be shared between projects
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
        let Some(project) = &self.project else {
            return;
        };
        ui.spacing_mut().item_spacing.y = style::TREE_GAP;
        let mut ask = None;
        let mut action = None;
        let active = self.viewer.as_ref().and_then(Viewer::active);
        ui.push_id("project", |ui| {
            let from = ui.scope_id().with("more");
            let dir = project.dir.display().to_string();
            let menu = text::menu_of(lang, &project.name);
            let mut entries = |ui: &mut egui::Ui| {
                if ui.button(Text::OpenProjectFolder.get(lang)).clicked() {
                    ask = Some(Ask::Open(project.dir.clone()));
                    ui.close();
                }
                for (title, sheet) in [
                    (Text::OutputSection, Sheet::Output),
                    (Text::PasteSection, Sheet::Paste),
                ] {
                    if ui.button(format!("{}...", title.get(lang))).clicked() {
                        ask = Some(Ask::Card(sheet, from));
                        ui.close();
                    }
                }
            };
            let name = RichText::new(&project.name).strong();
            let mut row = Row::new(0, &project.name, name);
            row.icon = Some((Icon::Folder, style::ACCENT_TEXT));
            row.tip = &dir;
            let row = tree::show(ui, row, Some((&menu, &mut entries)));
            if tree::escaped(ui, &row, active.is_some()) {
                action = Some(Action::ShowAll);
            }
        });
        if project.flights.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(style::HOME_GAP);
                let size = egui::Vec2::splat(style::EMPTY_ICON);
                let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                style::paint_icon(ui, Icon::Folder, area, style::MUTED);
                ui.label(Text::NoFlights.get(lang));
                let hint = RichText::new(Text::NoFlightsHint.get(lang));
                ui.label(hint.small().color(style::MUTED));
            });
        }
        let outdated: Vec<bool> = (0..project.flights.len())
            .map(|i| project.outdated(i))
            .collect();
        // the selected flight's track, and whether each result was made from other lines
        let loading = self.tracks.loading();
        let tracks: Vec<_> = project
            .flights
            .iter()
            .map(|f| self.tracks.edited(&f.folder, &f.edits, f.epsg()))
            .collect();
        let other_lines: Vec<bool> = project
            .flights
            .iter()
            .zip(&tracks)
            .enumerate()
            .map(|(i, (f, track))| {
                let adjust = project.adjusts(i);
                let stale = |t: &Arc<Track>| edits::stale(t, f.used_lines.as_deref(), adjust);
                f.state == State::Done && track.as_ref().is_some_and(stale)
            })
            .collect();
        // judged only when all are read: before that the right flights can look like the odd ones
        let apart = if loading {
            vec![Apart::default(); tracks.len()]
        } else {
            track::apart(&tracks)
        };
        let mut picked = None;
        for (i, f) in project.flights.iter().enumerate() {
            ui.push_id(("flight", i), |ui| {
                let selected = self.selected == Some(i);
                let result_file = project.result_file(i);
                let result_dir = result_file.as_deref().and_then(Path::parent);
                let from = ui.scope_id().with("more");
                let (icon, state, color) = status_icon(f.state);
                let state = text::status(lang, state);
                let folder = f.folder.display().to_string();
                let menu = text::menu_of(lang, &f.name);
                let trajectory = project.effective(i);
                let low = station::low_coverage(&trajectory, &f.folder, &self.looks);
                // one load check at a time: another choice would be overwritten by its end
                let idle = self.loading_sbet.is_none();
                let mut entries = |ui: &mut egui::Ui| {
                    let load = egui::Button::new(Text::LoadSbet.get(lang));
                    if ui.add_enabled(idle, load).clicked() {
                        ask = Some(Ask::LoadSbet(i));
                        ui.close();
                    }
                    let source = options::get(&trajectory, Field::Source);
                    let sbg = egui::Button::new(Text::UseSbg.get(lang));
                    if !source.is_empty() && ui.add_enabled(idle, sbg).clicked() {
                        ask = Some(Ask::UseSbg(i));
                        ui.close();
                    }
                    // of the SBET file in use, else of the result
                    let report = if source == "file" {
                        let sbet = Path::new(options::get(&trajectory, Field::SbetFile));
                        let there = self.looks.sbet_reports.contains(sbet);
                        there.then(|| station::report_of(sbet))
                    } else {
                        let outputs = result_file.as_ref().and_then(|r| self.looks.outputs.get(r));
                        outputs.and_then(|o| o.report.clone())
                    };
                    if let Some(report) = report
                        && ui.button(Text::OpenTrajectoryReport.get(lang)).clicked()
                    {
                        ask = Some(Ask::Report(report));
                        ui.close();
                    }
                    if let Some(dir) = result_dir
                        && ui.button(Text::OpenResultFolder.get(lang)).clicked()
                    {
                        ask = Some(Ask::Open(dir.to_path_buf()));
                        ui.close();
                    }
                    if ui.button(Text::RemoveFromList.get(lang)).clicked() {
                        ask = Some(Ask::Card(Sheet::Remove(i), from));
                        ui.close();
                    }
                };
                let name = RichText::new(&f.name);
                let name = if selected { name.strong() } else { name };
                let mut row = Row::new(1, &f.name, name);
                row.icon = Some((Icon::Trajectory, style::ACCENT_TEXT));
                row.tip = &folder;
                row.selected = selected;
                row.status = Some((icon, color, &state));
                let row = tree::show(ui, row, Some((&menu, &mut entries)));
                if tree::escaped(ui, &row, active.is_some()) {
                    action = Some(Action::ShowAll);
                }
                if row.clicked() {
                    picked = Some(i);
                }
                let report = !f.report.is_empty() || !f.error.is_empty();
                let strips = project.has_strip_result(i);
                let rerun = outdated[i] || other_lines[i];
                if selected && (rerun || report || strips || result_dir.is_some()) {
                    below(ui, 2, |ui| {
                        ui.horizontal(|ui| {
                            let button = |ui: &mut egui::Ui, on, icon, name: &str| {
                                ui.add_enabled_ui(on, |ui| {
                                    style::view_button(ui, icon, name, false)
                                })
                                .inner
                            };
                            if rerun {
                                let name = text::process_again(lang, &f.name);
                                let again = button(ui, !loading, Icon::Refresh, &name);
                                if again.clicked() {
                                    ask = Some(Ask::Again(i, again.id));
                                }
                            }
                            if report {
                                let name = text::result_of(lang, &f.name);
                                let open = button(ui, true, Icon::Report, &name);
                                if open.clicked() {
                                    ask = Some(Ask::Card(Sheet::Result(i), open.id));
                                }
                            }
                            if strips {
                                let name = text::strip_result_of(lang, &f.name);
                                let open = button(ui, true, Icon::Chart, &name);
                                if open.clicked() {
                                    ask = Some(Ask::Strips(i, open.id));
                                }
                            }
                            if let Some(dir) = result_dir {
                                let name = Text::OpenResultFolder.get(lang);
                                if button(ui, true, Icon::Folder, name).clicked() {
                                    ask = Some(Ask::Open(dir.to_path_buf()));
                                }
                            }
                        });
                    });
                }
                let failed =
                    selected && matches!(self.tracks.get(&f.folder), Some(Load::Failed(_)));
                let away = apart[i] != Apart::default();
                let same = project.same_named(i);
                let like_report = project.flights.len() > 1 && project.named_like_report(i);
                if !f.issues.is_empty()
                    || !same.is_empty()
                    || like_report
                    || rerun
                    || !f.error.is_empty()
                    || failed
                    || low.is_some()
                    || away
                {
                    below(ui, 2, |ui| {
                        for issue in &f.issues {
                            let problem = match *issue {
                                Issue::Unreadable => text::folder_unreadable(lang),
                                Issue::Missing(kind) => text::file_missing(lang, kind),
                                Issue::Multiple(kind) => text::file_multiple(lang, kind),
                            };
                            warning(ui, &problem);
                        }
                        if !same.is_empty() {
                            warning(ui, &text::same_folder_name(lang, &same));
                        }
                        if like_report {
                            warning(ui, &text::like_project(lang, &project.report_name()));
                        }
                        if let Some(metres) = apart[i].far_m {
                            warning(ui, &text::flight_apart(lang, metres));
                        }
                        if apart[i].other_zone {
                            warning(ui, Text::OtherZone.get(lang));
                        }
                        if outdated[i] {
                            warning(ui, Text::Outdated.get(lang));
                        }
                        if other_lines[i] {
                            warning(ui, Text::LinesChanged.get(lang));
                        }
                        if let Some(share) = low {
                            warning(ui, &text::coverage(lang, share, true));
                        }
                        for line in f.error.iter().take(style::ERROR_ROWS) {
                            let line = RichText::new(line).small().color(style::ERROR);
                            ui.add(egui::Label::new(line).truncate());
                        }
                        if selected && let Some(Load::Failed(e)) = self.tracks.get(&f.folder) {
                            let error = text::track_error(lang, e);
                            ui.label(RichText::new(error).small().color(style::ERROR));
                            if f.edits.is_empty() {
                                ui.label(RichText::new(Text::LinesFromPipeline.get(lang)).small());
                            } else {
                                let name = Text::RemoveLineEdits.get(lang);
                                if style::view_button(ui, Icon::Undo, name, false).clicked() {
                                    action = Some(Action::Forget);
                                }
                            }
                        }
                    });
                }
                if selected {
                    match (&tracks[i], self.tracks.get(&f.folder)) {
                        (Some(t), _) => {
                            let asked = lines(ui, lang, t, project.adjusts(i), active);
                            action = action.or(asked);
                        }
                        (None, Some(Load::Failed(_))) => {}
                        _ => below(ui, 2, |ui| {
                            let percent = self.tracks.percent(&f.folder);
                            let loading = text::loading_track(lang, percent);
                            ui.label(RichText::new(loading).small());
                        }),
                    }
                }
            });
        }
        if self.batch.is_none() && !self.leftovers.is_empty() {
            ui.add_space(style::PANEL_GAP);
            warning(ui, Text::Leftovers.get(lang));
            for name in &self.leftovers {
                ui.label(RichText::new(name).small().monospace());
            }
        }
        if let Some(i) = picked {
            self.selected = Some(i);
            // a click also retries a load that failed
            if let Some(f) = self.project.as_ref().and_then(|p| p.flights.get(i)) {
                self.tracks.retry(&f.folder);
            }
            let flight = self.project.as_ref().and_then(|p| p.flights.get(i));
            if let Some((viewer, f)) = self.viewer.as_mut().zip(flight) {
                viewer.retry(&f.folder);
            }
            ui.ctx().request_repaint();
        }
        if let Some(action) = action {
            self.apply_action(action);
            ui.ctx().request_repaint();
        }
        match ask {
            Some(Ask::Card(sheet, from)) => self.open_card(sheet, from),
            Some(Ask::Open(dir)) => self.open_folder(&dir),
            Some(Ask::Report(report)) => self.open_report(&report),
            Some(Ask::LoadSbet(i)) => self.pick = Some(Pick::LoadSbet(i)),
            Some(Ask::UseSbg(i)) => {
                if let Some(project) = &mut self.project {
                    project.use_sbg(i);
                    self.stale = true;
                    self.save_project();
                }
            }
            Some(Ask::Strips(i, from)) => {
                self.open_dialog(Kind::StripResult, from);
                if let Some(dialog) = &mut self.dialog {
                    dialog.flight = Some(i);
                }
            }
            Some(Ask::Again(i, from)) => {
                self.pending = Some(Some(i));
                self.return_focus = Some(from);
                self.stale = true;
            }
            None => return,
        }
        ui.ctx().request_repaint();
    }

    /// Carries out what the tree of the selected flight asked for.
    fn apply_action(&mut self, action: Action) {
        match (action, &mut self.viewer) {
            (Action::Show(segment), Some(viewer)) => return viewer.toggle(segment),
            (Action::ShowAll, Some(viewer)) => return viewer.show_all(),
            _ => {}
        }
        let Some(i) = self.selected else {
            return;
        };
        if let Action::Forget = action {
            if let Some(f) = self.project.as_mut().and_then(|p| p.flights.get_mut(i)) {
                f.edits.clear();
            }
            self.save_project();
            return;
        }
        let Some(track) = self.edited_track(i) else {
            return;
        };
        let Some(flight) = self.project.as_mut().and_then(|p| p.flights.get_mut(i)) else {
            return;
        };
        let edits = &mut flight.edits;
        match action {
            Action::Show(_) | Action::ShowAll | Action::Forget => return,
            Action::Survey(segment, survey) => edits::set_survey(edits, &track, segment, survey),
            Action::Revert(segment) => edits::revert(edits, &track, segment),
        }
        self.save_project();
    }

    pub(crate) fn remove_flight(&mut self, i: usize) {
        let Some(project) = &mut self.project else {
            return;
        };
        project.flights.remove(i);
        self.selected = match self.selected {
            Some(s) if s == i => None,
            Some(s) if s > i => Some(s - 1),
            s => s,
        };
        // the waiting index would point at another flight
        self.pending = None;
        self.stale = true;
        self.save_project();
    }

    /// Gives the viewer the results to draw; it loads what is new.
    pub(crate) fn show_result(&mut self, ctx: &egui::Context) {
        let (zone, drawn) = self.view_flights();
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let wanted = self.project.as_ref().map_or_else(Vec::new, |p| {
            let wanted = drawn.iter().filter_map(|&i| {
                Some(Wanted {
                    flight: p.flights.get(i)?.folder.clone(),
                    path: p.result_file(i)?,
                    view: p.view_file(i),
                })
            });
            wanted.collect()
        });
        viewer.set_clouds(ctx, zone, wanted);
    }
}
