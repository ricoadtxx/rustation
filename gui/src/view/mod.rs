//! The screens. The settings pages are one function each, all working on a [`Form`].

pub mod calibration;
pub mod cards;
pub mod dialog;
pub mod export;
pub mod home;
pub mod past;
pub mod pick;
pub mod processing;
pub mod shell;
pub mod strips;
pub mod trajectory;
pub mod tree;
pub mod workspace;

use eframe::egui;
use eframe::egui::RichText;
use rustation_gui::calib_view::mask_path;
use rustation_gui::options::{self, Field, Problem, Values};
use rustation_gui::probe::{self, Files};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};

/// A text field with its label, also for screen readers.
pub fn field(ui: &mut egui::Ui, label: &str, value: &mut String) -> egui::Response {
    let id = ui.label(label).id;
    ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
        .labelled_by(id)
}

/// The state of one set of options while its pages are drawn.
pub struct Form<'a> {
    pub lang: Lang,
    pub values: &'a mut Values,
    pub problems: Vec<(Field, Problem)>,
    /// A field was left or a choice was made: time to save.
    pub save: bool,
    /// The path field whose "Browse..." was pressed.
    pub pick: Option<Field>,
}

impl<'a> Form<'a> {
    /// `files` is what was last found on disk; drawing never looks itself.
    pub fn new(lang: Lang, values: &'a mut Values, files: &Files) -> Self {
        let mut problems = options::check(values);
        problems.extend(probe::problems(values, files).unwrap_or_default());
        Self {
            lang,
            problems,
            values,
            save: false,
            pick: None,
        }
    }

    pub fn get(&self, f: Field) -> &str {
        options::get(self.values, f)
    }

    pub fn relevant(&self, f: Field) -> bool {
        options::relevant(self.values, f)
    }

    /// The problem of the field, in words, right below it.
    pub fn problem(&self, ui: &mut egui::Ui, f: Field) {
        for &(_, why) in self.problems.iter().filter(|p| p.0 == f) {
            let problem = text::field_problem(self.lang, f, why);
            ui.label(RichText::new(problem).strong().color(style::ERROR));
        }
    }

    pub fn note(&self, ui: &mut egui::Ui, note: Text) {
        ui.small(note.get(self.lang));
    }

    /// A text field, if it has any effect.
    pub fn input(&mut self, ui: &mut egui::Ui, f: Field) {
        if !self.relevant(f) {
            return;
        }
        let mut s = self.values.get(&f).cloned().unwrap_or_default();
        let label = text::field_label(self.lang, f);
        // the name of a camera file holds a serial number: shown masked, so not to be typed in
        let masked = mask_path(&s);
        if f == Field::CameraFolder && masked != s {
            ui.label(label);
            ui.horizontal_wrapped(|ui| {
                ui.label(masked);
                if pick::browse_button(ui, self.lang, label) {
                    self.pick = Some(f);
                }
                if ui.button(Text::ClearField.get(self.lang)).clicked() {
                    self.values.remove(&f);
                    self.save = true;
                }
            });
            self.problem(ui, f);
            return;
        }
        let response = if options::PATHS.contains(&f) {
            let (response, browse) = pick::path_field(ui, self.lang, label, &mut s);
            if browse {
                self.pick = Some(f);
            }
            response
        } else {
            field(ui, label, &mut s)
        };
        if response.changed() {
            self.values.insert(f, s);
        }
        self.save |= response.lost_focus();
        self.problem(ui, f);
    }

    /// [`Form::choice`] under a page title that already says what it is: the field's label is
    /// only the accessible name of the group.
    pub fn titled_choice(&mut self, ui: &mut egui::Ui, f: Field, choices: &[(&str, Text)]) {
        if !self.relevant(f) {
            return;
        }
        let name = text::field_label(self.lang, f);
        let group = ui.vertical(|ui| self.radios(ui, f, choices)).response;
        group.widget_info(|| egui::WidgetInfo::labeled(egui::Role::RadioGroup, true, name));
        self.problem(ui, f);
    }

    fn radios(&mut self, ui: &mut egui::Ui, f: Field, choices: &[(&str, Text)]) {
        for &(value, label) in choices {
            let on = self.get(f) == value;
            if ui.radio(on, label.get(self.lang)).clicked() && !on {
                self.values.insert(f, value.to_owned());
                self.save = true;
            }
        }
    }

    /// Radio buttons; the empty string is the default choice.
    pub fn choice(&mut self, ui: &mut egui::Ui, f: Field, choices: &[(&str, Text)]) {
        if !self.relevant(f) {
            return;
        }
        ui.label(text::field_label(self.lang, f));
        self.radios(ui, f, choices);
        self.problem(ui, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_titled_choice_names_its_group_for_screen_readers() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut values = Values::new();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let mut form = Form::new(Lang::En, &mut values, &Files::new());
            form.titled_choice(ui, Field::Source, &[("", Text::SourceEkf)]);
        });
        // no renderer takes the font texture here
        out.textures_delta.clear();
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let name = text::field_label(Lang::En, Field::Source);
        let (_, group) = nodes
            .iter()
            .find(|(_, n)| n.role() == egui::Role::RadioGroup)
            .unwrap();
        assert_eq!(group.label(), Some(name));
        assert!(!group.children().is_empty());
        // and it is not written on the page as well
        assert!(!nodes.iter().any(|(_, n)| n.value() == Some(name)));
    }

    #[test]
    fn the_serial_in_a_camera_path_is_not_shown() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let path = "C:/kal/SYN-123456.camera";
        let mut values = Values::from([
            (Field::ColorSource, "photos".to_owned()),
            (Field::CameraFolder, path.to_owned()),
        ]);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            Form::new(Lang::En, &mut values, &Files::new()).input(ui, Field::CameraFolder);
        });
        out.textures_delta.clear();
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let shown = |s: &str| {
            let holds = |t: Option<&str>| t.is_some_and(|t| t.contains(s));
            nodes
                .iter()
                .any(|(_, n)| holds(n.value()) || holds(n.label()))
        };
        assert!(shown("SYN-****56") && !shown("123456"));
        assert_eq!(values[&Field::CameraFolder], path);
    }
}
