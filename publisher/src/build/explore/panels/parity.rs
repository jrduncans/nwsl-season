//! Parity: how evenly matched teams were in each season.

use askama::Template;
use serde::Serialize;

use super::super::controls::{Column, Segmented};
use super::super::parity::{self, Record};
use super::super::payload::{fixed, rounded};
use super::super::text::table_label;
use super::{Panel, Shown, UNAVAILABLE, progress, rate};

const SERIES: Segmented = Segmented::new(
    "Show",
    "parity-series",
    "parity-controls",
    &[("actual", "Points"), ("both", "Points and xPoints")],
    "actual",
);

const COLUMNS: [Column; 8] = [
    Column::new("season", "Season", "season").sorted("descending"),
    Column::new("teams", "Teams", "number of teams"),
    Column::new("matches", "Matches per team", "average matches per team"),
    Column::new("spread", "PPG spread", "PPG spread, in points per game"),
    Column::new(
        "chance",
        "Chance level",
        "chance level, the spread expected from chance alone",
    ),
    Column::new("xspread", "xPPG spread", "xPPG spread"),
    Column::new(
        "gap",
        "Top-to-bottom gap",
        "top-to-bottom gap, best minus worst points per game",
    ),
    Column::new(
        "iqr",
        "Middle half (IQR)",
        "middle half (IQR), the interquartile range of points per game",
    ),
];

#[derive(Serialize, Template)]
#[template(path = "explore/parity.html")]
pub struct Parity {
    /// Newest first.
    rows: Vec<Row>,
    /// Whether it hides the switch that leaves penalties out, which changes nothing
    /// here. The other views' pages leave that to `explore.js`.
    hides_penalties: bool,
    /// The season whose teams it lists.
    shown: Option<Season>,
    /// The seasons without xPoints for every match, and those in progress.
    xpoints_missing: String,
    active: String,
}

#[derive(Serialize)]
struct Row {
    season: String,
    active: bool,
    teams: usize,
    /// In the order of the columns, from the matches per team.
    values: [Shown; 6],
}

#[derive(Serialize)]
struct Season {
    year: String,
    active: bool,
    played: usize,
    summary: String,
    teams: Vec<Team>,
}

#[derive(Serialize)]
struct Team {
    name: String,
    played: usize,
    ppg: String,
    xppg: String,
}

impl Parity {
    pub fn new(records: &[Record]) -> Self {
        let default = parity::default_season(records);
        let shown = records.iter().find(|record| record.season == default);
        let without = records.iter().filter(|record| record.xspread.is_none());
        let without: Vec<_> = without.map(|record| record.season).collect();
        let active = records.iter().filter(|record| record.active);
        let active: Vec<_> = active
            .map(|record| {
                let each = (record.matches * 10.0).round() / 10.0;
                let progress = progress(record.season, record.played);
                format!("{progress} ({each} per team)")
            })
            .collect();
        Self {
            rows: records.iter().rev().map(row).collect(),
            hides_penalties: true,
            shown: shown.map(season),
            xpoints_missing: without.join(", "),
            active: active.join("; "),
        }
    }

    /// The panel that the other views' pages add.
    pub fn shared(self) -> Self {
        Self {
            hides_penalties: false,
            ..self
        }
    }
}

fn row(record: &Record) -> Row {
    let shown = |value| Shown::new(value, rate);
    Row {
        season: record.season.into(),
        active: record.active,
        teams: record.teams.len(),
        values: [
            Shown::new(Some(record.matches), |matches| fixed(matches, 1)),
            shown(Some(record.spread)),
            shown(Some(record.chance)),
            shown(record.xspread),
            shown(Some(record.gap)),
            shown(Some(record.iqr)),
        ],
    }
}

fn season(record: &Record) -> Season {
    let teams = record.teams.iter().map(|team| Team {
        name: team.name.into(),
        played: team.played,
        ppg: rate(rounded(team.ppg)),
        xppg: team
            .xppg
            .map_or(UNAVAILABLE.into(), |xppg| rate(rounded(xppg))),
    });
    Season {
        year: record.season.into(),
        active: record.active,
        played: record.played,
        summary: summary(record),
        teams: teams.collect(),
    }
}

/// What made the season's spread. `explore.js` has the same sentence.
fn summary(record: &Record) -> String {
    let [Some(best), Some(worst)] = [record.teams.first(), record.teams.last()] else {
        return String::new();
    };
    format!(
        "Top-to-bottom gap: {} PPG, from {} ({}) down to {} ({}). \
         Middle half of teams: {} to {} PPG (interquartile range {}).",
        rate(rounded(record.gap)),
        record.top.join(", "),
        rate(rounded(best.ppg)),
        record.bottom.join(", "),
        rate(rounded(worst.ppg)),
        rate(rounded(record.q1)),
        rate(rounded(record.q3)),
        rate(rounded(record.iqr))
    )
}

impl Panel for Parity {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
