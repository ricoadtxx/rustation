//! Windows: opening a `.rstn` file starts this application (ADR-016). Per user, without admin
//! rights, through `reg.exe`; a failure only means that a double click does not work.
// elsewhere only the tests use the decision
#![cfg_attr(not(windows), allow(dead_code))]

use crate::project::EXTENSION;
use std::collections::BTreeMap;

const PROG_ID: &str = "RUSTATION.Project";
const FRIENDLY: &str = "RUSTATION project";
/// Set to leave the registry alone (checks of the built application).
#[cfg(windows)]
const OPT_OUT: &str = "RUSTATION_NO_FILE_TYPE";
const USER_CLASSES: &str = r"HKEY_CURRENT_USER\Software\Classes";
/// Read itself: in the merged `HKEY_CLASSES_ROOT` an empty user default hides the machine's.
const MACHINE_CLASSES: &str = r"HKEY_LOCAL_MACHINE\Software\Classes";

/// The values of exported keys, by key and value name, both lower case; "" is the default value.
/// A value that is not a string reads as "?": set, by someone else.
type Values = BTreeMap<(String, String), String>;

/// One string value to write under `HKCU\Software\Classes`.
#[derive(Debug, PartialEq)]
struct Write {
    key: String,
    /// "" for the default value.
    name: &'static str,
    data: String,
}

/// Reads the text of `reg export`, which does not depend on the display language.
fn parse(text: &str, values: &mut Values) {
    // a quoted string with `\\` and `\"`, and the length it took
    let quoted = |s: &str| -> Option<(String, usize)> {
        let mut out = String::new();
        let mut chars = s.strip_prefix('"')?.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Some((out, i + 2)),
                '\\' => out.push(chars.next()?.1),
                c => out.push(c),
            }
        }
        None
    };
    let mut key = String::new();
    for line in text.lines() {
        if let Some(k) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            key = k.to_lowercase();
            continue;
        }
        let (name, rest) = if let Some(rest) = line.strip_prefix('@') {
            (String::new(), rest)
        } else if let Some((name, used)) = quoted(line) {
            (name.to_lowercase(), &line[used..])
        } else {
            continue;
        };
        if let Some(data) = rest.strip_prefix('=') {
            let data = quoted(data).map_or_else(|| "?".to_owned(), |q| q.0);
            values.insert((key.clone(), name), data);
        }
    }
}

/// What has to be written so that the extension opens with `exe`; empty when all is right.
fn plan(exe: &str, found: &Values) -> Vec<Write> {
    let get = |key: &str, name: &str| {
        found
            .get(&(key.to_lowercase(), name.to_lowercase()))
            .map(String::as_str)
    };
    let dot = format!(".{EXTENSION}");
    let user = |key: &str| format!(r"{USER_CLASSES}\{key}");
    let mut writes = Vec::new();
    let mut want = |key: String, name: &'static str, data: String| {
        if get(&user(&key), name) != Some(data.as_str()) {
            writes.push(Write { key, name, data });
        }
    };
    // no DefaultIcon: the executable has no icon resource
    want(PROG_ID.to_owned(), "", FRIENDLY.to_owned());
    let command = format!("\"{exe}\" \"%1\"");
    want(format!(r"{PROG_ID}\shell\open\command"), "", command);
    want(format!(r"{dot}\OpenWithProgids"), PROG_ID, String::new());
    // the extension itself is never taken from another program
    let free = |key: String| get(&key, "").is_none_or(|v| v.is_empty() || v == PROG_ID);
    if free(user(&dot)) && free(format!(r"{MACHINE_CLASSES}\{dot}")) {
        want(dot, "", PROG_ID.to_owned());
    }
    writes
}

/// The values of the keys that are read, each given as parent and name. `exists` asks the
/// parent, so a key that is there but cannot be read is not taken for an absent one. `None`,
/// which means change nothing, when either cannot say.
fn gather(
    exists: impl Fn(&str, &str) -> Option<bool>,
    export: impl Fn(&str) -> Option<String>,
) -> Option<Values> {
    let dot = format!(".{EXTENSION}");
    let mut found = Values::new();
    for (parent, name) in [
        (USER_CLASSES, dot.as_str()),
        (USER_CLASSES, PROG_ID),
        (MACHINE_CLASSES, dot.as_str()),
    ] {
        if exists(parent, name)? {
            parse(&export(&format!(r"{parent}\{name}"))?, &mut found);
        }
    }
    Some(found)
}

#[cfg(windows)]
fn apply() -> Option<()> {
    use std::ffi::OsStr;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    let reg_exe = PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\reg.exe");
    let reg = |args: &[&OsStr]| {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new(&reg_exe)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()
            .map(|s| s.success())
    };
    let exe = std::env::current_exe().ok()?.into_os_string();
    let exe = exe.into_string().ok()?;
    let temp = std::env::temp_dir().join(format!("rustation-{}.reg", std::process::id()));
    let found = gather(
        // a search among the subkey names: it succeeds only when the name is there
        |parent, name| {
            let search = ["query", parent, "/f", name, "/k", "/e"];
            reg(&search.map(OsStr::new))
        },
        |key| {
            let out = temp.as_os_str();
            let done = reg(&["export".as_ref(), key.as_ref(), out, "/y".as_ref()])?;
            let read = done.then(|| std::fs::read(&temp).ok()).flatten();
            let _ = std::fs::remove_file(&temp);
            let units: Vec<u16> = read?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect();
            Some(String::from_utf16_lossy(&units))
        },
    )?;
    for w in plan(&exe, &found) {
        let key = format!(r"{USER_CLASSES}\{}", w.key);
        let mut args = vec!["add", &key, "/d", &w.data, "/f"];
        if w.name.is_empty() {
            args.push("/ve");
        } else {
            args.extend(["/v", w.name]);
        }
        let args: Vec<&OsStr> = args.into_iter().map(AsRef::as_ref).collect();
        reg(&args)?;
    }
    Some(())
}

/// Registers the file type on a thread of its own; never blocks or fails the application.
pub fn register() {
    #[cfg(windows)]
    if std::env::var_os(OPT_OUT).is_none() {
        std::thread::spawn(apply);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Apps é\RUSTATION\rustation-gui.exe";

    /// The registry after `writes`, as `reg export` would give it.
    fn after(writes: &[Write], found: &mut Values) {
        for w in writes {
            let key = format!(r"{USER_CLASSES}\{}", w.key).to_lowercase();
            found.insert((key, w.name.to_lowercase()), w.data.clone());
        }
    }

    fn keys(writes: &[Write]) -> Vec<&str> {
        writes.iter().map(|w| w.key.as_str()).collect()
    }

    fn default_of(classes: &str, value: &str) -> ((String, String), String) {
        let key = format!(r"{classes}\.rstn").to_lowercase();
        ((key, String::new()), value.to_owned())
    }

    #[test]
    fn nothing_set_then_already_right_then_moved() {
        let mut found = Values::new();
        let writes = plan(EXE, &found);
        let command = r"RUSTATION.Project\shell\open\command";
        let all = [PROG_ID, command, r".rstn\OpenWithProgids", ".rstn"];
        assert_eq!(keys(&writes), all);
        assert_eq!(writes[1].data, format!("\"{EXE}\" \"%1\""));
        after(&writes, &mut found);
        assert_eq!(plan(EXE, &found), []);
        assert_eq!(
            keys(&plan(r"D:\moved\rustation-gui.exe", &found)),
            [command]
        );
    }

    #[test]
    fn another_program_keeps_the_extension() {
        for classes in [USER_CLASSES, MACHINE_CLASSES] {
            let found = Values::from([default_of(classes, "Other.Editor")]);
            assert!(!keys(&plan(EXE, &found)).contains(&".rstn"), "{classes}");
        }
        // ours elsewhere, or an empty default, is not another program's
        let found = Values::from([
            default_of(MACHINE_CLASSES, PROG_ID),
            default_of(USER_CLASSES, ""),
        ]);
        assert!(keys(&plan(EXE, &found)).contains(&".rstn"));
    }

    #[test]
    fn an_empty_user_default_does_not_hide_the_machines_owner() {
        let found = Values::from([
            default_of(USER_CLASSES, ""),
            default_of(MACHINE_CLASSES, "Other.Editor"),
        ]);
        assert!(!keys(&plan(EXE, &found)).contains(&".rstn"));
    }

    #[test]
    fn a_key_that_cannot_be_read_changes_nothing() {
        let text = |key: &str| Some(format!("[{key}]\r\n@=\"Other\"\r\n"));
        let all = gather(|_, _| Some(true), text).unwrap();
        assert_eq!(all.len(), 3);
        assert!(gather(|_, _| Some(false), |_| None).unwrap().is_empty());
        assert_eq!(gather(|_, _| Some(true), |_| None), None);
        assert_eq!(gather(|_, _| None, text), None);
    }

    #[test]
    fn reads_an_export() {
        let text = "Windows Registry Editor Version 5.00\r\n\r\n\
            [HKEY_CURRENT_USER\\Software\\Classes\\RUSTATION.Project\\shell\\open\\command]\r\n\
            @=\"\\\"C:\\\\Apps é\\\\RUSTATION\\\\rustation-gui.exe\\\" \\\"%1\\\"\"\r\n\r\n\
            [HKEY_LOCAL_MACHINE\\Software\\Classes\\.rstn]\r\n@=hex(2):40,00\r\n\"Content Type\"=\"text/plain\"\r\n\
            [HKEY_CURRENT_USER\\Software\\Classes\\.rstn\\OpenWithProgids]\r\n\
            \"RUSTATION.Project\"=\"\"\r\n";
        let mut found = Values::new();
        parse(text, &mut found);
        // command and list are right; a default that is not a string is someone else's
        assert_eq!(keys(&plan(EXE, &found)), [PROG_ID]);
    }
}
