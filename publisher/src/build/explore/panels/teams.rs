//! Compare teams: what each team did in a season against its xG and xPoints.

use askama::Template;
use serde::Serialize;

use super::super::archive::Summary;
use super::super::comparison::{self, MEASURES, PASS_COMPLETION, SHARE_OF_PASSES};
use super::super::controls::{Column, Segmented};
use super::super::text::{POINTS_NOTE, both, non_penalty};
use super::{Panel, UNAVAILABLE, gap, rate};
use crate::build::stage::logo;

/// Goals scored, goals allowed, goal differential, and points, in the order of the
/// table's columns.
const ORDER: [usize; MEASURES] = [DIFFERENCE, 0, 1, POINTS];
const DIFFERENCE: usize = 2;
const POINTS: usize = 3;

const FORM: &str = "team-controls";

const MEASURE: Segmented = Segmented::new(
    "Compare",
    "measure",
    FORM,
    &[
        ("difference", "Goal differential"),
        ("for", "Goals scored"),
        ("against", "Goals allowed"),
        ("points", "Points"),
    ],
    "difference",
)
.subject();

const QUADRANT: Segmented = Segmented::new(
    "Show",
    "quadrant-data",
    FORM,
    &[("goals", "Goals"), ("xg", "xG"), ("both", "Goals and xG")],
    "goals",
)
.subject()
.hidden();

const PASSING: Segmented = Segmented::new(
    "Show",
    "passes-show",
    FORM,
    &[
        ("share", SHARE_OF_PASSES),
        ("final-third", "Final-third passes"),
        ("completion", PASS_COMPLETION),
    ],
    "share",
)
.subject()
.hidden();

const PASSES: Segmented = Segmented::new(
    "Compare with",
    "passes-data",
    FORM,
    &[("xg", "xG"), ("allowed", "xG allowed")],
    "xg",
)
.hidden();

const UNITS: Segmented = Segmented::new(
    "Values",
    "units",
    FORM,
    &[("per-match", "Per match"), ("total", "Totals")],
    "per-match",
);

const LEADING: [Column; 2] = [
    Column::new("name", "Team", "Team"),
    Column::new("played", "Played", "Played"),
];

const COLUMNS: [Column; 12] = [
    Column::new("difference-actual", "Actual", "Goal differential: Actual").by_basis(),
    Column::new("difference-expected", "xG", "Goal differential: xG").by_basis(),
    Column::new("difference-gap", "Gap", "Goal differential: Gap")
        .by_basis()
        .sorted("descending"),
    Column::new("for-actual", "Actual", "Goals scored: Actual").by_basis(),
    Column::new("for-expected", "xG", "Goals scored: xG").by_basis(),
    Column::new("for-gap", "Gap", "Goals scored: Gap").by_basis(),
    Column::new("against-actual", "Actual", "Goals allowed: Actual").by_basis(),
    Column::new("against-expected", "xG", "Goals allowed: xG").by_basis(),
    Column::new("against-gap", "Gap", "Goals allowed: Gap").by_basis(),
    Column::new("points-actual", "Actual", "Points: Actual").by_basis(),
    Column::new("points-expected", "xPoints", "Points: xPoints").by_basis(),
    Column::new("points-gap", "Gap", "Points: Gap").by_basis(),
];

#[derive(Serialize, Template)]
#[template(path = "explore/compare_teams.html")]
pub struct Teams {
    /// Every season, newest first.
    seasons: Vec<&'static str>,
    shown: &'static str,
    /// By how far each team's goal differential was above its xG's.
    rows: Vec<Team>,
    missing_xg: bool,
}

#[derive(Serialize)]
struct Team {
    name: String,
    logo: String,
    played: usize,
    values: [Cells; MEASURES],
}

#[derive(Serialize)]
struct Cells {
    actual: String,
    expected: String,
    gap: String,
}

impl Teams {
    /// `shown` is one of the seasons.
    pub fn new(summaries: &[Summary], shown: &'static str) -> Self {
        let season = summaries
            .iter()
            .find(|summary| summary.season.year == shown);
        let season = season.filter(|summary| summary.compares_teams());
        let mut teams: Vec<_> = season.map_or(vec![], |summary| {
            let names = &summary.season.names;
            let teams = summary.teams.iter();
            teams
                .map(|team| {
                    let name = names.get(team.id).copied().unwrap_or(team.id);
                    (name, team, comparison::per_match(team))
                })
                .collect()
        });
        teams.sort_by(|(a_name, a, a_values), (b_name, b, b_values)| {
            let gap = |values: &[comparison::Value; MEASURES]| {
                let value = values[DIFFERENCE];
                value.expected.map(|expected| value.actual - expected)
            };
            // None is less than any number, so those are last.
            let by_gap = gap(b_values).partial_cmp(&gap(a_values));
            let by_gap = by_gap.unwrap_or(std::cmp::Ordering::Equal);
            by_gap.then(a_name.cmp(b_name)).then(a.id.cmp(b.id))
        });
        let mut goals = teams.iter().flat_map(|(_, _, values)| &values[..POINTS]);
        Self {
            seasons: summaries.iter().rev().map(|s| s.season.year).collect(),
            shown,
            missing_xg: goals.any(|value| value.expected.is_none()),
            rows: teams
                .into_iter()
                .map(|(name, team, values)| Team {
                    name: name.into(),
                    logo: logo(team.id),
                    played: team.played,
                    values: ORDER.map(|measure| cells(values[measure])),
                })
                .collect(),
        }
    }

    fn is_shown(&self, season: &str) -> bool {
        season == self.shown
    }
}

fn cells(value: comparison::Value) -> Cells {
    let expected = value.expected;
    Cells {
        actual: rate(value.actual),
        expected: expected.map_or(UNAVAILABLE.into(), rate),
        gap: expected.map_or(UNAVAILABLE.into(), |expected| gap(value.actual - expected)),
    }
}

impl Panel for Teams {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
