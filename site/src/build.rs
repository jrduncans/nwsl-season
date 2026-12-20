//! Turns records into the site's files. The same records always give the same
//! files: nothing here asks what time it is.

mod about;
mod html;
mod layout;
pub mod redirects;
pub mod rules;
pub mod saved;
mod standings;
mod statics;

use std::collections::BTreeMap;
use std::fmt::Write;

use jiff::Timestamp;
use redirects::{Redirect, Redirects, Status};
use serde::Serialize;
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
    pub redirects: Redirects,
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
    /// Reads the records. It fails if a stage it draws has none, because a site
    /// without its pages shouldn't replace one that has them.
    pub fn read(folder: &Folder) -> Result<Self, String> {
        let mut stages = BTreeMap::new();
        for (stage, _) in catalog::drawn() {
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

/// What the site will have, before its pages are drawn.
pub struct Plan<'a> {
    pages: BTreeMap<String, Page<'a>>,
    /// The files that come with the program.
    files: BTreeMap<String, File>,
    redirects: Redirects,
}

/// A page that can be drawn from the facts it was given, and nothing else. So
/// while those and the program stay the same, the page does too.
pub struct Page<'a> {
    /// The fingerprint of its facts.
    given: String,
    draw: Box<dyn FnOnce() -> Result<String, String> + 'a>,
}

impl<'a> Page<'a> {
    /// `draw` is a plain function, so it can't reach for anything but the facts.
    /// Give it only what it uses: anything more draws the page again for nothing.
    fn new<F: Serialize + 'a>(facts: F, draw: fn(&F) -> Result<String, String>) -> Self {
        let json = serde_json::to_vec(&facts).expect("facts are plain data");
        Self {
            given: fingerprint(&json),
            draw: Box::new(move || draw(&facts)),
        }
    }

    fn draw(self, address: &str) -> Result<File, String> {
        match (self.draw)() {
            Ok(body) => Ok(File::page(body)),
            Err(error) => Err(format!("{address}: {error}")),
        }
    }
}

impl Plan<'_> {
    /// The files that come with the program, and Cloudflare's rules.
    fn files_and_rules(&self) -> Result<BTreeMap<String, File>, String> {
        let mut files = self.files.clone();
        files.extend(rules::files(self)?);
        Ok(files)
    }

    /// Draws every page.
    pub fn draw(self) -> Result<Site, String> {
        let mut files = self.files;
        for (address, page) in self.pages {
            let file = page.draw(&address)?;
            files.insert(address, file);
        }
        Ok(Site {
            files,
            redirects: self.redirects,
        })
    }
}

/// Plans every file except [`LAST_FETCHED`].
pub fn plan(input: &Input) -> Result<Plan<'_>, String> {
    let mut pages = BTreeMap::from([
        ("/community".into(), about::community()),
        ("/privacy".into(), about::privacy()),
        (NOT_FOUND.into(), about::not_found()),
    ]);
    let mut redirects = Redirects::new();
    for (stage, league) in catalog::drawn() {
        let key = stage.key();
        let record = input
            .stages
            .get(&key)
            .ok_or_else(|| format!("{key} hasn't been loaded"))?;
        let page = standings::page(stage, league, record, &input.teams)
            .map_err(|error| format!("{}: {error}", stage.path()))?;
        pages.insert(stage.path(), page);
        redirects.extend(redirects::decided(stage));
    }
    if let Some((newest, _)) = catalog::drawn().next() {
        for from in ["/", "/seasons"] {
            let redirect = Redirect {
                to: newest.path(),
                status: Status::SeeOther,
            };
            redirects.insert(from.into(), redirect);
        }
    }
    Ok(Plan {
        pages,
        files: statics::files().into_iter().collect(),
        redirects,
    })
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

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    #[test]
    fn time_zones_come_with_the_program() {
        assert!(jiff::tz::db().available().count() > 400);
        let zone = TimeZone::get("America/Los_Angeles").unwrap();
        let kickoff = date(2026, 7, 4).at(19, 0, 0, 0);
        let kickoff = zone.to_timestamp(kickoff).unwrap();
        assert_eq!(kickoff.to_string(), "2026-07-05T02:00:00Z");
    }
}
