//! The dialogs: trajectory wizard, strip adjustment, colouring and settings, with a page list on
//! the left.

use crate::App;
use crate::view::pick::{Pick, path_field};
use crate::view::{Form, calibration, processing, strips, trajectory};
use eframe::egui::{self, RichText};
use rustation_gui::calib_view;
use rustation_gui::options::{Field, Group, get};
use rustation_gui::project::{Flight, Own, Project};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Trajectory,
    Strips,
    StripResult,
    Colour,
    Export,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Source,
    Base,
    Options,
    Summary,
    Colour,
    General,
    Calibration,
    Lidar,
    Camera,
    Export,
}

impl Page {
    fn title(self) -> Text {
        match self {
            Self::Source => Text::PagePayload,
            Self::Options => Text::PageOptions,
            Self::Export => Text::Export,
            Self::Base => Text::PageBase,
            Self::Summary => Text::PageSummary,
            Self::Colour => Text::PageColour,
            Self::General => Text::PageGeneral,
            Self::Calibration => Text::Calibration,
            Self::Lidar => Text::PageLidar,
            Self::Camera => Text::PageCamera,
        }
    }

    /// The group a flight can have its own settings of.
    fn own_group(self) -> Option<Group> {
        match self {
            Self::Source | Self::Base | Self::Options | Self::Summary => Some(Group::Trajectory),
            Self::Calibration | Self::Lidar | Self::Camera => Some(Group::Calibration),
            Self::Colour => Some(Group::Color),
            Self::General | Self::Export => None,
        }
    }
}

impl Kind {
    /// Without a project only the application's own settings can be shown.
    fn pages(self, project: bool) -> &'static [Page] {
        match self {
            Self::Trajectory => &[Page::Source, Page::Base, Page::Options, Page::Summary],
            Self::Export => &[Page::Export],
            // drawn by `strips`, without a page list
            Self::Strips | Self::StripResult => &[],
            Self::Colour => &[Page::Colour],
            Self::Settings if project => {
                &[Page::General, Page::Calibration, Page::Lidar, Page::Camera]
            }
            // calibration folders can be looked at without a project
            Self::Settings => &[Page::General, Page::Lidar, Page::Camera],
        }
    }

    fn title(self) -> Text {
        match self {
            Self::Trajectory => Text::Trajectory,
            Self::Strips => Text::Strips,
            Self::StripResult => Text::StripResult,
            Self::Colour => Text::Colour,
            Self::Export => Text::Export,
            Self::Settings => Text::Settings,
        }
    }

    pub fn size(self) -> egui::Vec2 {
        match self {
            Self::Trajectory => style::WIZARD_SIZE,
            Self::Strips => style::STRIP_SIZE,
            Self::StripResult => style::RESULT_SIZE,
            Self::Colour | Self::Export | Self::Settings => style::SETTINGS_SIZE,
        }
    }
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
            lidar: Default::default(),
            camera: Default::default(),
        });
        self.return_focus = Some(from);
        // results may have come or gone outside the application
        self.stale = true;
        // a run must not start with a half-typed value
        self.pending = None;
    }

    /// Also saves what a field with the cursor still in it holds.
    pub(crate) fn close_dialog(&mut self) {
        if self.dialog.take().is_none() {
            return;
        }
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
        let lang = self.settings.lang;
        let pages = dialog.kind.pages(self.project.is_some());
        dialog.page = dialog.page.min(pages.len() - 1);
        let room = ctx.content_rect().size() - egui::Vec2::splat(2.0 * style::DIALOG_GAP);
        let size = dialog.kind.size().min(room);
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("dialog"))
            .backdrop_color(style::BACKDROP)
            .frame(style::dialog_frame(style::RADIUS_CARD, egui::Margin::ZERO))
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                // a dialog of one page named like itself needs no list
                let listed = dialog.kind != Kind::Export;
                let nav_width = if listed { style::DIALOG_NAV_WIDTH } else { 0.0 };
                let (nav, rest) = rect.split_left_right_at_x(rect.left() + nav_width);
                let (body, footer) =
                    rest.split_top_bottom_at_y(rest.bottom() - style::DIALOG_FOOTER_HEIGHT);
                let radius = style::RADIUS_CARD;
                ui.painter().rect_filled(
                    nav,
                    egui::CornerRadius {
                        nw: radius,
                        sw: radius,
                        ..Default::default()
                    },
                    style::SIDEBAR,
                );
                ui.painter().rect_filled(
                    footer,
                    egui::CornerRadius {
                        sw: if listed { 0 } else { radius },
                        se: radius,
                        ..Default::default()
                    },
                    style::SIDEBAR,
                );
                let part = |ui: &mut egui::Ui, id: &str, rect: egui::Rect| {
                    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
                    child.set_clip_rect(rect.intersect(ui.clip_rect()));
                    child
                };

                let mut ui_nav = part(ui, "nav", nav - style::DIALOG_BAR_MARGIN);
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

                let mut ui_body = part(ui, "body", body - style::DIALOG_MARGIN);
                egui::ScrollArea::vertical()
                    .id_salt((dialog.kind.title().get(Lang::En), dialog.page))
                    .auto_shrink(false)
                    .show(&mut ui_body, |ui| {
                        self.notice(ui);
                        self.page(ui, pages[dialog.page], &mut dialog);
                    });

                let mut ui_footer = part(ui, "footer", footer - style::DIALOG_BAR_MARGIN);
                ui_footer.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = ui.button(Text::Close.get(lang));
                    // without a page list the focus starts here
                    if std::mem::take(&mut dialog.fresh) {
                        response.request_focus();
                    }
                    close = response.clicked();
                    if !listed {
                        self.export_button(ui);
                    }
                    if dialog.kind == Kind::Trajectory {
                        // drawn from the right: Back, Next, Close
                        let last = pages.len() - 1;
                        let next = ui.add_enabled_ui(dialog.page < last, |ui| {
                            ui.button(Text::Next.get(lang))
                        });
                        let back = ui
                            .add_enabled_ui(dialog.page > 0, |ui| ui.button(Text::Back.get(lang)));
                        if next.inner.clicked() {
                            dialog.page += 1;
                        }
                        if back.inner.clicked() {
                            dialog.page -= 1;
                        }
                    }
                });
            });
        // Escape first closes an open list, then the dialog.
        // Escape belongs to the progress card while something runs
        close |= !modal.any_popup_open
            && !self.busy()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        self.dialog = Some(dialog);
        if close {
            self.close_dialog();
            ctx.request_repaint();
        }
    }

    fn page(&mut self, ui: &mut egui::Ui, page: Page, dialog: &mut Dialog) {
        self.settings_page(ui, page, &mut dialog.scope);
        match page {
            Page::Lidar => self.calibration_view(ui, calib_view::Kind::Lidar, dialog),
            Page::Camera => self.calibration_view(ui, calib_view::Kind::Camera, dialog),
            _ => {}
        }
    }

    /// What the calibration files of the folder in effect, or of a browsed one, hold.
    fn calibration_view(&mut self, ui: &mut egui::Ui, kind: calib_view::Kind, dialog: &mut Dialog) {
        let lang = self.settings.lang;
        let flight = dialog.scope.or(self.selected);
        let in_effect = self
            .project
            .as_ref()
            .and_then(|p| calib_view::project_folder(p, flight, kind));
        let overridden = self.project.as_ref().is_some_and(|p| {
            let values = match flight {
                Some(i) => p.effective(i),
                None => p.options.clone(),
            };
            !get(&values, Field::Override).is_empty()
        });
        ui.separator();
        if calibration::files(ui, lang, kind, dialog.view(kind), in_effect, overridden) {
            self.pick = Some(Pick::ViewCalibration(kind));
            ui.ctx().request_repaint();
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
        let selected = self.selected;
        let mut open_report = None;
        let Some(project) = &mut self.project else {
            return;
        };
        let group = page.own_group();
        if group.is_some() {
            choose_scope(ui, lang, &project.flights, scope);
        }
        // egui keeps the undo history per id: it must not carry over to another set of values
        let owner = scope.and_then(|i| project.flights.get(i));
        let trajectory = Targets::of(project, *scope);
        let report = scope
            .or(selected)
            .and_then(|i| self.looks.outputs.get(&project.result_file(i)?))
            .and_then(|o| o.report.clone());
        let id = (project.dir.clone(), owner.map(|f| f.name.clone()));
        let mut save = false;
        let mut pick = None;
        let values = match (group, scope.and_then(|i| project.flights.get_mut(i))) {
            (Some(group), Some(flight)) => {
                let name = &flight.name;
                let (own, label) = match group {
                    Group::Trajectory => (&mut flight.trajectory, text::own_trajectory(lang, name)),
                    Group::Color => (&mut flight.color, text::own_colour(lang, name)),
                    _ => (&mut flight.calib, text::own_calibration(lang, name)),
                };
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
            let checks = trajectory::Checks {
                looks: &self.looks,
                flights: &trajectory.flights,
            };
            ui.push_id(id, |ui| match page {
                Page::Source => trajectory::source(ui, &mut form, &checks),
                Page::Base => trajectory::base(ui, &mut form, &checks),
                Page::Options => trajectory::options(ui, &mut form),
                Page::Summary => {
                    if trajectory::summary(ui, &form, &checks, report.as_deref()) {
                        open_report = report.clone();
                    }
                }
                Page::Calibration => calibration::general(ui, &mut form),
                Page::Lidar => calibration::lidar(ui, &mut form),
                Page::Camera => calibration::camera(ui, &mut form),
                Page::Colour => processing::colour(ui, &mut form),
                Page::General | Page::Export => {}
            });
            save |= form.save;
            pick = form
                .pick
                .map(|f| Pick::Option(f, scope.filter(|_| group.is_some())));
        } else {
            ui.label(Text::UsesProject.get(lang));
        }
        if let Some(path) = open_report
            && let Err(e) = rustation_gui::open::path(&path)
        {
            self.notice = Some((Text::OpenError, e.to_string()));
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
        if browse {
            self.pick = Some(Pick::Rtklib);
            ui.ctx().request_repaint();
        }
    }
}

/// The flights the trajectory settings of the chosen scope apply to.
struct Targets {
    /// Each with its name and folder.
    flights: Vec<trajectory::Target>,
}

impl Targets {
    fn of(project: &Project, scope: Option<usize>) -> Self {
        let flights = project
            .flights
            .iter()
            .enumerate()
            .filter(|(i, f)| match scope {
                Some(s) => s == *i,
                None => !f.trajectory.as_ref().is_some_and(|o| o.on),
            })
            .map(|(_, f)| trajectory::Target {
                name: f.name.clone(),
                folder: f.folder.clone(),
            })
            .collect();
        Self { flights }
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
