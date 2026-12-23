//! The page of the colour options, and what "Run" does for the whole project.

use super::Form;
use crate::{App, run_lines, settings_problems};
use eframe::egui::{self, RichText};
use rustation_gui::edits;
use rustation_gui::options::{self, Field};
use rustation_gui::project::State;
use rustation_gui::style;
use rustation_gui::text::{self, Text};

/// What "Run" for the whole project does with a flight.
#[derive(Debug, PartialEq)]
pub enum Fate {
    /// With the `--lines` rows of its run.
    Run(Option<Vec<String>>),
    UpToDate,
    /// No colour source, and no flight adjusted with it needs a run.
    NoColour,
    /// Its files are still being checked.
    Checking,
    /// It, or a flight adjusted with it, cannot run.
    LeftOut(String),
}

impl App {
    /// The fate of each flight, from what was last looked at. The list of the colour page and
    /// the run itself both come from here.
    pub(crate) fn colour_plan(&mut self) -> Vec<Fate> {
        let lang = self.settings.lang;
        let loading = self.tracks.loading();
        let checking = loading || self.stale || self.looking.is_some();
        let Some(project) = &self.project else {
            return Vec::new();
        };
        let count = project.flights.len();
        let coloured: Vec<bool> = (0..count)
            .map(|i| !options::get(&project.effective(i), Field::ColorSource).is_empty())
            .collect();
        let needs: Vec<bool> = (0..count)
            .map(|i| {
                let f = &project.flights[i];
                let track = self.tracks.edited(&f.folder, &f.edits, f.epsg());
                let changed = edits::changed(project, i, track.as_deref());
                coloured[i] && (f.state != State::Done || changed.contains(&true))
            })
            .collect();
        // flights adjusted together run together; one with a folder problem holds the others back
        let groups: Vec<Vec<usize>> = (0..count)
            .map(|i| Some(project.joint_all(i)).filter(|g| !g.is_empty()))
            .enumerate()
            .map(|(i, group)| group.unwrap_or_else(|| vec![i]))
            .collect();
        let active: Vec<bool> = groups.iter().map(|g| g.iter().any(|&j| needs[j])).collect();
        // `None` while unknown, else the lines of the run or what stops it
        let checks: Vec<Option<Result<Option<Vec<String>>, String>>> = (0..count)
            .map(|i| {
                let f = &project.flights[i];
                if !f.issues.is_empty() {
                    let all: Vec<_> = f.issues.iter().map(|&x| text::issue(lang, x)).collect();
                    return Some(Err(all.join("; ")));
                }
                if !active[i] {
                    return Some(Ok(None));
                }
                if checking {
                    return None;
                }
                let found = settings_problems(project, i, &self.files, &self.looks)?;
                let mut all: Vec<_> = found
                    .into_iter()
                    .map(|(f, p)| text::field_problem(lang, f, p))
                    .collect();
                let lines = run_lines(&mut self.tracks, project, i);
                if let Err(why) = lines {
                    all.push(text::blocked(lang, why).to_owned());
                }
                Some(match lines {
                    Ok(rows) if all.is_empty() => Ok(rows),
                    _ => Err(all.join("; ")),
                })
            })
            .collect();
        (0..count)
            .map(|i| match &checks[i] {
                Some(Err(why)) if active[i] => Fate::LeftOut(why.clone()),
                _ if !active[i] && !coloured[i] => Fate::NoColour,
                // its lines may have changed
                _ if !active[i] && loading => Fate::Checking,
                _ if !active[i] => Fate::UpToDate,
                own => {
                    let stops = groups[i]
                        .iter()
                        .find(|&&j| matches!(checks[j], Some(Err(_))));
                    match (stops, own) {
                        (Some(&j), _) => {
                            let name = &project.flights[j].name;
                            Fate::LeftOut(text::stopped_by(lang, name))
                        }
                        (None, Some(Ok(rows)))
                            if groups[i].iter().all(|&j| checks[j].is_some()) =>
                        {
                            Fate::Run(rows.clone())
                        }
                        _ => Fate::Checking,
                    }
                }
            })
            .collect()
    }

    /// The flights of the project and what "Run" would do with each.
    pub(crate) fn colour_list(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let plan = self.colour_plan();
        let Some(project) = &self.project else {
            return;
        };
        egui::ScrollArea::vertical()
            .id_salt("colour plan")
            .max_height(style::PLAN_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (f, fate) in project.flights.iter().zip(&plan) {
                    let status = match fate {
                        Fate::Run(_) => Text::PlanRun.get(lang),
                        Fate::UpToDate => Text::PlanCurrent.get(lang),
                        Fate::NoColour => Text::PlanNoColour.get(lang),
                        Fate::Checking => Text::CheckingFiles.get(lang),
                        Fate::LeftOut(why) => why,
                    };
                    let mut line = RichText::new(format!("{}: {status}", f.name)).small();
                    if matches!(fate, Fate::LeftOut(_)) {
                        line = line.color(style::WARN);
                    }
                    ui.label(line);
                }
            });
        ui.separator();
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::dialog::Kind;
    use crate::{Pending, probe};
    use rustation_gui::project::{Own, Project};
    use rustation_gui::station::Looks;
    use rustation_gui::text::Lang;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    /// A project of flights with complete folders, photos and camera files, coloured by photos.
    fn app(name: &str, flights: &[&str]) -> (App, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("rustation-plan-{name}-{}", std::process::id()));
        let mut project = Project::create(&dir.join("p"), "p").unwrap();
        for flight in flights {
            let folder = dir.join(flight);
            let photos = folder.join("EmbeddedCameraPhotos");
            let camera = folder.join("calibration").join("Camera");
            std::fs::create_dir_all(&photos).unwrap();
            std::fs::create_dir_all(&camera).unwrap();
            for file in ["a.sbg", "a.hesai", "a.ys"] {
                std::fs::write(folder.join(file), "").unwrap();
            }
            std::fs::write(photos.join("a.jpg"), "").unwrap();
            std::fs::write(camera.join("a.camera"), "").unwrap();
            project.add_flight(&folder).unwrap();
        }
        project.options.insert(Field::ColorSource, "photos".into());
        let app = App {
            project: Some(project),
            selected: Some(0),
            ..Default::default()
        };
        (app, dir)
    }

    fn look(app: &mut App) {
        let project = app.project.as_ref().unwrap();
        let found = probe::spawn(project, "", &Looks::default(), Arc::new(|| {}))
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        app.files = found.files;
        app.looks = found.looks;
        for f in &mut app.project.as_mut().unwrap().flights {
            f.issues.clone_from(&found.issues[&f.folder]);
        }
    }

    fn done(app: &mut App, i: usize) {
        let project = app.project.as_mut().unwrap();
        let used = project.effective(i);
        let with = project
            .joint(i)
            .iter()
            .map(|&j| project.flights[j].name.clone())
            .collect();
        let f = &mut project.flights[i];
        (f.state, f.used, f.used_with) = (State::Done, used, with);
    }

    fn without_colour() -> Option<Own> {
        Some(Own {
            on: true,
            values: Default::default(),
        })
    }

    fn run() -> Fate {
        Fate::Run(None)
    }

    #[test]
    fn the_project_run_takes_what_needs_colour() {
        let (mut app, dir) = app("take", &["current", "plain", "new", "off", "bad"]);
        // coloured already; finished before colour was chosen
        done(&mut app, 0);
        let project = app.project.as_mut().unwrap();
        project.options.remove(&Field::ColorSource);
        done(&mut app, 1);
        let project = app.project.as_mut().unwrap();
        project.options.insert(Field::ColorSource, "photos".into());
        project.flights[3].color = without_colour();
        std::fs::remove_file(dir.join("bad/EmbeddedCameraPhotos/a.jpg")).unwrap();
        assert_eq!(
            app.colour_plan()[2],
            Fate::Checking,
            "nothing was looked at"
        );
        look(&mut app);
        app.stale = true;
        let plan = app.colour_plan();
        assert_eq!(plan[2], Fate::Checking, "a look is due");
        assert_eq!(app.plan_blocked(&plan), Some(Text::CheckingFiles));
        app.stale = false;

        let plan = app.colour_plan();
        let why = text::field_problem(Lang::Id, Field::PhotoFolder, options::Problem::NoPhotos);
        assert_eq!(
            plan,
            [
                Fate::UpToDate,
                run(),
                run(),
                Fate::NoColour,
                Fate::LeftOut(why)
            ]
        );
        assert_eq!(app.plan_blocked(&plan), None);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_orthomosaic_colours_every_flight() {
        let (mut app, dir) = app("ortho", &["a", "b", "own"]);
        let [all, own] = ["all.tif", "own.tif"].map(|name| {
            let file = dir.join(name);
            std::fs::write(&file, "").unwrap();
            file.to_str().unwrap().to_owned()
        });
        let ortho = |file: &str| {
            options::Values::from([
                (Field::ColorSource, "ortho".into()),
                (Field::OrthoFile, file.to_owned()),
            ])
        };
        let project = app.project.as_mut().unwrap();
        // done with photos before the orthomosaic was chosen
        let used = project.effective(0);
        (project.flights[0].state, project.flights[0].used) = (State::Done, used);
        project.options.extend(ortho(&all));
        project.flights[2].color = Some(Own {
            on: true,
            values: ortho(&own),
        });
        look(&mut app);
        assert_eq!(app.colour_plan(), [run(), run(), run()]);
        let project = app.project.as_ref().unwrap();
        for (i, file) in [&all, &all, &own].into_iter().enumerate() {
            let args = options::process_args(&project.effective(i));
            let at = args.iter().position(|a| a == "--ortho").unwrap();
            assert_eq!(args[at + 1], file.as_str(), "flight {i}");
        }

        std::fs::remove_file(&own).unwrap();
        look(&mut app);
        let plan = app.colour_plan();
        assert_eq!(plan[..2], [run(), run()]);
        assert!(matches!(plan[2], Fate::LeftOut(_)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_joint_group_runs_whole_or_not_at_all() {
        let (mut app, dir) = app("joint", &["a", "b", "c"]);
        let project = app.project.as_mut().unwrap();
        project.options.insert(Field::Adjust, "yes".into());
        for i in 0..3 {
            done(&mut app, i);
        }
        look(&mut app);
        let plan = app.colour_plan();
        assert_eq!(plan, [Fate::UpToDate, Fate::UpToDate, Fate::UpToDate]);
        assert_eq!(app.plan_blocked(&plan), Some(Text::AllCurrent));

        app.project.as_mut().unwrap().flights[1].state = State::Failed;
        assert_eq!(app.colour_plan(), [run(), run(), run()]);

        std::fs::remove_file(dir.join("c/calibration/Camera/a.camera")).unwrap();
        look(&mut app);
        let plan = app.colour_plan();
        let stopped = Fate::LeftOut(text::stopped_by(Lang::Id, "c"));
        assert_eq!(plan[0], stopped);
        assert_eq!(plan[1], stopped);
        assert!(
            matches!(&plan[2], Fate::LeftOut(why) if *why != text::stopped_by(Lang::Id, "c")),
            "c names its own problem: {plan:?}"
        );
        assert_eq!(app.plan_blocked(&plan), Some(Text::NothingCanRun));

        // a folder problem holds the group back as well
        std::fs::write(dir.join("c/calibration/Camera/a.camera"), "").unwrap();
        std::fs::remove_file(dir.join("c/a.hesai")).unwrap();
        look(&mut app);
        let plan = app.colour_plan();
        assert_eq!(
            plan[..2],
            [stopped, Fate::LeftOut(text::stopped_by(Lang::Id, "c"))]
        );
        assert!(matches!(plan[2], Fate::LeftOut(_)));

        // but nothing is wrong with results that need no run
        app.project.as_mut().unwrap().flights[1].state = State::Done;
        let plan = app.colour_plan();
        assert_eq!(plan, [Fate::UpToDate, Fate::UpToDate, Fate::UpToDate]);
        assert_eq!(app.plan_blocked(&plan), Some(Text::AllCurrent));

        // while tracks are read, changed lines are not known yet
        let folders = [dir.join("a")];
        let wake: rustation_gui::job::Wake = Arc::new(|| {});
        app.tracks.sync(folders.iter().map(PathBuf::as_path), &wake);
        assert_eq!(app.colour_plan()[0], Fate::Checking);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_to_run_and_the_selection_of_a_run() {
        let (mut app, dir) = app("none", &["a", "b", "c"]);
        app.project.as_mut().unwrap().options.clear();
        look(&mut app);
        let plan = app.colour_plan();
        assert_eq!(app.plan_blocked(&plan), Some(Text::ChooseColour));
        assert_eq!(app.plan_blocked(&[]), Some(Text::NoFlights));

        app.open_dialog(Kind::Colour, egui::Id::unique("from"));
        app.close_dialog();
        app.run_colour(None);
        assert_eq!(
            (app.selected, app.pending),
            (Some(0), Some(Pending::Colour))
        );
        app.show_colour(&[0, 2]);
        assert_eq!(app.selected, Some(0));
        app.show_colour(&[1, 2]);
        assert_eq!(app.selected, Some(1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn process_still_stops_at_one_incomplete_flight() {
        let (mut app, dir) = app("process", &["a", "b"]);
        std::fs::remove_file(dir.join("b/EmbeddedCameraPhotos/a.jpg")).unwrap();
        look(&mut app);
        for what in [Pending::Waiting, Pending::Again(1)] {
            app.notice = None;
            app.process(&egui::Context::default(), what);
            let (title, detail) = app.notice.as_ref().unwrap();
            assert_eq!(*title, Text::SettingsIncomplete);
            assert!(detail.starts_with("b: "), "{detail}");
            assert!(app.batch.is_none() && app.pending.is_none());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_list_says_each_fate_in_both_languages() {
        for text in [
            Text::PlanRun,
            Text::PlanCurrent,
            Text::PlanNoColour,
            Text::AllCurrent,
            Text::NothingCanRun,
        ] {
            assert_ne!(text.get(Lang::Id), text.get(Lang::En));
        }
    }
}
