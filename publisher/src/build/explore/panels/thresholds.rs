//! Shield and playoff thresholds: what each outcome took in each finished season.

use askama::Template;
use serde::Serialize;

use super::super::controls::Segmented;
use super::super::payload::{fixed, rounded};
use super::super::thresholds::{Finish, Record, Threshold};
use super::{Panel, Shown, rate};
use crate::build::numbers::ordinal;

/// The key of each outcome, in the order of a record's values.
const OUTCOMES: [&str; 4] = ["shield", "home", "bye", SHOWN];
/// The outcome that the table starts with.
const SHOWN: &str = "playoffs";

const OUTCOME: Segmented = Segmented::new(
    "Outcome",
    "threshold-outcome",
    "",
    &[
        ("shield", "Shield"),
        ("home", "Home playoff game"),
        ("bye", "Playoff bye"),
        (SHOWN, "Playoffs"),
    ],
    SHOWN,
)
.subject()
.inline();

/// Each column's key, label, and `aria-sort`.
const HEADINGS: [(&str, &str, &str); 5] = [
    ("season", "Year", "descending"),
    ("team", "Team", "none"),
    ("points", "Points", "none"),
    ("played", "Matches", "none"),
    ("ppg", "PPG", "none"),
];

#[derive(Serialize)]
pub struct Thresholds {
    /// Oldest first. The page shows the last.
    seasons: Vec<Season>,
    /// Newest first.
    rows: Vec<Row>,
}

#[derive(Serialize)]
struct Season {
    year: String,
    playoffs: usize,
    home: usize,
    bye: usize,
    /// None for an outcome that the season didn't have.
    outcomes: Vec<Option<Outcome>>,
    note: String,
    record_notes: Vec<String>,
    results: String,
    format: String,
}

#[derive(Serialize)]
struct Outcome {
    label: &'static str,
    /// The last team to earn it, and the first not to.
    last: Option<String>,
    next: String,
    tied: bool,
    reason: String,
}

#[derive(Serialize)]
struct Row {
    outcome: &'static str,
    season: String,
    team: String,
    place: usize,
    tied: bool,
    points: u32,
    played: usize,
    ppg: Shown,
}

#[derive(Template)]
#[template(path = "explore/thresholds.html")]
struct View<'a> {
    seasons: &'a [Season],
    rows: &'a [Row],
    newest: &'a str,
}

impl View<'_> {
    fn has_shown(&self) -> bool {
        self.rows.iter().any(|row| row.outcome == SHOWN)
    }
}

impl Thresholds {
    pub fn new(records: &[Record]) -> Self {
        Self {
            seasons: records.iter().map(season).collect(),
            rows: records.iter().rev().flat_map(rows).collect(),
        }
    }
}

fn season(record: &Record) -> Season {
    let mut noted: Vec<&Finish> = Vec::new();
    for finish in record.shown() {
        let differs =
            finish.official_points != finish.earned || finish.official_played != finish.played;
        if differs && !noted.iter().any(|other| other.id == finish.id) {
            noted.push(finish);
        }
    }
    let stage = |slug: &str| format!("/seasons/{}/{slug}", record.season);
    Season {
        year: record.season.into(),
        playoffs: record.playoffs,
        home: record.home,
        bye: record.bye,
        outcomes: record.values.iter().map(outcome).collect(),
        note: record.note.clone(),
        record_notes: noted.into_iter().map(record_note).collect(),
        results: stage("regular-season"),
        format: stage("playoffs"),
    }
}

fn record_note(finish: &Finish) -> String {
    format!(
        "{}: {} earned points / {} played; official record {} points / {} matches.",
        finish.name, finish.earned, finish.played, finish.official_points, finish.official_played
    )
}

fn outcome(value: &Threshold) -> Option<Outcome> {
    let text = |finish: &Finish, ppg: f64| {
        let place = ordinal(finish.place);
        let points = finish.official_points;
        format!(
            "{} · {place} · {points} pts · {}",
            finish.name,
            rate(rounded(ppg))
        )
    };
    value.applicable.then(|| Outcome {
        label: value.label,
        last: value.ppg.map(|ppg| text(&value.cutoff, ppg)),
        next: value
            .next_ppg
            .map_or(String::new(), |ppg| text(&value.next, ppg)),
        tied: value.tied,
        reason: value.reason.clone(),
    })
}

fn rows(record: &Record) -> Vec<Row> {
    let values = OUTCOMES.into_iter().zip(&record.values);
    let settled = values.filter(|(_, value)| value.ppg.is_some());
    settled
        .map(|(outcome, value)| Row {
            outcome,
            season: record.season.into(),
            team: value.cutoff.name.into(),
            place: value.cutoff.place,
            tied: value.tied,
            points: value.cutoff.official_points,
            played: value.cutoff.official_played,
            ppg: Shown::new(value.ppg, |ppg| fixed(ppg, 3)),
        })
        .collect()
}

impl Panel for Thresholds {
    fn html(&self) -> Result<String, askama::Error> {
        let view = View {
            seasons: &self.seasons,
            rows: &self.rows,
            newest: self.seasons.last().map_or("", |season| &season.year),
        };
        view.render()
    }
}
