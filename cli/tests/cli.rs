use std::process::Command;

fn rustation(arg: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rustation"))
        .arg(arg)
        .output()
        .expect("run rustation")
}

#[test]
fn version_prints_package_version() {
    let out = rustation("--version");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stdout.trim(),
        format!("rustation {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_argument_fails_with_usage() {
    let out = rustation("--no-such-flag");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage:"));
}
