//! Head to head's match list, which also has every match the other views list:
//! each regular-season match once, with what the browser needs to draw it from
//! either side and on either basis.

use std::collections::BTreeMap;

use serde::Serialize;

use super::archive::{Summary, TeamMatch};
use super::opponents;
use crate::build::stage::{logo, match_pages};
use crate::venues;

#[derive(Serialize)]
pub struct Payload<'a> {
    pub teams: Vec<TeamName<'a>>,
    pub seasons: Vec<SeasonNames<'a>>,
    pub fixtures: Vec<Fixture<'a>>,
}

/// A team, with the names that `explore.js` reads.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TeamName<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub logo_url: String,
    pub code: &'a str,
}

#[derive(Serialize)]
pub struct SeasonNames<'a> {
    pub year: &'a str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
    /// The address of a match's page, without the ID at its end.
    pub pages: String,
    pub names: &'a BTreeMap<&'a str, &'a str>,
}

/// A match from the home side. Teams and seasons are places in the lists above.
#[derive(Serialize)]
pub struct Fixture<'a> {
    pub id: &'a str,
    pub season: usize,
    pub home: usize,
    pub away: usize,
    pub score: [i64; 2],
    pub xg: [Option<f64>; 2],
    pub xpoints: [Option<f64>; 2],
    #[serde(rename = "npGoals")]
    pub non_penalty_goals: Option<[i64; 2]>,
    #[serde(rename = "npxg")]
    pub non_penalty_xg: [Option<f64>; 2],
    /// Where it was played.
    pub date: String,
    #[serde(
        rename = "venueDateUnavailable",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub no_venue_date: bool,
    /// Each side's opponent factors, home first: scored, allowed, and expected
    /// points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opponents: Option<[[f64; 3]; 2]>,
    /// Whether each side was ahead at any time, home first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub led: Option<[bool; 2]>,
    /// How many passes each side tried, home first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passes: Option<[u32; 2]>,
}

/// Every team with a result in a season whose teams can be compared, by name and
/// then ID. Each is named as in the newest such season.
pub fn teams<'a>(all: &[Summary<'a>]) -> Vec<TeamName<'a>> {
    let mut named: BTreeMap<&str, TeamName> = BTreeMap::new();
    for summary in all.iter().rev().filter(|s| s.compares_teams()) {
        for team in &summary.teams {
            named.entry(team.id).or_insert_with(|| TeamName {
                id: team.id,
                name: summary
                    .season
                    .names
                    .get(team.id)
                    .copied()
                    .unwrap_or(team.id),
                logo_url: logo(team.id),
                code: "",
            });
        }
    }
    let mut teams: Vec<_> = named.into_values().collect();
    teams.sort_by(|a, b| a.name.cmp(b.name).then(a.id.cmp(b.id)));
    teams
}

/// The match list, from both bases' summaries, oldest first.
pub fn payload<'a>(
    all: &[Summary<'a>],
    non_penalty: &[Summary<'a>],
    teams: Vec<TeamName<'a>>,
) -> Payload<'a> {
    let numbers: BTreeMap<&str, usize> = teams.iter().enumerate().map(|(n, t)| (t.id, n)).collect();
    let mut seasons = Vec::new();
    let mut fixtures = Vec::new();
    for (summary, without_penalties) in all.iter().zip(non_penalty) {
        if !summary.compares_teams() {
            continue;
        }
        let season = summary.season;
        let at = seasons.len();
        seasons.push(SeasonNames {
            year: season.year,
            active: summary.in_progress(),
            pages: match_pages(season.regular),
            names: &season.names,
        });
        let home_matches = |summary: &Summary<'a>| -> BTreeMap<&'a str, TeamMatch<'a>> {
            let each = summary.teams.iter().flat_map(|team| &team.matches);
            each.filter(|m| m.home).map(|m| (m.id, *m)).collect()
        };
        let without_penalties = home_matches(without_penalties);
        let away_points: BTreeMap<&str, Option<f64>> = summary
            .teams
            .iter()
            .flat_map(|team| &team.matches)
            .filter(|m| !m.home)
            .map(|m| (m.id, m.xpoints))
            .collect();
        let opponents = opponents::adjustment(season).map_or(BTreeMap::new(), |a| a.factors);
        for team in &summary.teams {
            let Some(&home) = numbers.get(team.id) else {
                continue;
            };
            for m in team.matches.iter().filter(|m| m.home) {
                let Some(&away) = numbers.get(m.opponent) else {
                    continue;
                };
                let date = m.zone.map(|zone| venues::date(m.kickoff, zone));
                let np = without_penalties.get(m.id);
                let fixture = Fixture {
                    id: m.id,
                    season: at,
                    home,
                    away,
                    score: m.score,
                    xg: pair(m.xg),
                    xpoints: [m.xpoints, away_points.get(m.id).copied().flatten()],
                    non_penalty_goals: np.filter(|np| np.goals_covered).map(|np| np.goals),
                    non_penalty_xg: pair(np.and_then(|np| np.xg)),
                    no_venue_date: date.is_none(),
                    date: date.unwrap_or_else(|| "Venue date unavailable".into()),
                    opponents: opponents.get(m.id).copied(),
                    led: m.led,
                    passes: m.passes,
                };
                fixtures.push(fixture);
            }
        }
    }
    let places = places(all);
    fixtures.sort_by_key(|fixture| places[fixture.id]);
    Payload {
        teams,
        seasons,
        fixtures,
    }
}

/// Each match's place in the match list, by ID. The files for each basis name
/// matches by it. Matches are in order of kickoff, then ID.
pub fn places<'a>(all: &[Summary<'a>]) -> BTreeMap<&'a str, usize> {
    let compared = all.iter().filter(|summary| summary.compares_teams());
    let teams = compared.flat_map(|summary| &summary.teams);
    let matches = teams.flat_map(|team| &team.matches);
    let mut matches: Vec<_> = matches
        .filter(|m| m.home)
        .map(|m| (m.kickoff, m.id))
        .collect();
    matches.sort_unstable();
    let ids = matches.into_iter().map(|(_, id)| id);
    ids.enumerate().map(|(place, id)| (id, place)).collect()
}

fn pair(xg: Option<[f64; 2]>) -> [Option<f64>; 2] {
    xg.map_or([None, None], |[home, away]| [Some(home), Some(away)])
}
