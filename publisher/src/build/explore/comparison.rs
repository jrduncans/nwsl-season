//! Every team in each season on one basis, which Compare teams, Rankings, Match by
//! match, and Season by season draw.

use std::collections::BTreeMap;

use serde::Serialize;

use super::archive::{Basis, Summary, TeamMatch, TeamScoring};
use super::benchmarks::{self, Benchmark, Projection};
use super::context::PlayoffLine;
use super::nil_if_empty;
use super::opponents::{self, Coverage};
use super::panels::percent;
use super::payload::{fixed, rounded};
use super::text;
use crate::build::numbers::{minus, ordinal};
use crate::build::stage::{logo, match_pages};
use crate::records::Thirds;

/// Goals scored, goals allowed, goal differential, and points.
pub const MEASURES: usize = 4;
/// The measure where less is better.
pub const ALLOWED: usize = 1;

/// What we call the passes that a team tried, out of both teams' in its matches.
pub const SHARE_OF_PASSES: &str = "Share of passes";
/// The same, of the passes that each team tried from its own final third.
pub const SHARE_OF_FINAL_THIRD: &str = "Share of final-third passes";
/// How many of a team's passes were completed.
pub const PASS_COMPLETION: &str = "Pass completion";
/// Those that are a percentage, whose units never change.
pub const PASSING: [&str; 3] = [SHARE_OF_PASSES, SHARE_OF_FINAL_THIRD, PASS_COMPLETION];

pub const UNAVAILABLE: &str = "Unavailable";

#[derive(Serialize)]
pub struct Season<'s> {
    #[serde(rename = "season")]
    pub year: &'static str,
    pub active: bool,
    /// None unless its teams can be compared.
    #[serde(serialize_with = "nil_if_empty")]
    pub teams: Vec<Team<'s>>,
    pub benchmarks: Vec<Benchmark<'s>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opponents: Option<Coverage>,
    /// The league context has this.
    #[serde(skip)]
    pub playoff_line: Option<PlayoffLine>,
    /// The address of a match's page, without the ID at its end. The match
    /// list has this.
    #[serde(skip)]
    pub pages: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Team<'s> {
    pub id: &'s str,
    pub name: &'s str,
    pub logo: String,
    pub played: usize,
    xg_covered: usize,
    x_points_covered: usize,
    /// A match.
    pub values: [Value; MEASURES],
    totals: [Value; MEASURES],
    /// A percentage, which doesn't depend on the basis. None unless every match has it.
    pub share_of_passes: Option<f64>,
    /// These two are the same.
    pub share_of_final_third: Option<f64>,
    pub pass_completion: Option<f64>,
    /// From its own third to the final one.
    thirds: Option<Thirds>,
    /// By the values, then by the totals.
    pub rankings: [Vec<Ranking>; 2],
    /// Places in the match list.
    #[serde(rename = "matches")]
    places: Vec<usize>,
    #[serde(skip)]
    pub matches: &'s [TeamMatch<'s>],
}

/// Goals, or points, and the xG or xPoints for them, as the data files have them.
#[derive(Serialize, Clone, Copy, Default)]
pub struct Value {
    pub actual: f64,
    pub expected: Option<f64>,
}

impl Value {
    fn new(actual: f64, expected: Option<f64>) -> Self {
        Self {
            actual: rounded(actual),
            expected: expected.map(rounded),
        }
    }

    pub fn get(self, expected: bool) -> Option<f64> {
        if expected {
            self.expected
        } else {
            Some(self.actual)
        }
    }
}

#[derive(Serialize, Clone)]
pub struct Ranking {
    pub label: String,
    pub value: String,
    pub rank: String,
    /// How far down the ranks it is, from 0 to 100. Empty without a rank.
    pub position: String,
}

/// Every season, newest first. `lines` are the playoff lines of the finished ones,
/// and `places` are each match's in the match list.
pub fn seasons<'s>(
    basis: Basis,
    summaries: &'s [Summary<'s>],
    lines: &BTreeMap<&str, PlayoffLine>,
    places: &BTreeMap<&str, usize>,
    projection: Option<&Projection>,
) -> Vec<Season<'s>> {
    let mut seasons = compared(basis, summaries, places);
    for (season, summary) in seasons.iter_mut().zip(summaries.iter().rev()) {
        let table = benchmarks::Table::new(summary);
        let line = lines.get(season.year).cloned();
        season.playoff_line = line.or_else(|| table.current_playoff_line(summary));
        let projection = projection.filter(|projection| projection.season == season.year);
        season.benchmarks = benchmarks::benchmarks(summary, &table, &season.teams, projection);
    }
    seasons
}

/// The same without benchmarks and playoff lines, which only the data files have.
/// Benchmarks can take a forecast, so a page's facts mustn't wait for them.
pub fn compared<'s>(
    basis: Basis,
    summaries: &'s [Summary<'s>],
    places: &BTreeMap<&str, usize>,
) -> Vec<Season<'s>> {
    let newest_first = summaries.iter().rev();
    newest_first
        .map(|summary| {
            let teams = if summary.compares_teams() {
                teams(basis, summary, places)
            } else {
                vec![]
            };
            Season {
                year: summary.season.year,
                active: summary.in_progress(),
                benchmarks: vec![],
                teams,
                opponents: opponents::adjustment(summary.season).map(|a| a.coverage),
                playoff_line: None,
                pages: match_pages(summary.season.regular),
            }
        })
        .collect()
}

/// The newest season whose teams can be compared, or else the newest.
pub fn default_season(summaries: &[Summary]) -> Option<&'static str> {
    let mut newest_first = summaries.iter().rev();
    let compared = newest_first.find(|summary| summary.compares_teams());
    let shown = compared.or(summaries.last());
    shown.map(|summary| summary.season.year)
}

/// What a team did a match.
#[expect(clippy::cast_precision_loss, reason = "a season is short")]
pub fn per_match(team: &TeamScoring) -> [Value; MEASURES] {
    let played = team.played as f64;
    sums(team).map(|(actual, expected)| {
        Value::new(actual / played, expected.map(|expected| expected / played))
    })
}

/// A team's match, from its side.
#[expect(clippy::cast_precision_loss, reason = "goals are few")]
pub fn match_values(m: &TeamMatch) -> [Value; MEASURES] {
    let value = Value::new;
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
            let matches = team.matches.iter();
            Team {
                id: team.id,
                name: names.get(team.id).copied().unwrap_or(team.id),
                logo: logo(team.id),
                played: team.played,
                xg_covered: team.xg_covered,
                x_points_covered: team.xpoints_covered,
                values: per_match(team),
                totals: totals(team),
                share_of_passes: team.share_of_passes.map(rounded),
                share_of_final_third: team.share_of_final_third().map(rounded),
                pass_completion: team.pass_completion().map(rounded),
                thirds: team.thirds.map(|[own, _]| own),
                rankings: Default::default(),
                places: matches.filter_map(|m| places.get(m.id).copied()).collect(),
                matches: &team.matches,
            }
        })
        .collect();
    let values: Vec<_> = teams.iter().map(|team| team.values).collect();
    let totals: Vec<_> = teams.iter().map(|team| team.totals).collect();
    let passing = teams.iter().map(|team| {
        [
            team.share_of_passes,
            team.share_of_final_third,
            team.pass_completion,
        ]
    });
    let passing: Vec<_> = passing.collect();
    for (at, team) in teams.iter_mut().enumerate() {
        team.rankings = [(&values, 2), (&totals, 0)].map(|(values, decimals)| {
            let mut ranks = rankings(basis, values, at, decimals);
            for (measure, label) in PASSING.into_iter().enumerate() {
                let each: Vec<_> = passing.iter().map(|values| values[measure]).collect();
                ranks.push(ranking(label.into(), &each, at, false, percent));
            }
            ranks
        });
    }
    teams
}

fn totals(team: &TeamScoring) -> [Value; MEASURES] {
    sums(team).map(|(actual, expected)| Value::new(actual, expected))
}

#[expect(clippy::cast_precision_loss, reason = "goals are few")]
fn sums(team: &TeamScoring) -> [(f64, Option<f64>); MEASURES] {
    let difference = team.xg_for.zip(team.xg_against);
    [
        (team.goals_for as f64, team.xg_for),
        (team.goals_against as f64, team.xg_against),
        (
            (team.goals_for - team.goals_against) as f64,
            difference.map(|(scored, allowed)| scored - allowed),
        ),
        (f64::from(team.points), team.xpoints),
    ]
}

/// One team's ranks: by goals scored, goals allowed, and goal differential, then by
/// xG for each. Goals show this many decimals, and xG two.
fn rankings(basis: Basis, teams: &[[Value; MEASURES]], at: usize, decimals: u8) -> Vec<Ranking> {
    let labels = [
        ["Goals scored", "Goals allowed", "Goal differential"],
        ["xG", "xG allowed", "xG differential"],
    ];
    let mut ranks = vec![];
    for (labels, expected) in labels.into_iter().zip([false, true]) {
        for (measure, label) in labels.into_iter().enumerate() {
            let each = teams.iter().map(|values| values[measure].get(expected));
            let each: Vec<_> = each.collect();
            let decimals = if expected { 2 } else { decimals };
            let text = |value| minus(&fixed(value, decimals));
            let label = text::on(basis, label);
            ranks.push(ranking(label, &each, at, measure == ALLOWED, text));
        }
    }
    ranks
}

/// One team's rank by one value.
fn ranking(
    label: String,
    each: &[Option<f64>],
    at: usize,
    less_is_better: bool,
    text: impl Fn(f64) -> String,
) -> Ranking {
    // A team without a value could belong anywhere, so then nobody has a rank.
    let all: Option<Vec<f64>> = each.iter().copied().collect();
    let ranked = all.map(|all| rank(&all, at, less_is_better));
    let (rank, position) = ranked.unwrap_or((UNAVAILABLE.into(), String::new()));
    Ranking {
        label,
        value: each[at].map_or(UNAVAILABLE.into(), text),
        rank,
        position,
    }
}

/// A value's rank, such as "Tied 4th", and how far down it is. Ties share a rank,
/// and the next one skips.
#[expect(clippy::cast_precision_loss, reason = "a league has few teams")]
#[expect(clippy::float_cmp, reason = "a tie is exact")]
pub fn rank(values: &[f64], at: usize, less_is_better: bool) -> (String, String) {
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
