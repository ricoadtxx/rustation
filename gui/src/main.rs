//! The egui view over the library. See `SPEC.md`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod view;

use eframe::egui;
use rustation_gui::edits;
use rustation_gui::file_type;
use rustation_gui::job::{self, Batch, Wake};
use rustation_gui::options::{self, Field, Problem};
use rustation_gui::probe::{self, Card, Files, Found};
use rustation_gui::project::{
    self, AddError, Project, State, dropped_folders, is_project_file_name, safe_name, start_path,
};
use rustation_gui::settings::Settings;
use rustation_gui::station::{self, Looks};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use rustation_gui::track::{Track, Tracks};
use rustation_gui::viewer::Viewer;
use rustation_gui::yaml::FileError;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
use view::cards::Card as ProjectCard;
use view::dialog::{Before, Dialog};
use view::export::ExportForm;
use view::home::NewProject;
use view::past::Past;
use view::pick::Pick;
use view::processing::Fate;

/// What a run was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pending {
    /// Every waiting flight ("Process").
    Waiting,
    /// One flight again.
    Again(usize),
    /// The flights of the project that need colouring.
    Colour,
}

fn main() -> eframe::Result {
    let start = start_path(std::env::args_os());
    file_type::register();
    let options = eframe::NativeOptions {
        depth_buffer: 32,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(style::WINDOW_SIZE)
            .with_min_inner_size(style::WINDOW_MIN_SIZE)
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        Text::AppName.get(Lang::default()),
        options,
        Box::new(|cc| {
            style::apply(&cc.egui_ctx);
            let rs = cc
                .wgpu_render_state
                .as_ref()
                .ok_or("wgpu backend required")?;
            let mut app = App::new(&cc.egui_ctx);
            app.viewer = Some(Viewer::new(rs));
            if let Some(path) = start {
                app.open_at_start(&path);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Text fields; kept as typed until a button uses them.
#[derive(Default)]
struct Fields {
    name: String,
    location: String,
    output: String,
    import: String,
}

/// What waits for the project to be saved.
#[derive(Clone, Copy)]
enum Leave {
    Project,
    App,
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
    /// What the status bar says about the last change of a range, and since when.
    said: Option<(String, Instant)>,
    /// The flight folder, segment and line edits from before the running drag on the timeline.
    dragged: Option<(PathBuf, usize, Vec<edits::Edit>)>,
    /// The small card open over the project.
    card: Option<ProjectCard>,
    confirm_close: bool,
    /// Leaving was refused because the project could not be saved.
    leaving: Option<Leave>,
    /// The user chose to close without saving.
    discarded: bool,
    closing: bool,
    /// What was last found on disk, and the look that is under way.
    files: Files,
    leftovers: Vec<String>,
    looks: Looks,
    /// The export dialog's choices and the running export.
    export: ExportForm,
    looking: Option<Receiver<Found>>,
    /// Something changed that makes a new look due.
    stale: bool,
    /// A run that was asked for and waits for the look.
    pending: Option<Pending>,
    /// What the search field of the home screen holds.
    search: String,
    /// The "new project" card of the home screen, while it is open.
    new_form: Option<NewProject>,
    /// The check of an SBET file the user chose.
    loading_sbet: Option<Receiver<view::sbet::Loaded>>,
    /// How each flight of the last SBET run ended.
    sbet_done: Vec<job::SbetOutcome>,
    /// The past flights tab of the home screen.
    past: Past,
    /// The file or folder dialog to open next.
    pick: Option<Pick>,
    /// A report that is being copied.
    saving: Option<Receiver<Result<(), String>>>,
    /// What was read of each recent project; absent while it is being read.
    cards: BTreeMap<String, Card>,
    reading: Option<Receiver<(String, Card)>>,
    viewer: Option<Viewer>,
    /// Trajectory of each flight of the open project.
    tracks: Tracks,
    /// Number of result files, by flight folder.
    results: BTreeMap<PathBuf, usize>,
    /// The flight being looked at.
    selected: Option<usize>,
    dialog: Option<Dialog>,
    /// Set while the settings dialog holds changes that are not saved; nothing is written then.
    before: Option<Before>,
    /// Gets the focus when the dialog or progress card is gone.
    return_focus: Option<egui::Id>,
    give_focus: Option<egui::Id>,
}

/// A path as typed or pasted (Explorer's "Copy as path" adds quotes).
fn typed(s: &str) -> &str {
    s.trim().trim_matches('"')
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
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
        app.read_recent(ctx);
        app
    }

    fn open_at_start(&mut self, path: &Path) {
        // a settings error must not be hidden by the project that opens
        let settings_error = self.notice.take();
        self.show_project(Project::open(path));
        self.notice = self.notice.take().or(settings_error);
    }

    fn read_recent(&mut self, ctx: &egui::Context) {
        self.cards.clear();
        self.past.cards_changed();
        let ctx = ctx.clone();
        self.reading = Some(probe::recent(
            &self.settings.recent,
            Arc::new(move || ctx.request_repaint()),
        ));
    }

    /// Closes the project; it stays open when it cannot be saved.
    fn go_home(&mut self, ctx: &egui::Context) {
        if self.project.is_none() {
            return;
        }
        if self.save_project() {
            self.close_project(ctx);
        } else {
            self.leaving = Some(Leave::Project);
        }
    }

    /// Leaves although the project could not be saved.
    fn discard(&mut self, ctx: &egui::Context, leave: Leave) {
        match leave {
            Leave::Project => self.close_project(ctx),
            Leave::App => {
                self.discarded = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn close_project(&mut self, ctx: &egui::Context) {
        self.forget();
        self.project = None;
        self.new_form = None;
        self.read_recent(ctx);
    }

    fn save_settings(&mut self) {
        if self.before.is_none()
            && let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            self.notice = Some((Text::SettingsError, e.to_string()));
        }
    }

    /// `false`, with a notice, if there is a project and it could not be saved.
    fn save_project(&mut self) -> bool {
        self.leaving = None;
        if self.before.is_none()
            && let Some(Err(e)) = self.project.as_mut().map(Project::save)
        {
            let detail = text::file_error(self.settings.lang, &e);
            self.notice = Some((Text::ProjectError, detail));
            return false;
        }
        self.say_moved();
        true
    }

    /// Says where a save went when it could not use the project's file, and remembers that.
    fn say_moved(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        let Some(file) = project.moved.take() else {
            return;
        };
        let entry = project.recent_entry().to_string_lossy().into_owned();
        let hint = Text::ProjectMovedHint.get(self.settings.lang);
        self.notice = None;
        self.settings.remember(&entry);
        self.save_settings();
        // a settings error stays
        if self.notice.is_none() {
            self.notice = Some((Text::ProjectMoved, format!("{hint}\n{}", file.display())));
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
        self.looks = Looks::default();
        self.export = ExportForm::default();
        self.looking = None;
        self.pending = None;
        self.card = None;
        self.loading_sbet = None;
        self.sbet_done.clear();
        self.said = None;
        self.dragged = None;
        self.selected = None;
        self.tracks.clear();
        self.results.clear();
        if let Some(viewer) = &mut self.viewer {
            viewer.set_flight(None, None, Vec::new());
            viewer.clear();
        }
    }

    fn show_project(&mut self, project: Result<Project, FileError>) {
        match project {
            Ok(p) => {
                // before saving the settings, which may set a notice of its own
                self.notice = None;
                self.settings.remember(&p.recent_entry().to_string_lossy());
                self.save_settings();
                self.fields = Fields {
                    output: p.output.to_string_lossy().into_owned(),
                    ..Default::default()
                };
                self.project = Some(p);
                self.new_form = None;
                self.past.leave();
                self.forget();
                self.stale = true;
            }
            Err(e) => {
                let detail = text::file_error(self.settings.lang, &e);
                self.notice = Some((Text::ProjectError, detail));
            }
        }
    }

    /// Shows a project just made, with the calibration files chosen for new ones.
    fn start_project(&mut self, mut project: Project) {
        project.options.extend(self.settings.calibration.clone());
        self.show_project(Ok(project));
        self.save_project();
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
        let mut paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // the settings can only take back what was there when they opened
        if paths.is_empty() || self.busy() || self.before.is_some() {
            return;
        }
        // a project file opens its project; it is never imported as a flight folder
        let is_project = |p: &PathBuf| is_project_file_name(p) && p.is_file();
        let project_file = paths.iter().find(|p| is_project(p)).cloned();
        paths.retain(|p| !is_project(p));
        paths = dropped_folders(paths);
        if self.project.is_some() {
            if !paths.is_empty() {
                self.import(paths);
            }
            if project_file.is_some() {
                let hint = Text::CloseProjectFirstHint.get(self.settings.lang);
                self.notice = Some((Text::CloseProjectFirst, hint.to_owned()));
            }
        } else if let Some(file) = project_file {
            self.show_project(Project::open(&file));
        } else if let Some(dir) = paths.first() {
            if dir.is_dir() && !matches!(project::find(dir), Ok(None)) {
                self.show_project(Project::open(dir));
            } else {
                // the new project form, filled so that it gives this folder; a drive or a name
                // the form would change leaves the fields as they are
                let name = dir.file_name().and_then(|n| n.to_str());
                let parent = dir.parent().and_then(Path::to_str);
                if let (Some(name), Some(parent)) = (name, parent)
                    && safe_name(name) == name
                {
                    self.fields.name = name.to_owned();
                    self.fields.location = parent.to_owned();
                }
                self.open_new_project(None);
            }
        }
    }

    /// The track of flight `i` as shown: with its edits, in the zone of its result.
    fn edited_track(&mut self, i: usize) -> Option<Arc<Track>> {
        let f = self.project.as_ref()?.flights.get(i)?;
        self.tracks.edited(&f.folder, &f.edits, f.epsg())
    }

    /// Takes over a change of a range made on the timeline; saved when it is complete.
    fn apply_edit(&mut self, ctx: &egui::Context) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let (request, live) = (viewer.take_edit(), viewer.dragging());
        // the copy lasts as long as its drag
        let dragged = self.dragged.take();
        let Some(request) = request else {
            self.dragged = dragged.filter(|_| live);
            return;
        };
        let (Some(project), Some(i)) = (&mut self.project, self.selected) else {
            return;
        };
        let Some(flight) = project.flights.get_mut(i) else {
            return;
        };
        let epsg = flight.epsg();
        let Some(track) = self.tracks.edited(&flight.folder, &flight.edits, epsg) else {
            return;
        };
        let before = dragged
            .filter(|(folder, segment, _)| *folder == flight.folder && *segment == request.segment)
            .map_or_else(|| flight.edits.clone(), |d| d.2);
        edits::step_range(
            &mut flight.edits,
            &before,
            &track,
            request.segment,
            request.range,
        );
        if !request.done {
            self.dragged = Some((flight.folder.clone(), request.segment, before));
        } else {
            let adjust = project.adjusts(i);
            let flight = &project.flights[i];
            let shown = self.tracks.edited(&flight.folder, &flight.edits, epsg);
            let line = shown.as_ref().and_then(|t| {
                let s = t.segments.get(request.segment)?;
                let auto = t.auto.get(request.segment)?;
                let change = if request.range.is_some() && s.ranged {
                    text::RangeChange::Saved(rustation_gui::track::seconds(s.t0, s.t1))
                } else if (s.t0, s.t1) == (auto.t0, auto.t1) {
                    text::RangeChange::Back
                } else {
                    text::RangeChange::BackPartly
                };
                let name = text::track_name(s.kind, s.number);
                let done = flight.state == State::Done;
                let lang = self.settings.lang;
                Some(text::range_said(lang, &name, change, adjust, done))
            });
            self.said = line.map(|l| (l, Instant::now()));
            self.save_project();
        }
        ctx.request_repaint();
    }

    /// A child of the pipeline is running or queued: the progress card locks the window.
    fn busy(&self) -> bool {
        self.batch.is_some() || self.export.running()
    }

    /// Starts the run that was asked for.
    fn process(&mut self, ctx: &egui::Context, asked_for: Pending) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        for f in &mut project.flights {
            f.issues = project::check_flight(&f.folder);
        }
        let again = match asked_for {
            Pending::Waiting => None,
            Pending::Again(i) => Some(i),
            Pending::Colour => return self.process_colour(ctx),
        };
        let wanted = again.map_or_else(|| Batch::waiting(project), |i| vec![i]);
        // flights adjusted together run together, so all of them are checked
        let asked = wanted;
        let wanted = Batch::with_joint(project, &asked);
        // the chosen lines of each flight go with its run; a flight they stop is left out
        let mut blocked = Vec::new();
        let mut reasons = Vec::new();
        for &i in &wanted {
            match run_lines(&mut self.tracks, project, i) {
                Ok(rows) => project.flights[i].lines = rows,
                Err(why) => {
                    blocked.push(i);
                    let name = &project.flights[i].name;
                    reasons.push(format!("{name}: {}", text::blocked(lang, why)));
                }
            }
        }
        // the others would run only because of a flight that does not
        if asked.iter().all(|i| blocked.contains(i)) {
            blocked.clone_from(&wanted);
        }
        let mut incomplete = Vec::new();
        for i in wanted.into_iter().filter(|i| !blocked.contains(i)) {
            let Some(problems) = settings_problems(project, i, &self.files, &self.looks) else {
                // changed since the look: look again first
                self.pending = Some(asked_for);
                self.stale = true;
                return;
            };
            let name = &project.flights[i].name;
            incomplete.extend(
                problems
                    .into_iter()
                    .map(|(f, p)| format!("{name}: {}", text::field_problem(lang, f, p))),
            );
        }
        if !incomplete.is_empty() {
            incomplete.extend(reasons);
            self.notice = Some((Text::SettingsIncomplete, incomplete.join("\n")));
            return;
        }
        let Some((spawn, wake)) = self.pipeline(ctx) else {
            return;
        };
        let Some(project) = &mut self.project else {
            return;
        };
        let batch = match again {
            Some(i) => Batch::again(project, i, spawn, wake),
            None => Batch::new(project, spawn, wake),
        };
        self.start(batch.without(&blocked), reasons);
    }

    /// Runs what [`App::colour_plan`] says, and names what it leaves out.
    fn process_colour(&mut self, ctx: &egui::Context) {
        let plan = self.colour_plan();
        if plan.contains(&Fate::Checking) {
            self.pending = Some(Pending::Colour);
            self.stale = true;
            return;
        }
        let Some(project) = &mut self.project else {
            return;
        };
        let mut run = Vec::new();
        let mut reasons = Vec::new();
        for (i, fate) in plan.into_iter().enumerate() {
            let flight = &mut project.flights[i];
            match fate {
                Fate::Run(rows) => {
                    flight.lines = rows;
                    run.push(i);
                }
                Fate::LeftOut(why) => reasons.push(format!("{}: {why}", flight.name)),
                Fate::UpToDate | Fate::NoColour | Fate::Checking => {}
            }
        }
        let Some((spawn, wake)) = self.pipeline(ctx) else {
            return;
        };
        self.show_colour(&run);
        self.start(Batch::of(run, spawn, wake), reasons);
    }

    /// Selects a flight of the colour run `run`, unless one is, and shows RGB.
    fn show_colour(&mut self, run: &[usize]) {
        let Some(&first) = run.first() else {
            return;
        };
        if self.selected.is_none_or(|i| !run.contains(&i)) {
            self.selected = Some(first);
        }
        if let Some(viewer) = &mut self.viewer {
            viewer.show_rgb();
        }
    }

    /// Takes `batch` as the running one; `reasons` name the flights that are not in it.
    fn start(&mut self, batch: Batch, reasons: Vec<String>) {
        let skipped = (!reasons.is_empty()).then(|| (Text::NotProcessed, reasons.join("\n")));
        if batch.is_finished() {
            self.notice = skipped.or_else(|| Some((Text::NothingToDo, String::new())));
        } else {
            self.notice = skipped;
            self.card = None;
            self.batch = Some(batch);
        }
    }
}

/// The `--lines` rows of flight `i`, or why its chosen lines stop it.
fn run_lines(
    tracks: &mut Tracks,
    project: &Project,
    i: usize,
) -> Result<Option<Vec<String>>, edits::Blocked> {
    let flight = &project.flights[i];
    let track = tracks.edited(&flight.folder, &flight.edits, flight.epsg());
    edits::run_lines(track.as_deref(), &flight.edits, project.adjusts(i))
}

/// Everything in the settings of flight `i` that stops its run; `None` while something they need
/// has not been looked at.
fn settings_problems(
    project: &Project,
    i: usize,
    files: &Files,
    looks: &Looks,
) -> Option<Vec<(Field, Problem)>> {
    let values = project.effective(i);
    let folder = &project.flights[i].folder;
    let found = probe::flight_problems(&values, folder, files)?;
    let station = station::station(&values, folder, looks)?;
    let shared =
        probe::shared_photos(project, i).then_some((Field::PhotoFolder, Problem::SharedPhotos));
    let all = options::check(&values).into_iter().chain(found);
    Some(all.chain(station.problems).chain(shared).collect())
}

impl eframe::App for App {
    // Closing with the cursor still in a field must not lose what was typed there.
    fn on_exit(&mut self) {
        self.restore_settings();
        if self.project.is_some() && !self.discarded {
            self.save_project();
        }
        self.save_settings();
    }

    // Also runs while the window is minimized, so the queue keeps moving.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(pick) = self.pick.take() {
            self.run_pick(ctx, frame, pick);
            ctx.request_repaint();
        }
        if let Some(saving) = &self.saving {
            match saving.try_recv() {
                Ok(done) => {
                    self.saving = None;
                    if let Err(e) = done {
                        self.notice = Some((Text::ReportError, e));
                    }
                    ctx.request_repaint();
                }
                // the thread is short: look again soon
                Err(_) => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        }
        if let (Some(batch), Some(project)) = (&mut self.batch, &mut self.project) {
            let running = batch.flight();
            if let Err(e) = batch.tick(project) {
                let detail = text::file_error(self.settings.lang, &e);
                self.notice = Some((Text::ProjectError, detail));
            }
            // a run of a flight ended: read its result again
            if batch.flight() != running
                && let Some(flight) = running.and_then(|i| project.flights.get(i))
                // still running: it has collected for a joint run and has no new result
                && flight.state != State::Running
                && let Some(viewer) = &mut self.viewer
            {
                viewer.reread(&flight.folder);
            }
            if batch.is_finished() {
                let outcomes = batch.take_outcomes();
                self.batch = None;
                self.stale = true;
                self.confirm_close = false;
                if self.closing {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else if !outcomes.is_empty() {
                    self.sbet_done = outcomes;
                    let from = self.return_focus.unwrap_or(egui::Id::NULL);
                    self.open_card(view::cards::Sheet::SbetDone, from);
                }
            } else {
                // For the elapsed time.
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        self.say_moved();
        self.tick_export(ctx);
        self.tick_load_sbet();
        while let Some((dir, card)) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.cards.insert(dir, card);
            self.past.cards_changed();
        }
        let found = self.looking.as_ref().map(Receiver::try_recv);
        // a look that died must not stop the later ones
        if matches!(found, Some(Err(TryRecvError::Disconnected))) {
            self.looking = None;
        }
        if let Some(Ok(found)) = found {
            self.looking = None;
            self.files = found.files;
            self.leftovers = found.leftovers;
            self.results = found.results;
            self.looks = found.looks;
            // a batch has judged the folders itself, and its groups must stay as they are
            if self.batch.is_none()
                && let Some(project) = &mut self.project
            {
                for f in &mut project.flights {
                    if let Some(issues) = found.issues.get(&f.folder) {
                        f.issues.clone_from(issues);
                    }
                }
            }
            ctx.request_repaint();
        }
        // one look at a time: `stale` waits for the running one to end
        if self.stale
            && self.looking.is_none()
            && let Some(project) = &self.project
        {
            self.stale = false;
            // "Process" reads again what could not be read, even if it looks unchanged
            if self.pending.is_some() {
                self.looks.forget_failures();
            }
            let ctx = ctx.clone();
            self.looking = Some(probe::spawn(
                project,
                typed(&self.settings.rtklib),
                &self.looks,
                Arc::new(move || ctx.request_repaint()),
            ));
        }
        if let Some(project) = &self.project {
            let repaint = ctx.clone();
            let wake: Wake = Arc::new(move || repaint.request_repaint());
            let folders = project.flights.iter().map(|f| f.folder.as_path());
            self.tracks.sync(folders, &wake);
            if self.tracks.loading() {
                // the percentage moves without any input
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // after the look, and with every track there to take the chosen lines from
        if self.looking.is_none()
            && self.loading_sbet.is_none()
            && !self.tracks.loading()
            && let Some(asked_for) = self.pending.take()
        {
            self.process(ctx, asked_for);
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && !self.busy() && self.project.is_some() && !self.discarded {
            // unsaved settings go first: while they are open nothing is written, nor its failure seen
            if self.before.is_some() {
                self.restore_settings();
                self.dialog = None;
            }
            if !self.save_project() {
                // its notice must be reachable
                self.card = None;
                self.leaving = Some(Leave::App);
                self.closing = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }
        if self.busy() && closing {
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
        // Locks the keyboard out too; the modal alone blocks the pointer.
        if self.busy() {
            ui.disable();
        }
        let frame = |fill, margin| egui::Frame::new().fill(fill).inner_margin(margin);
        egui::Panel::bottom("status")
            .resizable(false)
            .frame(frame(style::SIDEBAR, style::STATUS_MARGIN))
            .show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("rail")
            .exact_size(style::RAIL_WIDTH)
            .resizable(false)
            .frame(frame(style::SIDEBAR, style::RAIL_MARGIN))
            .show(ui, |ui| self.rail(ui));
        // a dialog shows the notice itself, the progress card too
        if self.notice.is_some() && self.dialog.is_none() && !self.busy() {
            egui::Panel::top("notice")
                .frame(frame(style::SURFACE, style::PANEL_MARGIN))
                .show(ui, |ui| self.notice(ui));
        }
        if self.project.is_some() {
            egui::Panel::left("project")
                .exact_size(style::PANEL_WIDTH)
                .resizable(false)
                .frame(frame(style::SURFACE, style::PANEL_MARGIN))
                .show(ui, |ui| self.project_panel(ui));
        }
        // the panel above may have closed or changed what is shown
        self.sync_selection();
        self.show_track();
        self.show_result(&ctx);
        if self.project.is_some() {
            if let Some(viewer) = &mut self.viewer
                && viewer.has_timeline()
            {
                let max = ui.available_height() * style::TIMELINE_MAX_SHARE;
                egui::Panel::bottom("timeline")
                    .resizable(true)
                    .default_size(style::TIMELINE_HEIGHT)
                    .min_size(style::TIMELINE_MIN_HEIGHT)
                    .max_size(max)
                    .frame(frame(style::SURFACE, style::PANEL_MARGIN))
                    .show(ui, |ui| viewer.timeline(ui, self.settings.lang));
            }
            self.apply_edit(&ctx);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    if let Some(viewer) = &mut self.viewer {
                        viewer.ui(ui, self.settings.lang);
                    }
                });
        } else {
            egui::CentralPanel::default()
                .frame(frame(style::SURFACE, style::HOME_MARGIN))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| self.home(ui));
                });
        }
        if self.project.is_none() {
            self.new_project_card(&ctx);
        }
        self.project_card(&ctx);
        self.dialog(&ctx);
        self.progress_card(&ctx);
        // Asked for after the screen is drawn, and a frame after the dialog, which still holds
        // the lower layers out of focus in the frame it closes.
        if self.dialog.is_none()
            && self.card.is_none()
            && self.new_form.is_none()
            && !self.busy()
            && self.pending.is_none()
        {
            if let Some(id) = self.return_focus.take() {
                self.give_focus = Some(id);
                ctx.request_repaint();
            } else if let Some(id) = self.give_focus.take() {
                ctx.memory_mut(|m| m.request_focus(id));
                ctx.request_repaint();
            }
        }
    }
}
