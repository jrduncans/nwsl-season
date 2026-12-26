//! Turns records into the site's files. The same records always give the same
//! files: nothing here asks what time it is.

mod about;
mod baseline;
mod bracket;
pub mod clinching;
mod clinching_data;
mod clinching_outlook;
mod clinching_page;
mod clinching_team_page;
mod clinching_words;
mod cup_standings;
mod early_forecast;
mod evaluation;
pub(crate) mod explore;
mod explore_paths;
pub(crate) mod forecast_lab;
pub mod forecasts;
mod home;
mod layout;
mod match_list;
mod match_page;
mod menu;
mod numbers;
mod playoffs_lab;
mod race;
pub mod redirects;
pub mod rules;
pub mod saved;
mod schedule_difficulty;
mod share;
mod simple_table;
pub mod sitemap;
pub mod snapshot;
mod stage;
mod standings;
mod statics;
mod team_chances;
mod team_page;
mod timeline;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::sync::Mutex;

use explore::venues::Zones;
use jiff::Timestamp;
use menu::{Menu, Section};
use nwsl_engine::schedule_difficulty::Venue;
use race::History;
use redirects::Redirects;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use stage::Phase;

use crate::catalog::{self, Catalog, Kind as StageKind, Size};
use crate::records::{Checks, Folder, Match, Shots, Stage, Status as Played, Team, Teams};

/// The page for addresses that don't exist.
pub const NOT_FOUND: &str = "/404.html";

/// When each stage was last checked, for the footers. It changes with every
/// check, so it's a file of its own.
pub const LAST_FETCHED: &str = "/last-fetched.json";

/// The key in [`LAST_FETCHED`] that has each stage's unplayed kickoffs. Stage keys
/// have a slash, so none is the same.
pub const UNFINISHED: &str = "unfinished";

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
    /// `sitemap.xml`.
    Xml,
    /// The season engine, which browsers run.
    Wasm,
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
            Self::Xml => "application/xml; charset=utf-8",
            Self::Wasm => "application/wasm",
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
            Self::Xml,
            Self::Wasm,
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
            Self::Xml => "xml",
            Self::Wasm => "wasm",
        }
    }
}

#[derive(Default)]
pub(crate) struct Baselines(Mutex<BTreeMap<String, baseline::Baseline>>);

impl PartialEq for Baselines {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// The records that pages are drawn from.
#[derive(PartialEq)]
pub struct Input {
    pub teams: Teams,
    catalog: Catalog,
    /// Each stage that has been loaded, newest season first.
    stages: Vec<(&'static catalog::Stage, Stage)>,
    /// The shots of the stages that have any, by the stage's key.
    shots: BTreeMap<String, Shots>,
    /// The stages whose last answer from ASA about their matches as a whole
    /// couldn't be used, by key.
    failed: BTreeSet<String>,
    pub(crate) zones: Zones,
    baselines: Baselines,
}

impl Input {
    /// Reads the records of these stages. It fails if one that has been published has
    /// none, because a site without its pages shouldn't replace one that has them. A
    /// stage of the current season that hasn't any has no matches yet.
    pub fn read(folder: &Folder, catalog: Catalog) -> Result<Self, String> {
        let mut loaded = Vec::new();
        let mut shots = BTreeMap::new();
        for stage in catalog.stages() {
            let kept = folder.shots(stage)?;
            if !kept.is_empty() {
                shots.insert(stage.key(), kept);
            }
            match folder.stage(stage)? {
                Some(record) => loaded.push((stage, record)),
                None if stage.league.is_some() || !catalog.is_current(stage) => {
                    return Err(format!("{} hasn't been loaded", stage.key()));
                }
                None => loaded.push((
                    stage,
                    Stage {
                        changed: Timestamp::UNIX_EPOCH,
                        matches: Vec::new(),
                    },
                )),
            }
        }
        let checks = folder.checks()?;
        let failed = checks
            .into_iter()
            .filter(|(_, times)| times.matches_failed.is_some());
        Ok(Self {
            zones: Zones::new(&loaded, &folder.stadiums()?),
            teams: folder.teams()?,
            catalog,
            stages: loaded,
            shots,
            failed: failed.map(|(key, _)| key).collect(),
            baselines: Baselines::default(),
        })
    }

    /// The baseline forecast for a regular season, shared across every page that needs it.
    pub(crate) fn baseline(
        &self,
        stage: &'static catalog::Stage,
        league: &catalog::League,
        record: &Stage,
    ) -> Result<baseline::Baseline, String> {
        let key = stage.key();
        if let Some(found) = self
            .baselines
            .0
            .lock()
            .expect("baseline cache not poisoned")
            .get(&key)
        {
            return Ok(found.clone());
        }
        let baseline = baseline::Baseline::new(stage, league, record, self)?;
        self.baselines
            .0
            .lock()
            .expect("baseline cache not poisoned")
            .insert(key, baseline.clone());
        Ok(baseline)
    }

    /// Whether the pages of the current Playoffs warn that they may be out of
    /// date, because ASA's last answer about their matches couldn't be used. No
    /// other stage warns.
    fn is_out_of_date(&self, stage: &catalog::Stage) -> bool {
        stage.kind == StageKind::Playoffs
            && self.catalog.is_current(stage)
            && self.failed.contains(&stage.key())
    }

    /// Whether a stage has a page of its own to visit. One of the current season may have no page
    /// yet: a knockout stage needs its first match, or for the Playoffs, a final
    /// table to fill the bracket from.
    fn shows(&self, stage: &catalog::Stage) -> bool {
        let has_matches = || {
            let mut stages = self.stages.iter();
            stages.any(|(other, record)| *other == stage && !record.matches.is_empty())
        };
        let seeded = || {
            let regular = self.regular_season(stage.season);
            regular.is_some_and(|(_, record)| record.has_final_table())
        };
        !self.catalog.is_current(stage)
            || match stage.kind {
                StageKind::RegularSeason | StageKind::CupGroups => true,
                StageKind::CupKnockout | StageKind::CupFinal => has_matches(),
                StageKind::Playoffs => has_matches() || seeded(),
            }
    }

    fn regular_season(&self, season: &str) -> Option<&(&'static catalog::Stage, Stage)> {
        let mut stages = self.stages.iter();
        stages.find(|(stage, _)| stage.season == season && stage.kind == StageKind::RegularSeason)
    }

    /// The record of a stage, if it has been loaded.
    pub fn stage(&self, stage: &catalog::Stage) -> Option<&Stage> {
        let mut stages = self.stages.iter();
        let found = stages.find(|(other, _)| *other == stage);
        found.map(|(_, record)| record)
    }

    /// The shots of a stage's matches, if any have been loaded.
    pub fn shots(&self, stage: &catalog::Stage) -> Option<&Shots> {
        self.shots.get(&stage.key())
    }

    /// The two regular seasons before a season, newest first, or as many as there are.
    fn regular_seasons_before(&self, season: &str) -> impl Iterator<Item = &Stage> {
        let stages = self.stages.iter();
        stages
            .filter(move |(other, _)| other.league.is_some() && other.season < season)
            .take(2)
            .map(|(_, record)| record)
    }

    /// How home and away teams did in the two regular seasons before a stage.
    fn venue_before(&self, stage: &catalog::Stage) -> Venue {
        let before = self.regular_seasons_before(stage.season);
        let matches = before.flat_map(|record| &record.matches);
        let mut venue = Venue::default();
        for m in matches.filter(|m| m.status == Played::FullTime) {
            if let Some(score) = m.score {
                venue.add(score);
            }
        }
        venue
    }

    /// The seeds of the teams in a stage. Only the Playoffs have them, and only once
    /// the regular season's table is final.
    fn seeds(&self, stage: &catalog::Stage, record: &Stage) -> Seeds<'_> {
        let playing = record.matches.iter().flat_map(|m| [&m.home, &m.away]);
        let playing: BTreeSet<_> = playing.collect();
        let mut seeds = self.final_seeds(stage);
        seeds.retain(|id, _| playing.contains(id));
        seeds
    }

    /// The seed of every team in the regular season before a stage's Playoffs, once
    /// its table is final.
    fn final_seeds(&self, stage: &catalog::Stage) -> Seeds<'_> {
        let regular = self.regular_season(stage.season);
        let (StageKind::Playoffs, Some((regular, results))) = (stage.kind, regular) else {
            return Seeds::new();
        };
        let Some(league) = &regular.league else {
            return Seeds::new();
        };
        standings::places(regular, league, results)
    }
}

/// The seeds of teams in the Playoffs: their places in the regular season.
type Seeds<'a> = BTreeMap<&'a String, usize>;

/// A value as JSON, for a page or a data file.
fn json(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

/// The teams that play in a stage.
pub(crate) fn teams_in<'a>(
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
/// while those and the program stay the same, the page does too. Most are HTML, but
/// a data file drawn from records, such as `team.json`, is one too. Like HTML, the
/// browser checks it each time, so it needs no header rule.
pub struct Page<'a> {
    kind: Kind,
    /// [`Cache::Forever`] puts the fingerprint of its contents in its name, as
    /// [`Page::versioned`] says.
    cache: Cache,
    /// The fingerprint of its facts.
    given: String,
    /// Its address has the fingerprint of everything it is drawn from, the program
    /// included. So it needn't be drawn again for a new program.
    lasts: bool,
    draw: Box<dyn FnOnce() -> Result<Vec<u8>, String> + 'a>,
}

impl<'a> Page<'a> {
    /// `draw` is a plain function, so it can't reach for anything but the facts.
    /// Give it only what it uses: anything more draws the page again for nothing.
    fn new<F: Serialize + 'a>(facts: F, draw: fn(&F) -> Result<String, String>) -> Self {
        let json = serde_json::to_vec(&facts).expect("facts are plain data");
        Self {
            kind: Kind::Html,
            cache: Cache::Check,
            given: fingerprint(&json),
            lasts: false,
            draw: Box::new(move || draw(&facts).map(String::into_bytes)),
        }
    }

    /// An image that other sites show, at an address that changes with its facts and
    /// with what draws it.
    fn image<F: Serialize + 'a>(facts: F, draw: fn(&F) -> Result<Vec<u8>, String>) -> Self {
        let json = serde_json::to_vec(&facts).expect("facts are plain data");
        Self {
            kind: Kind::SharedPng,
            cache: Cache::Check,
            given: fingerprint(&json),
            lasts: true,
            draw: Box::new(move || draw(&facts)),
        }
    }

    /// A data file, drawn as [`Page::new`] draws HTML.
    fn data<F: Serialize + 'a>(facts: F, draw: fn(&F) -> Result<String, String>) -> Self {
        Self {
            kind: Kind::Json,
            ..Self::new(facts, draw)
        }
    }

    /// A data file whose name has the fingerprint of its contents, such as
    /// `/explore/data/common.0123456789ab.json` for `/explore/data/common.json`. A
    /// browser keeps it for good, and pages find its name in another file.
    fn versioned<F: Serialize + 'a>(facts: F, draw: fn(&F) -> Result<String, String>) -> Self {
        Self {
            cache: Cache::Forever,
            ..Self::data(facts, draw)
        }
    }

    fn draw(self, address: &str) -> Result<File, String> {
        match (self.draw)() {
            Ok(body) => Ok(File {
                kind: self.kind,
                cache: self.cache,
                body,
            }),
            Err(error) => Err(format!("{address}: {error}")),
        }
    }
}

/// Where a page planned at an address is served, once it is drawn into a file
/// with this fingerprint. Only [`Page::versioned`] moves.
fn served_at(cache: Cache, address: &str, contents: &str) -> String {
    if cache != Cache::Forever {
        return address.to_owned();
    }
    match address.rsplit_once('.') {
        Some((name, extension)) => format!("{name}.{contents}.{extension}"),
        None => format!("{address}.{contents}"),
    }
}

impl Plan<'_> {
    /// Leaves out the images that only other sites show, in link previews. Drawing them
    /// takes half the time of a small site's build.
    #[must_use]
    pub fn without_link_previews(mut self) -> Self {
        self.pages.retain(|_, page| page.kind != Kind::SharedPng);
        self
    }

    /// Draws every page.
    pub fn draw(self) -> Result<Site, String> {
        let mut files = self.files;
        let mut served = BTreeMap::new();
        for (address, page) in self.pages {
            let file = page.draw(&address)?;
            let at = served_at(file.cache, &address, &fingerprint(&file.body));
            files.insert(at.clone(), file);
            served.insert(address, at);
        }
        files.insert(explore::VERSIONS.into(), versions(&served));
        Ok(Site {
            files,
            redirects: self.redirects,
        })
    }
}

/// The file that names the version of each of Explore's data files, from where each
/// planned page is served.
fn versions(served: &BTreeMap<String, String>) -> File {
    let served = served.iter();
    explore::versions(served.map(|(address, at)| (address.as_str(), at.as_str())))
}

/// Whether nothing in a stage is left to play. The current Playoffs list their
/// matches a round at a time, so they need the whole bracket, with a winner of each
/// match.
fn is_over(stage: &catalog::Stage, record: &Stage) -> bool {
    let has_winner = |m: &Match| {
        let score = m.score.filter(|_| m.status == Played::FullTime);
        score.is_some_and(|score| stage::winner(score, m.shootout).is_some())
    };
    match stage.size {
        Size::Filling(all) => record.matches.len() == all && record.matches.iter().all(has_winner),
        Size::Even { .. } | Size::Matches(_) => record.is_decided(),
    }
}

/// How far along a stage is. One that has no matches yet hasn't a phase, unless
/// it's the Playoffs, whose bracket the seeds fill.
fn phase(stage: &catalog::Stage, record: &Stage, input: &Input) -> Option<Phase> {
    let is_upcoming = |m: &Match| m.status == Played::PreMatch;
    if record.matches.is_empty() {
        (stage.kind == StageKind::Playoffs && input.shows(stage)).then_some(Phase::Unlisted)
    } else if is_over(stage, record) {
        Some(Phase::Over)
    } else if record.matches.iter().all(is_upcoming) {
        Some(Phase::Upcoming)
    } else {
        Some(Phase::Underway)
    }
}

/// Plans every file except [`LAST_FETCHED`].
pub fn plan(input: &Input) -> Result<Plan<'_>, String> {
    let menu = || Menu::of_site(input, Section::Other);
    let mut pages = BTreeMap::from([
        ("/community".into(), about::community(menu())),
        ("/privacy".into(), about::privacy(menu())),
        (NOT_FOUND.into(), about::not_found(menu())),
        (evaluation::ADDRESS.into(), evaluation::page(menu())),
    ]);
    let mut redirects: Redirects = Redirects::new();
    let mut home = None;
    let mut clinching_by_season: BTreeMap<&'static str, clinching::Clinching<'_>> = BTreeMap::new();
    let explored = explore::load(input)?;
    let all_summaries = explore::all_summaries(&explored);
    let across = across(input, &all_summaries);
    for (stage, record) in &input.stages {
        let phase = phase(stage, record, input);
        if phase != Some(Phase::Over) && !input.catalog.is_current(stage) {
            return Err(format!("{} has matches left to play", stage.key()));
        }
        let Some(phase) = phase else {
            if stage.kind == StageKind::Playoffs {
                pages.insert(stage.path(), match_list::waiting(stage, input));
                redirects.extend(redirects::moved(stage, false));
            }
            continue;
        };
        if let Some(league) = &stage.league {
            let history = History::new(stage, league, record, input)
                .map_err(|error| format!("{}{}: {error}", stage.path(), stage::RACE))?;
            if phase != Phase::Over {
                let solved = clinching::Clinching::new(stage, record)
                    .map_err(|error| format!("{}{}: {error}", stage.path(), stage::CLINCHING))?;
                clinching_by_season.insert(stage.season, solved);
            }
            let clinching = clinching_by_season.get(stage.season);
            pages.extend(season_pages(
                stage, league, phase, record, &history, clinching, input,
            )?);
            // The newest season comes first.
            home = home.or(Some((stage, league, phase, record, history)));
        } else if let Some(slots) = stage.bracket() {
            let address = bracket::address(stage, input);
            let page = bracket::page(stage, slots, phase, record, input)
                .map_err(|error| format!("{address}: {error}"))?;
            pages.insert(address, page);
        } else if menu::challenge_cup(input, stage.season).is_none() {
            // Nothing else is on this page's address.
            let page = cup_standings::page(stage, phase, record, input);
            let page = page.map_err(|error| format!("{}: {error}", stage.path()))?;
            pages.insert(stage.path(), page);
        }
        if stage.has_match_pages() {
            pages.extend(match_page::pages(stage, phase, record, input, &across)?);
        }
        let has_cup = menu::challenge_cup(input, stage.season).is_some();
        redirects.extend(redirects::moved(stage, has_cup));
        if phase == Phase::Over && stage.has_match_pages() {
            redirects.extend(redirects::decided(stage));
        }
        if phase == Phase::Upcoming && stage.league.is_some() {
            redirects.extend([redirects::before(stage)]);
        }
    }
    for first in input.catalog.seasons() {
        let address = stage::matches(first.season);
        let page = match_list::page(first.season, input);
        let page = page.map_err(|error| format!("{address}: {error}"))?;
        pages.extend(page.map(|page| (address, page)));
    }
    if let Some((stage, league, phase, record, history)) = home {
        let clinching = clinching_by_season.get(stage.season);
        let forecast = forecast(stage, league, phase, record, &history, clinching, input)
            .map_err(|error| format!("{}: {error}", stage::FORECAST))?;
        let has_models = forecast.len() > 1;
        pages.extend(forecast);
        redirects.extend(redirects::to_forecast(has_models));
        let (page, main) = home::page(stage, league, phase, record, history, clinching, input)
            .map_err(|error| format!("{}: {error}", home::ADDRESS))?;
        pages.insert(home::ADDRESS.into(), page);
        redirects.extend([redirects::seasons(main)]);
    }
    let (explore, listed) = explore::pages(input, &explored, &all_summaries)?;
    pages.extend(explore);
    // Last, because they link only pages that the site has.
    pages.extend(team_page::pages(input, &clinching_by_season, |a| {
        pages.contains_key(a)
    })?);
    pages.insert(sitemap::ADDRESS.into(), sitemap::page(input, listed)?);
    let robots = ("/robots.txt".into(), about::robots());
    Ok(Plan {
        pages,
        files: statics::files().into_iter().chain([robots]).collect(),
        redirects,
    })
}

/// The pages at a regular season's address and below, besides those of its matches: for
/// good, its standings and race, and until it is over, what is left to settle.
fn season_pages<'a>(
    stage: &'static catalog::Stage,
    league: &'static catalog::League,
    phase: Phase,
    record: &'a Stage,
    history: &History<'a>,
    clinching: Option<&clinching::Clinching<'a>>,
    input: &'a Input,
) -> Result<Vec<(String, Page<'a>)>, String> {
    let path = stage.path();
    let failed = |below: &str, error: String| format!("{path}{below}: {error}");
    let standings = standings::page(stage, league, phase, record, history, clinching, input);
    let standings = standings.map_err(|error| failed("", error))?;
    let race = race::page(stage, phase, record, history.clone(), input);
    let mut pages = vec![
        (path.clone(), standings),
        (format!("{path}{}", stage::RACE), race),
    ];
    match phase {
        Phase::Upcoming => {
            let timing = stage::Timing::new(phase, record, history, input);
            pages.push(clinching_page::before(stage, league, timing, input));
        }
        Phase::Underway => {
            let below = stage::SCHEDULE_DIFFICULTY;
            let page = schedule_difficulty::page(stage, phase, record, history, input);
            let page = page.map_err(|error| failed(below, error))?;
            pages.push((format!("{path}{below}"), page));
            let solved = clinching.expect("underway season has clinching");
            let clinching = clinching_page::pages(stage, league, phase, record, solved, input);
            pages.extend(clinching.map_err(|error| failed(stage::CLINCHING, error))?);
        }
        Phase::Over | Phase::Unlisted => {}
    }
    Ok(pages)
}

/// The forecast of the newest season: who will make the Playoffs, then who will win them,
/// and once nothing is left to play, an early look at the next season. Only the last has
/// no other models.
fn forecast<'a>(
    stage: &'static catalog::Stage,
    league: &'static catalog::League,
    phase: Phase,
    record: &'a Stage,
    history: &History<'a>,
    clinching: Option<&clinching::Clinching<'a>>,
    input: &'a Input,
) -> Result<Vec<(String, Page<'a>)>, String> {
    if phase != Phase::Over {
        return forecast_lab::pages(stage, league, phase, record, history, clinching, input);
    }
    let mut stages = input.stages.iter();
    let playoffs = stages
        .find(|(other, _)| other.season == stage.season && other.kind == StageKind::Playoffs)
        .filter(|(playoffs, record)| {
            playoffs_lab::is_available(playoffs, input) && !is_over(playoffs, record)
        });
    if let Some((playoffs, record)) = playoffs
        && let Some(slots) = playoffs.bracket()
        && let Some(phase) = self::phase(playoffs, record, input)
    {
        return playoffs_lab::pages(playoffs, slots, phase, record, input);
    }
    let early = early_forecast::page(stage, league, phase, record, input)?;
    Ok(vec![(stage::FORECAST.into(), early)])
}

fn across<'a>(input: &'a Input, all: &[explore::Summary<'_>]) -> match_page::Across<'a> {
    match_page::Across {
        played: played_regular_season(input),
        records: explore::records(all),
    }
}

/// The teams with a result in any regular season. Explore has pages for them.
fn played_regular_season(input: &Input) -> BTreeSet<&String> {
    let regular = input
        .stages
        .iter()
        .filter(|(stage, _)| stage.league.is_some());
    let matches = regular.flat_map(|(_, record)| &record.matches);
    let results = matches.filter(|m| m.status == Played::FullTime);
    results.flat_map(|m| [&m.home, &m.away]).collect()
}

/// The file of when each stage was last checked, for the footers. Under
/// [`UNFINISHED`], it also has the kickoffs of each stage's matches that haven't
/// been played, for the late-results notice: whether one is late depends on the
/// time, which no page can know when it's drawn.
pub fn last_fetched(checks: &Checks, input: &Input) -> File {
    let mut file: BTreeMap<String, serde_json::Value> = checks
        .iter()
        .filter_map(|(key, times)| Some((key.clone(), json!(times.latest()?))))
        .collect();
    let unfinished: BTreeMap<String, BTreeSet<Timestamp>> = input
        .stages
        .iter()
        .filter_map(|(stage, record)| {
            let upcoming = record
                .matches
                .iter()
                .filter(|m| m.status == Played::PreMatch);
            let kickoffs: BTreeSet<_> = upcoming.map(|m| m.kickoff).collect();
            (!kickoffs.is_empty()).then(|| (stage.key(), kickoffs))
        })
        .collect();
    file.insert(UNFINISHED.into(), json!(unfinished));
    File {
        kind: Kind::Json,
        cache: Cache::Check,
        body: serde_json::to_vec(&file).expect("times are plain data"),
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
    use explore::venues::Zones;
    use jiff::Timestamp;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;

    #[test]
    fn versioned_pages_are_served_under_their_fingerprint() {
        let at = |cache, address| served_at(cache, address, "0123456789ab");
        assert_eq!(
            at(Cache::Forever, "/explore/data/common.json"),
            "/explore/data/common.0123456789ab.json"
        );
        assert_eq!(at(Cache::Forever, "/data"), "/data.0123456789ab");
        assert_eq!(
            at(Cache::Check, "/explore/data/common.json"),
            "/explore/data/common.json"
        );
    }

    fn played(status: Played) -> Match {
        Match {
            id: "match".into(),
            kickoff: Timestamp::UNIX_EPOCH,
            matchday: None,
            home: "home".into(),
            away: "away".into(),
            stadium: None,
            status,
            score: (status == Played::FullTime).then_some([1, 0]),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        }
    }

    /// Which of the current season's stages have a page to visit, if it has a match in
    /// some of them.
    fn shown(matches: &[(StageKind, Played)]) -> Vec<StageKind> {
        let current = || Catalog::new(catalog::STAGES).season("2026");
        let stages = matches.iter().map(|(kind, status)| {
            let record = Stage {
                changed: Timestamp::UNIX_EPOCH,
                matches: vec![played(*status)],
            };
            let stage = current().find(|stage| stage.kind == *kind).unwrap();
            (stage, record)
        });
        let input = Input {
            teams: Teams::new(),
            catalog: Catalog::through(catalog::STAGES, "2026"),
            stages: stages.collect(),
            failed: BTreeSet::new(),
            shots: BTreeMap::new(),
            zones: Zones::default(),
            baselines: Baselines::default(),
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
    fn the_current_playoffs_are_over_once_every_match_has_a_winner() {
        let mut stages = Catalog::new(catalog::STAGES).season("2026");
        let playoffs = stages.find(|stage| stage.kind == StageKind::Playoffs);
        let playoffs = playoffs.unwrap();
        let m = played(Played::FullTime);
        let over = |matches| {
            let changed = Timestamp::UNIX_EPOCH;
            is_over(playoffs, &Stage { changed, matches })
        };
        assert!(over(vec![m.clone(); 7]));
        // ASA lists the final only after the semifinals.
        assert!(!over(vec![m.clone(); 6]));
        let last = |score, shootout| {
            let m = Match {
                score,
                shootout,
                ..m.clone()
            };
            [vec![played(Played::FullTime); 6], vec![m]].concat()
        };
        assert!(!over(last(Some([1, 1]), None)));
        assert!(over(last(Some([1, 1]), Some([3, 4]))));
        assert!(!over(last(None, None)));
    }

    #[test]
    fn the_fetch_times_list_each_stages_unplayed_kickoffs_once() {
        let at = |text: &str| text.parse::<Timestamp>().unwrap();
        let kickoff = |status, time| Match {
            kickoff: at(time),
            ..played(status)
        };
        let mut current = Catalog::new(catalog::STAGES).season("2026");
        let regular = current.next().unwrap();
        let matches = vec![
            kickoff(Played::FullTime, "2026-03-14T19:00:00Z"),
            kickoff(Played::Abandoned, "2026-03-15T19:00:00Z"),
            kickoff(Played::PreMatch, "2026-03-21T19:00:00Z"),
            kickoff(Played::PreMatch, "2026-03-21T19:00:00Z"),
            kickoff(Played::PreMatch, "2026-03-22T02:00:00Z"),
        ];
        let changed = Timestamp::UNIX_EPOCH;
        let input = Input {
            teams: Teams::new(),
            catalog: Catalog::through(catalog::STAGES, "2026"),
            stages: vec![(regular, Stage { changed, matches })],
            failed: BTreeSet::new(),
            shots: BTreeMap::new(),
            zones: Zones::default(),
            baselines: Baselines::default(),
        };
        let checks = Checks::from([(
            regular.key(),
            crate::records::StageChecks {
                matches: Some(at("2026-03-20T12:00:00Z")),
                ..Default::default()
            },
        )]);
        let file = last_fetched(&checks, &input);
        assert_eq!(
            String::from_utf8(file.body).unwrap(),
            r#"{"2026/regular-season":"2026-03-20T12:00:00Z","unfinished":{"2026/regular-season":["2026-03-21T19:00:00Z","2026-03-22T02:00:00Z"]}}"#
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
