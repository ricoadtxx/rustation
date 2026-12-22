//! The LiDAR and camera pages of the settings: the calibration file processing uses, chosen from
//! a list, what it holds, and the values typed by hand.

use super::Form;
use super::pick::Pick;
use crate::App;
use eframe::egui::{self, RichText};
use rustation_gui::calib_view::{
    Content, File, Kind, Meta, Page, chosen, degrees, mask_path, shown, to_store,
};
use rustation_gui::options::{self, Field, INTRINSICS, VECTORS};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use rustation_parse::calib::{CameraCalibration, LidarCalibration, LidarSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn calibration_field(kind: Kind) -> Field {
    match kind {
        Kind::Lidar => Field::CalibFolder,
        Kind::Camera => Field::CameraFolder,
    }
}

/// The flight's own folder of calibration files.
pub fn default_calibration(flight: &Path, kind: Kind) -> PathBuf {
    let of = match kind {
        Kind::Lidar => "LiDAR",
        Kind::Camera => "Camera",
    };
    flight.join("calibration").join(of)
}

fn warn(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(style::WARN));
}

impl App {
    pub(super) fn calibration_page(&mut self, ui: &mut egui::Ui, kind: Kind, page: &mut Page) {
        let lang = self.settings.lang;
        let field = calibration_field(kind);
        ui.strong(
            match kind {
                Kind::Lidar => Text::PageLidar,
                Kind::Camera => Text::PageCamera,
            }
            .get(lang),
        );
        if kind == Kind::Camera {
            ui.small(Text::NoteCameraOnlyColour.get(lang));
        }
        let stored = self
            .project
            .as_ref()
            .map(|p| PathBuf::from(options::get(&p.options, field)))
            .filter(|p| !p.as_os_str().is_empty());
        if let Some(path) = stored.as_ref().filter(|p| p.is_absolute())
            && !page.extra.contains(path)
        {
            page.extra.push(path.clone());
        }
        let flights = self.project.as_ref().map_or(0, |p| p.flights.len());
        self.own_settings(ui, kind);
        let flight = self.project.as_ref().and_then(|p| {
            let i = self.selected.filter(|&i| i < p.flights.len()).unwrap_or(0);
            p.flights.get(i)
        });
        if let Some(flight) = flight {
            ui.small(text::calibration_of(lang, &flight.name));
        }
        let default = flight.map(|f| default_calibration(&f.folder, kind));
        let overridden = self
            .project
            .as_ref()
            .is_some_and(|p| !options::get(&p.options, Field::Override).is_empty());

        let ctx = ui.ctx().clone();
        let wake = move || {
            let wake: rustation_gui::job::Wake = Arc::new(move || ctx.request_repaint());
            wake
        };
        let has_project = self.project.is_some();
        let looked = page.looked;
        let found = page.files(kind, default, wake);
        let files: &[File] = found.flatten().unwrap_or_default();
        let row = if has_project {
            chosen(files, stored.as_deref())
        } else {
            looked
                .filter(|&i| i < files.len())
                .or_else(|| files.len().checked_sub(1))
        };
        let mut clicked = None;
        let mut browse = false;
        ui.horizontal_top(|ui| {
            let width = style::FILE_PANEL_WIDTH.min(ui.available_width() * style::FILE_PANEL_SHARE);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("files")
                        .min_scrolled_height(style::FILE_LIST_HEIGHT)
                        .max_height(style::FILE_LIST_HEIGHT)
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            for (i, file) in files.iter().enumerate() {
                                if file_row(ui, lang, file, row == Some(i)) {
                                    clicked = Some(i);
                                }
                            }
                        });
                    ui.vertical_centered(|ui| {
                        browse = ui.button(Text::ChooseFile.get(lang)).clicked();
                    });
                });
            });
            ui.add_space(style::PANEL_GAP);
            ui.vertical(|ui| {
                match found {
                    None => {
                        ui.label(Text::ReadingCalibration.get(lang));
                    }
                    Some(None) => {
                        let why = RichText::new(Text::ReadStopped.get(lang));
                        ui.label(why.color(style::ERROR));
                    }
                    Some(Some(_)) if files.is_empty() => {
                        let none = match kind {
                            Kind::Lidar => Text::NoProfile,
                            Kind::Camera => Text::NoCamera,
                        };
                        warn(ui, none.get(lang));
                    }
                    Some(Some(_)) if row.is_none() => warn(ui, Text::NothingChosen.get(lang)),
                    Some(Some(_)) => {}
                }
                if !has_project {
                    ui.label(Text::NoProjectForFile.get(lang));
                } else if flights > 1 && (stored.is_some() || row.is_some()) {
                    let note = if stored.is_some() {
                        Text::AllFlights
                    } else {
                        Text::AutomaticPerFlight
                    };
                    ui.label(RichText::new(note.get(lang)).color(style::MUTED));
                }
                details(ui, lang, kind, row.and_then(|i| files.get(i)), overridden);
            });
        });

        // a clicked row stays in the list when the choice moves on
        // the row in use stays as it is stored: another path to the same file outdates results
        let choice = clicked.filter(|&i| row != Some(i)).and_then(|i| {
            let file = files.get(i)?;
            Some((
                i,
                file.path.clone(),
                to_store(files, i).map(Path::to_path_buf),
            ))
        });
        if let Some((i, path, store)) = choice {
            if !page.extra.contains(&path) {
                page.extra.push(path);
            }
            page.looked = Some(i);
            self.store_calibration(field, store);
            ui.ctx().request_repaint();
        }
        if browse {
            self.pick = Some(Pick::Calibration(kind));
            ui.ctx().request_repaint();
        }
        self.by_hand(ui, kind);
    }

    fn store_calibration(&mut self, field: Field, path: Option<PathBuf>) {
        let Some(project) = &mut self.project else {
            return;
        };
        match path.map(PathBuf::into_os_string) {
            None => {
                project.options.remove(&field);
            }
            Some(path) => match path.into_string() {
                Ok(path) => {
                    project.options.insert(field, path);
                }
                Err(path) => {
                    let detail =
                        text::not_unicode(self.settings.lang, &mask_path(&path.to_string_lossy()));
                    self.notice = Some((Text::PathError, detail));
                    return;
                }
            },
        }
        self.stale = true;
    }

    /// Flights whose own settings stand in the way of what this page chooses.
    fn own_settings(&mut self, ui: &mut egui::Ui, kind: Kind) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        let camera = options::get(&project.options, Field::CameraFolder).to_owned();
        for flight in &mut project.flights {
            if flight.calib.as_ref().is_some_and(|o| o.on) {
                ui.horizontal_wrapped(|ui| {
                    warn(ui, text::own_calibration_in_use(lang, &flight.name));
                    let label = Text::UseProjectSettings.get(lang);
                    let button = ui.button(label);
                    let spoken = format!("{label}: {}", flight.name);
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken)
                    });
                    if button.clicked() {
                        flight.calib = None;
                        self.stale = true;
                    }
                });
            }
            let own_camera = flight
                .color
                .as_ref()
                .is_some_and(|o| o.on && options::get(&o.values, Field::CameraFolder) != camera);
            if kind == Kind::Camera && own_camera {
                warn(ui, text::own_colour_in_use(lang, &flight.name));
            }
        }
    }

    /// The override file and the typed values, closed unless an override is in effect.
    fn by_hand(&mut self, ui: &mut egui::Ui, kind: Kind) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        let on = !options::get(&project.options, Field::Override).is_empty();
        let mut form = Form::new(lang, &mut project.options, &self.files);
        form.problem(ui, calibration_field(kind));
        egui::CollapsingHeader::new(Text::ChangeByHand.get(lang))
            .id_salt(("by hand", kind.extension(), &project.dir))
            .default_open(on)
            .show(ui, |ui| {
                form.note(ui, Text::NoteByHand);
                form.choice(
                    ui,
                    Field::Override,
                    &[
                        ("", Text::OverrideNone),
                        ("file", Text::OverrideFile),
                        ("typed", Text::OverrideTyped),
                    ],
                );
                form.input(ui, Field::OverrideFile);
                if !form.relevant(Field::LidarBoresightX) {
                    return;
                }
                match kind {
                    Kind::Lidar => {
                        form.note(ui, Text::NoteLidar);
                        for &f in VECTORS[..2].iter().flat_map(|(fields, _)| fields) {
                            form.input(ui, f);
                        }
                    }
                    Kind::Camera => {
                        form.note(ui, Text::NoteCamera);
                        let mounting = VECTORS[2..].iter().flat_map(|(fields, _)| fields);
                        for &f in mounting.chain(&INTRINSICS) {
                            form.input(ui, f);
                        }
                    }
                }
            });
        let (save, pick) = (form.save, form.pick);
        if save {
            self.stale = true;
        }
        if let Some(field) = pick {
            self.pick = Some(Pick::Option(field, None));
            ui.ctx().request_repaint();
        }
    }
}

/// One file of the list; `true` when clicked.
fn file_row(ui: &mut egui::Ui, lang: Lang, file: &File, on: bool) -> bool {
    let mut label = file.name.clone();
    if let Ok((_, meta)) = &file.content
        && !meta.scanner.is_empty()
    {
        label = format!("{label} - {}", meta.scanner);
    }
    if file.default {
        label = format!("{label} · {}", Text::DefaultFile.get(lang));
    }
    let width = ui.available_width();
    let row = egui::Button::selectable(on, label)
        .wrap()
        .min_size(egui::vec2(width, 0.0));
    let response = ui.add(row);
    let folder = file.path.parent().map(|p| p.display().to_string());
    let response = match folder {
        Some(folder) => response.on_hover_text(mask_path(&folder)),
        None => response,
    };
    response.clicked()
}

/// Label and value, two of them side by side.
fn pairs(ui: &mut egui::Ui, lang: Lang, items: &[(Text, &str)]) {
    egui::Grid::new("details").num_columns(2).show(ui, |ui| {
        for two in items.chunks(2) {
            for (name, _) in two {
                ui.label(RichText::new(name.get(lang)).color(style::MUTED));
            }
            ui.end_row();
            for (_, value) in two {
                ui.label(if value.is_empty() { "–" } else { value });
            }
            ui.end_row();
        }
    });
}

fn details(ui: &mut egui::Ui, lang: Lang, kind: Kind, file: Option<&File>, overridden: bool) {
    let empty = Meta::default();
    let (content, meta) = match file.map(|f| &f.content) {
        Some(Ok((content, meta))) => (Some(content), meta),
        _ => (None, &empty),
    };
    let stem = file.map_or("", |f| f.name.as_str());
    match kind {
        Kind::Lidar => pairs(
            ui,
            lang,
            &[
                (Text::DetailName, stem),
                (Text::Scanner, &meta.scanner),
                (Text::CalibrationDate, &meta.date),
                (Text::SerialNumber, &meta.serial),
            ],
        ),
        Kind::Camera => {
            let camera = match content {
                Some(Content::Camera(c)) => c.first(),
                _ => None,
            };
            let size = |f: fn(&CameraCalibration) -> u32| {
                camera.map(f).map_or_else(String::new, |n| n.to_string())
            };
            let name = if meta.name.is_empty() {
                stem
            } else {
                &meta.name
            };
            pairs(
                ui,
                lang,
                &[
                    (Text::DetailName, name),
                    (Text::CalibrationDate, &meta.date),
                    (Text::SerialNumber, &meta.serial),
                    (Text::ScannerSerial, &meta.scanner_serial),
                    // the only model `parse` accepts
                    (Text::CameraModel, camera.map_or("", |_| "RadialTangential")),
                    (Text::ImageWidth, &size(|c| c.width)),
                    (Text::ImageHeight, &size(|c| c.height)),
                ],
            );
        }
    }
    if let Some(Err(e)) = file.map(|f| &f.content) {
        ui.label(RichText::new(text::calibration_error(lang, e)).color(style::ERROR));
    }
    ui.separator();
    if overridden {
        warn(ui, Text::NoteViewOverride.get(lang));
    }
    match content {
        Some(Content::Lidar(lidar)) => lidar_values(ui, lang, lidar),
        Some(Content::Camera(cameras)) => camera_values(ui, lang, cameras),
        None => {}
    }
}

fn row(ui: &mut egui::Ui, name: &str, values: &[String]) {
    ui.label(name);
    ui.label(values.join(", "));
    ui.end_row();
}

fn lidar_values(ui: &mut egui::Ui, lang: Lang, lidar: &LidarCalibration) {
    if lidar.selected == LidarSet::Global {
        ui.strong(Text::UsedGlobal.get(lang));
        egui::Grid::new("global").striped(true).show(ui, |ui| {
            let m = &lidar.global;
            row(ui, Text::Boresight.get(lang), &m.boresight_rad.map(degrees));
            row(ui, Text::LeverArm.get(lang), &m.lever_arm_m.map(shown));
        });
        return;
    }
    ui.strong(Text::UsedPerBeam.get(lang));
    // compared as shown: one line for all when they read the same
    let levers: Vec<[String; 3]> = lidar
        .per_beam
        .iter()
        .map(|m| m.lever_arm_m.map(shown))
        .collect();
    let same = levers.windows(2).all(|w| w[0] == w[1]);
    egui::ScrollArea::both()
        .id_salt("beams")
        .max_height(style::BEAM_TABLE_HEIGHT)
        .show(ui, |ui| {
            egui::Grid::new("beam table").striped(true).show(ui, |ui| {
                use Text::*;
                let lever_heads: &[Text] = if same {
                    &[]
                } else {
                    &[XMetres, YMetres, ZMetres]
                };
                for head in [Beam, RollDeg, PitchDeg, HeadingDeg]
                    .iter()
                    .chain(lever_heads)
                {
                    ui.strong(head.get(lang));
                }
                ui.end_row();
                for (i, (m, lever)) in lidar.per_beam.iter().zip(&levers).enumerate() {
                    ui.label((i + 1).to_string());
                    for value in m.boresight_rad.map(degrees) {
                        ui.label(value);
                    }
                    if !same {
                        for value in lever {
                            ui.label(value);
                        }
                    }
                    ui.end_row();
                }
            });
        });
    if same && let Some(lever) = levers.first() {
        ui.label(format!(
            "{}: {}",
            Text::LeverArm.get(lang),
            lever.join(", ")
        ));
    }
}

fn camera_values(ui: &mut egui::Ui, lang: Lang, cameras: &[CameraCalibration]) {
    if cameras.len() != 1 {
        warn(ui, Text::ManyCameras.get(lang));
    }
    for (i, c) in cameras.iter().enumerate() {
        ui.strong(text::camera_number(lang, i));
        egui::Grid::new(("camera", i)).striped(true).show(ui, |ui| {
            let k = &c.intrinsics;
            let all = |v: &[f64]| v.iter().copied().map(shown).collect::<Vec<_>>();
            let m = &c.mounting;
            row(ui, Text::Boresight.get(lang), &m.boresight_rad.map(degrees));
            row(ui, Text::LeverArm.get(lang), &m.lever_arm_m.map(shown));
            row(ui, Text::TimeOffset.get(lang), &all(&[c.time_offset]));
            ui.strong(Text::Intrinsics.get(lang));
            ui.end_row();
            row(ui, "px, py, s, a", &all(&[k.px, k.py, k.s, k.a]));
            row(ui, "k1, k2, k3, f", &all(&[k.k1, k.k2, k.k3, k.f]));
            row(ui, "t1, t2", &all(&[k.t1, k.t2]));
        });
    }
}
