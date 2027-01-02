//! Match by match: a team's results through a season, with trailing averages.

use std::fmt::Write;

use askama::Template;
use serde::Serialize;

use super::super::archive::TeamMatch;
use super::super::benchmarks;
use super::super::comparison::{self, ALLOWED, SHARE_OF_PASSES, Season, Value};
use super::super::text::{both, non_penalty, table_label};
use super::{Club, NO_VENUE_DATE, Panel, UNAVAILABLE, rate, result, score, venue};
use crate::venues;

/// How many matches each average is of. `explore.js` can change it.
const WINDOW: usize = 5;
const SMOOTHING: [usize; 3] = [3, WINDOW, 10];

const VIEWS: [(&str, &str); 7] = [
    ("balance", "Scoring balance"),
    ("compare", "Goals vs xG"),
    ("difference", "Margins"),
    ("points", "Points vs xPoints"),
    ("relative", "Benchmarks"),
    ("comebacks", "Comebacks and leads"),
    ("passes", SHARE_OF_PASSES),
];

const AVERAGES: [(&str, &str); 4] = [
    ("goals", "Goals"),
    ("xg", "xG"),
    ("points", "Points"),
    ("xpoints", "xPoints"),
];

/// The table's columns before the averages, each with the key that sorts by it, if
/// any does. It starts in the order of the first.
const COLUMNS: [(&str, &str); 10] = [
    ("match", "Match"),
    ("", "Date (venue local)"),
    ("venue", "Venue"),
    ("", "Opponent"),
    ("", "Score"),
    ("result", "Result"),
    ("", "Points"),
    ("", "xG for"),
    ("", "xG against"),
    ("", "xPoints"),
];

const AVERAGED: [&str; 4] = ["Goals scored", "Goals allowed", "xG scored", "xG allowed"];

#[derive(Serialize, Template)]
#[template(path = "explore/season_trend.html")]
#[expect(clippy::struct_excessive_bools, reason = "each shows a different part")]
pub struct SeasonTrend {
    /// Every season, newest first, and every team.
    seasons: Vec<String>,
    teams: Vec<Club>,
    team: Club,
    /// The team, as the season named it.
    named: Club,
    shown: String,
    active: bool,
    /// The matches, in the order played.
    rows: Vec<Row>,
    missing_xg: bool,
    /// Whether a match's venue has no known time zone.
    missing_date: bool,
    /// Whether the season's opponents can be rated.
    adjusts: bool,
    note: String,
    /// What the team can be compared with.
    references: Vec<(&'static str, &'static str)>,
}

#[derive(Serialize)]
struct Row {
    /// The address of the match's page.
    path: String,
    /// The cells after the match's number.
    cells: Vec<String>,
}

/// The cell that links to the match's page.
const SCORE: usize = 3;

impl SeasonTrend {
    /// `shown` is one of the seasons.
    pub fn new(seasons: &[Season], teams: &[Club], team: &Club, shown: &str) -> Self {
        let season = seasons.iter().find(|season| season.year == shown);
        let all = season.map_or(&[][..], |season| &season.teams);
        let own = all.iter().find(|other| other.id == team.id);
        let matches = own.map_or(&[][..], |own| own.matches);
        let values: Vec<_> = matches.iter().map(comparison::match_values).collect();
        let name = |id: &str| {
            let team = all.iter().find(|team| team.id == id);
            team.map_or(id, |team| team.name).to_owned()
        };
        let dates: Vec<_> = matches
            .iter()
            .map(|m| m.zone.map(|zone| venues::date(m.kickoff, zone)))
            .collect();
        let rows = matches.iter().zip(&dates).enumerate();
        let rows = rows.map(|(at, (m, date))| {
            let date = date.clone().unwrap_or_else(|| NO_VENUE_DATE.into());
            let pages = season.map_or("", |season| &season.pages);
            Row {
                path: format!("{pages}{}", m.id),
                cells: cells(m, date, name(m.opponent), &values[..=at]),
            }
        });
        let coverage = season.and_then(|season| season.opponents.as_ref());
        let mut note =
            format!("Each point averages the last {WINDOW} matches, including that one.");
        if let Some(coverage) = coverage {
            note.push_str(" Adjust for opponents rescales values to an average opponent at a neutral venue with even rest.");
            if coverage.xg_matches != coverage.completed {
                let _ = write!(
                    note,
                    " Opponent ratings use {} of {} matches with xG.",
                    coverage.xg_matches, coverage.completed
                );
            }
        }
        let active = season.is_some_and(|season| season.active);
        let mut references = vec![("team", "None (team average only)")];
        references.extend(benchmarks::labels(active));
        Self {
            seasons: seasons.iter().map(|season| season.year.into()).collect(),
            teams: teams.to_vec(),
            team: team.clone(),
            named: own.map_or_else(|| team.clone(), Club::in_season),
            shown: shown.into(),
            active,
            rows: rows.collect(),
            missing_xg: matches.iter().any(|m| m.xg.is_none()),
            missing_date: dates.iter().any(Option::is_none),
            adjusts: coverage.is_some(),
            note,
            references,
        }
    }
}

/// `so_far` has the values of each match up to this one.
fn cells(
    m: &TeamMatch,
    date: String,
    opponent: String,
    so_far: &[[Value; comparison::MEASURES]],
) -> Vec<String> {
    let shown = |value: Option<f64>| value.map_or(UNAVAILABLE.into(), rate);
    let mean = |measure: usize, expected| {
        let values = so_far.iter().map(|each| each[measure].get(expected));
        shown(trailing(&values.collect::<Vec<_>>()))
    };
    vec![
        date,
        venue(m).into(),
        opponent,
        score(m.score),
        result(m).into(),
        m.points.to_string(),
        shown(m.xg.map(|xg| xg[0])),
        shown(m.xg.map(|xg| xg[1])),
        shown(m.xpoints),
        mean(0, false),
        mean(ALLOWED, false),
        mean(0, true),
        mean(ALLOWED, true),
    ]
}

/// The average of the last matches, or of all of them until there are enough. One
/// without a value leaves a gap, not an average of the others.
#[expect(clippy::cast_precision_loss, reason = "the window is small")]
fn trailing(values: &[Option<f64>]) -> Option<f64> {
    let last = &values[values.len().saturating_sub(WINDOW)..];
    let each = last.iter().map(|value| Some((*value)? / last.len() as f64));
    each.sum()
}

impl Panel for SeasonTrend {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_average_is_of_the_last_five_and_skips_no_match() {
        let values = [Some(9.0), Some(1.0), Some(2.0), Some(3.0)];
        assert_eq!(trailing(&values[..1]), Some(9.0));
        assert_eq!(trailing(&values[..2]), Some(5.0));
        let mut values = values.to_vec();
        values.extend([Some(4.0), Some(5.0)]);
        assert_eq!(trailing(&values).map(rate), Some("3.00".into()));
        values.push(None);
        assert_eq!(trailing(&values), None);
        values.extend([Some(1.0); 4]);
        assert_eq!(trailing(&values), None);
        values.push(Some(1.0));
        assert_eq!(trailing(&values).map(rate), Some("1.00".into()));
    }
}
