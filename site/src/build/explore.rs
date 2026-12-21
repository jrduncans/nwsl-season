//! Explore's data files. Every Explore page shares their data, which changes with
//! any result, so no page names them: pages read `current.json`, which names the
//! current version of each. docs/explore-guide.md "Browser payloads" says what
//! each has. So far there is only `shared`, the data that has both bases or none.

mod archive;
mod head_to_head;
mod parity;
mod payload;
mod team_seasons;
mod thresholds;
mod venues;
mod views;

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

use super::explore_paths;
use super::layout::{MAX_TITLE, TITLE_SUFFIX};
use super::{Input, Page, forecasts, teams_in};
use crate::catalog::Size;
use crate::records::Team;
use archive::{Basis, Played, Season, summaries};

/// Where the data files are.
pub const DATA: &str = "/explore/data/";

/// The team that a page shows when its address names none.
const DEFAULT_TEAM: &str = "Pk5LeeNqOW";

/// The data files, planned at their names without a fingerprint.
pub fn pages(input: &Input) -> Result<Vec<(String, Page<'_>)>, String> {
    let seasons = seasons(input)?;
    let teams = slugs(input);
    let shared = Page::versioned((seasons, teams), |(seasons, teams)| {
        Ok(payload::json(&shared(seasons, teams)))
    });
    Ok(vec![(format!("{DATA}shared.json"), shared)])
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
            let matches = record.matches.iter().map(|m| Played {
                id: &m.id,
                kickoff: m.kickoff,
                home: &m.home,
                away: &m.away,
                stadium: m.stadium.as_deref(),
                status: m.status,
                score: m.score,
                xg: m.xg.as_ref(),
            });
            let before = forecasts::before(stage, input).xg;
            Ok(Season {
                year: stage.season,
                current: stage.is_current(),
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

/// A team's name, as Go's `standings.DisplayName` gives it.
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
struct Shared<'a> {
    h2h: head_to_head::Payload<'a>,
    #[serde(rename = "teamSeasons")]
    team_seasons: Both<'a>,
    #[serde(serialize_with = "nil_if_empty")]
    thresholds: Vec<thresholds::Record<'a>>,
    #[serde(serialize_with = "nil_if_empty")]
    parity: Vec<parity::Record<'a>>,
    defaults: Defaults<'a>,
    views: Vec<views::Group>,
    teams: &'a BTreeMap<String, String>,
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
#[expect(clippy::struct_field_names, reason = "the names are Go's JSON keys")]
struct Defaults<'a> {
    default_threshold_season: &'a str,
    default_parity_season: &'a str,
    default_history_team: &'a str,
}

/// Go writes an empty list it never added to as null.
fn nil_if_empty<S: Serializer, T: Serialize>(list: &[T], serializer: S) -> Result<S::Ok, S::Error> {
    if list.is_empty() {
        serializer.serialize_none()
    } else {
        list.serialize(serializer)
    }
}

fn shared<'a>(seasons: &'a [Season<'a>], teams: &'a BTreeMap<String, String>) -> Shared<'a> {
    let all = summaries(seasons, Basis::All);
    let non_penalty = summaries(seasons, Basis::NonPenalty);
    let names = head_to_head::teams(&all);
    let history_team = names.iter().find(|team| team.id == DEFAULT_TEAM);
    let history_team = history_team.or(names.first()).map_or("", |team| team.id);
    let thresholds = thresholds::records(&all);
    let parity = parity::records(&all);
    Shared {
        defaults: Defaults {
            default_threshold_season: thresholds::default_season(&thresholds),
            default_parity_season: parity::default_season(&parity),
            default_history_team: history_team,
        },
        team_seasons: Both {
            all: team_seasons::team_seasons(&all, &all),
            non_penalty: team_seasons::team_seasons(&all, &non_penalty),
        },
        h2h: head_to_head::payload(&all, &non_penalty, names),
        thresholds,
        parity,
        views: views::groups(),
        teams,
        title_suffix: TITLE_SUFFIX,
        max_title_length: MAX_TITLE,
    }
}
