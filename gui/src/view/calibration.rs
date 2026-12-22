//! Pages of the calibration settings: general, LiDAR, camera, and the view of the files.

use super::Form;
use super::home::fitted;
use super::pick::browse_button;
use eframe::egui::{self, RichText};
use rustation_gui::calib_view::{
    Content, File, InEffect, Kind, Page, Use, degrees, mask_path, metres, used,
};
use rustation_gui::options::{Field, INTRINSICS, VECTORS};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use rustation_parse::calib::{CameraCalibration, LidarCalibration, LidarSet};
use std::sync::Arc;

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
    let mounting = VECTORS[2..].iter().flat_map(|(fields, _)| fields);
    for &f in mounting.chain(&INTRINSICS) {
        form.input(ui, f);
    }
}

/// The read-only view of the calibration files; `true` when "Browse..." was pressed. What
/// processing does with them is said only of the folder in effect, never of a browsed one.
pub fn files(
    ui: &mut egui::Ui,
    lang: Lang,
    kind: Kind,
    page: &mut Page,
    in_effect: Option<InEffect>,
    overridden: bool,
) -> bool {
    ui.label(Text::NoteView.get(lang));
    let claims = page.browsed.is_none() && in_effect.as_ref().is_some_and(|e| e.used);
    if page.browsed.is_none() && in_effect.as_ref().is_some_and(|e| !e.used) {
        ui.label(RichText::new(Text::CameraNotUsed.get(lang)).color(style::WARN));
    }
    if claims && overridden {
        ui.label(RichText::new(Text::NoteViewOverride.get(lang)).color(style::WARN));
    }
    let folder = page.browsed.clone().or_else(|| {
        let in_effect = in_effect?;
        if let Some(flight) = in_effect.flight {
            ui.label(text::calibration_of(lang, flight));
        }
        Some(in_effect.folder)
    });
    let mut browse = false;
    ui.horizontal(|ui| {
        browse = browse_button(ui, lang, Text::ViewFolder.get(lang));
        if page.browsed.is_some() && ui.button(Text::ViewProjectFolder.get(lang)).clicked() {
            page.browsed = None;
        }
        if folder.is_some() && ui.button(Text::Reload.get(lang)).clicked() {
            page.reload();
        }
    });
    let Some(folder) = folder else {
        ui.label(Text::NoViewFolder.get(lang));
        return browse;
    };
    let shown = mask_path(&folder.display().to_string());
    let elided = fitted(ui, &shown, ui.available_width());
    ui.label(RichText::new(elided).color(style::MUTED))
        .on_hover_text(shown);
    let ctx = ui.ctx().clone();
    let wake = move || {
        let wake: rustation_gui::job::Wake = Arc::new(move || ctx.request_repaint());
        wake
    };
    match page.files(kind, &folder, wake) {
        None => {
            ui.label(Text::ReadingCalibration.get(lang));
        }
        Some((Err(e), _)) => {
            let why = e.as_ref().map_or_else(
                || Text::ReadStopped.get(lang).to_owned(),
                |e| text::calibration_error(lang, e),
            );
            ui.label(RichText::new(why).color(style::ERROR));
        }
        Some((Ok(list), selected)) => listing(ui, lang, kind, list, selected, claims),
    }
    browse
}

fn listing(
    ui: &mut egui::Ui,
    lang: Lang,
    kind: Kind,
    list: &[File],
    selected: &mut usize,
    claims: bool,
) {
    let state = used(list.len());
    let (none, refused, several) = match kind {
        Kind::Lidar => (
            Text::NoProfile,
            Text::AmbiguousProfile,
            Text::SeveralProfiles,
        ),
        Kind::Camera => (Text::NoCamera, Text::AmbiguousCamera, Text::SeveralCameras),
    };
    let ambiguous = if claims { refused } else { several };
    match state {
        Use::None => {
            ui.label(RichText::new(none.get(lang)).color(style::WARN));
        }
        Use::Ambiguous => {
            ui.label(RichText::new(ambiguous.get(lang)).color(style::WARN));
        }
        Use::One => {}
    }
    for (i, file) in list.iter().enumerate() {
        let name = if claims && state == Use::One {
            format!("{} ({})", file.name, Text::UsedByPipeline.get(lang))
        } else {
            file.name.clone()
        };
        if ui.selectable_label(*selected == i, name).clicked() {
            *selected = i;
        }
    }
    let Some(file) = list.get(*selected) else {
        return;
    };
    ui.separator();
    match &file.content {
        Err(e) => {
            ui.label(RichText::new(text::calibration_error(lang, e)).color(style::ERROR));
        }
        Ok(Content::Lidar(lidar)) => lidar_values(ui, lang, lidar),
        Ok(Content::Camera(cameras)) => camera_values(ui, lang, cameras, claims),
    }
}

fn row(ui: &mut egui::Ui, lang: Lang, name: Text, values: &[String]) {
    ui.label(name.get(lang));
    ui.label(values.join(", "));
    ui.end_row();
}

fn lidar_values(ui: &mut egui::Ui, lang: Lang, lidar: &LidarCalibration) {
    let set = match lidar.selected {
        LidarSet::Global => Text::SetGlobal,
        LidarSet::PerBeam => Text::SetPerBeam,
    };
    ui.strong(set.get(lang));
    ui.label(Text::GlobalMounting.get(lang));
    egui::Grid::new("global").striped(true).show(ui, |ui| {
        let m = &lidar.global;
        row(ui, lang, Text::Boresight, &m.boresight_rad.map(degrees));
        row(ui, lang, Text::LeverArm, &m.lever_arm_m.map(metres));
    });
    ui.label(Text::PerBeamMounting.get(lang));
    egui::ScrollArea::both()
        .id_salt("beams")
        .max_height(style::BEAM_TABLE_HEIGHT)
        .show(ui, |ui| {
            egui::Grid::new("beam table").striped(true).show(ui, |ui| {
                use Text::*;
                for head in [
                    Beam, RollDeg, PitchDeg, HeadingDeg, XMetres, YMetres, ZMetres,
                ] {
                    ui.strong(head.get(lang));
                }
                ui.end_row();
                for (beam, m) in lidar.per_beam.iter().enumerate() {
                    ui.label(beam.to_string());
                    let angles = m.boresight_rad.map(degrees);
                    for value in angles.into_iter().chain(m.lever_arm_m.map(metres)) {
                        ui.label(value);
                    }
                    ui.end_row();
                }
            });
        });
}

fn camera_values(ui: &mut egui::Ui, lang: Lang, cameras: &[CameraCalibration], claims: bool) {
    if claims && cameras.len() != 1 {
        ui.label(RichText::new(Text::ManyCameras.get(lang)).color(style::WARN));
    }
    for (i, c) in cameras.iter().enumerate() {
        ui.strong(text::camera_number(lang, i));
        egui::Grid::new(("camera", i)).striped(true).show(ui, |ui| {
            let k = &c.intrinsics;
            let shown = |v: &[f64]| v.iter().map(f64::to_string).collect::<Vec<_>>();
            let size = [format!("{} x {}", c.width, c.height)];
            row(ui, lang, Text::ImageSize, &size);
            let m = &c.mounting;
            row(ui, lang, Text::Boresight, &m.boresight_rad.map(degrees));
            row(ui, lang, Text::LeverArm, &m.lever_arm_m.map(metres));
            row(ui, lang, Text::FocalLength, &shown(&[k.f]));
            row(ui, lang, Text::PrincipalPoint, &shown(&[k.px, k.py]));
            row(ui, lang, Text::SkewAffinity, &shown(&[k.s, k.a]));
            row(ui, lang, Text::Radial, &shown(&[k.k1, k.k2, k.k3]));
            row(ui, lang, Text::Tangential, &shown(&[k.t1, k.t2]));
            row(ui, lang, Text::TimeOffset, &shown(&[c.time_offset]));
        });
    }
}
