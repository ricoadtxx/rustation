//! Defensive YAML reading and atomic writing for the files this application owns.

use std::fmt;
use std::path::{Path, PathBuf};
use yaml_rust2::parser::Parser;
use yaml_rust2::yaml::Hash;
use yaml_rust2::{Event, Yaml, YamlEmitter, YamlLoader};

const MAX_BYTES: u64 = 4 << 20;
const MAX_DEPTH: usize = 8;

/// A file of this application could not be read or written.
#[derive(Debug)]
pub struct FileError {
    pub path: PathBuf,
    pub reason: String,
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.reason)
    }
}

impl std::error::Error for FileError {}

pub(crate) fn error(path: &Path, reason: impl fmt::Display) -> FileError {
    FileError {
        path: path.to_owned(),
        reason: reason.to_string(),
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

/// Writes through a temporary file, so a crash never leaves a half-written one.
pub(crate) fn write(path: &Path, map: Hash) -> Result<(), FileError> {
    let mut out = String::new();
    YamlEmitter::new(&mut out)
        .dump(&Yaml::Hash(map))
        .map_err(|e| error(path, e))?;
    out.push('\n');
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| error(path, e))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, out).map_err(|e| error(path, e))?;
    std::fs::rename(&tmp, path).map_err(|e| error(path, e))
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
