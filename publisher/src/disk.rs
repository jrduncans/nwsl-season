//! Files that are replaced whole, so a crash never leaves half of one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Whether a new file has to reach the disk before it replaces the old one, so that
/// losing power can't leave half of it.
static WAITS: AtomicBool = AtomicBool::new(true);

/// Stops waiting for the disk, for the rest of the process. Only for tests: their
/// files are temporary, and waiting took most of their time.
pub fn skip_waiting() {
    WAITS.store(false, Ordering::Relaxed);
}

/// Writes a new file beside the old one and then swaps it in.
pub fn replace(path: &Path, body: &[u8]) -> Result<(), String> {
    let write = || -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut name = path.as_os_str().to_owned();
        name.push(".new");
        let mut file = File::create(&name)?;
        file.write_all(body)?;
        if WAITS.load(Ordering::Relaxed) {
            file.sync_all()?;
        }
        fs::rename(&name, path)
    };
    write().map_err(|error| format!("write {}: {error}", path.display()))
}

/// Reads a file, or nothing if there is none.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(body) => Ok(Some(body)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    read(path)?
        .map(|body| {
            serde_json::from_slice(&body)
                .map_err(|error| format!("read {}: {error}", path.display()))
        })
        .transpose()
}

pub fn replace_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let mut body = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("write {}: {error}", path.display()))?;
    body.push(b'\n');
    replace(path, &body)
}

/// Reads a key from its `NAME=value` line in a file.
pub fn key(path: &str, name: &str) -> Result<String, String> {
    optional_key(path, name)?.ok_or_else(|| format!("{path} has no {name} line"))
}

/// The same, or nothing if the file has no such line.
pub fn optional_key(path: &str, name: &str) -> Result<Option<String>, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("read {path}: {error}"))?;
    Ok(find_key(&text, name).map(Into::into))
}

fn find_key<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(name)?.strip_prefix('='))
        .map(|key| key.trim().trim_matches(['"', '\'']))
        .find(|key| !key.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_key_from_its_line() {
        let text = "# a note\nKEY_TWO=\"def\"\nKEY=\"abc\"\n";
        assert_eq!(find_key(text, "KEY"), Some("abc"));
        assert_eq!(find_key(text, "KEY_TWO"), Some("def"));
        assert_eq!(find_key("KEY=\nOTHER=abc\n", "KEY"), None);
    }
}
