//! The copy of the site on disk: the files, each named by its contents, and two
//! lists of which address has which. One list is the site as last built, and the
//! other as last published.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Input, LAST_FETCHED, Site, fingerprint, rules};
use crate::disk;
use crate::records::{Checks, Folder};

/// Which address has which file.
pub type List = BTreeMap<String, String>;

/// Where the saved site is.
#[derive(Clone, Debug)]
pub struct Saved(PathBuf);

/// What the pages were last built from.
#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct Source {
    /// The program, because the code behind any page may have changed.
    program: String,
    /// The fingerprints of the records.
    records: BTreeMap<String, String>,
}

/// What a build changed.
#[derive(Debug, PartialEq, Eq)]
pub struct Built {
    /// Whether the pages were built, or only the last check times.
    pub pages: bool,
    /// The addresses that are new, different or gone.
    pub changed: Vec<String>,
}

impl Saved {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Brings the copy up to date with the records. If they and the program are
    /// the same as last time, only the last check times can differ.
    pub fn build(&self, folder: &Folder, program: &str) -> Result<Built, String> {
        let input = Input::read(folder)?;
        let source = Source::new(&input, program);
        let old = self.built()?;
        let same = old.is_some()
            && disk::read_json(&self.path("built-from.json"))?.as_ref() == Some(&source);
        let old = old.unwrap_or_default();
        let checks = folder.checks()?;
        let new = if same {
            let mut list = old.clone();
            self.add(&mut list, &last_fetched_only(&checks))?;
            list
        } else {
            let mut site = super::pages(&input)?;
            let rules = rules::files(&site)?;
            site.files.extend(rules);
            site.files.extend(last_fetched_only(&checks).files);
            let mut list = List::new();
            self.add(&mut list, &site)?;
            list
        };
        let changed = differences(&old, &new);
        if !changed.is_empty() {
            disk::replace_json(&self.path("built.json"), &new)?;
        }
        if !same {
            // Last, so a build that stops partway is done again.
            disk::replace_json(&self.path("built-from.json"), &source)?;
        }
        self.remove_unused()?;
        Ok(Built {
            pages: !same,
            changed,
        })
    }

    /// The site as last built, if it has been.
    pub fn built(&self) -> Result<Option<List>, String> {
        disk::read_json(&self.path("built.json"))
    }

    /// The site as last published, if it has been.
    pub fn published(&self) -> Result<Option<List>, String> {
        disk::read_json(&self.path("published.json"))
    }

    /// Records that Cloudflare has a list's files.
    pub fn set_published(&self, list: &List) -> Result<(), String> {
        disk::replace_json(&self.path("published.json"), list)
    }

    /// A file's contents, by its name in a list.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let path = self.file(name);
        fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))
    }

    /// Writes a site's files, and puts them on a list.
    fn add(&self, list: &mut List, site: &Site) -> Result<(), String> {
        for (address, file) in &site.files {
            let name = format!("{}.{}", fingerprint(&file.body), file.kind.extension());
            if !self.file(&name).exists() {
                disk::replace(&self.file(&name), &file.body)?;
            }
            list.insert(address.clone(), name);
        }
        Ok(())
    }

    /// Removes files that neither list has.
    fn remove_unused(&self) -> Result<(), String> {
        let built = self.built()?.unwrap_or_default();
        let published = self.published()?.unwrap_or_default();
        let used: BTreeSet<_> = built.values().chain(published.values()).collect();
        let folder = self.path("files");
        let remove = || -> std::io::Result<()> {
            for entry in fs::read_dir(&folder)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if !used.contains(&name) {
                    fs::remove_file(entry.path())?;
                }
            }
            Ok(())
        };
        remove().map_err(|error| format!("clean up {}: {error}", folder.display()))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path("files").join(name)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Source {
    fn new(input: &Input, program: &str) -> Self {
        let json = |value: Result<Vec<u8>, _>| fingerprint(&value.expect("records are plain data"));
        let mut records =
            BTreeMap::from([("teams".into(), json(serde_json::to_vec(&input.teams)))]);
        for (key, stage) in &input.stages {
            records.insert(key.clone(), json(serde_json::to_vec(stage)));
        }
        Self {
            program: program.into(),
            records,
        }
    }
}

fn last_fetched_only(checks: &Checks) -> Site {
    Site {
        files: [(LAST_FETCHED.into(), super::last_fetched(checks))].into(),
        ..Site::default()
    }
}

/// The addresses that two lists don't agree on.
pub fn differences(old: &List, new: &List) -> Vec<String> {
    let addresses: BTreeSet<_> = old.keys().chain(new.keys()).collect();
    addresses
        .into_iter()
        .filter(|address| old.get(*address) != new.get(*address))
        .cloned()
        .collect()
}
