//! Season by season: what a team did a match in every season, and the league's best
//! and worst beside it.

use askama::Template;
use serde::Serialize;

use super::super::comparison::{self, ALLOWED, MEASURES, PASS_COMPLETION, SHARE_OF_PASSES, Season};
use super::super::context::{self, Extreme};
use super::super::controls::{Column, Segmented};
use super::super::text::{POINTS_NOTE, both, non_penalty, table_label};
use super::{Club, Panel, UNAVAILABLE, percent, rate};

const FORM: &str = "team-history-controls";

/// The measure that the page's records are of.
const DIFFERENCE: usize = 2;
const POINTS: usize = 3;

/// The order of the measures in the table.
const ORDER: [usize; MEASURES] = [DIFFERENCE, 0, ALLOWED, POINTS];

const MEASURE: Segmented = Segmented::new(
    "Compare",
    "measure",
    FORM,
    &[
        ("difference", "Goal differential"),
        ("for", "Goals scored"),
        ("against", "Goals allowed"),
        ("points", "Points"),
        ("share", SHARE_OF_PASSES),
        ("final-third", "Final-third passes"),
        ("completion", PASS_COMPLETION),
    ],
    "difference",
)
.subject();

const SERIES: Segmented = Segmented::new(
    "Show",
    "series",
    FORM,
    &[("both", "Goals and xG"), ("goals", "Goals"), ("xg", "xG")],
    "both",
);

const LEADING: [Column; 2] = [
    Column::new("season", "Season", "Season").sorted("descending"),
    Column::new("played", "Played", "Played"),
];

/// Apart from the rest, because nothing is expected of them.
const PASSES: [Column; 3] = [
    Column::new("share", "Share", SHARE_OF_PASSES),
    Column::new(
        "final-third",
        "Final-third share",
        "Final-third share of passes",
    ),
    Column::new("completion", "Completed", "Completed passes"),
];

const COLUMNS: [Column; 8] = [
    Column::new("difference-actual", "Goals", "Goal differential: Goals").by_basis(),
    Column::new("difference-expected", "xG", "Goal differential: xG").by_basis(),
    Column::new("for-actual", "Goals", "Goals scored: Goals").by_basis(),
    Column::new("for-expected", "xG", "Goals scored: xG").by_basis(),
    Column::new("against-actual", "Goals", "Goals allowed: Goals").by_basis(),
    Column::new("against-expected", "xG", "Goals allowed: xG").by_basis(),
    Column::new("points-actual", "Points", "Points: Points").by_basis(),
    Column::new("points-expected", "xPoints", "Points: xPoints").by_basis(),
];

#[derive(Serialize, Template)]
#[template(path = "explore/team_history.html")]
pub struct TeamHistory {
    teams: Vec<Club>,
    team: Club,
    /// The team's seasons, newest first.
    rows: Vec<Row>,
    missing_xg: bool,
    missing_xpoints: bool,
    /// Goal differential's, then xG differential's.
    context: [Series; 2],
}

#[derive(Serialize)]
struct Row {
    season: String,
    played: usize,
    values: [Cells; MEASURES],
    /// The share of passes, that of final-third passes, and the pass completion.
    passing: [String; 3],
}

#[derive(Serialize)]
struct Cells {
    actual: String,
    expected: String,
}

/// A series' records, and its best and worst in each season.
#[derive(Serialize)]
struct Series {
    label: &'static str,
    /// Empty without a record.
    since: String,
    high: Option<Bound>,
    low: Option<Bound>,
    seasons: Vec<InSeason>,
}

#[derive(Serialize)]
struct InSeason {
    year: String,
    active: bool,
    /// The team's, such as "4th of 12".
    rank: Option<String>,
    high: Option<Bound>,
    low: Option<Bound>,
}

#[derive(Serialize)]
struct Bound {
    value: String,
    holders: Vec<String>,
}

impl TeamHistory {
    pub fn new(seasons: &[Season], teams: &[Club], team: &Club) -> Self {
        let own = seasons.iter().filter_map(|season| {
            let own = season.teams.iter().find(|other| other.id == team.id)?;
            Some((season.year, own))
        });
        let own: Vec<_> = own.collect();
        let missing = |measures: &[usize]| {
            let mut values = own
                .iter()
                .flat_map(|(_, own)| measures.iter().map(|measure| own.values[*measure]));
            values.any(|value| value.expected.is_none())
        };
        Self {
            teams: teams.to_vec(),
            team: team.clone(),
            missing_xg: missing(&[0, ALLOWED, DIFFERENCE]),
            missing_xpoints: missing(&[POINTS]),
            rows: own
                .iter()
                .map(|(year, own)| Row {
                    season: (*year).into(),
                    played: own.played,
                    values: ORDER.map(|measure| {
                        let value = own.values[measure];
                        Cells {
                            actual: rate(value.actual),
                            expected: value.expected.map_or(UNAVAILABLE.into(), rate),
                        }
                    }),
                    passing: [
                        own.share_of_passes,
                        own.share_of_final_third,
                        own.pass_completion,
                    ]
                    .map(|value| value.map_or(UNAVAILABLE.into(), percent)),
                })
                .collect(),
            context: [
                series(seasons, team, false, "Goal differential"),
                series(seasons, team, true, "xG differential"),
            ],
        }
    }
}

fn series(seasons: &[Season], team: &Club, expected: bool, label: &'static str) -> Series {
    let series = context::series(seasons, label.into(), |team| {
        team.values[DIFFERENCE].get(expected)
    });
    let ranges = series.seasons.iter().zip(seasons);
    let ranges = ranges.filter(|(range, _)| range.teams > 0);
    Series {
        label,
        since: series.since.into(),
        high: series.high.as_ref().map(bound),
        low: series.low.as_ref().map(bound),
        seasons: ranges
            .map(|(range, season)| InSeason {
                year: range.season.into(),
                active: range.active,
                rank: rank(season, team, expected),
                high: range.high.as_ref().map(bound),
                low: range.low.as_ref().map(bound),
            })
            .collect(),
    }
}

/// None unless every team has a value, and the team is one of them.
fn rank(season: &Season, team: &Club, expected: bool) -> Option<String> {
    let at = season.teams.iter().position(|other| other.id == team.id)?;
    let values = season.teams.iter();
    let values = values.map(|team| team.values[DIFFERENCE].get(expected));
    let values: Vec<f64> = values.collect::<Option<_>>()?;
    let (rank, _) = comparison::rank(&values, at, false);
    Some(format!("{rank} of {}", values.len()))
}

fn bound(extreme: &Extreme) -> Bound {
    let holders = extreme.holders.iter();
    let holders = holders.map(|h| format!("{} · {} · {} played", h.name, h.season, h.played));
    Bound {
        value: rate(extreme.value),
        holders: holders.collect(),
    }
}

impl Panel for TeamHistory {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
