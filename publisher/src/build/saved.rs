//! The copy of the site on disk: the files, each named by its contents, and two
//! lists of which address has which. One list is the site as last built, and the
//! other as last published, with the files that were kept for pages already open.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::explore::VERSIONS;
use super::{
    File, Input, LAST_FETCHED, Plan, fingerprint, last_fetched, rules, served_at, versions,
};
use crate::catalog::Catalog;
use crate::disk;
use crate::publish::release::Retired;
use crate::records::Folder;

/// Which address has which file.
pub type List = BTreeMap<String, String>;

/// Where the site was last published. Losing this only means publishing it again.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct Live {
    pub worker: String,
    /// Cloudflare's ID, to find it in the list of the Worker's versions.
    pub version: String,
}

/// Where the saved site is.
#[derive(Clone, Debug)]
pub struct Saved(PathBuf);

/// What the pages were last drawn from. Losing this only means drawing them all
/// again.
#[derive(Serialize, Deserialize, Default, PartialEq, Debug)]
struct Drawn {
    /// The program and its catalog, because the code behind any page, or a fact that
    /// isn't among those it was given, may have changed.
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
    /// The stadiums whose time zone is a guess or unknown.
    pub unsure_zones: Vec<String>,
}

impl Saved {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Brings the copy up to date with the records. It draws only the pages that
    /// were given something new, or for a new program or catalog, all but the images
    /// whose addresses cover those. The catalog can change without a new program, when
    /// a season arrives.
    pub fn build(&self, folder: &Folder, catalog: Catalog, program: &str) -> Result<Built, String> {
        let program = &fingerprint(format!("{program} {catalog:?}").as_bytes());
        let input = Input::read(folder, catalog)?;
        let unsure_zones = input.zones.unsure().cloned().collect();
        let Plan {
            pages: planned,
            mut files,
            redirects,
        } = super::plan(&input)?;
        let last: Option<Drawn> = disk::read_json(&self.path("drawn.json"))?;
        let last = last.unwrap_or_default();

        files.insert(LAST_FETCHED.into(), last_fetched(&folder.checks()?, &input));
        let mut pages = BTreeMap::new();
        // Where each page is served, with its file's name, kind, and cache lifetime.
        let mut served = BTreeMap::new();
        let mut addresses = BTreeMap::new();
        let mut drawn = Vec::new();
        for (address, page) in planned {
            let (kind, cache) = (page.kind, page.cache);
            let before = last.pages.get(&address);
            let is_same_program = page.lasts || last.program == *program;
            let before = before.filter(|old| is_same_program && old.given == page.given);
            let page = if let Some(page) = before {
                page.clone()
            } else {
                let given = page.given.clone();
                let file = page.draw(&address)?;
                let name = name(&file);
                // Its name on disk is the fingerprint of its contents.
                if !self.file(&name).exists() {
                    disk::replace(&self.file(&name), &file.body)?;
                }
                drawn.push(address.clone());
                DrawnPage { given, file: name }
            };
            let contents = page.file.split('.').next().unwrap_or_default();
            let at = served_at(cache, &address, contents);
            addresses.insert(address.clone(), at.clone());
            served.insert(at, (page.file.clone(), kind, cache));
            pages.insert(address, page);
        }
        files.insert(VERSIONS.into(), versions(&addresses));
        let mut kinds: BTreeMap<_, _> = files
            .iter()
            .map(|(address, file)| (address.clone(), (file.kind, file.cache)))
            .collect();
        let pages_kinds = served
            .iter()
            .map(|(at, (_, kind, cache))| (at.clone(), (*kind, *cache)));
        kinds.extend(pages_kinds);
        files.extend(rules::files(&kinds, &redirects)?);

        // Nothing is written until all of it is drawn.
        let mut new: List = served
            .into_iter()
            .map(|(at, (name, _, _))| (at, name))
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
            program: program.clone(),
            pages,
        };
        if now != last {
            disk::replace_json(&self.path("drawn.json"), &now)?;
        }
        // Last, so that a build that stops partway still has the files that
        // drawn.json names.
        self.remove_unused()?;
        Ok(Built {
            drawn,
            changed,
            unsure_zones,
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

    /// Where the published list went, unless `scripts/publisher-job resume` has
    /// cleared it.
    pub fn live(&self) -> Result<Option<Live>, String> {
        disk::read_json(&self.path("live.json"))
    }

    pub fn set_live(&self, live: &Live) -> Result<(), String> {
        disk::replace_json(&self.path("live.json"), live)
    }

    /// When each file that is only on the published list was replaced.
    pub fn retired(&self) -> Result<Retired, String> {
        let retired = disk::read_json(&self.path("retired.json"))?;
        Ok(retired.unwrap_or_default())
    }

    pub fn set_retired(&self, retired: &Retired) -> Result<(), String> {
        if *retired == self.retired()? {
            return Ok(());
        }
        disk::replace_json(&self.path("retired.json"), retired)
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
