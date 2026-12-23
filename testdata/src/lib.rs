//! Paths to flight data kept outside git (AGENTS.md §9). Use as a dev-dependency only.

use std::path::PathBuf;

/// Folder holding the sample flights (`data/` of the repo on a dev machine).
pub const DATA_ENV: &str = "RUSTATION_DATA";
/// Set to `1` to turn missing data into a test failure instead of a skip.
pub const REQUIRE_ENV: &str = "RUSTATION_REQUIRE_DATA";

/// Path of `rel` (e.g. `"sample6/YS-20261219-023708.sbg"`) inside `RUSTATION_DATA`,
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

/// The only file with extension `ext` (no dot) in the folder `dir_rel` of `RUSTATION_DATA`, for
/// files whose names are not fixed (they hold serial numbers). `None` when the data is not
/// available, or when the folder holds zero or several such files, so the caller can skip.
///
/// # Panics
/// Instead of returning `None` when `RUSTATION_REQUIRE_DATA=1`. The message names only the folder
/// and the extension, never a file name.
pub fn data_file_with_ext(dir_rel: &str, ext: &str) -> Option<PathBuf> {
    resolve_ext(
        std::env::var_os(DATA_ENV).map(PathBuf::from),
        std::env::var(REQUIRE_ENV).is_ok_and(|v| v == "1"),
        dir_rel,
        ext,
    )
}

fn resolve_ext(root: Option<PathBuf>, require: bool, dir_rel: &str, ext: &str) -> Option<PathBuf> {
    let mut found = root
        .as_ref()
        .and_then(|r| std::fs::read_dir(r.join(dir_rel)).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext));
    let one = found.next().filter(|_| found.next().is_none());
    if one.is_none() && require {
        panic!(
            "exactly one *.{ext} file expected in test data folder {dir_rel:?} ({DATA_ENV} set: {}) and {REQUIRE_ENV}=1",
            root.is_some()
        );
    }
    one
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

    fn ext_root(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rustation-testdata-ext-{name}-{}",
            std::process::id()
        ));
        fs::create_dir_all(dir.join("cal")).unwrap();
        for f in files {
            fs::write(dir.join("cal").join(f), b"x").unwrap();
        }
        dir
    }

    #[test]
    fn ext_single_match_is_found() {
        let root = ext_root("single", &["a.profile", "b.txt"]);
        assert_eq!(
            resolve_ext(Some(root.clone()), true, "cal", "profile"),
            Some(root.join("cal/a.profile"))
        );
    }

    #[test]
    fn ext_zero_or_many_means_skip() {
        let root = ext_root("many", &["a.profile", "b.profile", "c.txt"]);
        assert_eq!(
            resolve_ext(Some(root.clone()), false, "cal", "profile"),
            None
        );
        assert_eq!(
            resolve_ext(Some(root.clone()), false, "cal", "camera"),
            None
        );
        assert_eq!(resolve_ext(Some(root), false, "nodir", "profile"), None);
        assert_eq!(resolve_ext(None, false, "cal", "profile"), None);
    }

    #[test]
    fn ext_required_message_has_no_file_names() {
        let root = ext_root("msg", &["secret-name.profile", "other-name.profile"]);
        let r = std::panic::catch_unwind(|| resolve_ext(Some(root), true, "cal", "profile"));
        let payload = r.unwrap_err();
        let msg = payload
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default();
        assert!(
            msg.contains("RUSTATION_REQUIRE_DATA=1")
                && msg.contains("cal")
                && msg.contains("profile")
        );
        assert!(!msg.contains("secret-name") && !msg.contains("other-name"));
    }

    #[test]
    #[should_panic(expected = "RUSTATION_REQUIRE_DATA=1")]
    fn ext_required_without_root_fails() {
        resolve_ext(None, true, "cal", "profile");
    }
}
