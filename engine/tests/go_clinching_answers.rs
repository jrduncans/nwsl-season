//! The engine's one-line clinching answers match the Go calculation they
//! replaced, across the 2026 season (baseline, assumed results, with and
//! without a score record, and simulated finishes) and close small leagues
//! that reach rare tiebreaks.

use std::fs;
use std::path::Path;

use nwsl_engine::clinching::Played;
use nwsl_engine::clinching_answers::{Answers, FinishShare, Match, Request, ScoreRecord, answer};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    seasons: Vec<Season>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Season {
    name: String,
    teams: usize,
    matches: Vec<Match>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assumed {
    #[serde(rename = "match")]
    index: usize,
    outcome: Played,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    team: usize,
    achievements: Vec<usize>,
    places: usize,
    #[serde(default)]
    record: ScoreRecord,
    #[serde(default)]
    complete: bool,
    #[serde(default)]
    assumed: Vec<Assumed>,
    #[serde(default)]
    finishes: Option<Vec<FinishShare>>,
    answers: Answers,
}

#[test]
fn same_one_line_answers_as_go() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata/clinching-one-line-answers.json");
    let raw = fs::read_to_string(&path).expect("read recorded Go clinching answers");
    let recording: Recording = serde_json::from_str(&raw).expect("parse recorded Go answers");

    let mut checked = 0usize;
    for season in &recording.seasons {
        for case in &season.cases {
            let mut matches = season.matches.clone();
            for fixed in &case.assumed {
                matches[fixed.index].assumed = Some(fixed.outcome);
            }
            let request = Request {
                deductions: vec![],
                teams: season.teams,
                matches,
                team: case.team,
                achievements: case.achievements.clone(),
                places: case.places,
                record: case.record,
                complete: case.complete,
                finishes: case.finishes.clone(),
            };
            let got = answer(&request).expect("valid recorded request");
            assert_eq!(got, case.answers, "{} — {}", season.name, case.name);
            checked += 1;
        }
    }
    assert!(checked >= 50, "only checked {checked} recorded cases");
}
