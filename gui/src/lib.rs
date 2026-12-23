//! Desktop application: logic independent of egui, plus the theme (`style`) and the 3D viewer
//! (`viewer`). The screens are in `main.rs`. See `SPEC.md`.

pub mod calib_view;
pub mod edits;
pub mod file_type;
pub mod flights;
pub mod job;
pub mod open;
pub mod options;
pub mod probe;
pub mod project;
pub mod settings;
pub mod station;
pub mod strip_report;
pub mod style;
#[cfg(test)]
mod testfiles;
pub mod text;
pub mod tolerance;
pub mod track;
pub mod viewer;
pub mod yaml;
