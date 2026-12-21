use rustation_gnss::Rtklib;

/// RTKLIB for the test, or `None` to skip. `RUSTATION_REQUIRE_RTKLIB=1` turns a skip into a failure.
pub fn rtklib() -> Option<Rtklib> {
    match Rtklib::locate() {
        Ok(r) => Some(r),
        Err(e) => {
            assert!(
                !std::env::var("RUSTATION_REQUIRE_RTKLIB").is_ok_and(|v| v == "1"),
                "RTKLIB required but not found: {e}"
            );
            println!("skip: RTKLIB not available");
            None
        }
    }
}

/// Empty scratch folder under the system temp dir, unique per test.
pub fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("rustation-gnss-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
