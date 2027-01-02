//! Explore's pages, and their data files. A page has what its view shows before
//! `explore.js` runs, which draws the charts from the data files. Every Explore page
//! shares their data, which changes with any result, so no page names them: pages
//! read `current.json`, which names the current version of each.
//! docs/explore-guide.md "Browser payloads" says what each has: `common` has the
//! data on both bases or none, and `all` and `non-penalty` each have the rest on one.
//! `views` has every view's panel.

mod archive;
mod benchmarks;
mod comparison;
mod context;
mod controls;
mod head_to_head;
mod league;
mod listed;
mod matches;
mod opponents;
mod page;
mod panels;
mod parity;
mod payload;
mod team_seasons;
mod text;
mod thresholds;
mod views;

use std::collections::BTreeMap;
use std::rc::Rc;

use serde::{Serialize, Serializer};

use super::explore_paths;
use super::forecast_lab::schedule_note;
use super::layout::{MAX_TITLE, TITLE_SUFFIX};
use super::{Cache, File, Input, Kind, Page, forecasts, teams_in};
use crate::catalog::{Kind as StageKind, Size};
use crate::goals;
use crate::records::{Status, Team};
use archive::{Basis, Played, Season, summaries};
use benchmarks::Projection;
use head_to_head::TeamName;
pub use matches::Record;

/// Where the data files are.
pub const DATA: &str = "/explore/data/";

/// The file that names the current version of each of the others.
pub const VERSIONS: &str = "/explore/data/current.json";

/// The team that a page shows when its address names none.
const DEFAULT_TEAM: &str = "Pk5LeeNqOW";

/// Every regular season Explore draws from, ready to share across `records` and `pages`.
#[derive(Clone)]
pub struct Archive<'a>(Rc<Vec<Season<'a>>>);

pub use archive::Summary;

impl Serialize for Archive<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Loads every regular season's matches, shots, and passes once for both Explore and match records.
pub fn load(input: &Input) -> Result<Archive<'_>, String> {
    Ok(Archive(Rc::new(seasons(input)?)))
}

/// The `Basis::All` summaries shared by match records and Explore's pages.
pub fn all_summaries<'a>(archive: &'a Archive<'a>) -> Vec<Summary<'a>> {
    summaries(&archive.0, Basis::All)
}

/// The pages, and the data files, planned at their names without a fingerprint.
/// [`versions`] makes the file that names those. Then the addresses that the sitemap
/// lists.
#[expect(clippy::type_complexity, reason = "it is two lists")]
pub fn pages<'a>(
    input: &'a Input,
    seasons: &Archive<'a>,
    all: &[Summary<'_>],
) -> Result<(Vec<(String, Page<'a>)>, Vec<String>), String> {
    let non_penalty = summaries(&seasons.0, Basis::NonPenalty);
    let slugs = slugs(input);
    let mut pages = page::pages(input, all, &non_penalty, &slugs);
    let listed = listed::addresses(all, &slugs);
    let projection = projection(input)?;
    let common = Page::versioned((seasons.clone(), slugs), |(seasons, teams)| {
        Ok(payload::json(&common(&seasons.0, teams)))
    });
    let matches = Page::versioned(seasons.clone(), |seasons| {
        Ok(payload::json(&matches_payload(&seasons.0)))
    });
    let facts = (seasons.clone(), projection);
    let all = Page::versioned(facts.clone(), |(seasons, projection)| {
        Ok(on_basis(Basis::All, &seasons.0, projection.as_ref()))
    });
    let non_penalty = Page::versioned(facts, |(seasons, projection)| {
        Ok(on_basis(Basis::NonPenalty, &seasons.0, projection.as_ref()))
    });
    pages.extend([
        (format!("{DATA}common.json"), common),
        (format!("{DATA}matches.json"), matches),
        (format!("{DATA}all.json"), all),
        (format!("{DATA}non-penalty.json"), non_penalty),
    ]);
    Ok((pages, listed))
}

/// Where each match that Matches has near the top ranks since 2016, by its ID.
pub fn records(all: &[Summary<'_>]) -> BTreeMap<String, Vec<Record>> {
    matches::records(&matches::matches(all))
}

/// The file at [`VERSIONS`], from where each planned page is served. It can't be
/// planned: a data file has no version until it's drawn.
pub fn versions<'p>(served: impl Iterator<Item = (&'p str, &'p str)>) -> File {
    let data = served.filter_map(|(planned, at)| {
        let name = planned.strip_prefix(DATA)?.strip_suffix(".json")?;
        Some((name, at.strip_prefix(DATA)?))
    });
    let data: BTreeMap<_, _> = data.collect();
    File {
        kind: Kind::Json,
        cache: Cache::Check,
        body: payload::json(&data).into_bytes(),
    }
}

/// The forecast of a season in progress, once it has a result and while it has a
/// match left.
fn projection(input: &Input) -> Result<Option<Projection>, String> {
    let mut stages = input.stages.iter();
    let current =
        stages.find(|(stage, _)| input.catalog.is_current(stage) && stage.league.is_some());
    let Some((stage, record)) = current else {
        return Ok(None);
    };
    let Some(league) = &stage.league else {
        return Ok(None);
    };
    let with = |status| record.matches.iter().filter(move |m| m.status == status);
    let completed = with(Status::FullTime).count();
    if completed == 0 || with(Status::PreMatch).next().is_none() {
        return Ok(None);
    }
    let available = with(Status::FullTime).filter(|m| m.xg.is_some()).count();
    let mut coverage = vec![format!(
        "xG coverage: {available} of {completed} completed matches."
    )];
    let schedule = schedule_note(stage, record);
    if !schedule.is_empty() {
        coverage.push(schedule);
    }
    Ok(Some(Projection {
        season: stage.season,
        baseline: input.baseline(stage, league, record)?,
        coverage: coverage.join(" "),
    }))
}

/// Every regular season, oldest first.
fn seasons(input: &Input) -> Result<Vec<Season<'_>>, String> {
    let regular = input
        .stages
        .iter()
        .rev()
        .filter(|(stage, _)| stage.league.is_some());
    regular
        .map(|(stage, record)| {
            let teams = teams_in(record, &input.teams)?;
            let names = teams.iter().map(|(id, team)| (id.as_str(), name(id, team)));
            let shots = input.shots(stage);
            let passing = input.passing(stage);
            let matches = record.matches.iter().map(|m| Played {
                id: &m.id,
                kickoff: m.kickoff,
                home: &m.home,
                away: &m.away,
                zone: input.zones.get(m),
                status: m.status,
                score: m.score,
                xg: m.xg.as_ref(),
                led: shots
                    .and_then(|shots| shots.get(&m.id)?.goals(m))
                    .map(|goals| goals::led(&goals)),
                passes: passing.and_then(|passing| passing.get(&m.id)?.attempted(m)),
                thirds: passing.and_then(|passing| passing.get(&m.id)?.thirds(m)),
            });
            let [_, before] = forecasts::venue_before(stage.season, input);
            let mut season = input.catalog.season(stage.season);
            Ok(Season {
                year: stage.season,
                regular: stage,
                playoffs: season.find(|other| other.kind == StageKind::Playoffs),
                current: input.catalog.is_current(stage),
                size: match stage.size {
                    Size::Even {
                        teams,
                        matches_each,
                        awarded,
                    } => teams * matches_each / 2 - awarded.len(),
                    Size::Matches(size) | Size::Filling(size) => size,
                },
                names: names.collect(),
                matches: matches.collect(),
                before: (before.matches, before.total),
            })
        })
        .collect()
}

/// A team's name, or the first of its others that it has.
fn name<'a>(id: &'a str, team: &'a Team) -> &'a str {
    let names = [&team.name, &team.short_name, &team.code].map(String::as_str);
    names
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or(id)
}

/// Each team's name in addresses: every one that has one of its own, and each
/// other team with a regular-season match.
fn slugs(input: &Input) -> BTreeMap<String, String> {
    let regular = input
        .stages
        .iter()
        .filter(|(stage, _)| stage.league.is_some());
    let matches = regular.flat_map(|(_, record)| &record.matches);
    let ids = matches.flat_map(|m| [&m.home, &m.away]);
    let teams: BTreeMap<_, _> = ids
        .filter_map(|id| Some((id, input.teams.get(id)?)))
        .collect();
    explore_paths::every(&teams)
}

#[derive(Serialize)]
struct Common<'a> {
    #[serde(rename = "teamSeasons")]
    team_seasons: Both<'a>,
    #[serde(serialize_with = "nil_if_empty")]
    thresholds: Vec<thresholds::Record<'a>>,
    #[serde(serialize_with = "nil_if_empty")]
    parity: Vec<parity::Record<'a>>,
    defaults: Defaults<'a>,
    views: Vec<views::Group>,
    teams: &'a BTreeMap<String, String>,
    #[serde(rename = "teamNames")]
    team_names: BTreeMap<&'a str, &'a str>,
    #[serde(rename = "titleSuffix")]
    title_suffix: &'static str,
    #[serde(rename = "maxTitleLength")]
    max_title_length: usize,
}

#[derive(Serialize)]
struct Both<'a> {
    all: Vec<team_seasons::TeamSeason<'a>>,
    #[serde(rename = "nonPenalty")]
    non_penalty: Vec<team_seasons::TeamSeason<'a>>,
}

/// What a page shows when its address doesn't say.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_field_names,
    reason = "the names are the JSON keys that `explore.js` reads"
)]
struct Defaults<'a> {
    default_threshold_season: &'a str,
    default_parity_season: &'a str,
    default_history_team: &'a str,
}

/// Writes an empty list as null, which `explore.js` takes for one.
fn nil_if_empty<S: Serializer, T: Serialize>(list: &[T], serializer: S) -> Result<S::Ok, S::Error> {
    if list.is_empty() {
        serializer.serialize_none()
    } else {
        list.serialize(serializer)
    }
}

/// The team that a page shows when its address names none.
fn default_team<'t, 'a>(teams: &'t [TeamName<'a>]) -> Option<&'t TeamName<'a>> {
    let team = teams.iter().find(|team| team.id == DEFAULT_TEAM);
    team.or(teams.first())
}

fn common<'a>(seasons: &'a [Season<'a>], teams: &'a BTreeMap<String, String>) -> Common<'a> {
    let all = summaries(seasons, Basis::All);
    let non_penalty = summaries(seasons, Basis::NonPenalty);
    let names = head_to_head::teams(&all);
    let history_team = default_team(&names).map_or("", |team| team.id);
    let thresholds = thresholds::records(&all);
    let parity = parity::records(&all);
    Common {
        defaults: Defaults {
            default_threshold_season: thresholds::default_season(&thresholds),
            default_parity_season: parity::default_season(&parity),
            default_history_team: history_team,
        },
        team_seasons: Both {
            all: team_seasons::team_seasons(&all, &all),
            non_penalty: team_seasons::team_seasons(&all, &non_penalty),
        },
        team_names: names.iter().map(|team| (team.id, team.name)).collect(),
        thresholds,
        parity,
        views: views::groups(),
        teams,
        title_suffix: TITLE_SUFFIX,
        max_title_length: MAX_TITLE,
    }
}

/// The canonical match list shared by Match by match, Matches, and Head to head.
fn matches_payload<'a>(seasons: &'a [Season<'a>]) -> head_to_head::Payload<'a> {
    let all = summaries(seasons, Basis::All);
    let non_penalty = summaries(seasons, Basis::NonPenalty);
    let names = head_to_head::teams(&all);
    head_to_head::payload(&all, &non_penalty, names)
}

/// What changes with the basis.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OnBasis<'s> {
    default_team_season: &'s str,
    #[serde(serialize_with = "nil_if_empty")]
    chart_data: Vec<league::Scoring<'s>>,
    #[serde(serialize_with = "nil_if_empty")]
    team_seasons: &'s [comparison::Season<'s>],
    history_context: [context::Metric<'s>; comparison::MEASURES],
    passing_context: context::Passing<'s>,
    #[serde(serialize_with = "nil_if_empty")]
    home_advantage: Vec<league::HomeAdvantage<'s>>,
}

fn on_basis(basis: Basis, seasons: &[Season], projection: Option<&Projection>) -> String {
    // Official results decide the playoff lines, and the match list's order.
    let all = summaries(seasons, Basis::All);
    let lines = thresholds::playoff_lines(&thresholds::records(&all));
    let places = head_to_head::places(&all);
    let summaries = match basis {
        Basis::All => all,
        Basis::NonPenalty => summaries(seasons, basis),
    };
    let team_seasons = comparison::seasons(basis, &summaries, &lines, &places, projection);
    payload::json(&OnBasis {
        default_team_season: comparison::default_season(&summaries).unwrap_or(""),
        chart_data: league::scoring(&summaries),
        history_context: context::context(basis, &team_seasons),
        passing_context: context::passing(&team_seasons),
        home_advantage: league::home_advantage(&summaries),
        team_seasons: &team_seasons,
    })
}
