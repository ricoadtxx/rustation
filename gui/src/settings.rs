//! Per-user settings.

use crate::options::{Field, Values};
use crate::text::Lang;
use crate::yaml::{self, FileError};
use std::path::{Path, PathBuf};
use yaml_rust2::yaml::Hash;

const MAX_RECENT: usize = 10;
/// What [`Settings::calibration`] can hold.
const CALIBRATION: [Field; 2] = [Field::CalibFolder, Field::CameraFolder];

#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    pub lang: Lang,
    /// Folder of the RTKLIB tools, empty for the pipeline's own search.
    pub rtklib: String,
    /// Project folders, newest first.
    pub recent: Vec<String>,
    /// Folders searched for past flights.
    pub data_folders: Vec<String>,
    /// Calibration files chosen without a project: a new project starts with them.
    pub calibration: Values,
}

impl Settings {
    /// `%APPDATA%\RUSTATION\settings.yaml`, elsewhere `$XDG_CONFIG_HOME` or `~/.config`.
    pub fn default_path() -> Option<PathBuf> {
        let var = |k| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let base = if cfg!(windows) {
            var("APPDATA")?
        } else {
            var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))?
        };
        Some(base.join("RUSTATION").join("settings.yaml"))
    }

    /// A missing file gives the defaults; a bad one is an error and is kept as `.bad`.
    pub fn load(path: &Path) -> Result<Self, FileError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::parse(path).inspect_err(|_| {
            // The next save overwrites the file, so keep what the user had.
            let _ = std::fs::copy(path, path.with_extension("bad"));
        })
    }

    fn parse(path: &Path) -> Result<Self, FileError> {
        let h = yaml::read(path)?;
        let text = |k| yaml::get(&h, k).and_then(|v| v.as_str());
        Ok(Self {
            lang: text("language")
                .and_then(Lang::from_code)
                .unwrap_or_default(),
            rtklib: text("rtklib").unwrap_or_default().to_owned(),
            recent: yaml::string_list(&h, "recent")
                .ok_or_else(|| yaml::error(path, "recent: expected a list of strings"))?,
            data_folders: yaml::string_list(&h, "data_folders")
                .ok_or_else(|| yaml::error(path, "data_folders: expected a list of strings"))?,
            calibration: CALIBRATION
                .into_iter()
                .filter_map(|f| Some((f, text(f.key())?.to_owned())))
                .collect(),
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), FileError> {
        let mut h = Hash::new();
        yaml::put(&mut h, "language", yaml::string(self.lang.code()));
        yaml::put(&mut h, "rtklib", yaml::string(&self.rtklib));
        yaml::put(&mut h, "recent", yaml::strings(&self.recent));
        yaml::put(&mut h, "data_folders", yaml::strings(&self.data_folders));
        for (field, path) in &self.calibration {
            yaml::put(&mut h, field.key(), yaml::string(path));
        }
        yaml::write(path, h)
    }

    pub fn remember(&mut self, project: &str) {
        self.recent.retain(|p| p != project);
        self.recent.insert(0, project.to_owned());
        self.recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_defaults_and_bad_file() {
        let dir = std::env::temp_dir().join(format!("rustation-settings-{}", std::process::id()));
        let path = dir.join("sub").join("settings.yaml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        assert_eq!(Settings::default().lang, Lang::Id);
        let mut s = Settings {
            lang: Lang::En,
            rtklib: r"C:\Alat Bantu\rtklib é".into(),
            recent: vec![],
            data_folders: vec![r"D:\data é: #1".into()],
            calibration: CALIBRATION.map(|f| (f, r"D:\kal é: #1".into())).into(),
        };
        for i in 0..12 {
            s.remember(&format!(r"D:\proyek {i}: #1"));
        }
        s.remember(r"D:\proyek 5: #1");
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], r"D:\proyek 5: #1");
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
        // a file from before data folders existed
        std::fs::write(&path, "language: \"en\"\nrecent: []\n").unwrap();
        assert_eq!(
            Settings::load(&path).unwrap().data_folders,
            Vec::<String>::new()
        );
        std::fs::write(&path, "data_folders: 3\n").unwrap();
        assert!(Settings::load(&path).is_err());
        std::fs::write(&path, "recent: 3\n").unwrap();
        assert!(Settings::load(&path).is_err());
        assert!(path.with_extension("bad").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
