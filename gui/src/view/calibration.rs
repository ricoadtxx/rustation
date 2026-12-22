//! Pages of the calibration settings: general, LiDAR, camera.

use super::Form;
use eframe::egui;
use rustation_gui::options::{Field, INTRINSICS, VECTORS};
use rustation_gui::text::Text;

pub fn general(ui: &mut egui::Ui, form: &mut Form) {
    ui.strong(Text::PageGeneral.get(form.lang));
    form.input(ui, Field::CalibFolder);
    form.note(ui, Text::NoteCalib);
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
}

/// The page title; false (with a hint) unless typed values are chosen.
fn typed(ui: &mut egui::Ui, form: &Form, title: Text) -> bool {
    ui.strong(title.get(form.lang));
    let on = form.relevant(Field::LidarBoresightX);
    if !on {
        form.note(ui, Text::NoteTypedOff);
    }
    on
}

pub fn lidar(ui: &mut egui::Ui, form: &mut Form) {
    if !typed(ui, form, Text::PageLidar) {
        return;
    }
    form.note(ui, Text::NoteLidar);
    for (fields, _) in &VECTORS[..2] {
        for &f in fields {
            form.input(ui, f);
        }
    }
}

pub fn camera(ui: &mut egui::Ui, form: &mut Form) {
    if !typed(ui, form, Text::PageCamera) {
        return;
    }
    form.note(ui, Text::NoteCamera);
    form.input(ui, Field::CameraIndex);
    let mounting = VECTORS[2..].iter().flat_map(|(fields, _)| fields);
    for &f in mounting.chain(&INTRINSICS) {
        form.input(ui, f);
    }
}
