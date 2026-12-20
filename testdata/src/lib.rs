//! Paths to flight data kept outside git (AGENTS.md §9). Use as a dev-dependency only.

use std::path::PathBuf;

/// Folder holding the sample flights (`data/` of the repo on a dev machine).
pub const DATA_ENV: &str = "RUSTATION_DATA";
/// Set to `1` to turn missing data into a test failure instead of a skip.
pub const REQUIRE_ENV: &str = "RUSTATION_REQUIRE_DATA";

/// Path of `rel` (e.g. `"sample2/YS-20261219-023708.sbg"`) inside `RUSTATION_DATA`,
/// or `None` when the data is not available, so the caller can skip.
///
/// # Panics
/// When the file is missing and `RUSTATION_REQUIRE_DATA=1`, so a test cannot skip silently.
pub fn data_file(rel: &str) -> Option<PathBuf> {
    resolve(
        std::env::var_os(DATA_ENV).map(PathBuf::from),
        std::env::var(REQUIRE_ENV).is_ok_and(|v| v == "1"),
        rel,
    )
}

fn resolve(root: Option<PathBuf>, require: bool, rel: &str) -> Option<PathBuf> {
    let found = root.as_ref().map(|r| r.join(rel)).filter(|p| p.is_file());
    if found.is_none() && require {
        panic!("test data {rel:?} not found ({DATA_ENV}={root:?}) and {REQUIRE_ENV}=1");
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_root(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustation-testdata-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("sample1")).unwrap();
        fs::write(dir.join("sample1/present.bin"), b"x").unwrap();
        dir
    }

    #[test]
    fn no_root_means_skip() {
        assert_eq!(resolve(None, false, "sample1/present.bin"), None);
    }

    #[test]
    fn present_file_is_found() {
        let root = temp_root("present");
        assert_eq!(
            resolve(Some(root.clone()), true, "sample1/present.bin"),
            Some(root.join("sample1/present.bin"))
        );
    }

    #[test]
    fn missing_file_means_skip() {
        let root = temp_root("missing");
        assert_eq!(resolve(Some(root), false, "sample1/absent.bin"), None);
    }

    #[test]
    fn a_directory_is_not_a_file() {
        let root = temp_root("dir");
        assert_eq!(resolve(Some(root), false, "sample1"), None);
    }

    #[test]
    #[should_panic(expected = "RUSTATION_REQUIRE_DATA=1")]
    fn required_and_missing_fails() {
        let root = temp_root("required");
        resolve(Some(root), true, "sample1/absent.bin");
    }

    #[test]
    #[should_panic(expected = "RUSTATION_REQUIRE_DATA=1")]
    fn required_without_root_fails() {
        resolve(None, true, "sample1/present.bin");
    }
}
