//! Pages of the trajectory wizard: source, base station, summary.

use super::Form;
use eframe::egui;
use rustation_gui::options::{self, Axis, Field, Group};
use rustation_gui::text::{self, Text};

/// Where the trajectory comes from.
pub fn payload(ui: &mut egui::Ui, form: &mut Form) {
    ui.strong(Text::PagePayload.get(form.lang));
    form.choice(
        ui,
        Field::Source,
        &[("", Text::SourceEkf), ("own", Text::SourceOwn)],
    );
    form.note(ui, Text::NoteSource);
    if form.relevant(Field::Snr) {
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
}

fn coordinate(ui: &mut egui::Ui, form: &mut Form, f: Field, axis: Axis) {
    form.input(ui, f);
    if let Ok(degrees) = options::parse_coordinate(form.get(f), axis) {
        ui.label(text::read_as(form.lang, degrees));
    }
}

/// The base station; only for an own trajectory.
pub fn base(ui: &mut egui::Ui, form: &mut Form) {
    if !form.relevant(Field::Lat) {
        return;
    }
    ui.strong(Text::PageBase.get(form.lang));
    form.note(ui, Text::NoteCoordinate);
    coordinate(ui, form, Field::Lat, Axis::Latitude);
    coordinate(ui, form, Field::Lon, Axis::Longitude);
    form.input(ui, Field::Height);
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
    form.choice(
        ui,
        Field::Antenna,
        &[("", Text::AntennaHeader), ("typed", Text::AntennaTyped)],
    );
    form.input(ui, Field::AntennaH);
    form.note(ui, Text::NoteAntenna);
    form.input(ui, Field::BaseObs);
    form.note(ui, Text::NoteBaseObs);
}

/// What is chosen and what is still missing. No coordinates.
pub fn summary(ui: &mut egui::Ui, form: &Form) {
    let lang = form.lang;
    ui.strong(Text::PageSummary.get(lang));
    let own = form.get(Field::Source) == "own";
    ui.label(
        if own {
            Text::SourceOwn
        } else {
            Text::SourceEkf
        }
        .get(lang),
    );
    let problems: Vec<_> = form
        .problems
        .iter()
        .copied()
        .filter(|(f, _)| f.group() == Group::Trajectory)
        .collect();
    if problems.is_empty() {
        ui.label(Text::SettingsComplete.get(lang));
    } else {
        ui.label(Text::SettingsIncomplete.get(lang));
        for (f, why) in problems {
            ui.label(text::field_problem(lang, f, why));
        }
    }
}
