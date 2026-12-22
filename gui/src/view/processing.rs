//! The pages of the processing and colour options.

use super::Form;
use eframe::egui;
use rustation_gui::options::Field;
use rustation_gui::text::Text;

/// Strip adjustment, GCP and scan angle.
pub fn adjustment(ui: &mut egui::Ui, form: &mut Form) {
    let mut on = form.get(Field::Adjust) == "yes";
    if ui
        .checkbox(&mut on, Text::AdjustOn.get(form.lang))
        .changed()
    {
        let value = if on { "yes" } else { "" };
        form.values.insert(Field::Adjust, value.to_owned());
        form.save = true;
    }
    form.note(ui, Text::NoteAdjust);
    form.input(ui, Field::Gcp);
    form.note(ui, Text::NoteGcp);
    form.input(ui, Field::ScanAngle);
    form.note(ui, Text::NoteScan);
}

/// Where the colour of the points comes from.
pub fn colour(ui: &mut egui::Ui, form: &mut Form) {
    ui.strong(Text::PageColour.get(form.lang));
    form.choice(
        ui,
        Field::ColorSource,
        &[
            ("", Text::PaintNone),
            ("photos", Text::PaintPhotos),
            ("ortho", Text::PaintOrtho),
        ],
    );
    let photos = form.relevant(Field::PhotoFolder);
    let ortho = form.relevant(Field::OrthoFile);
    if photos {
        form.note(ui, Text::NotePhotos);
        form.input(ui, Field::PhotoFolder);
        form.input(ui, Field::CameraFolder);
        form.input(ui, Field::PhotoLatency);
        form.note(ui, Text::NoteLatency);
    }
    if ortho {
        form.input(ui, Field::OrthoFile);
        form.note(ui, Text::NoteOrtho);
    }
    if photos || ortho {
        form.note(ui, Text::NoteColourCost);
    }
}
