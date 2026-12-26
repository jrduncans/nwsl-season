//! One season's data file: everything a browser needs to forecast it.

use serde::{Deserialize, Serialize};

use crate::forecast::{self, BracketRequest, Strengths};
use crate::web::{Assumed, Fixture, Match, Team, check_fixtures, is_default, play_matches};

/// Teams and matches are numbered from 0.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Lab {
    pub season: String,
    /// The date of the last match played. Empty before the first.
    pub results_through: String,
    /// What is wrong with the recorded matches. Empty for nothing.
    pub schedule_note: String,
    pub iterations: usize,
    pub playoff_places: usize,
    pub teams: Vec<Team>,
    pub matches: Vec<Match>,
    /// The matches a visitor can assume, in kickoff order.
    pub fixtures: Vec<Fixture>,
    /// Places each team is certain to reach, or certain not to: first, the top
    /// four and the playoffs, as the number of places.
    pub clinched: Vec<Vec<usize>>,
    pub eliminated: Vec<Vec<usize>>,
    /// Without the chances to advance, which depend on the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bracket: Option<BracketRequest>,
    /// Points that the league took from each team. Empty for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deductions: Vec<u32>,
    pub models: Vec<Model>,
}

/// A forecast model, fitted to the season.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    pub inputs: String,
    pub assumptions: String,
    /// The model a forecast address without one means.
    #[serde(default, skip_serializing_if = "is_default")]
    pub default: bool,
    pub seed: u64,
    /// The goals the home and away team are expected to score in each match
    /// still to play, in the order of those matches.
    pub expected: Vec<[f64; 2]>,
    /// See [`BracketRequest::advance`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub advance: Vec<Vec<f64>>,
    /// See [`BracketRequest::strengths`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strengths: Option<Strengths>,
    /// See [`forecast::Request::spread`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spread: Vec<f64>,
}

impl Lab {
    /// Checks what drawing relies on. The forecast checks the rest.
    pub fn check(&self) -> Result<(), String> {
        let teams = self.teams.len();
        if teams == 0 || self.playoff_places > teams {
            return Err(format!(
                "{} playoff places among {teams} teams",
                self.playoff_places
            ));
        }
        let pending = self.matches.iter().filter(|m| m.score.is_none()).count();
        let known = |m: &Match| m.home < teams && m.away < teams && m.home != m.away;
        if self.clinched.len() != teams || self.eliminated.len() != teams {
            return Err("every team needs its certain places".into());
        }
        if !self.matches.iter().all(known) {
            return Err("a match has an unknown team".into());
        }
        check_fixtures(&self.matches, &self.fixtures)?;
        if self.models.iter().any(|m| m.expected.len() != pending) {
            return Err("a model doesn't have every match still to play".into());
        }
        Ok(())
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn remaining(&self) -> usize {
        self.matches.iter().filter(|m| m.score.is_none()).count()
    }

    /// Asks for a model's forecast with some results assumed.
    pub fn question(&self, model: &Model, assumed: &Assumed) -> forecast::Request {
        let matches = play_matches(&self.matches, &model.expected, assumed);
        let bracket = self.bracket.clone().map(|bracket| BracketRequest {
            advance: model.advance.clone(),
            strengths: model.strengths.clone(),
            ..bracket
        });
        forecast::Request {
            teams: self.teams.len(),
            matches,
            playoff_places: self.playoff_places,
            iterations: self.iterations,
            seed: model.seed,
            bracket,
            seed_pairs: vec![],
            deductions: self.deductions.clone(),
            spread: model.spread.clone(),
        }
    }
}
