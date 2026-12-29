//! Team-seasons: the best and worst seasons that teams have had, by points a
//! match.

use askama::Template;
use serde::Serialize;

use super::super::controls::{Column, Segmented};
use super::super::payload::rounded;
use super::super::team_seasons::{POINTS, TeamSeason};
use super::super::text::{POINTS_NOTE, table_label};
use super::{Panel, UNAVAILABLE, gap, rate};

/// The most points a match can earn, where the scale ends.
const MOST_POINTS: f64 = 3.0;

/// How many bars each end has, if there are more team-seasons than fit.
const EACH_END: usize = 10;

const SCATTER: &str = "Eligible regular-season team-seasons since 2016. One dot per team-season with complete expected data. Horizontal axis: xPoints per match (expected). Vertical axis: Points per match (actual). Dashed diagonal: actual matches expected. Hollow dots are in-progress seasons.";

const FORM: &str = "team-seasons-controls";

const MEASURE: Segmented = Segmented::new(
    "Measure",
    "team-seasons-measure",
    FORM,
    &[
        ("points", "Points"),
        ("for", "Goals scored"),
        ("against", "Goals allowed"),
        ("difference", "Goal differential"),
        ("won-from-behind", "Points won from behind"),
        ("dropped-from-ahead", "Points dropped from ahead"),
    ],
    "points",
)
.subject();

const DISPLAY: Segmented = Segmented::new(
    "Chart",
    "team-seasons-display",
    FORM,
    &[("ranking", "Ranking"), ("scatter", "Scatter")],
    "ranking",
);

const RANK_BY: Segmented = Segmented::new(
    "Rank by",
    "team-seasons-rank-by",
    FORM,
    &[
        ("actual", "Actual"),
        ("expected", "Expected"),
        ("gap", "Gap"),
    ],
    "actual",
);

const COLUMNS: [Column; 7] = [
    Column::new("rank", "Rank", "Rank").sorted("ascending"),
    Column::new("team", "Team", "Team"),
    Column::new("season", "Season", "Season"),
    Column::new("played", "Matches", "Matches"),
    Column::new("actual", "Actual", "Actual"),
    Column::new("expected", "Expected", "Expected"),
    Column::new("gap", "Gap", "Gap"),
];

#[derive(Serialize, Template)]
#[template(path = "explore/team_seasons.html")]
pub struct TeamSeasons {
    /// By rank.
    rows: Vec<Row>,
    top: Vec<Bar>,
    bottom: Vec<Bar>,
    /// How many have no bar, between the two.
    between: usize,
}

#[derive(Serialize, Clone)]
struct Row {
    id: String,
    season: String,
    name: String,
    logo: String,
    active: bool,
    played: usize,
    rank: usize,
    /// Points, xPoints, and the first less the second, a match.
    actual: String,
    expected: String,
    gap: String,
}

#[derive(Serialize, Clone)]
struct Bar {
    row: Row,
    /// Percentages of the scale.
    width: String,
    /// Where its xPoints are.
    marker: Option<String>,
    is_zero: bool,
}

impl TeamSeasons {
    pub fn new(seasons: &[TeamSeason]) -> Self {
        let ranked = seasons
            .iter()
            .filter(|season| season.values[POINTS].eligible);
        let mut ranked: Vec<_> = ranked.collect();
        // Ties stay in the order that they were in.
        ranked.sort_by_key(|season| season.values[POINTS].ranks[0]);
        let mut bars: Vec<Bar> = ranked.iter().map(|season| bar(season)).collect();
        let between = bars.len().saturating_sub(2 * EACH_END);
        if between > 0 {
            bars.drain(EACH_END..EACH_END + between);
        }
        let bottom = bars.split_off(EACH_END.min(bars.len().div_ceil(2)));
        Self {
            rows: ranked.into_iter().map(row).collect(),
            top: bars,
            bottom,
            between,
        }
    }
}

fn row(season: &TeamSeason) -> Row {
    let points = &season.values[POINTS];
    let [actual, expected, by] =
        [points.actual, points.expected, points.gap].map(|value| value.map(rounded));
    let incomplete = || "xPoints incomplete".to_owned();
    Row {
        id: season.id.into(),
        season: season.season.into(),
        name: season.name.into(),
        logo: season.logo.clone(),
        active: season.active,
        played: season.played,
        rank: points.ranks[0],
        actual: actual.map_or(UNAVAILABLE.into(), rate),
        expected: expected.map_or_else(incomplete, rate),
        gap: by.map_or_else(incomplete, gap),
    }
}

fn bar(season: &TeamSeason) -> Bar {
    let points = &season.values[POINTS];
    let position = |value: f64| format!("{:.4}%", value / MOST_POINTS * 100.0);
    let actual = points.actual.unwrap_or_default();
    Bar {
        row: row(season),
        width: position(actual),
        marker: points.expected.map(position),
        is_zero: actual == 0.0,
    }
}

impl Panel for TeamSeasons {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
