//! The page of the colour options.

use super::Form;
use eframe::egui;
use rustation_gui::options::Field;
use rustation_gui::text::Text;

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
