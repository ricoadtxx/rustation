//! Defensive YAML reading and atomic writing for the files this application owns.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use yaml_rust2::parser::Parser;
use yaml_rust2::yaml::Hash;
use yaml_rust2::{Event, Yaml, YamlLoader};

const MAX_BYTES: u64 = 4 << 20;
const MAX_DEPTH: usize = 8;

/// Why; the application's own reasons are typed so they can be translated.
#[derive(Debug, PartialEq)]
pub enum Reason {
    NotFullPath,
    NotUnicode,
    ProjectExists,
    ProjectVersion,
    NoProject,
    /// A key of the file is missing or has the wrong type.
    BadKey(String),
    /// The text would not load back as written, or is too large to load.
    NotStorable,
    /// From the file system or the YAML reader, in English.
    Other(String),
}

/// A file of this application could not be read or written.
#[derive(Debug)]
pub struct FileError {
    pub path: PathBuf,
    pub reason: Reason,
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.path.display())?;
        match &self.reason {
            Reason::NotFullPath => f.write_str("not a full path"),
            Reason::NotUnicode => f.write_str("the path is not valid Unicode"),
            Reason::ProjectExists => f.write_str("a project already exists here"),
            Reason::ProjectVersion => f.write_str("unsupported project version"),
            Reason::NoProject => f.write_str("no RUSTATION project here"),
            Reason::BadKey(k) => write!(f, "{k}: missing or wrong type"),
            Reason::NotStorable => f.write_str("a text or the size of the file cannot be stored"),
            Reason::Other(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for FileError {}

pub(crate) fn error(path: &Path, reason: impl fmt::Display) -> FileError {
    fail(path, Reason::Other(reason.to_string()))
}

pub(crate) fn fail(path: &Path, reason: Reason) -> FileError {
    FileError {
        path: path.to_owned(),
        reason,
    }
}

fn parse(src: &str) -> Result<Yaml, &'static str> {
    // Aliases expand exponentially and deep nesting overflows the loader's stack,
    // so both are refused on the event stream, before loading.
    let mut parser = Parser::new_from_str(src);
    let mut depth = 0usize;
    loop {
        match parser.next_token().map_err(|_| "invalid YAML")?.0 {
            Event::Alias(_) => return Err("YAML aliases are not supported"),
            Event::SequenceStart(..) | Event::MappingStart(..) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err("YAML nested too deeply");
                }
            }
            Event::SequenceEnd | Event::MappingEnd => depth = depth.saturating_sub(1),
            Event::StreamEnd => break,
            _ => {}
        }
    }
    let mut docs = YamlLoader::load_from_str(src).map_err(|_| "invalid YAML")?;
    match (docs.pop(), docs.is_empty()) {
        (Some(doc), true) => Ok(doc),
        _ => Err("expected exactly one YAML document"),
    }
}

/// The top-level mapping of the file.
pub(crate) fn read(path: &Path) -> Result<Hash, FileError> {
    let len = std::fs::metadata(path).map_err(|e| error(path, e))?.len();
    if len > MAX_BYTES {
        return Err(error(path, "file too large"));
    }
    let src = std::fs::read_to_string(path).map_err(|e| error(path, e))?;
    match parse(&src).map_err(|e| error(path, e))? {
        Yaml::Hash(h) => Ok(h),
        _ => Err(error(path, "expected a mapping")),
    }
}

/// What a file that may be ours holds.
pub(crate) enum Content {
    Doc(Yaml),
    /// Text that is not YAML and has nothing of ours.
    Foreign,
    /// Too large, empty, or a YAML file with a `version` that does not parse.
    Damaged(FileError),
}

/// `Err` only when the file system refuses (locked, not downloaded, gone).
pub(crate) fn inspect(path: &Path) -> Result<Content, FileError> {
    let damaged = |why: &str| Ok(Content::Damaged(error(path, why)));
    if std::fs::metadata(path).map_err(|e| error(path, e))?.len() > MAX_BYTES {
        return damaged("file too large");
    }
    let bytes = std::fs::read(path).map_err(|e| error(path, e))?;
    let text = String::from_utf8_lossy(&bytes);
    if text.trim().is_empty() || text.contains('\0') {
        return damaged("the file is empty or holds no text");
    }
    let parsed = std::str::from_utf8(&bytes)
        .map_err(|_| "not UTF-8 text")
        .and_then(parse);
    match parsed {
        Ok(doc) => Ok(Content::Doc(doc)),
        Err(why) if text.lines().any(|l| l.starts_with("version:")) => damaged(why),
        Err(_) => Ok(Content::Foreign),
    }
}

/// A value on one line, in YAML flow style with every string double-quoted: the emitter of
/// `yaml-rust2` leaves strings such as `0o17` plain, and they load back as numbers.
fn flow(v: &Yaml, out: &mut String) {
    let list = |out: &mut String, open, close, items: &mut dyn Iterator<Item = String>| {
        out.push(open);
        out.push_str(&items.collect::<Vec<_>>().join(", "));
        out.push(close);
    };
    let one = |v: &Yaml| {
        let mut out = String::new();
        flow(v, &mut out);
        out
    };
    match v {
        Yaml::String(s) => {
            out.push('"');
            for c in s.chars() {
                match c {
                    '"' | '\\' => out.extend(['\\', c]),
                    c if c.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
                    c => out.push(c),
                }
            }
            out.push('"');
        }
        Yaml::Integer(i) => out.push_str(&i.to_string()),
        Yaml::Boolean(b) => out.push_str(&b.to_string()),
        Yaml::Array(a) => list(out, '[', ']', &mut a.iter().map(one)),
        Yaml::Hash(h) => list(
            out,
            '{',
            '}',
            &mut h.iter().map(|(k, v)| format!("{}: {}", one(k), one(v))),
        ),
        // not written by this application; the read-back check refuses it
        _ => out.push('~'),
    }
}

/// One line per top-level key, and one per item of a top-level list.
fn emit(map: &Hash) -> String {
    let mut out = String::new();
    for (key, value) in map {
        out.push_str(key.as_str().unwrap_or_default());
        out.push(':');
        match value {
            Yaml::Array(a) if !a.is_empty() => {
                for item in a {
                    out.push_str("\n  - ");
                    flow(item, &mut out);
                }
            }
            v => {
                out.push(' ');
                flow(v, &mut out);
            }
        }
        out.push('\n');
    }
    out
}

/// Writes through a temporary file, so a crash never leaves a half-written one. Nothing is
/// touched unless the text loads back as the same values.
pub(crate) fn write(path: &Path, map: Hash) -> Result<(), FileError> {
    let out = emit(&map);
    if out.len() as u64 > MAX_BYTES || parse(&out) != Ok(Yaml::Hash(map)) {
        return Err(fail(path, Reason::NotStorable));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| error(path, e))?;
    }
    let (tmp, file) = temp_file(path).map_err(|e| error(path, e))?;
    let written = {
        let mut file = file;
        file.write_all(out.as_bytes())
            .and_then(|()| file.sync_all())
    };
    written
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            error(path, e)
        })
}

/// A new file next to `path`, under a name no user's file has; never an existing one, so what a
/// crash left behind is passed over.
fn temp_file(path: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut tries = 0;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!("{name}.{}-{n}.rustation-tmp", std::process::id()));
        match std::fs::File::create_new(&tmp) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 1000 => tries += 1,
            done => return done.map(|file| (tmp, file)),
        }
    }
}

pub(crate) fn get<'a>(h: &'a Hash, key: &str) -> Option<&'a Yaml> {
    h.get(&Yaml::String(key.to_owned()))
}

pub(crate) fn put(h: &mut Hash, key: &str, value: Yaml) {
    h.insert(Yaml::String(key.to_owned()), value);
}

pub(crate) fn string(s: &str) -> Yaml {
    Yaml::String(s.to_owned())
}

pub(crate) fn strings(list: &[String]) -> Yaml {
    Yaml::Array(list.iter().map(|s| string(s)).collect())
}

/// Missing key: empty list. Anything but a list of strings: `None`.
pub(crate) fn string_list(h: &Hash, key: &str) -> Option<Vec<String>> {
    match get(h, key) {
        None => Some(Vec::new()),
        Some(Yaml::Array(a)) => a.iter().map(|v| v.as_str().map(str::to_owned)).collect(),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_leaves_other_files_alone() {
        let dir = crate::project::tests::temp("tmpname");
        let file = dir.join("a.rstn");
        let users = dir.join("a.tmp");
        std::fs::write(&users, "mine").unwrap();
        // a leftover of a crash does not block saving
        let n = 0..50;
        for i in n {
            let left = format!("a.rstn.{}-{i}.rustation-tmp", std::process::id());
            std::fs::write(dir.join(left), "half").unwrap();
        }
        let mut map = Hash::new();
        put(&mut map, "version", Yaml::Integer(2));
        write(&file, map.clone()).unwrap();
        assert_eq!(std::fs::read_to_string(&users).unwrap(), "mine");
        assert_eq!(read(&file).unwrap(), map);
        // a failed rename removes the temporary file
        let held = dir.join("folder.rstn");
        std::fs::create_dir(&held).unwrap();
        let count = || std::fs::read_dir(&dir).unwrap().count();
        let before = count();
        assert!(write(&held, map).is_err());
        assert_eq!(count(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_string_loads_back_and_a_refused_write_keeps_the_old_file() {
        let dir = std::env::temp_dir().join(format!("rustation-yaml-{}", std::process::id()));
        let path = dir.join("a.yaml");
        let nasty = [
            "0o17",
            "+-5",
            "0x1F",
            "true",
            "~",
            "null",
            "1e3",
            "-",
            "",
            " a ",
            "a: b #c",
            "[x]",
            "\"q\" \\n",
            "tab\there\r\n",
            "\u{1b}[0m\u{85}\u{2028}é測",
            "&a",
            "*a",
            "---",
        ];
        let mut map = Hash::new();
        put(&mut map, "version", Yaml::Integer(2));
        put(&mut map, "list", Yaml::Array(nasty.map(string).to_vec()));
        put(&mut map, "empty", Yaml::Array(Vec::new()));
        put(&mut map, "map", Yaml::Hash(Hash::new()));
        for (i, s) in nasty.iter().enumerate() {
            put(&mut map, &format!("k{i}"), string(s));
        }
        write(&path, map.clone()).unwrap();
        assert_eq!(read(&path).unwrap(), map);

        put(&mut map, "big", string(&"x".repeat(MAX_BYTES as usize)));
        assert_eq!(write(&path, map).unwrap_err().reason, Reason::NotStorable);
        assert!(read(&path).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
