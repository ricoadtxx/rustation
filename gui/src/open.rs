//! Opens a file with the program the system uses for it.

use std::path::Path;
use std::process::{Command, Stdio};

/// The command that opens `path`; no shell, so the path is never parsed.
pub fn command(path: &Path) -> Command {
    let mut cmd = if cfg!(windows) {
        let mut cmd = Command::new("rundll32");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

/// Starts the program and leaves it running.
pub fn path(path: &Path) -> std::io::Result<()> {
    let mut child = command(path).spawn()?;
    // only to reap it
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_is_one_argument() {
        let path = Path::new("a b, & c.html");
        assert_eq!(command(path).get_args().last(), Some(path.as_os_str()));
    }
}
