//! Seasons to forecast, and the old Go simulation's answers about them.

use std::collections::HashMap;

use nwsl_engine::forecast::Request;
use serde::Deserialize;

/// `tests/testdata/forecast-answers.json`: seasons as requests, and Go's chances for
/// each from `runs` simulated seasons. `engine/README.md` says how it was
/// recorded.
#[derive(Deserialize)]
pub struct Case {
    pub name: String,
    pub request: Request,
    pub runs: u32,
    pub teams: Vec<Team>,
    #[serde(default)]
    pub slots: Vec<[Vec<f64>; 2]>,
    #[serde(default)]
    pub seedings: Vec<Seeding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Team {
    pub points: HashMap<usize, f64>,
    pub positions: Vec<f64>,
    #[serde(default)]
    pub reach: Vec<f64>,
    #[serde(default)]
    pub lose: Vec<f64>,
    #[serde(default)]
    pub miss: f64,
    #[serde(default)]
    pub champion: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seeding {
    pub team: usize,
    pub seed: usize,
    pub opponent: Option<usize>,
    /// `h`, `d` or `a` for each of the team's own matches.
    pub own: String,
    pub chance: f64,
}

pub fn cases() -> Vec<Case> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/testdata/forecast-answers.json"
    );
    let json = std::fs::read_to_string(path).expect("read the recording");
    serde_json::from_str(&json).expect("parse the recording")
}
