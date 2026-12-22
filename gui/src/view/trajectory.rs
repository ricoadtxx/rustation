//! Pages of the trajectory wizard: source, base station, PPK options, summary.

use super::Form;
use eframe::egui::{self, RichText};
use rustation_gui::options::{self, Axis, DATUMS, Field, Group, Problem};
use rustation_gui::station::{
    self, AutoBase, BaseReport, LONG_BASELINE_M, LOW_COVERAGE, Looks, Station,
};
use rustation_gui::style;
use rustation_gui::text::{self, Text};
use std::path::{Path, PathBuf};

/// A flight the settings apply to.
pub struct Target {
    pub name: String,
    pub folder: PathBuf,
}

/// What was read for the flights of the chosen scope.
pub struct Checks<'a> {
    pub looks: &'a Looks,
    pub flights: &'a [Target],
}

impl Checks<'_> {
    /// The findings of each flight, under its name when there is more than one. `None` while
    /// they are read.
    fn each(
        &self,
        ui: &mut egui::Ui,
        form: &mut Form,
        mut draw: impl FnMut(&mut egui::Ui, &mut Form, &Target, Option<Station>),
    ) {
        for target in self.flights {
            let found = station::station(form.values, &target.folder, self.looks);
            ui.push_id(&target.name, |ui| {
                if self.flights.len() > 1 {
                    ui.strong(&target.name);
                }
                draw(ui, form, target, found);
            });
        }
    }
}

fn warning(ui: &mut egui::Ui, text: impl Into<String>, color: egui::Color32) {
    ui.label(RichText::new(text).color(color));
}

fn problem_line(ui: &mut egui::Ui, form: &Form, field: Field, why: Problem) {
    let text = text::field_problem(form.lang, field, why);
    ui.label(RichText::new(text).strong().color(style::ERROR));
}

/// Where the trajectory comes from.
pub fn source(ui: &mut egui::Ui, form: &mut Form, checks: &Checks) {
    ui.strong(Text::PagePayload.get(form.lang));
    form.titled_choice(
        ui,
        Field::Source,
        &[
            ("", Text::SourceEkf),
            ("own", Text::SourceOwn),
            ("file", Text::SourceFile),
        ],
    );
    form.note(ui, Text::NoteSource);
    if !form.relevant(Field::SbetFile) {
        return;
    }
    form.input(ui, Field::SbetFile);
    form.note(ui, Text::NoteSbet);
    if form.get(Field::SbetFile).is_empty() {
        return;
    }
    checks.each(ui, form, |ui, form, _, found| {
        let Some(found) = found else {
            ui.label(Text::CheckingFiles.get(form.lang));
            return;
        };
        if let Some(share) = found.coverage {
            let color = if share < LOW_COVERAGE {
                style::WARN
            } else {
                style::TEXT
            };
            warning(
                ui,
                text::coverage(form.lang, share, share < LOW_COVERAGE),
                color,
            );
        }
        for (field, why) in found.problems {
            problem_line(ui, form, field, why);
        }
    });
}

/// SNR mask.
pub fn options(ui: &mut egui::Ui, form: &mut Form) {
    ui.strong(Text::PageOptions.get(form.lang));
    if !form.relevant(Field::Snr) {
        form.note(ui, Text::NoteOwnOnly);
        return;
    }
    form.choice(
        ui,
        Field::Snr,
        &[
            ("", Text::SnrDefault),
            ("value", Text::SnrTyped),
            ("off", Text::SnrOff),
        ],
    );
    form.input(ui, Field::SnrValue);
    form.note(ui, Text::NoteSnr);
}

fn coordinate(ui: &mut egui::Ui, form: &mut Form, f: Field, axis: Axis) {
    form.input(ui, f);
    if let Ok(degrees) = options::parse_coordinate(form.get(f), axis) {
        ui.label(text::read_as(form.lang, degrees));
    }
}

/// The latitude field, which also takes a pasted "latitude, longitude[, height]". The clipboard
/// text is read, not the field, where it may have landed beside the old value.
fn latitude(ui: &mut egui::Ui, form: &mut Form, height_cleared: egui::Id) {
    let pasted = ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Paste(text) => Some(text.clone()),
            _ => None,
        })
    });
    let before = form.get(Field::Lat).to_owned();
    coordinate(ui, form, Field::Lat, Axis::Latitude);
    let Some(pasted) = pasted.filter(|_| form.get(Field::Lat) != before) else {
        return;
    };
    if let Some(cleared) = options::paste_position(form.values, &pasted) {
        ui.data_mut(|d| d.insert_temp(height_cleared, cleared));
        form.save = true;
    }
}

fn datum(ui: &mut egui::Ui, form: &mut Form) {
    let lang = form.lang;
    let chosen = form.get(Field::Datum).to_owned();
    let none = Text::DatumNone.get(lang);
    ui.horizontal(|ui| {
        let label = ui.label(text::field_label(lang, Field::Datum)).id;
        egui::ComboBox::from_id_salt("datum")
            .selected_text(if chosen.is_empty() { none } else { &chosen })
            .show_ui(ui, |ui| {
                for value in std::iter::once("").chain(DATUMS) {
                    let name = if value.is_empty() { none } else { value };
                    if ui.selectable_label(chosen == value, name).clicked() {
                        form.values.insert(Field::Datum, value.to_owned());
                        form.save = true;
                    }
                }
            })
            .response
            .labelled_by(label);
    });
    form.note(ui, Text::NoteDatum);
}

/// What the RINEX file of one flight says, and what it says about the typed position.
fn base_report(ui: &mut egui::Ui, form: &mut Form, base: &BaseReport) {
    let lang = form.lang;
    if let Some(AutoBase::One(path)) = &base.auto {
        ui.label(text::auto_base(lang, path));
        if named_button(ui, Text::UseThisFile.get(lang), path) {
            form.values.insert(Field::BaseObs, path.clone());
            form.save = true;
        }
    }
    let Some(file) = &base.file else {
        if !matches!(base.auto, Some(AutoBase::None | AutoBase::Many)) {
            warning(ui, Text::NoBaseHeader.get(lang), style::WARN);
        }
        return;
    };
    let typed = form.relevant(Field::AntennaH);
    match file.antenna_height_m {
        Some(h) => {
            let used = if typed {
                Text::AntennaNotUsed
            } else {
                Text::AntennaUsed
            };
            ui.label(text::antenna_header(lang, h, used));
        }
        None if !typed => warning(ui, Text::NoAntennaHeader.get(lang), style::WARN),
        None => {}
    }
    if let Some(name) = &file.marker {
        ui.label(text::marker(lang, name));
    }
    match base.covers {
        Some(true) => {
            ui.label(Text::SpanCovers.get(lang));
        }
        Some(false) => warning(ui, Text::SpanShort.get(lang), style::WARN),
        None => {
            ui.label(Text::SpanUnknown.get(lang));
        }
    }
    let position = &base.position;
    if !position.checked {
        ui.label(Text::HeaderNotChecked.get(lang));
    }
    if let Some(metres) = position.far_m {
        warning(ui, text::far_from_header(lang, metres), style::WARN);
    }
    for (field, doubt) in [
        (Field::Lat, position.lat_doubt.map(Problem::LatSign)),
        (Field::Lon, position.lon_doubt.map(Problem::LonSign)),
    ] {
        if let Some(why) = doubt {
            warning(ui, text::sign_doubt(lang, field, why), style::WARN);
        }
    }
    if position.same {
        warning(ui, Text::HeaderSame.get(lang), style::WARN);
    }
}

/// A button whose accessible name also says which file it takes.
fn named_button(ui: &mut egui::Ui, label: &str, what: &str) -> bool {
    let response = ui.button(label);
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{label}: {what}"))
    });
    response.clicked()
}

/// The base station; only for an own trajectory.
pub fn base(ui: &mut egui::Ui, form: &mut Form, checks: &Checks) {
    ui.strong(Text::PageBase.get(form.lang));
    if !form.relevant(Field::Lat) {
        form.note(ui, Text::NoteBaseOff);
        return;
    }
    form.note(ui, Text::NoteCoordinate);
    let height_cleared = ui.make_persistent_id("height_cleared");
    latitude(ui, form, height_cleared);
    coordinate(ui, form, Field::Lon, Axis::Longitude);
    form.input(ui, Field::Height);
    let cleared = ui.data(|d| d.get_temp(height_cleared)).unwrap_or(false);
    if cleared && form.get(Field::Height).is_empty() {
        warning(ui, Text::HeightCleared.get(form.lang), style::WARN);
    }
    form.choice(
        ui,
        Field::HeightType,
        &[
            ("", Text::HeightEllipsoid),
            ("orthometric", Text::HeightOrthometric),
        ],
    );
    form.note(ui, Text::NoteHeight);
    if form.relevant(Field::Geoid) {
        form.choice(
            ui,
            Field::Geoid,
            &[("", Text::GeoidSbg), ("typed", Text::GeoidTyped)],
        );
        form.input(ui, Field::GeoidN);
        form.note(ui, Text::NoteGeoid);
    }
    datum(ui, form);
    form.choice(
        ui,
        Field::Antenna,
        &[("", Text::AntennaHeader), ("typed", Text::AntennaTyped)],
    );
    form.input(ui, Field::AntennaH);
    form.note(ui, Text::NoteAntenna);
    form.input(ui, Field::BaseObs);
    form.note(ui, Text::NoteBaseObs);
    checks.each(ui, form, |ui, form, _, found| {
        let Some(found) = found else {
            ui.label(Text::CheckingFiles.get(form.lang));
            return;
        };
        if let Some(base) = &found.base {
            base_report(ui, form, base);
            if let Some(metres) = base.baseline_m {
                let long = metres > LONG_BASELINE_M;
                let color = if long { style::ERROR } else { style::TEXT };
                warning(ui, text::baseline(form.lang, metres, long), color);
            }
        }
        for (field, why) in found.problems {
            problem_line(ui, form, field, why);
        }
    });
}

/// What is chosen and what is still missing. No coordinates. `true` when the report button was
/// pressed.
pub fn summary(ui: &mut egui::Ui, form: &Form, checks: &Checks, report: Option<&Path>) -> bool {
    let lang = form.lang;
    ui.strong(Text::PageSummary.get(lang));
    let source = match form.get(Field::Source) {
        "own" => Text::SourceOwn,
        "file" => Text::SourceFile,
        _ => Text::SourceEkf,
    };
    ui.label(source.get(lang));
    let mut problems: Vec<_> = form
        .problems
        .iter()
        .copied()
        .filter(|(f, _)| f.group() == Group::Trajectory)
        .map(|(f, why)| text::field_problem(lang, f, why))
        .collect();
    let mut checking = false;
    for target in checks.flights {
        let Some(found) = station::station(form.values, &target.folder, checks.looks) else {
            checking = true;
            continue;
        };
        problems.extend(
            found
                .problems
                .into_iter()
                .map(|(f, why)| format!("{}: {}", target.name, text::field_problem(lang, f, why))),
        );
    }
    if checking {
        ui.label(Text::CheckingFiles.get(lang));
    } else if problems.is_empty() {
        ui.label(Text::SettingsComplete.get(lang));
    }
    if !problems.is_empty() {
        ui.label(Text::SettingsIncomplete.get(lang));
        for problem in problems {
            ui.label(problem);
        }
    }
    if form.get(Field::Source) == "own" {
        match checks.looks.rtklib {
            Some(true) => {
                ui.label(Text::RtklibFound.get(lang));
            }
            Some(false) => warning(ui, Text::RtklibMissing.get(lang), style::ERROR),
            None => {}
        }
    }
    report.is_some() && ui.button(Text::OpenTrajectoryReport.get(lang)).clicked()
}
