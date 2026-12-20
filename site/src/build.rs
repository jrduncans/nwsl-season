//! Turns records into the site's files. The same records always give the same
//! files: nothing here asks what time it is.

mod about;
mod evaluation;
mod html;
mod layout;
mod match_list;
pub mod redirects;
pub mod rules;
pub mod saved;
mod stage;
mod standings;
mod statics;

use std::collections::BTreeMap;
use std::fmt::Write;

use jiff::Timestamp;
use redirects::{Redirect, Redirects, Status};
use serde::Serialize;
use sha2::{Digest, Sha256};
use stage::MATCH_LIST;

use crate::catalog::{self, Kind as StageKind};
use crate::records::{Checks, Folder, Stage, Team, Teams};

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
    /// `robots.txt`, and the rules that Cloudflare follows rather than serves.
    Text,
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
            Self::Text => "text/plain; charset=utf-8",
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
            Self::Text,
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
            Self::Text => "txt",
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
    /// Each stage that has been loaded, newest season first.
    stages: Vec<(&'static catalog::Stage, Stage)>,
}

impl Input {
    /// Reads the records of these stages. It fails if a regular season has none,
    /// because a site without its pages shouldn't replace one that has them.
    pub fn read(folder: &Folder, stages: &'static [catalog::Stage]) -> Result<Self, String> {
        let mut loaded = Vec::new();
        for stage in stages {
            match folder.stage(stage)? {
                Some(record) => loaded.push((stage, record)),
                None if stage.league.is_some() => {
                    return Err(format!("{} hasn't been loaded", stage.key()));
                }
                None => {}
            }
        }
        Ok(Self {
            teams: folder.teams()?,
            stages: loaded,
        })
    }

    /// Whether the pickers list a stage. One of the current season may have no page
    /// yet: a knockout stage needs its first match, or for the Playoffs, a final
    /// table to fill the bracket from.
    fn shows(&self, stage: &catalog::Stage) -> bool {
        let record = |of: &catalog::Stage| {
            let mut stages = self.stages.iter();
            Some(&stages.find(|(other, _)| *other == of)?.1)
        };
        let has_matches = || record(stage).is_some_and(|r| !r.matches.is_empty());
        let seeded = || {
            let mut stages = catalog::season(stage.season);
            let regular = stages.find(|other| other.kind == StageKind::RegularSeason);
            regular.and_then(record).is_some_and(Stage::has_final_table)
        };
        !stage.is_current()
            || match stage.kind {
                StageKind::RegularSeason | StageKind::CupGroups => true,
                StageKind::CupKnockout | StageKind::CupFinal => has_matches(),
                StageKind::Playoffs => has_matches() || seeded(),
            }
    }
}

/// The teams that play in a stage.
fn teams_in<'a>(
    record: &'a Stage,
    teams: &'a Teams,
) -> Result<BTreeMap<&'a String, &'a Team>, String> {
    let ids = record.matches.iter().flat_map(|m| [&m.home, &m.away]);
    ids.map(|id| match teams.get(id) {
        Some(team) => Ok((id, team)),
        None => Err(format!("team {id:?} isn't in the team list")),
    })
    .collect()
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
        (evaluation::ADDRESS.into(), evaluation::page()),
    ]);
    let mut redirects: Redirects = redirects::model_evaluation().collect();
    let mut newest = None;
    for (stage, record) in &input.stages {
        let Some(league) = &stage.league else {
            continue;
        };
        if !record.is_decided() {
            if stage.is_current() {
                // It can't be drawn yet.
                continue;
            }
            return Err(format!("{} has matches left to play", stage.key()));
        }
        let standings = standings::page(stage, league, record, input);
        let matches = match_list::page(stage, record, input);
        for (below, page) in [("", standings), (MATCH_LIST, matches)] {
            let address = format!("{}{below}", stage.path());
            let page = page.map_err(|error| format!("{address}: {error}"))?;
            pages.insert(address, page);
        }
        redirects.extend(redirects::decided(stage));
        newest.get_or_insert(stage);
    }
    if let Some(newest) = newest {
        for from in ["/", "/seasons"] {
            let redirect = Redirect {
                to: newest.path(),
                status: Status::SeeOther,
            };
            redirects.insert(from.into(), redirect);
        }
    }
    let mut files: BTreeMap<_, _> = statics::files().into_iter().collect();
    files.insert("/robots.txt".into(), about::robots());
    Ok(Plan {
        pages,
        files,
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
    use jiff::Timestamp;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::records::{Match, Status as Played};

    /// Which of the current season's stages the pickers list, if it has a match in
    /// some of them.
    fn shown(matches: &[(StageKind, Played)]) -> Vec<StageKind> {
        let current = || catalog::STAGES.iter().filter(|stage| stage.is_current());
        let stages = matches.iter().map(|(kind, status)| {
            let record = Stage {
                changed: Timestamp::UNIX_EPOCH,
                matches: vec![Match {
                    id: "match".into(),
                    kickoff: Timestamp::UNIX_EPOCH,
                    matchday: None,
                    home: "home".into(),
                    away: "away".into(),
                    stadium: None,
                    status: *status,
                    score: (*status == Played::FullTime).then_some([1, 0]),
                    minutes: None,
                    knockout: None,
                    extra_time: None,
                    penalties: None,
                    shootout: None,
                    asa_updated: None,
                    xg: None,
                }],
            };
            let stage = current().find(|stage| stage.kind == *kind).unwrap();
            (stage, record)
        });
        let input = Input {
            teams: Teams::new(),
            stages: stages.collect(),
        };
        let shown = current().filter(|stage| input.shows(stage));
        shown.map(|stage| stage.kind).collect()
    }

    #[test]
    fn the_playoffs_show_once_the_table_is_final_or_they_have_a_match() {
        use StageKind::{CupFinal, Playoffs, RegularSeason};
        let regular = |status| (RegularSeason, status);
        assert_eq!(shown(&[regular(Played::PreMatch)]), [RegularSeason]);
        assert_eq!(shown(&[regular(Played::Abandoned)]), [RegularSeason]);
        assert_eq!(
            shown(&[regular(Played::FullTime)]),
            [RegularSeason, Playoffs]
        );
        assert_eq!(
            shown(&[regular(Played::Abandoned), (Playoffs, Played::PreMatch)]),
            [RegularSeason, Playoffs]
        );
        assert_eq!(
            shown(&[regular(Played::PreMatch), (CupFinal, Played::PreMatch)]),
            [RegularSeason, CupFinal]
        );
    }

    #[test]
    fn time_zones_come_with_the_program() {
        assert!(jiff::tz::db().available().count() > 400);
        let zone = TimeZone::get("America/Los_Angeles").unwrap();
        let kickoff = date(2026, 7, 4).at(19, 0, 0, 0);
        let kickoff = zone.to_timestamp(kickoff).unwrap();
        assert_eq!(kickoff.to_string(), "2026-07-05T02:00:00Z");
    }
}
