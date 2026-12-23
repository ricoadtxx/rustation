//! The dialogs: strip adjustment, colouring, export and settings, with a page list on the left.
//! The SBET wizard is in `sbet`.

use crate::view::pick::{Pick, path_field};
use crate::view::processing::Fate;
use crate::view::{Form, processing, sbet, strips};
use crate::{App, Pending};
use eframe::egui::{self, RichText};
use rustation_gui::calib_view;
use rustation_gui::options::{self, Field, Group, Values};
use rustation_gui::project::{Flight, Own};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Sbet,
    Strips,
    StripResult,
    Colour,
    Export,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Colour,
    General,
    Lidar,
    Camera,
    Export,
}

impl Page {
    fn title(self) -> Text {
        match self {
            Self::Export => Text::Export,
            Self::Colour => Text::PageColour,
            Self::General => Text::PageGeneral,
            Self::Lidar => Text::PageLidar,
            Self::Camera => Text::PageCamera,
        }
    }

    /// The group a flight can have its own settings of.
    fn own_group(self) -> Option<Group> {
        match self {
            Self::Colour => Some(Group::Color),
            Self::General | Self::Export | Self::Lidar | Self::Camera => None,
        }
    }
}

impl Kind {
    fn pages(self) -> &'static [Page] {
        match self {
            Self::Export => &[Page::Export],
            // drawn by `strips` and `sbet`, without these pages
            Self::Sbet | Self::Strips | Self::StripResult => &[],
            Self::Colour => &[Page::Colour],
            Self::Settings => &[Page::Lidar, Page::Camera, Page::General],
        }
    }

    fn title(self) -> Text {
        match self {
            Self::Sbet => Text::SbetTitle,
            Self::Strips => Text::Strips,
            Self::StripResult => Text::StripResult,
            Self::Colour => Text::Colour,
            Self::Export => Text::Export,
            Self::Settings => Text::Settings,
        }
    }

    /// The size in a window that leaves `room`.
    pub fn size(self, room: egui::Vec2) -> egui::Vec2 {
        let size = match self {
            Self::Sbet => style::WIZARD_SIZE,
            Self::Strips => style::STRIP_SIZE,
            Self::StripResult => style::RESULT_SIZE,
            Self::Colour | Self::Export => style::SETTINGS_SIZE,
            // the calibration tables use what a large window has
            Self::Settings => {
                (room * style::SETTINGS_SHARE).clamp(style::SETTINGS_SIZE, style::SETTINGS_MAX_SIZE)
            }
        };
        size.min(room)
    }
}

/// Draws the bars of a dialog of `size` and gives its page list, body and footer.
pub(crate) fn parts(ui: &mut egui::Ui, size: egui::Vec2, listed: bool) -> [egui::Ui; 3] {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let nav_width = if listed { style::DIALOG_NAV_WIDTH } else { 0.0 };
    let (nav, rest) = rect.split_left_right_at_x(rect.left() + nav_width);
    let (body, footer) = rest.split_top_bottom_at_y(rest.bottom() - style::DIALOG_FOOTER_HEIGHT);
    let radius = style::RADIUS_CARD;
    let left = egui::CornerRadius {
        nw: radius,
        sw: radius,
        ..Default::default()
    };
    ui.painter().rect_filled(nav, left, style::SIDEBAR);
    let below = egui::CornerRadius {
        sw: if listed { 0 } else { radius },
        se: radius,
        ..Default::default()
    };
    ui.painter().rect_filled(footer, below, style::SIDEBAR);
    let mut part = |id: &str, rect: egui::Rect| {
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child
    };
    [
        part("nav", nav - style::DIALOG_BAR_MARGIN),
        part("body", body - style::DIALOG_MARGIN),
        part("footer", footer - style::DIALOG_BAR_MARGIN),
    ]
}

/// What the settings dialog can change, as it was when it opened: put back unless saved.
pub struct Before {
    lang: Lang,
    rtklib: String,
    calibration: Values,
    /// The project's options and each flight's own calibration.
    project: Option<(Values, Vec<Option<Own>>)>,
}

pub struct Dialog {
    pub kind: Kind,
    page: usize,
    /// `None`: the whole project.
    scope: Option<usize>,
    /// The page list, or the close button, still has to take the focus.
    pub fresh: bool,
    /// The flight of the strip dialogs.
    pub flight: Option<usize>,
    pub strips: strips::State,
    pub wizard: Option<sbet::Wizard>,
    lidar: calib_view::Page,
    camera: calib_view::Page,
}

impl Dialog {
    /// The calibration view of `kind`.
    pub fn view(&mut self, kind: calib_view::Kind) -> &mut calib_view::Page {
        match kind {
            calib_view::Kind::Lidar => &mut self.lidar,
            calib_view::Kind::Camera => &mut self.camera,
        }
    }
}

impl App {
    /// `from` gets the focus back when the dialog closes.
    pub(crate) fn open_dialog(&mut self, kind: Kind, from: egui::Id) {
        self.dialog = Some(Dialog {
            kind,
            page: 0,
            scope: None,
            fresh: true,
            flight: self.selected,
            strips: Default::default(),
            wizard: (self.project.as_ref().zip(self.selected))
                .filter(|_| kind == Kind::Sbet)
                .and_then(|(p, i)| sbet::Wizard::new(p, i)),
            lidar: Default::default(),
            camera: Default::default(),
        });
        if kind == Kind::Settings {
            self.before = Some(Before {
                lang: self.settings.lang,
                rtklib: self.settings.rtklib.clone(),
                calibration: self.settings.calibration.clone(),
                project: self.project.as_ref().map(|p| {
                    let own = p.flights.iter().map(|f| f.calib.clone()).collect();
                    (p.options.clone(), own)
                }),
            });
        }
        self.return_focus = Some(from);
        // results may have come or gone outside the application, and folders may have been mended
        self.stale = true;
        // a run must not start with a half-typed value
        self.pending = None;
    }

    /// Takes back what the settings dialog changed and did not save.
    pub(crate) fn restore_settings(&mut self) {
        let Some(before) = self.before.take() else {
            return;
        };
        self.settings.lang = before.lang;
        self.settings.rtklib = before.rtklib;
        self.settings.calibration = before.calibration;
        if let (Some(project), Some((options, own))) = (&mut self.project, before.project) {
            project.options = options;
            for (flight, calib) in project.flights.iter_mut().zip(own) {
                flight.calib = calib;
            }
        }
        self.stale = true;
    }

    /// Also saves what a field with the cursor still in it holds.
    pub(crate) fn close_dialog(&mut self) {
        if self.dialog.take().is_none() {
            return;
        }
        self.restore_settings();
        self.stale = true;
        self.save_project();
        self.save_settings();
    }

    pub(crate) fn dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        if matches!(dialog.kind, Kind::Strips | Kind::StripResult) {
            self.strips(ctx, dialog);
            return;
        }
        if dialog.kind == Kind::Sbet {
            self.sbet_wizard(ctx, dialog);
            return;
        }
        let lang = self.settings.lang;
        let pages = dialog.kind.pages();
        dialog.page = dialog.page.min(pages.len() - 1);
        let room = ctx.content_rect().size() - egui::Vec2::splat(2.0 * style::DIALOG_GAP);
        let size = dialog.kind.size(room);
        let mut close = false;
        let mut run = None;
        let modal = egui::Modal::new(egui::Id::unique("dialog"))
            .backdrop_color(style::BACKDROP)
            .frame(style::dialog_frame(style::RADIUS_CARD, egui::Margin::ZERO))
            .show(ctx, |ui| {
                // a dialog of one page named like itself needs no list
                let listed = dialog.kind != Kind::Export;
                let [mut ui_nav, mut ui_body, mut ui_footer] = parts(ui, size, listed);
                if listed {
                    let title = RichText::new(dialog.kind.title().get(lang));
                    ui_nav.label(title.size(style::FONT_DIALOG));
                    ui_nav.add_space(style::PANEL_GAP);
                }
                for (i, page) in pages.iter().enumerate().filter(|_| listed) {
                    let on = i == dialog.page;
                    let mut name = RichText::new(page.title().get(lang));
                    if on {
                        name = name.color(style::ACCENT_TEXT);
                    }
                    let button = egui::Button::selectable(on, name)
                        .min_size(egui::vec2(ui_nav.available_width(), 0.0));
                    let response = ui_nav.add(button);
                    if on && std::mem::take(&mut dialog.fresh) {
                        response.request_focus();
                    }
                    if response.clicked() {
                        dialog.page = i;
                    }
                }

                // these two fill the dialog and scroll their own columns
                if matches!(pages[dialog.page], Page::Lidar | Page::Camera) {
                    self.page(&mut ui_body, pages[dialog.page], &mut dialog);
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt((dialog.kind.title().get(Lang::En), dialog.page))
                        .auto_shrink(false)
                        .show(&mut ui_body, |ui| {
                            self.notice(ui);
                            self.page(ui, pages[dialog.page], &mut dialog);
                        });
                }

                ui_footer.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let settings = dialog.kind == Kind::Settings;
                    // drawn from the right: Save, then Cancel
                    if settings && style::primary_button(ui, Text::Save.get(lang)).clicked() {
                        // kept: closing saves
                        self.before = None;
                        close = true;
                    }
                    let name = if settings { Text::Discard } else { Text::Close };
                    let response = ui.button(name.get(lang));
                    // without a page list the focus starts here
                    if std::mem::take(&mut dialog.fresh) {
                        response.request_focus();
                    }
                    close |= response.clicked();
                    if !listed {
                        self.export_button(ui);
                    }
                    if dialog.kind == Kind::Colour {
                        run = self.colour_button(ui, dialog.scope);
                    }
                });
            });
        // Escape first closes an open list, then the dialog.
        // Escape belongs to the progress card while something runs
        close |= !modal.any_popup_open
            && !self.busy()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        self.dialog = Some(dialog);
        if close || run.is_some() {
            self.close_dialog();
            ctx.request_repaint();
        }
        if let Some(scope) = run {
            self.run_colour(scope);
        }
    }

    /// Processes with the colour just chosen: flight `scope` again, or the project's flights
    /// that need it.
    pub(crate) fn run_colour(&mut self, scope: Option<usize>) {
        if let Some(i) = scope {
            self.show_colour(&[i]);
        }
        // runs when the look is back
        self.pending = Some(scope.map_or(Pending::Colour, Pending::Again));
    }

    /// Why "Run" on the colour page is not possible for `flight`.
    fn colour_blocked(&self, flight: Option<usize>) -> Option<Text> {
        let project = self.project.as_ref();
        let Some((p, i)) = project.zip(flight).filter(|(p, i)| *i < p.flights.len()) else {
            return Some(Text::NoFlights);
        };
        if let Some(why) = self.colour_busy() {
            Some(why)
        } else if options::get(&p.effective(i), Field::ColorSource).is_empty() {
            Some(Text::ChooseColour)
        } else {
            None
        }
    }

    fn colour_busy(&self) -> Option<Text> {
        if self.batch.is_some() {
            Some(Text::Processing)
        } else if self.tracks.loading() {
            Some(Text::WaitTracks)
        } else if self.pending.is_some() {
            Some(Text::CheckingFiles)
        } else {
            None
        }
    }

    /// Why "Run" is not possible for the whole project with this `plan`.
    pub(crate) fn plan_blocked(&self, plan: &[Fate]) -> Option<Text> {
        let any = |f: fn(&Fate) -> bool| plan.iter().any(f);
        if plan.is_empty() {
            Some(Text::NoFlights)
        } else if let Some(why) = self.colour_busy() {
            Some(why)
        } else if any(|f| *f == Fate::Checking) {
            Some(Text::CheckingFiles)
        } else if any(|f| matches!(f, Fate::Run(_))) {
            None
        } else if any(|f| matches!(f, Fate::LeftOut(_))) {
            Some(Text::NothingCanRun)
        } else if any(|f| *f == Fate::UpToDate) {
            Some(Text::AllCurrent)
        } else {
            Some(Text::ChooseColour)
        }
    }

    /// "Run" of the colour page. Returns what to process when clicked.
    fn colour_button(&mut self, ui: &mut egui::Ui, scope: Option<usize>) -> Option<Option<usize>> {
        let lang = self.settings.lang;
        let (blocked, run) = match scope {
            Some(i) => (self.colour_blocked(scope), vec![i]),
            None => {
                let plan = self.colour_plan();
                let run = plan.iter().enumerate();
                let run = run.filter_map(|(i, f)| matches!(f, Fate::Run(_)).then_some(i));
                (self.plan_blocked(&plan), run.collect())
            }
        };
        let tip = match (&self.project, run.as_slice()) {
            (Some(p), [i]) => {
                let name = p.flights.get(*i).map_or("", |f| f.name.as_str());
                text::runs_colour(lang, name)
            }
            _ => text::runs_colour_flights(lang, run.len()),
        };
        let mut clicked = false;
        ui.add_enabled_ui(blocked.is_none(), |ui| {
            clicked = style::primary_button(ui, Text::Run.get(lang))
                .on_hover_text(tip)
                .clicked();
        });
        if let Some(why) = blocked {
            ui.small(why.get(lang));
        }
        clicked.then_some(scope)
    }

    fn page(&mut self, ui: &mut egui::Ui, page: Page, dialog: &mut Dialog) {
        match page {
            Page::Lidar => self.calibration_page(ui, calib_view::Kind::Lidar, &mut dialog.lidar),
            Page::Camera => self.calibration_page(ui, calib_view::Kind::Camera, &mut dialog.camera),
            _ => self.settings_page(ui, page, &mut dialog.scope),
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui, page: Page, scope: &mut Option<usize>) {
        let lang = self.settings.lang;
        if page == Page::General {
            self.general(ui);
            return;
        }
        if page == Page::Export {
            self.export_page(ui);
            return;
        }
        let Some(project) = &mut self.project else {
            return;
        };
        let group = page.own_group();
        if group.is_some() {
            choose_scope(ui, lang, &project.flights, scope);
        }
        if page == Page::Colour && scope.is_none() {
            self.colour_list(ui);
        }
        let Some(project) = &mut self.project else {
            return;
        };
        // egui keeps the undo history per id: it must not carry over to another set of values
        let owner = scope.and_then(|i| project.flights.get(i));
        let id = (project.dir.clone(), owner.map(|f| f.name.clone()));
        let mut save = false;
        let mut pick = None;
        let values = match (group, scope.and_then(|i| project.flights.get_mut(i))) {
            (Some(group), Some(flight)) => {
                let name = &flight.name;
                // colour is the one group these pages set per flight
                let (own, label) = (&mut flight.color, text::own_colour(lang, name));
                let mut on = own.as_ref().is_some_and(|o| o.on);
                if ui.checkbox(&mut on, label).changed() {
                    // starts as a copy of the project's settings; unticking keeps what was typed
                    let own = own.get_or_insert_with(|| {
                        let same = project.options.iter().filter(|(f, _)| f.group() == group);
                        Own {
                            on,
                            values: same.map(|(f, v)| (*f, v.clone())).collect(),
                        }
                    });
                    own.on = on;
                    save = true;
                }
                own.as_mut().filter(|o| o.on).map(|o| &mut o.values)
            }
            _ => Some(&mut project.options),
        };
        if let Some(values) = values {
            let mut form = Form::new(lang, values, &self.files);
            ui.push_id(id, |ui| match page {
                Page::Colour => processing::colour(ui, &mut form),
                Page::General | Page::Export | Page::Lidar | Page::Camera => {}
            });
            save |= form.save;
            pick = form
                .pick
                .map(|f| Pick::Option(f, scope.filter(|_| group.is_some())));
        } else {
            ui.label(Text::UsesProject.get(lang));
        }
        if save {
            self.stale = true;
            self.save_project();
        }
        if pick.is_some() {
            self.pick = pick;
            ui.ctx().request_repaint();
        }
    }

    fn general(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.strong(Text::PageGeneral.get(lang));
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
        let label = Text::RtklibFolder.get(lang);
        let (response, browse) = path_field(ui, lang, label, &mut self.settings.rtklib);
        if response.lost_focus() {
            self.stale = true;
            self.save_settings();
        }
        ui.small(Text::NoteRtklib.get(lang));
        if browse {
            self.pick = Some(Pick::Rtklib);
            ui.ctx().request_repaint();
        }
        self.outliers(ui);
    }

    /// An option of the open project, saved like the others: only with "Save".
    fn outliers(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        ui.add_space(style::PANEL_GAP);
        let mut on = self
            .project
            .as_ref()
            .is_none_or(|p| options::removes_outliers(&p.options));
        let label = text::field_label(lang, Field::RemoveOutliers);
        let response = ui
            .add_enabled(self.project.is_some(), egui::Checkbox::new(&mut on, label))
            .on_disabled_hover_text(Text::OpenProjectFirst.get(lang));
        if response.changed()
            && let Some(project) = &mut self.project
        {
            options::set_remove_outliers(&mut project.options, on);
            self.stale = true;
            self.save_project();
        }
        ui.small(Text::RemoveOutliersHint.get(lang));
    }
}

/// Whether the page edits the project's settings or one flight's own.
fn choose_scope(ui: &mut egui::Ui, lang: Lang, flights: &[Flight], scope: &mut Option<usize>) {
    let whole = Text::WholeProject.get(lang);
    let shown = scope
        .and_then(|i| flights.get(i))
        .map_or(whole, |f| f.name.as_str());
    ui.horizontal(|ui| {
        let label = ui.label(Text::SettingsFor.get(lang)).id;
        egui::ComboBox::from_id_salt("scope")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(scope, None, whole);
                for (i, f) in flights.iter().enumerate() {
                    ui.selectable_value(scope, Some(i), &f.name);
                }
            })
            .response
            .labelled_by(label);
    });
    ui.separator();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustation_gui::project::Project;

    #[test]
    fn colour_runs_the_chosen_flight_once_a_source_is_chosen() {
        let dir = std::env::temp_dir().join(format!("rustation-colour-{}", std::process::id()));
        let mut project = Project::create(&dir.join("p"), "p").unwrap();
        for name in ["a", "b"] {
            let flight = dir.join(name);
            std::fs::create_dir_all(&flight).unwrap();
            project.add_flight(&flight).unwrap();
        }
        let mut app = App {
            project: Some(project),
            selected: Some(0),
            ..Default::default()
        };
        let set = |app: &mut App, source: &str| {
            let project = app.project.as_mut().unwrap();
            project.options.insert(Field::ColorSource, source.into());
        };
        assert_eq!(app.colour_blocked(None), Some(Text::NoFlights));
        assert_eq!(app.colour_blocked(Some(2)), Some(Text::NoFlights));
        assert_eq!(app.colour_blocked(Some(1)), Some(Text::ChooseColour));
        set(&mut app, "photos");
        assert_eq!(app.colour_blocked(Some(1)), None);
        // the flight's own settings count, not the project's
        app.project.as_mut().unwrap().flights[1].color = Some(Own {
            on: true,
            values: Default::default(),
        });
        assert_eq!(app.colour_blocked(Some(1)), Some(Text::ChooseColour));
        assert_eq!(app.colour_blocked(Some(0)), None);

        app.open_dialog(Kind::Colour, egui::Id::unique("from"));
        app.close_dialog();
        app.run_colour(Some(1));
        assert_eq!(
            (app.selected, app.pending),
            (Some(1), Some(Pending::Again(1)))
        );
        assert!(app.stale, "the files are looked at before the run");
        assert_eq!(app.colour_blocked(Some(0)), Some(Text::CheckingFiles));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_take_effect_only_with_save() {
        let dir = std::env::temp_dir().join(format!("rustation-settings-{}", std::process::id()));
        let flight = dir.join("flight");
        std::fs::create_dir_all(&flight).unwrap();
        let mut project = Project::create(&dir.join("p"), "p").unwrap();
        project.add_flight(&flight).unwrap();
        project.flights[0].calib = Some(Own {
            on: true,
            values: Default::default(),
        });
        project.save().unwrap();
        let mut app = App {
            project: Some(project),
            ..Default::default()
        };
        let change = |app: &mut App| {
            app.settings.lang = Lang::En;
            app.settings.rtklib = "r".into();
            let project = app.project.as_mut().unwrap();
            project.options.insert(Field::CalibFolder, "c".into());
            options::set_remove_outliers(&mut project.options, false);
            project.flights[0].calib = None;
            app.save_project();
        };
        let saved = || Project::open(&dir.join("p")).unwrap();
        let from = egui::Id::unique("from");

        app.open_dialog(Kind::Settings, from);
        change(&mut app);
        assert!(saved().options.is_empty(), "nothing is written before Save");
        app.close_dialog();
        let project = app.project.as_ref().unwrap();
        assert!(project.options.is_empty() && project.flights[0].calib.is_some());
        assert_eq!(
            (app.settings.lang, app.settings.rtklib.as_str()),
            (Lang::Id, "")
        );

        app.open_dialog(Kind::Settings, from);
        change(&mut app);
        // what the Save button does
        app.before = None;
        app.close_dialog();
        assert_eq!(app.settings.lang, Lang::En);
        let project = saved();
        assert_eq!(project.options.len(), 2);
        assert!(project.flights[0].calib.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_calibration_chosen_at_home_is_kept_and_starts_new_projects() {
        let dir = std::env::temp_dir().join(format!("rustation-home-calib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.yaml");
        let mut app = App {
            settings_path: Some(path.clone()),
            ..Default::default()
        };
        let from = egui::Id::unique("from");
        let file = dir.join("a.profile");
        let choose = |app: &mut App| {
            app.open_dialog(Kind::Settings, from);
            app.store_calibration(Field::CalibFolder, Some(file.clone()));
        };
        choose(&mut app);
        app.close_dialog();
        assert!(app.settings.calibration.is_empty(), "not without Save");

        choose(&mut app);
        // what the Save button does
        app.before = None;
        app.close_dialog();
        // the application starts again
        app.settings = rustation_gui::settings::Settings::load(&path).unwrap();
        let project = dir.join("p");
        app.start_project(Project::create(&project, "p").unwrap());
        let wanted = Values::from([(Field::CalibFolder, file.to_str().unwrap().to_owned())]);
        assert_eq!(Project::open(&project).unwrap().options, wanted);

        // a choice in the project stays there
        app.store_calibration(Field::CalibFolder, None);
        assert_eq!(app.settings.calibration, wanted);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_settings_follow_the_window() {
        let size = |w, h| Kind::Settings.size(egui::vec2(w, h));
        assert_eq!(size(860.0, 630.0), egui::vec2(860.0, 630.0));
        assert_eq!(size(1360.0, 780.0), egui::vec2(1156.0, 663.0));
        assert_eq!(size(3000.0, 2000.0), style::SETTINGS_MAX_SIZE);
    }
}
