//! The copy of the site on disk: the files, each named by its contents, and two
//! lists of which address has which. One list is the site as last built, and the
//! other as last published.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{File, Input, LAST_FETCHED, fingerprint, last_fetched};
use crate::catalog::Stage;
use crate::disk;
use crate::records::Folder;

/// Which address has which file.
pub type List = BTreeMap<String, String>;

/// Where the saved site is.
#[derive(Clone, Debug)]
pub struct Saved(PathBuf);

/// What the pages were last drawn from. Losing this only means drawing them all
/// again.
#[derive(Serialize, Deserialize, Default, PartialEq, Debug)]
struct Drawn {
    /// The program, because the code behind any page may have changed.
    program: String,
    /// By address.
    pages: BTreeMap<String, DrawnPage>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct DrawnPage {
    /// The fingerprint of the facts it was given.
    given: String,
    /// The name of the file that came out.
    file: String,
}

/// What a build changed.
#[derive(Debug, PartialEq, Eq)]
pub struct Built {
    /// The pages that were drawn, because what they were given changed.
    pub drawn: Vec<String>,
    /// The addresses that are new, different or gone.
    pub changed: Vec<String>,
}

impl Saved {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Brings the copy up to date with the records. It draws only the pages that
    /// were given something new, or all of them for a new program.
    pub fn build(
        &self,
        folder: &Folder,
        stages: &'static [Stage],
        program: &str,
    ) -> Result<Built, String> {
        let input = Input::read(folder, stages)?;
        let plan = super::plan(&input)?;
        let last: Option<Drawn> = disk::read_json(&self.path("drawn.json"))?;
        let last = last.unwrap_or_default();

        let mut files = plan.files_and_rules()?;
        files.insert(LAST_FETCHED.into(), last_fetched(&folder.checks()?, &input));
        let mut pages = BTreeMap::new();
        let mut drawn = Vec::new();
        for (address, page) in plan.pages {
            let before = last.pages.get(&address);
            let before = before.filter(|old| last.program == program && old.given == page.given);
            let page = if let Some(page) = before {
                page.clone()
            } else {
                let given = page.given.clone();
                let file = page.draw(&address)?;
                let name = name(&file);
                files.insert(address.clone(), file);
                drawn.push(address.clone());
                DrawnPage { given, file: name }
            };
            pages.insert(address, page);
        }

        // Nothing is written until all of it is drawn.
        let mut new: List = pages
            .iter()
            .map(|(address, page)| (address.clone(), page.file.clone()))
            .collect();
        for (address, file) in files {
            let name = name(&file);
            if !self.file(&name).exists() {
                disk::replace(&self.file(&name), &file.body)?;
            }
            new.insert(address, name);
        }
        let old = self.built()?.unwrap_or_default();
        let changed = differences(&old, &new);
        if !changed.is_empty() {
            disk::replace_json(&self.path("built.json"), &new)?;
        }
        let now = Drawn {
            program: program.into(),
            pages,
        };
        if now != last {
            disk::replace_json(&self.path("drawn.json"), &now)?;
        }
        // Last, so that a build that stops partway still has the files that
        // drawn.json names.
        self.remove_unused()?;
        Ok(Built { drawn, changed })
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

/// A file's name on disk, from its contents.
fn name(file: &File) -> String {
    format!("{}.{}", fingerprint(&file.body), file.kind.extension())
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
