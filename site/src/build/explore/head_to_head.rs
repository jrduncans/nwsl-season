//! Head to head's match list, which also has every match the other views list:
//! each regular-season match once, with what the browser needs to draw it from
//! either side and on either basis. Go's `headToHeadPayload`.

use std::collections::BTreeMap;

use nwsl_engine::forecast_models::{self, Opponents, Scored, opponents};
use serde::Serialize;

use super::archive::{Season, Summary, TeamMatch};
use super::venues;
use crate::build::stage::logo;
use crate::records::Status;

#[derive(Serialize)]
pub struct Payload<'a> {
    pub teams: Vec<TeamName<'a>>,
    pub seasons: Vec<SeasonNames<'a>>,
    pub fixtures: Vec<Fixture<'a>>,
}

/// A team, as Go writes its `teamNameView`.
#[derive(Serialize, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct TeamName<'a> {
    #[serde(rename = "ID")]
    pub id: &'a str,
    pub name: &'a str,
    #[serde(rename = "LogoURL")]
    pub logo_url: String,
    pub code: &'a str,
}

#[derive(Serialize)]
pub struct SeasonNames<'a> {
    pub year: &'a str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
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
        let opponents = factors(season);
        for team in &summary.teams {
            let Some(&home) = numbers.get(team.id) else {
                continue;
            };
            for m in team.matches.iter().filter(|m| m.home) {
                let Some(&away) = numbers.get(m.opponent) else {
                    continue;
                };
                let date = venues::date(m.kickoff, m.stadium, m.id);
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
                };
                fixtures.push((m.kickoff, fixture));
            }
        }
    }
    fixtures.sort_by(|(a, x), (b, y)| a.cmp(b).then(x.id.cmp(y.id)));
    Payload {
        teams,
        seasons,
        fixtures: fixtures.into_iter().map(|(_, fixture)| fixture).collect(),
    }
}

fn pair(xg: Option<[f64; 2]>) -> [Option<f64>; 2] {
    xg.map_or([None, None], |[home, away]| [Some(home), Some(away)])
}

/// Each finished match's opponent factors, by ID, for both sides.
fn factors<'a>(season: &Season<'a>) -> BTreeMap<&'a str, [[f64; 3]; 2]> {
    let ids: Vec<&str> = season.names.keys().copied().collect();
    let number = |id: &str| ids.iter().position(|other| *other == id);
    let mut matches: Vec<_> = season
        .matches
        .iter()
        .filter(|m| m.status != Status::Abandoned)
        .collect();
    matches.sort_by_key(|m| m.kickoff);
    let mut fitted = Vec::new();
    for m in &matches {
        let (Some(home), Some(away)) = (number(m.home), number(m.away)) else {
            return BTreeMap::new();
        };
        let finished = m.status == Status::FullTime;
        fitted.push(forecast_models::Match {
            teams: [home, away],
            kickoff: m.kickoff.as_second(),
            goals: m
                .score
                .filter(|_| finished)
                .map(|score| score.map(u32::cast_signed)),
            xg: m.xg.filter(|_| finished).map(|xg| xg.all),
            non_penalty_xg: None,
        });
    }
    let before = Scored {
        matches: season.before.0,
        total: season.before.1,
    };
    let Some(Opponents { factors, .. }) = opponents(ids.len(), &fitted, &before) else {
        return BTreeMap::new();
    };
    let sides = matches.iter().zip(factors);
    sides
        .filter_map(|(m, pair)| {
            let pair = pair?.map(|side| [side.scored, side.allowed, side.expected_points]);
            Some((m.id, pair))
        })
        .collect()
}
