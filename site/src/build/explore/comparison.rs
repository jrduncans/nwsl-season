//! Every team in each season on one basis, which Compare teams, Rankings, Match by
//! match, and Season by season draw. Go's `exploreTeamSeasonsFor`.

use std::collections::BTreeMap;

use serde::Serialize;

use super::archive::{Basis, Summary, TeamMatch, TeamScoring};
use super::benchmarks::{self, Benchmark, Projection};
use super::context::PlayoffLine;
use super::nil_if_empty;
use super::opponents::{self, Coverage};
use crate::build::numbers::minus;
use crate::build::stage::logo;

/// Goals scored, goals allowed, goal differential, and points.
pub const MEASURES: usize = 4;
/// The measure where less is better.
pub const ALLOWED: usize = 1;

const UNAVAILABLE: &str = "Unavailable";

#[derive(Serialize)]
pub struct Season<'s> {
    #[serde(rename = "season")]
    pub year: &'s str,
    pub active: bool,
    /// None unless its teams can be compared.
    #[serde(serialize_with = "nil_if_empty")]
    pub teams: Vec<Team<'s>>,
    pub benchmarks: Vec<Benchmark<'s>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    opponents: Option<Coverage>,
    /// The league context has this.
    #[serde(skip)]
    pub playoff_line: Option<PlayoffLine>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Team<'s> {
    pub id: &'s str,
    pub name: &'s str,
    logo: String,
    pub played: usize,
    xg_covered: usize,
    x_points_covered: usize,
    /// A match.
    pub values: [Value; MEASURES],
    totals: [Value; MEASURES],
    /// By the values, then by the totals.
    rankings: [Vec<Ranking>; 2],
    /// Places in the shared data's match list.
    #[serde(rename = "matches")]
    places: Vec<usize>,
    #[serde(skip)]
    pub matches: &'s [TeamMatch<'s>],
}

/// Goals, or points, and the xG or xPoints for them.
#[derive(Serialize, Clone, Copy, Default)]
pub struct Value {
    pub actual: f64,
    pub expected: Option<f64>,
}

impl Value {
    pub fn get(self, expected: bool) -> Option<f64> {
        if expected {
            self.expected
        } else {
            Some(self.actual)
        }
    }
}

#[derive(Serialize, Clone)]
struct Ranking {
    label: String,
    value: String,
    rank: String,
    /// How far down the ranks it is, from 0 to 100.
    position: String,
}

/// Every season, newest first. `lines` are the playoff lines of the finished ones,
/// and `places` are each match's in the shared data's list.
pub fn seasons<'s>(
    basis: Basis,
    summaries: &'s [Summary<'s>],
    lines: &BTreeMap<&str, PlayoffLine>,
    places: &BTreeMap<&str, usize>,
    projection: Option<&Projection>,
) -> Vec<Season<'s>> {
    let newest_first = summaries.iter().rev();
    newest_first
        .map(|summary| {
            let year = summary.season.year;
            let teams = if summary.compares_teams() {
                teams(basis, summary, places)
            } else {
                vec![]
            };
            let table = benchmarks::Table::new(summary);
            let line = lines.get(year).cloned();
            let projection = projection.filter(|projection| projection.season == year);
            Season {
                year,
                active: summary.in_progress(),
                benchmarks: benchmarks::benchmarks(summary, &table, &teams, projection),
                teams,
                opponents: opponents::adjustment(summary.season).map(|a| a.coverage),
                playoff_line: line.or_else(|| table.current_playoff_line(summary)),
            }
        })
        .collect()
}

/// The newest season whose teams can be compared, or else the newest.
pub fn default_season<'s>(seasons: &[Season<'s>]) -> &'s str {
    let compared = seasons.iter().find(|season| !season.teams.is_empty());
    compared
        .or(seasons.first())
        .map_or("", |season| season.year)
}

/// A team's match, from its side.
#[expect(clippy::cast_precision_loss, reason = "goals are few")]
pub fn match_values(m: &TeamMatch) -> [Value; MEASURES] {
    let value = |actual, expected| Value { actual, expected };
    let [scored, allowed] = m.goals;
    [
        value(scored as f64, m.xg.map(|xg| xg[0])),
        value(allowed as f64, m.xg.map(|xg| xg[1])),
        value((scored - allowed) as f64, m.xg.map(|xg| xg[0] - xg[1])),
        value(f64::from(m.points), m.xpoints),
    ]
}

fn teams<'s>(
    basis: Basis,
    summary: &'s Summary<'s>,
    places: &BTreeMap<&str, usize>,
) -> Vec<Team<'s>> {
    let names = &summary.season.names;
    let mut teams: Vec<Team> = summary
        .teams
        .iter()
        .map(|team| {
            let totals = totals(team);
            #[expect(clippy::cast_precision_loss, reason = "a season is short")]
            let played = team.played as f64;
            let matches = team.matches.iter();
            Team {
                id: team.id,
                name: names.get(team.id).copied().unwrap_or(team.id),
                logo: logo(team.id),
                played: team.played,
                xg_covered: team.xg_covered,
                x_points_covered: team.xpoints_covered,
                values: totals.map(|total| Value {
                    actual: total.actual / played,
                    expected: total.expected.map(|expected| expected / played),
                }),
                totals,
                rankings: Default::default(),
                places: matches.filter_map(|m| places.get(m.id).copied()).collect(),
                matches: &team.matches,
            }
        })
        .collect();
    let values: Vec<_> = teams.iter().map(|team| team.values).collect();
    let totals: Vec<_> = teams.iter().map(|team| team.totals).collect();
    for (at, team) in teams.iter_mut().enumerate() {
        team.rankings = [
            rankings(basis, &values, at, 2),
            rankings(basis, &totals, at, 0),
        ];
    }
    teams
}

#[expect(clippy::cast_precision_loss, reason = "goals are few")]
fn totals(team: &TeamScoring) -> [Value; MEASURES] {
    let value = |actual, expected| Value { actual, expected };
    let difference = team.xg_for.zip(team.xg_against);
    [
        value(team.goals_for as f64, team.xg_for),
        value(team.goals_against as f64, team.xg_against),
        value(
            (team.goals_for - team.goals_against) as f64,
            difference.map(|(scored, allowed)| scored - allowed),
        ),
        value(f64::from(team.points), team.xpoints),
    ]
}

/// One team's ranks: by goals scored, goals allowed, and goal differential, then by
/// xG for each. Goals show this many decimals, and xG two.
fn rankings(basis: Basis, teams: &[[Value; MEASURES]], at: usize, decimals: usize) -> Vec<Ranking> {
    let labels = [
        ["Goals scored", "Goals allowed", "Goal differential"],
        ["xG", "xG allowed", "xG differential"],
    ];
    let mut ranks = vec![];
    for (labels, expected) in labels.into_iter().zip([false, true]) {
        for (measure, label) in labels.into_iter().enumerate() {
            let each = teams.iter().map(|values| values[measure].get(expected));
            let own = teams[at][measure].get(expected);
            let decimals = if expected { 2 } else { decimals };
            // A team without xG could belong anywhere, so then nobody has a rank.
            let all: Option<Vec<f64>> = each.collect();
            let ranked = all.map(|all| rank(&all, at, measure == ALLOWED));
            let (rank, position) = ranked.unwrap_or((UNAVAILABLE.into(), String::new()));
            ranks.push(Ranking {
                label: basis.label(label),
                value: own.map_or(UNAVAILABLE.into(), |own| {
                    minus(&format!("{own:.decimals$}"))
                }),
                rank,
                position,
            });
        }
    }
    ranks
}

/// A value's rank, such as "Tied 4th", and how far down it is. Ties share a rank,
/// and the next one skips.
#[expect(clippy::cast_precision_loss, reason = "a league has few teams")]
#[expect(clippy::float_cmp, reason = "a tie is exact")]
fn rank(values: &[f64], at: usize, less_is_better: bool) -> (String, String) {
    let own = values[at];
    let better = |value: f64| {
        if less_is_better {
            value < own
        } else {
            value > own
        }
    };
    let ahead = values.iter().filter(|value| better(**value)).count();
    let tied = values.iter().filter(|value| **value == own).count() > 1;
    let position = if values.len() > 1 {
        100.0 * ahead as f64 / (values.len() - 1) as f64
    } else {
        0.0
    };
    let tied = if tied { "Tied " } else { "" };
    (
        format!("{tied}{}", ordinal(ahead + 1)),
        format!("{position:.4}"),
    )
}

fn ordinal(n: usize) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ties_share_a_rank_and_the_next_one_skips() {
        let values = [1.5, 2.0, 1.5, 0.5];
        let ranks = |less| [0, 1, 2, 3].map(|at| rank(&values, at, less).0);
        assert_eq!(ranks(false), ["Tied 2nd", "1st", "Tied 2nd", "4th"]);
        assert_eq!(ranks(true), ["Tied 2nd", "4th", "Tied 2nd", "1st"]);
        assert_eq!(rank(&values, 3, false).1, "100.0000");
        assert_eq!(rank(&values, 0, false).1, "33.3333");
        assert_eq!(
            [11, 12, 13, 21].map(ordinal),
            ["11th", "12th", "13th", "21st"]
        );
    }

    #[test]
    fn nobody_has_an_xg_rank_unless_every_team_has_xg() {
        let team = |actual, expected| [Value { actual, expected }; MEASURES];
        let teams = [team(1.0, Some(1.25)), team(-2.0, None)];
        let first = rankings(Basis::NonPenalty, &teams, 0, 2);
        assert_eq!(first[0].label, "Non-penalty goals scored");
        assert_eq!((&*first[0].value, &*first[0].rank), ("1.00", "1st"));
        assert_eq!(first[3].label, "npxG");
        assert_eq!((&*first[3].value, &*first[3].rank), ("1.25", UNAVAILABLE));
        let second = rankings(Basis::All, &teams, 1, 0);
        assert_eq!(second[2].value, "−2");
        assert_eq!((&*second[3].value, &*second[3].position), (UNAVAILABLE, ""));
    }
}
