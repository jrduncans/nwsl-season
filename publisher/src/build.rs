//! Turns records into the site's files. The same records always give the same
//! files: nothing here asks what time it is.

mod about;
mod baseline;
mod bracket;
mod bracket_page;
pub mod clinching;
mod clinching_data;
mod clinching_outlook;
mod clinching_page;
mod clinching_scenarios;
mod clinching_team_page;
mod clinching_words;
mod cup_standings;
mod early_forecast;
mod evaluation;
mod explore;
mod explore_paths;
pub(crate) mod forecast_lab;
pub mod forecasts;
mod highs_lows;
mod home;
mod input;
mod layout;
mod match_list;
mod match_page;
mod menu;
mod numbers;
mod page;
mod playoff_places;
mod playoffs_lab;
mod postponed;
mod race;
pub mod redirects;
pub mod rules;
mod schedule_difficulty;
mod share;
mod simple_table;
pub mod sitemap;
pub mod snapshot;
mod stage;
mod standings;
mod statics;
mod table;
mod team_chances;
mod team_page;
mod timeline;
mod timing;

use std::collections::{BTreeMap, BTreeSet};

use input::{Seeds, is_over, phase};
use jiff::Timestamp;
use menu::{Menu, Section};
use page::{json, served_at};
use race::History;
use redirects::Redirects;
use serde_json::json;
use stage::Phase;

pub use input::Input;
pub(crate) use input::teams_in;
pub use page::{Cache, File, Kind, Page};

use crate::catalog::{self, Kind as StageKind};
use crate::hash::{fingerprint, hex};
use crate::records::{Checks, Stage, Status as Played};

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

/// What the site will have, before its pages are drawn.
pub struct Plan<'a> {
    pages: BTreeMap<String, Page<'a>>,
    /// The files that come with the program.
    files: BTreeMap<String, File>,
    redirects: Redirects,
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
        let placed = self.place(|address, page| {
            let file = page.draw(address)?;
            Ok((fingerprint(&file.body), file))
        })?;
        let mut files = placed.files;
        files.extend(placed.pages);
        Ok(Site {
            files,
            redirects: placed.redirects,
        })
    }

    /// Works out where each page is served. `draw` draws the page planned at an address,
    /// or finds the file it was drawn into before. It returns the fingerprint of the
    /// file's contents, and what to keep for the page.
    pub(crate) fn place<T>(
        self,
        mut draw: impl FnMut(&str, Page) -> Result<(String, T), String>,
    ) -> Result<Placed<T>, String> {
        let mut pages = BTreeMap::new();
        let mut served = BTreeMap::new();
        for (address, page) in self.pages {
            let cache = page.cache;
            let (contents, drawn) = draw(&address, page)?;
            let at = served_at(cache, &address, &contents);
            pages.insert(at.clone(), drawn);
            served.insert(address, at);
        }
        let mut files = self.files;
        files.insert(explore::VERSIONS.into(), versions(&served));
        Ok(Placed {
            pages,
            files,
            redirects: self.redirects,
        })
    }
}

/// A plan's pages, each where it is served.
pub(crate) struct Placed<T> {
    pub pages: BTreeMap<String, T>,
    /// The other files, except [`LAST_FETCHED`].
    pub files: BTreeMap<String, File>,
    pub redirects: Redirects,
}

/// The file that names the version of each of Explore's data files, from where each
/// planned page is served.
fn versions(served: &BTreeMap<String, String>) -> File {
    let served = served.iter();
    explore::versions(served.map(|(address, at)| (address.as_str(), at.as_str())))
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
            let address = bracket_page::address(stage, input);
            let page = bracket_page::page(stage, slots, phase, record, input)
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
            let timing = timing::Timing::new(phase, record, history.latest(), input);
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

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::input::Baselines;
    use super::*;
    use crate::catalog::Catalog;
    use crate::records::{Match, Teams};
    use crate::venues::Zones;

    fn played(status: Played) -> Match {
        Match {
            status,
            score: (status == Played::FullTime).then_some([1, 0]),
            ..Match::scheduled("match", Timestamp::UNIX_EPOCH, ["home", "away"])
        }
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
            passing: BTreeMap::new(),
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
