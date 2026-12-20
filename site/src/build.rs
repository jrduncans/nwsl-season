//! Turns records into the site's files. The same records always give the same
//! files: nothing here asks what time it is.

mod html;
mod layout;
pub mod rules;
pub mod saved;
mod standings;
mod statics;

use std::collections::BTreeMap;
use std::fmt::Write;

use jiff::Timestamp;
use sha2::{Digest, Sha256};

use crate::catalog;
use crate::records::{Checks, Folder, Stage, Teams};

/// The page for addresses that don't exist.
pub const NOT_FOUND: &str = "/404.html";

/// When each stage was last checked, for the footers. It changes with every
/// check, so it's a file of its own.
pub const LAST_FETCHED: &str = "/last-fetched.json";

/// Everything the site has, by address.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Site {
    pub files: BTreeMap<String, File>,
    /// Addresses that send visitors elsewhere, with a status of 303.
    pub redirects: BTreeMap<String, String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct File {
    pub kind: Kind,
    pub cache: Cache,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Html,
    Css,
    Script,
    Json,
    Svg,
    Png,
    /// An image that other sites show in link previews.
    SharedPng,
    Icon,
    /// Rules for Cloudflare, which it follows rather than serves.
    Rules,
}

/// How long a browser may use its copy without asking.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cache {
    /// It asks each time whether its copy is current.
    Check,
    Day,
    /// The name changes with the contents, so a copy never goes stale.
    Forever,
}

impl Kind {
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Html => "text/html; charset=utf-8",
            Self::Css => "text/css; charset=utf-8",
            Self::Script => "text/javascript; charset=utf-8",
            Self::Json => "application/json",
            Self::Svg => "image/svg+xml",
            Self::Png | Self::SharedPng => "image/png",
            Self::Icon => "image/x-icon",
            Self::Rules => "text/plain; charset=utf-8",
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        let kinds = [
            Self::Html,
            Self::Css,
            Self::Script,
            Self::Json,
            Self::Svg,
            Self::Png,
            Self::Icon,
            Self::Rules,
        ];
        kinds.into_iter().find(|kind| kind.extension() == extension)
    }

    /// The ending of its name on disk.
    fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Css => "css",
            Self::Script => "js",
            Self::Json => "json",
            Self::Svg => "svg",
            Self::Png | Self::SharedPng => "png",
            Self::Icon => "ico",
            Self::Rules => "txt",
        }
    }
}

impl File {
    fn page(body: String) -> Self {
        Self {
            kind: Kind::Html,
            cache: Cache::Check,
            body: body.into_bytes(),
        }
    }
}

/// The records that pages are drawn from.
pub struct Input {
    pub teams: Teams,
    /// By [`catalog::Stage::key`].
    pub stages: BTreeMap<String, Stage>,
}

impl Input {
    /// Reads the records. It fails if a stage hasn't been loaded, because a site
    /// without its pages shouldn't replace one that has them.
    pub fn read(folder: &Folder) -> Result<Self, String> {
        let mut stages = BTreeMap::new();
        for (stage, _) in catalog::handled() {
            let key = stage.key();
            let record = folder
                .stage(stage)?
                .ok_or_else(|| format!("{key} hasn't been loaded"))?;
            stages.insert(key, record);
        }
        Ok(Self {
            teams: folder.teams()?,
            stages,
        })
    }
}

/// Builds every file except [`LAST_FETCHED`].
pub fn pages(input: &Input) -> Result<Site, String> {
    let mut site = Site::default();
    for (stage, league) in catalog::handled() {
        let key = stage.key();
        let record = input
            .stages
            .get(&key)
            .ok_or_else(|| format!("{key} hasn't been loaded"))?;
        let page = standings::page(stage, league, record, &input.teams)
            .map_err(|error| format!("{}: {error}", stage.path()))?;
        site.files.insert(stage.path(), File::page(page));
    }
    site.files
        .insert(NOT_FOUND.into(), File::page(layout::not_found()?));
    site.files.extend(statics::files());
    if let Some((newest, _)) = catalog::handled().next() {
        for from in ["/", "/seasons"] {
            site.redirects.insert(from.into(), newest.path());
        }
    }
    Ok(site)
}

/// The file of when each stage was last checked.
pub fn last_fetched(checks: &Checks) -> File {
    let times: BTreeMap<&String, Timestamp> = checks
        .iter()
        .filter_map(|(key, times)| Some((key, times.latest()?)))
        .collect();
    File {
        kind: Kind::Json,
        cache: Cache::Check,
        body: serde_json::to_vec(&times).expect("times are plain data"),
    }
}

/// Names contents by what they are.
pub fn fingerprint(body: &[u8]) -> String {
    hex(&Sha256::digest(body)[..6])
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}
