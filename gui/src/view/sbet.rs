//! "Generate SBET": the wizard Base, Payload, Export, the run it starts, and "Load SBET".
//! The wizard works on its own copy of the settings; nothing is stored before "Make SBET".

use crate::view::dialog::{Dialog, parts};
use crate::view::pick::{Pick, browse_button};
use crate::{App, typed};
use eframe::egui::{self, Color32, RichText};
use rustation_gui::job::{self, Batch, Spawner, Wake};
use rustation_gui::options::{self, Axis, DATUMS, Field, Problem, Values};
use rustation_gui::probe::Files;
use rustation_gui::project::Project;
use rustation_gui::station::{
    self, AutoBase, BaseReport, LONG_BASELINE_M, Looks, SbetRefusal, Station, check_sbet_file,
};
use rustation_gui::style;
use rustation_gui::text::{self, Lang, Text};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

const PAGES: [Text; 3] = [Text::StepBase, Text::StepPayload, Text::StepExport];
/// The fields each page is checked for.
const FIELDS: [&[Field]; 3] = [
    &[
        Field::BaseObs,
        Field::Lat,
        Field::Lon,
        Field::Height,
        Field::HeightType,
        Field::Geoid,
        Field::GeoidN,
        Field::Antenna,
        Field::AntennaH,
    ],
    &[Field::Snr, Field::SnrValue],
    &[],
];

/// What the file checks of the wizard depend on: the typed base file and the other flights.
type Key = (String, bool);

struct Target {
    index: usize,
    name: String,
    folder: PathBuf,
}

pub struct Wizard {
    /// The flight itself first, then the others of the project.
    flights: Vec<Target>,
    page: usize,
    values: Values,
    /// The output folder of the flight itself, as typed.
    output: String,
    /// Make one for the other flights as well.
    others: bool,
    looks: Looks,
    files: Files,
    looked: Option<Key>,
    looking: Option<(Key, Receiver<(Looks, Files)>)>,
    message: Option<String>,
    /// "Make SBET" was pressed and waits for the file checks.
    go: bool,
}

/// Why the wizard cannot go on: still reading, or the first thing that is wrong.
#[derive(Debug, PartialEq)]
enum Block {
    Checking,
    Wrong(String),
}

impl Wizard {
    pub fn new(project: &Project, flight: usize) -> Option<Self> {
        let f = project.flights.get(flight)?;
        let target = |(index, f): (usize, &rustation_gui::project::Flight)| Target {
            index,
            name: f.name.clone(),
            folder: f.folder.clone(),
        };
        let others = project.flights.iter().enumerate().filter(|o| o.0 != flight);
        let output = project.dir.join("sbet").join(&f.name);
        Some(Self {
            flights: std::iter::once(target((flight, f)))
                .chain(others.map(target))
                .collect(),
            page: 0,
            values: project.sbet_prefill(flight),
            output: output.to_string_lossy().into_owned(),
            others: false,
            looks: Looks::default(),
            files: Files::new(),
            looked: None,
            looking: None,
            message: None,
            go: false,
        })
    }

    fn chosen(&self) -> &[Target] {
        let n = if self.others { self.flights.len() } else { 1 };
        &self.flights[..n]
    }

    /// Each flight to make an SBET for, with its output folder: the others beside the typed one,
    /// under their own names.
    fn targets(&self) -> Vec<(usize, PathBuf)> {
        let output = PathBuf::from(typed(&self.output));
        let beside = output.parent().unwrap_or(&output).to_owned();
        self.chosen()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let folder = if i == 0 {
                    output.clone()
                } else {
                    beside.join(&t.name)
                };
                (t.index, folder)
            })
            .collect()
    }

    pub fn base(&self) -> &str {
        options::get(&self.values, Field::BaseObs)
    }

    pub fn output(&self) -> &str {
        &self.output
    }

    /// Sets the field a file dialog was opened for.
    pub fn picked_base(&mut self, path: String) {
        self.values.insert(Field::BaseObs, path);
    }

    /// A picked folder holds the run's own folder, named like the flight.
    pub fn picked_output(&mut self, dir: &str) {
        let output = Path::new(dir).join(&self.flights[0].name);
        self.output = output.to_string_lossy().into_owned();
    }

    /// Reads the files the checks need, on a thread of its own, one look at a time.
    fn look(&mut self, ctx: &egui::Context, rtklib: &str) {
        if let Some((key, receiver)) = &self.looking {
            match receiver.try_recv() {
                Ok((looks, files)) => {
                    self.looks = looks;
                    self.files = files;
                    self.looked = Some(key.clone());
                    self.looking = None;
                }
                // a look that died must not stop the later ones
                Err(TryRecvError::Disconnected) => self.looking = None,
                Err(TryRecvError::Empty) => return,
            }
        }
        let key = (
            options::get(&self.values, Field::BaseObs).to_owned(),
            self.others,
        );
        if self.looked.as_ref() == Some(&key) {
            return;
        }
        let v = self.values.clone();
        let flights: Vec<(PathBuf, Values)> = self
            .chosen()
            .iter()
            .map(|t| (t.folder.clone(), v.clone()))
            .collect();
        let (old, rtklib) = (self.looks.clone(), rtklib.to_owned());
        let (send, receive) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let files = options::paths(&v)
                .map(|(f, p)| ((f, p.to_owned()), options::check_path(f, p)))
                .collect();
            let looks = station::look(&flights, &[], &rtklib, &old);
            let _ = send.send((looks, files));
            ctx.request_repaint();
        });
        self.looking = Some((key, receive));
    }

    fn station(&self, t: &Target) -> Option<Station> {
        station::station(&self.values, &t.folder, &self.looks)
    }

    /// The first thing that keeps page `page` from being used.
    fn check(&self, lang: Lang, page: usize) -> Result<(), Block> {
        let wrong = |f, why| Err(Block::Wrong(text::field_problem(lang, f, why)));
        let of_page = |f: &Field| FIELDS[page].contains(f);
        if let Some((f, why)) = options::check(&self.values)
            .into_iter()
            .find(|p| of_page(&p.0))
        {
            return wrong(f, why);
        }
        if page == 2 {
            let output = typed(&self.output);
            if output.is_empty() {
                return Err(Block::Wrong(Text::OutputNeeded.get(lang).to_owned()));
            }
            if !Path::new(output).is_absolute() {
                return Err(Block::Wrong(Text::PathError.get(lang).to_owned()));
            }
            return match self.looks.rtklib {
                None => Err(Block::Checking),
                Some(false) => Err(Block::Wrong(Text::RtklibMissing.get(lang).to_owned())),
                Some(true) => Ok(()),
            };
        }
        if page != 0 {
            return Ok(());
        }
        // what was read must be about the file that is typed now
        let key = (
            options::get(&self.values, Field::BaseObs).to_owned(),
            self.others,
        );
        if self.looked.as_ref() != Some(&key) {
            return Err(Block::Checking);
        }
        for (path, why) in &self.files {
            if let Some(why) = why {
                return wrong(path.0, *why);
            }
        }
        for (i, t) in self.chosen().iter().enumerate() {
            let found = self.station(t).ok_or(Block::Checking)?;
            if let Some(&(f, why)) = found.problems.iter().find(|p| of_page(&p.0)) {
                let problem = text::field_problem(lang, f, why);
                return Err(Block::Wrong(match (self.others, i) {
                    (false, 0) => problem,
                    _ => format!("{}: {problem}", t.name),
                }));
            }
        }
        Ok(())
    }

    /// "Next": checks the page and goes on, or stays with the reason.
    fn next(&mut self, lang: Lang) {
        self.go = false;
        match self.check(lang, self.page) {
            Ok(()) => {
                self.page += 1;
                self.message = None;
            }
            Err(Block::Wrong(why)) => self.message = Some(why),
            Err(Block::Checking) => {
                self.message = Some(Text::CheckingFiles.get(lang).to_owned());
            }
        }
    }

    /// "Make SBET": `true` when every page is in order, else the first bad page is shown.
    fn finish(&mut self, lang: Lang) -> bool {
        self.go = false;
        for page in 0..PAGES.len() {
            match self.check(lang, page) {
                Ok(()) => {}
                Err(Block::Wrong(why)) => {
                    self.page = page;
                    self.message = Some(why);
                    return false;
                }
                Err(Block::Checking) => {
                    self.go = true;
                    self.message = Some(Text::CheckingFiles.get(lang).to_owned());
                    return false;
                }
            }
        }
        true
    }
}

/// A note beside a field, and its colour.
type Notes = Vec<(String, Color32)>;

fn muted(lang: Lang, text: Text) -> (String, Color32) {
    (text.get(lang).to_owned(), style::MUTED)
}

fn notes_ui(ui: &mut egui::Ui, notes: &Notes) {
    for (text, color) in notes {
        ui.label(RichText::new(text).small().color(*color));
    }
}

/// One line of the form: label, field, and the note at the right of its field, or below it when
/// there is no room for a note column.
fn row(ui: &mut egui::Ui, label: &str, notes: &Notes, field: impl FnOnce(&mut egui::Ui, egui::Id)) {
    form_row(ui, label, notes, false, field);
}

/// A [`row`] for a path: its field takes the note column too, the notes go below.
fn long_row(
    ui: &mut egui::Ui,
    label: &str,
    notes: &Notes,
    field: impl FnOnce(&mut egui::Ui, egui::Id),
) {
    form_row(ui, label, notes, true, field);
}

fn form_row(
    ui: &mut egui::Ui,
    label: &str,
    notes: &Notes,
    long: bool,
    field: impl FnOnce(&mut egui::Ui, egui::Id),
) {
    let column = |ui: &mut egui::Ui, width: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui);
        });
    };
    ui.horizontal_top(|ui| {
        let gap = ui.spacing().item_spacing.x;
        let room = ui.available_width()
            >= style::WIZARD_LABEL_WIDTH
                + style::WIZARD_FIELD_WIDTH
                + style::WIZARD_NOTE_MIN
                + 2.0 * gap;
        let wide = room && !long;
        let mut id = egui::Id::NULL;
        column(ui, style::WIZARD_LABEL_WIDTH, &mut |ui| {
            id = ui.label(RichText::new(label).color(style::MUTED)).id;
        });
        let width = if wide {
            style::WIZARD_FIELD_WIDTH
        } else {
            ui.available_width()
        };
        let mut field = Some(field);
        column(ui, width, &mut |ui| {
            if let Some(field) = field.take() {
                field(ui, id);
            }
            if !wide {
                notes_ui(ui, notes);
            }
        });
        if wide {
            let rest = ui.available_width();
            column(ui, rest, &mut |ui| notes_ui(ui, notes));
        }
    });
}

/// A path field with its "Browse..." button beside it, within the field column; `true` when
/// the button was pressed. `changed` gets whether the text was edited.
fn path_row(
    ui: &mut egui::Ui,
    lang: Lang,
    what: &str,
    value: &mut String,
    hint: &str,
    id: egui::Id,
    changed: &mut bool,
) -> bool {
    ui.horizontal(|ui| {
        let gap = ui.spacing().item_spacing.x;
        let width = ui.available_width() - style::WIZARD_BROWSE_SPACE - gap;
        let height = ui.spacing().interact_size.y;
        ui.allocate_ui(egui::vec2(width, height), |ui| {
            let field = egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(f32::INFINITY);
            *changed = ui.add(field).labelled_by(id).changed();
        });
        browse_button(ui, lang, what)
    })
    .inner
}

/// A text field of the wizard's values, with what is wrong with it below. An empty one is only
/// reported by "Next".
fn text_field(ui: &mut egui::Ui, lang: Lang, w: &mut Wizard, f: Field, label: egui::Id) {
    let mut s = w.values.get(&f).cloned().unwrap_or_default();
    let response = ui
        .add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY))
        .labelled_by(label);
    if response.changed() {
        w.values.insert(f, s);
        w.message = None;
    }
    for &(_, why) in options::check(&w.values)
        .iter()
        .filter(|p| p.0 == f && p.1 != Problem::Required)
    {
        let problem = text::field_problem(lang, f, why);
        ui.label(RichText::new(problem).color(style::ERROR));
    }
}

/// Radio buttons of one choice; the empty value is the default.
fn radios(ui: &mut egui::Ui, lang: Lang, w: &mut Wizard, f: Field, choices: &[(&str, Text)]) {
    let name = text::field_label(lang, f);
    let group = ui
        .vertical(|ui| {
            for &(value, label) in choices {
                let on = options::get(&w.values, f) == value;
                if ui.radio(on, label.get(lang)).clicked() && !on {
                    w.values.insert(f, value.to_owned());
                    w.message = None;
                }
            }
        })
        .response;
    group.widget_info(|| egui::WidgetInfo::labeled(egui::Role::RadioGroup, true, name));
}

fn coordinate(ui: &mut egui::Ui, lang: Lang, w: &mut Wizard, f: Field, axis: Axis, id: egui::Id) {
    text_field(ui, lang, w, f, id);
    if let Ok(degrees) = options::parse_coordinate(options::get(&w.values, f), axis) {
        ui.label(RichText::new(text::read_as(lang, degrees)).small());
    }
}

/// What the header of the base file and the flight say about the typed position.
fn position_notes(lang: Lang, found: Option<&Station>, notes: &mut Notes) {
    let Some(base) = found.and_then(|s| s.base.as_ref()) else {
        return;
    };
    let position = &base.position;
    if base.file.is_some() && !position.checked {
        notes.push(muted(lang, Text::HeaderNotChecked));
    }
    if let Some(metres) = position.far_m {
        notes.push((text::far_from_header(lang, metres), style::WARN));
    }
    for (field, doubt) in [
        (Field::Lat, position.lat_doubt.map(Problem::LatSign)),
        (Field::Lon, position.lon_doubt.map(Problem::LonSign)),
    ] {
        if let Some(why) = doubt {
            notes.push((text::sign_doubt(lang, field, why), style::WARN));
        }
    }
    if position.same {
        notes.push((Text::HeaderSame.get(lang).to_owned(), style::WARN));
    }
    if let Some(metres) = base.baseline_m {
        let long = metres > LONG_BASELINE_M;
        let color = if long { style::ERROR } else { style::MUTED };
        notes.push((text::baseline(lang, metres, long), color));
    }
}

/// The marker of the base file and whether it covers the flight.
fn base_notes(lang: Lang, base: &BaseReport) -> Notes {
    let mut notes = Notes::new();
    let file = base.file.as_ref();
    if let Some(name) = file.and_then(|f| f.marker.as_ref()) {
        notes.push((text::marker(lang, name), style::MUTED));
    }
    match base.covers {
        Some(true) => notes.push(muted(lang, Text::SpanCovers)),
        Some(false) => notes.push((Text::SpanShort.get(lang).to_owned(), style::WARN)),
        None if file.is_some() => notes.push(muted(lang, Text::SpanUnknown)),
        // without a file to read, what is wrong is said with the problems
        None if matches!(base.auto, Some(AutoBase::None | AutoBase::Many)) => {}
        None => notes.push((Text::NoBaseHeader.get(lang).to_owned(), style::WARN)),
    }
    notes
}

/// The antenna height of the header, or that there is none where one is needed.
fn antenna_note(lang: Lang, base: &BaseReport, typed_height: bool) -> Option<(String, Color32)> {
    match base.file.as_ref()?.antenna_height_m {
        Some(h) => {
            let used = if typed_height {
                Text::AntennaNotUsed
            } else {
                Text::AntennaUsed
            };
            Some((text::antenna_header(lang, h, used), style::MUTED))
        }
        None if !typed_height => Some((Text::NoAntennaHeader.get(lang).to_owned(), style::WARN)),
        None => None,
    }
}

/// What is wrong or doubtful for one flight, for the list on the last page.
fn flight_notes(lang: Lang, w: &Wizard, t: &Target) -> Notes {
    let Some(found) = w.station(t) else {
        return vec![muted(lang, Text::CheckingFiles)];
    };
    let mut notes: Notes = found
        .problems
        .iter()
        .map(|&(f, why)| (text::field_problem(lang, f, why), style::ERROR))
        .collect();
    let mut more = Notes::new();
    position_notes(lang, Some(&found), &mut more);
    if let Some(base) = &found.base {
        more.extend(base_notes(lang, base));
        let typed_height = options::relevant(&w.values, Field::AntennaH);
        more.extend(antenna_note(lang, base, typed_height));
    }
    notes.extend(more.into_iter().filter(|n| n.1 != style::MUTED));
    notes
}

fn base_page(ui: &mut egui::Ui, lang: Lang, w: &mut Wizard, pick: &mut Option<Pick>) {
    let found = w.station(&w.flights[0]);
    let base = found.as_ref().and_then(|s| s.base.as_ref());
    // shown in the empty field, never stored: each flight takes the file of its own folder
    let auto = match base.and_then(|b| b.auto.as_ref()) {
        // only the name: it is in the flight folder, and a whole path would be cut off
        Some(AutoBase::One(path)) => Path::new(path).file_name().and_then(|n| n.to_str()),
        _ => None,
    };

    let mut notes = Notes::new();
    if auto.is_some() {
        notes.push(muted(lang, Text::FoundInFlight));
    }
    match base {
        Some(base) => notes.extend(base_notes(lang, base)),
        None if found.is_none() => notes.push(muted(lang, Text::CheckingFiles)),
        None => {}
    }
    for &(f, why) in found.iter().flat_map(|s| &s.problems) {
        if f == Field::BaseObs {
            notes.push((text::field_problem(lang, f, why), style::WARN));
        }
    }
    notes.push(muted(lang, Text::NoteBaseObs));
    let label = Text::LabelBaseObs.get(lang);
    long_row(ui, label, &notes, |ui, id| {
        let mut s = w.values.get(&Field::BaseObs).cloned().unwrap_or_default();
        let mut changed = false;
        let hint = auto.unwrap_or_default();
        if path_row(ui, lang, label, &mut s, hint, id, &mut changed) {
            *pick = Some(Pick::SbetBase);
        }
        if changed {
            w.values.insert(Field::BaseObs, s);
            w.message = None;
        }
    });

    let notes = vec![
        muted(lang, Text::NoteSurveyed),
        muted(lang, Text::NoteCoordinate),
    ];
    let cleared_id = ui.make_persistent_id("height_cleared");
    row(ui, Text::LabelLat.get(lang), &notes, |ui, id| {
        // the clipboard text is read, not the field, where it may have landed beside the old value
        let pasted = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        });
        let before = options::get(&w.values, Field::Lat).to_owned();
        coordinate(ui, lang, w, Field::Lat, Axis::Latitude, id);
        let changed = options::get(&w.values, Field::Lat) != before;
        if let Some(pasted) = pasted.filter(|_| changed)
            && let Some(cleared) = options::paste_position(&mut w.values, &pasted)
        {
            ui.data_mut(|d| d.insert_temp(cleared_id, cleared));
        }
    });
    let mut notes = Notes::new();
    position_notes(lang, found.as_ref(), &mut notes);
    row(ui, Text::LabelLon.get(lang), &notes, |ui, id| {
        coordinate(ui, lang, w, Field::Lon, Axis::Longitude, id);
    });
    row(ui, Text::LabelHeight.get(lang), &Notes::new(), |ui, id| {
        text_field(ui, lang, w, Field::Height, id);
        let cleared = ui.data(|d| d.get_temp(cleared_id)).unwrap_or(false);
        if cleared && options::get(&w.values, Field::Height).is_empty() {
            ui.label(RichText::new(Text::HeightCleared.get(lang)).color(style::WARN));
        }
    });
    let notes = vec![muted(lang, Text::NoteHeight)];
    row(ui, Text::LabelHeightType.get(lang), &notes, |ui, _| {
        let choices = [
            ("", Text::HeightEllipsoid),
            ("orthometric", Text::HeightOrthometric),
        ];
        radios(ui, lang, w, Field::HeightType, &choices);
    });
    if options::relevant(&w.values, Field::Geoid) {
        let notes = vec![muted(lang, Text::NoteGeoid)];
        row(ui, Text::LabelGeoid.get(lang), &notes, |ui, id| {
            let choices = [("", Text::GeoidSbg), ("typed", Text::GeoidTyped)];
            radios(ui, lang, w, Field::Geoid, &choices);
            if options::relevant(&w.values, Field::GeoidN) {
                text_field(ui, lang, w, Field::GeoidN, id);
            }
        });
    }
    let datum = options::get(&w.values, Field::Datum).to_owned();
    let notes = vec![
        (text::datum_about(lang, &datum).to_owned(), style::MUTED),
        muted(lang, Text::NoteDatum),
    ];
    row(ui, Text::LabelDatum.get(lang), &notes, |ui, id| {
        let none = Text::DatumNone.get(lang);
        egui::ComboBox::from_id_salt("datum")
            .width(ui.available_width())
            .selected_text(if datum.is_empty() { none } else { &datum })
            .show_ui(ui, |ui| {
                for value in std::iter::once("").chain(DATUMS) {
                    let name = if value.is_empty() { none } else { value };
                    if ui.selectable_label(datum == value, name).clicked() {
                        w.values.insert(Field::Datum, value.to_owned());
                    }
                }
            })
            .response
            .labelled_by(id);
    });
    let typed_height = options::relevant(&w.values, Field::AntennaH);
    let mut notes = Notes::new();
    notes.extend(base.and_then(|b| antenna_note(lang, b, typed_height)));
    notes.push(muted(lang, Text::NoteAntenna));
    row(ui, Text::LabelAntenna.get(lang), &notes, |ui, id| {
        let choices = [("", Text::AntennaHeader), ("typed", Text::AntennaTyped)];
        radios(ui, lang, w, Field::Antenna, &choices);
        if options::relevant(&w.values, Field::AntennaH) {
            text_field(ui, lang, w, Field::AntennaH, id);
        }
    });
    row(
        ui,
        Text::LabelAntennaRef.get(lang),
        &Notes::new(),
        |ui, _| {
            ui.label(Text::Arp.get(lang));
        },
    );
}

fn payload_page(ui: &mut egui::Ui, lang: Lang, w: &mut Wizard) {
    let notes = vec![muted(lang, Text::NoteLever)];
    row(ui, Text::LabelLever.get(lang), &notes, |ui, _| {
        ui.label(Text::LeverFromFlight.get(lang));
    });
    let notes = vec![muted(lang, Text::NoteSnr)];
    row(ui, Text::LabelSnr.get(lang), &notes, |ui, id| {
        let choices = [
            ("", Text::SnrDefault),
            ("value", Text::SnrTyped),
            ("off", Text::SnrOff),
        ];
        radios(ui, lang, w, Field::Snr, &choices);
        if options::relevant(&w.values, Field::SnrValue) {
            text_field(ui, lang, w, Field::SnrValue, id);
        }
    });
}

fn export_page(ui: &mut egui::Ui, lang: Lang, w: &mut Wizard, pick: &mut Option<Pick>) {
    let notes = vec![muted(lang, Text::NoteSbetOutput)];
    let label = Text::OutputFolder.get(lang);
    long_row(ui, label, &notes, |ui, id| {
        let mut changed = false;
        if path_row(ui, lang, label, &mut w.output, "", id, &mut changed) {
            *pick = Some(Pick::SbetOutput);
        }
        if changed {
            w.message = None;
        }
    });
    row(ui, Text::LabelReport.get(lang), &Notes::new(), |ui, _| {
        ui.label(Text::ReportAlways.get(lang));
    });
    row(ui, Text::LabelRtklib.get(lang), &Notes::new(), |ui, _| {
        let (text, color) = match w.looks.rtklib {
            Some(true) => (Text::RtklibFound, style::OK),
            Some(false) => (Text::RtklibMissing, style::ERROR),
            None => (Text::CheckingFiles, style::MUTED),
        };
        ui.label(RichText::new(text.get(lang)).color(color));
    });
    if w.flights.len() > 1 {
        ui.add_space(style::PANEL_GAP);
        if ui
            .checkbox(&mut w.others, Text::AlsoOthers.get(lang))
            .changed()
        {
            w.message = None;
        }
    }
    if w.others {
        for t in w.chosen() {
            let notes = flight_notes(lang, w, t);
            if !notes.is_empty() {
                ui.strong(&t.name);
                notes_ui(ui, &notes);
            }
        }
    }
}

/// The page of the wizard that is shown, with its title.
fn page(ui: &mut egui::Ui, lang: Lang, w: &mut Wizard, pick: &mut Option<Pick>) {
    let title = PAGES[w.page].get(lang).to_uppercase();
    ui.label(RichText::new(title).size(style::FONT_PAGE));
    ui.add_space(style::PANEL_GAP);
    match w.page {
        0 => base_page(ui, lang, w, pick),
        1 => payload_page(ui, lang, w),
        _ => export_page(ui, lang, w, pick),
    }
}

impl App {
    pub(crate) fn sbet_wizard(&mut self, ctx: &egui::Context, mut dialog: Dialog) {
        let lang = self.settings.lang;
        let Some(mut w) = dialog.wizard.take() else {
            return;
        };
        w.look(ctx, typed(&self.settings.rtklib));
        let room = ctx.content_rect().size() - egui::Vec2::splat(2.0 * style::DIALOG_GAP);
        let size = dialog.kind.size(room);
        let (mut close, mut run, mut pick) = (false, false, None);
        let fresh = std::mem::take(&mut dialog.fresh);
        let modal = egui::Modal::new(egui::Id::unique("sbet wizard"))
            .backdrop_color(style::BACKDROP)
            .frame(style::dialog_frame(style::RADIUS_CARD, egui::Margin::ZERO))
            .show(ctx, |ui| {
                let [mut nav, mut body, mut footer] = parts(ui, size, true);
                nav.vertical_centered(|ui| {
                    let title = Text::SbetTitle.get(lang);
                    ui.label(RichText::new(title).size(style::FONT_DIALOG));
                    let flight = RichText::new(&w.flights[0].name).color(style::MUTED);
                    ui.add(egui::Label::new(flight).truncate());
                });
                nav.add_space(style::PANEL_GAP);
                for (i, title) in PAGES.iter().enumerate() {
                    let on = i == w.page;
                    let mut name = RichText::new(format!("{}. {}", i + 1, title.get(lang)));
                    if on {
                        name = name.color(style::ACCENT_TEXT);
                    }
                    let button = egui::Button::selectable(on, name)
                        .min_size(egui::vec2(nav.available_width(), 0.0));
                    let response = nav.add(button);
                    if on && fresh {
                        response.request_focus();
                    }
                    if response.clicked() {
                        w.page = i;
                        w.message = None;
                    }
                }
                egui::ScrollArea::vertical()
                    .id_salt(("sbet page", w.page))
                    .auto_shrink(false)
                    .show(&mut body, |ui| {
                        self.notice(ui);
                        page(ui, lang, &mut w, &mut pick);
                    });
                footer.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let last = w.page + 1 == PAGES.len();
                    // drawn from the right: Next, Back, Cancel
                    let name = if last { Text::MakeSbet } else { Text::Next };
                    let next = style::primary_button(ui, name.get(lang)).clicked();
                    let back = ui
                        .add_enabled_ui(w.page > 0, |ui| ui.button(Text::Back.get(lang)))
                        .inner
                        .clicked();
                    close |= ui.button(Text::Discard.get(lang)).clicked();
                    if back {
                        w.page -= 1;
                        w.message = None;
                    }
                    if next && !last {
                        w.next(lang);
                    }
                    run |= next && last;
                    if let Some(message) = &w.message {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let color = if w.go { style::MUTED } else { style::ERROR };
                            let message = RichText::new(message).color(color);
                            ui.add(egui::Label::new(message).wrap());
                        });
                    }
                });
            });
        close |= !modal.any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if let Some(pick) = pick {
            self.pick = Some(pick);
            ctx.request_repaint();
        }
        // a button, or the one pressed while the files were still being read
        // an edit or another page clears the message, and with it the waiting press
        w.go &= w.message.is_some();
        let run = (run || w.go) && !close && w.finish(lang);
        // without the pipeline the wizard stays, with what was typed
        close |= run && self.make_sbet(ctx, &w);
        dialog.wizard = Some(w);
        self.dialog = Some(dialog);
        if close {
            self.close_dialog();
            ctx.request_repaint();
        }
    }

    /// Stores the flight's base station and starts the run; `false` when it cannot start.
    fn make_sbet(&mut self, ctx: &egui::Context, w: &Wizard) -> bool {
        let Some((spawn, wake)) = self.pipeline(ctx) else {
            return false;
        };
        let Some(project) = &mut self.project else {
            return false;
        };
        project.keep_base(w.flights[0].index, &w.values);
        self.stale = true;
        self.card = None;
        self.batch = Some(Batch::sbet(w.targets(), w.values.clone(), spawn, wake));
        self.save_project();
        true
    }

    /// How to start the pipeline; `None`, with a notice, when it is not there.
    pub(crate) fn pipeline(&mut self, ctx: &egui::Context) -> Option<(Spawner, Wake)> {
        let cli = match job::cli_beside_exe() {
            Ok(p) if p.is_file() => p,
            Ok(p) => {
                self.notice = Some((Text::NoPipeline, p.display().to_string()));
                return None;
            }
            Err(e) => {
                self.notice = Some((Text::NoPipeline, e.to_string()));
                return None;
            }
        };
        let rtklib = typed(&self.settings.rtklib).to_owned();
        let ctx = ctx.clone();
        let spawn: Spawner = Box::new(move |args| job::command(&cli, &rtklib, args));
        let wake: Wake = Arc::new(move || ctx.request_repaint());
        Some((spawn, wake))
    }

    /// Checks the file on a thread of its own, then flight `i` uses it.
    pub(crate) fn load_sbet(&mut self, ctx: &egui::Context, i: usize, sbet: String) {
        let Some(f) = self.project.as_ref().and_then(|p| p.flights.get(i)) else {
            return;
        };
        let folder = f.folder.clone();
        let (send, receive) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let checked = check_sbet_file(&folder, &sbet);
            let _ = send.send(Loaded {
                folder,
                sbet: PathBuf::from(sbet),
                checked,
            });
            ctx.request_repaint();
        });
        self.loading_sbet = Some(receive);
    }

    pub(crate) fn tick_load_sbet(&mut self) {
        let loaded = match self.loading_sbet.as_ref().map(Receiver::try_recv) {
            Some(Ok(loaded)) => loaded,
            Some(Err(TryRecvError::Empty)) | None => return,
            Some(Err(TryRecvError::Disconnected)) => {
                self.loading_sbet = None;
                return;
            }
        };
        self.loading_sbet = None;
        self.loaded_sbet(loaded);
    }

    fn loaded_sbet(&mut self, loaded: Loaded) {
        let lang = self.settings.lang;
        let Some(project) = &mut self.project else {
            return;
        };
        // the flight may have been removed while the file was read
        let folder = &loaded.folder;
        let Some(i) = project.flights.iter().position(|f| &f.folder == folder) else {
            return;
        };
        match loaded.checked {
            Ok(()) => {
                project.use_sbet(i, None, &loaded.sbet);
                self.notice = None;
                self.stale = true;
                self.save_project();
            }
            Err(why) => {
                let name = loaded.sbet.file_name().unwrap_or_default();
                let why = text::sbet_refused(lang, &name.to_string_lossy(), &why);
                self.notice = Some((Text::SbetRefused, why));
            }
        }
    }
}

/// What the thread that checks a chosen SBET file found.
pub struct Loaded {
    folder: PathBuf,
    sbet: PathBuf,
    checked: Result<(), SbetRefusal>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::dialog::Kind;
    use std::time::{Duration, Instant};

    /// A project with two flights whose folders hold nothing that can be read.
    fn project(tag: &str) -> (PathBuf, Project) {
        let root =
            std::env::temp_dir().join(format!("rustation-wizard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut p = Project::create(&root.join("p"), "p").unwrap();
        for name in ["flight with a rather long name 0123456789", "b"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            p.add_flight(&root.join(name)).unwrap();
        }
        p.save().unwrap();
        (root, p)
    }

    /// As after the look, with nothing wrong on disk.
    fn looked(w: &mut Wizard) {
        let ctx = egui::Context::default();
        w.look(&ctx, "");
        let start = Instant::now();
        while w.looking.is_some() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
            w.look(&ctx, "");
        }
        w.files.clear();
        w.looks.rtklib = Some(true);
    }

    #[test]
    fn the_other_flights_only_when_ticked() {
        let (root, p) = project("targets");
        let mut w = Wizard::new(&p, 1).unwrap();
        let out = p.dir.join("sbet");
        assert_eq!(w.targets(), [(1, out.join("b"))]);
        w.others = true;
        assert_eq!(
            w.targets(),
            [(1, out.join("b")), (0, out.join(&p.flights[0].name)),]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pages_are_checked_in_order() {
        let (root, p) = project("order");
        let mut w = Wizard::new(&p, 0).unwrap();
        let lang = Lang::En;
        // no base file in the folder, nothing typed: the first field is named and the page stays
        looked(&mut w);
        w.next(lang);
        assert_eq!(w.page, 0);
        let lat = text::field_problem(lang, Field::Lat, Problem::Required);
        assert_eq!(w.message.as_deref(), Some(lat.as_str()));

        // "Make SBET" from the last page jumps to the first bad page
        for (f, v) in [(Field::Snr, "value"), (Field::SnrValue, "x")] {
            w.values.insert(f, v.to_owned());
        }
        w.page = 2;
        assert!(!w.finish(lang));
        assert_eq!(w.page, 0);

        // with the base in order, page 2 is the first bad one
        let base = root.join("base.obs");
        std::fs::write(&base, "").unwrap();
        for (f, v) in [
            (Field::Lat, "-1"),
            (Field::Lon, "100"),
            (Field::Height, "5"),
            (Field::BaseObs, base.to_str().unwrap()),
        ] {
            w.values.insert(f, v.to_owned());
        }
        looked(&mut w);
        w.page = 2;
        assert!(!w.finish(lang));
        assert_eq!(w.page, 1);
        w.values.insert(Field::Snr, String::new());
        assert!(w.finish(lang), "{:?}", w.message);
        w.output = "relative".into();
        assert!(!w.finish(lang));
        assert_eq!(w.page, 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                Default::default(),
                style::WINDOW_MIN_SIZE,
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.dialog(ui.ctx()));
        out.textures_delta.clear();
        out
    }

    /// What the last page or the base page says, as a screen reader gets it.
    fn said(w: &mut Wizard, shown: usize) -> String {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        w.page = shown;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            page(ui, Lang::En, w, &mut None);
        });
        out.textures_delta.clear();
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let texts = nodes.iter().filter_map(|(_, n)| n.value().or(n.label()));
        texts.collect::<Vec<_>>().join("\n")
    }

    /// Both flights ticked, the position typed, a base file in each folder.
    fn two_flights(p: &Project) -> Wizard {
        for f in &p.flights {
            std::fs::write(f.folder.join("base.obs"), "").unwrap();
        }
        let mut w = Wizard::new(p, 0).unwrap();
        w.others = true;
        for (f, v) in [
            (Field::Lat, "-1"),
            (Field::Lon, "100"),
            (Field::Height, "5"),
        ] {
            w.values.insert(f, v.to_owned());
        }
        looked(&mut w);
        w
    }

    fn base_arg(w: &Wizard) -> Option<std::ffi::OsString> {
        let args = options::sbet_args(&w.values).unwrap();
        let at = args.iter().position(|a| a == "--base-obs")?;
        args.get(at + 1).cloned()
    }

    #[test]
    fn each_flight_takes_its_own_base_file_unless_one_is_typed() {
        let (root, p) = project("own-base");
        let mut w = two_flights(&p);
        assert!(w.finish(Lang::En), "{:?}", w.message);
        assert_eq!(w.base(), "");
        assert_eq!(base_arg(&w), None);
        // the note about the found file stays after later looks
        looked(&mut w);
        assert!(said(&mut w, 0).contains(Text::FoundInFlight.get(Lang::En)));

        let typed = p.flights[0].folder.join("base.obs");
        w.values
            .insert(Field::BaseObs, typed.to_str().unwrap().to_owned());
        looked(&mut w);
        assert!(w.finish(Lang::En), "{:?}", w.message);
        assert_eq!(base_arg(&w), Some(typed.into_os_string()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_flight_without_a_base_file_blocks_and_is_listed() {
        let (root, p) = project("no-base");
        let mut w = two_flights(&p);
        std::fs::remove_file(p.flights[1].folder.join("base.obs")).unwrap();
        w.looked = None;
        looked(&mut w);
        w.page = 2;
        assert!(!w.finish(Lang::En));
        assert_eq!(w.page, 0);
        let why = text::field_problem(Lang::En, Field::BaseObs, Problem::NoBaseObs);
        assert_eq!(w.message, Some(format!("b: {why}")));
        let listed = said(&mut w, 2);
        assert!(
            listed.contains("\nb\n") && listed.contains(&why),
            "{listed}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn without_the_pipeline_nothing_is_stored() {
        // the test binary has no `rustation` beside it unless the workspace was built there
        if job::cli_beside_exe().is_ok_and(|p| p.is_file()) {
            return;
        }
        let (root, p) = project("no-cli");
        let w = Wizard::new(&p, 0).unwrap();
        let mut app = App {
            project: Some(p),
            ..Default::default()
        };
        assert!(!app.make_sbet(&egui::Context::default(), &w));
        assert!(app.batch.is_none() && app.notice.is_some());
        let project = app.project.as_ref().unwrap();
        assert!(project.flights[0].trajectory.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancel_discards_what_was_typed() {
        let (root, p) = project("cancel");
        let mut app = App {
            project: Some(p),
            ..Default::default()
        };
        app.selected = Some(0);
        app.open_dialog(Kind::Sbet, egui::Id::NULL);
        let wizard = app.dialog.as_mut().unwrap().wizard.as_mut().unwrap();
        wizard.values.insert(Field::Lat, "-1".into());
        let ctx = egui::Context::default();
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![escape]);
        assert!(app.dialog.is_none());
        let project = app.project.as_ref().unwrap();
        assert!(project.flights[0].trajectory.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn no_page_is_wider_than_its_room_in_the_smallest_window() {
        let (root, p) = project("width");
        let ctx = egui::Context::default();
        style::apply(&ctx);
        let long = root.join("a folder name that goes on".repeat(5));
        let room = style::WINDOW_MIN_SIZE - egui::Vec2::splat(2.0 * style::DIALOG_GAP);
        let body = Kind::Sbet.size(room).x
            - style::DIALOG_NAV_WIDTH
            - f32::from(style::DIALOG_MARGIN.left + style::DIALOG_MARGIN.right);
        for lang in [Lang::Id, Lang::En] {
            for shown in 0..PAGES.len() {
                let mut w = Wizard::new(&p, 0).unwrap();
                w.page = shown;
                w.others = true;
                w.output = long.to_string_lossy().into_owned();
                for (f, v) in [
                    (Field::HeightType, "orthometric"),
                    (Field::Geoid, "typed"),
                    (Field::Antenna, "typed"),
                    (Field::Snr, "value"),
                    (Field::Lat, "not a number"),
                ] {
                    w.values.insert(f, v.to_owned());
                }
                w.values.insert(Field::BaseObs, w.output.clone());
                let mut width = 0.0;
                for _ in 0..3 {
                    let mut out = ctx.run_ui(Default::default(), |ui| {
                        ui.allocate_ui(egui::vec2(body, 2000.0), |ui| {
                            ui.set_max_width(body);
                            page(ui, lang, &mut w, &mut None);
                            width = ui.min_rect().width();
                        });
                    });
                    out.textures_delta.clear();
                }
                assert!(width <= body + 0.5, "page {shown}: {width} > {body}");
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
