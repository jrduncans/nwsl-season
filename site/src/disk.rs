//! Files that are replaced whole, so a crash never leaves half of one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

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
        file.sync_all()?;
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
