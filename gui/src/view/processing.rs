//! The page of the processing options.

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
