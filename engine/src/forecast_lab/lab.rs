//! One season's data file: everything a browser needs to forecast it.

use serde::Deserialize;

use crate::forecast::{self, BracketRequest};

use super::scenario::Assumed;

/// Teams and matches are numbered from 0.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Lab {
    pub season: String,
    /// The date of the last match played. Empty before the first.
    pub results_through: String,
    /// What is wrong with the cached matches. Empty for nothing.
    pub schedule_note: String,
    /// The same, for a comparison or page with a model whose `venue_pending`
    /// is set.
    pub venue_note: String,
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
    pub bracket: Option<BracketRequest>,
    pub models: Vec<Model>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub code: String,
    /// Empty for none.
    pub logo: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub id: String,
    pub home: usize,
    pub away: usize,
    /// Missing for a match still to play.
    pub score: Option<[i32; 2]>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    #[serde(rename = "match")]
    pub at: usize,
    /// For a browser without the page's script, which shows local times.
    pub kickoff: String,
    pub kickoff_utc: String,
}

/// A forecast model, fitted to the season.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    pub inputs: String,
    pub assumptions: String,
    /// The model a Forecast Lab address without one means.
    #[serde(default)]
    pub default: bool,
    /// Its home advantage is still missing earlier seasons.
    #[serde(default)]
    pub venue_pending: bool,
    pub seed: u64,
    /// The goals the home and away team are expected to score in each match
    /// still to play, in the order of those matches.
    pub expected: Vec<[f64; 2]>,
    /// See [`BracketRequest::advance`].
    #[serde(default)]
    pub advance: Vec<Vec<f64>>,
}

impl Lab {
    /// Checks what drawing relies on. The forecast checks the rest.
    pub fn check(&self) -> Result<(), String> {
        let teams = self.teams.len();
        let pending = self.matches.iter().filter(|m| m.score.is_none()).count();
        let known = |m: &Match| m.home < teams && m.away < teams;
        if self.clinched.len() != teams || self.eliminated.len() != teams {
            return Err("every team needs its certain places".into());
        }
        if !self.matches.iter().all(known) {
            return Err("a match has an unknown team".into());
        }
        if self.fixtures.iter().any(|f| f.at >= self.matches.len()) {
            return Err("a fixture has an unknown match".into());
        }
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
        let mut expected = model.expected.iter();
        let matches = self.matches.iter().enumerate().map(|(at, m)| {
            let pending = m.score.is_none();
            forecast::Match {
                home: m.home,
                away: m.away,
                score: m.score,
                expected: pending.then(|| expected.next().copied()).flatten(),
                assumed: assumed.get(&at).copied(),
            }
        });
        let bracket = self.bracket.clone().map(|bracket| BracketRequest {
            advance: model.advance.clone(),
            ..bracket
        });
        forecast::Request {
            teams: self.teams.len(),
            matches: matches.collect(),
            playoff_places: self.playoff_places,
            iterations: self.iterations,
            seed: model.seed,
            bracket,
            seed_pairs: vec![],
        }
    }
}
