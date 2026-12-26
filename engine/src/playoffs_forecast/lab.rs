//! One season's playoff data file: everything a browser needs to forecast it.

use serde::{Deserialize, Serialize};

use crate::forecast::{
    self, BracketRequest, PlayoffMatch, Progress, Sides, SlotRequest, Strengths,
};
use crate::web::{Team, is_default};

use super::scenario::Assumed;

/// Teams, rounds and bracket slots are numbered from 0, and seeds from 1.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Lab {
    pub season: String,
    /// Non-empty when championship odds are withheld.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub warning: String,
    pub iterations: usize,
    pub playoff_places: usize,
    pub teams: Vec<Team>,
    /// Qualifiers listed in the table and heatmap, in standings order.
    pub qualifiers: Vec<Qualifier>,
    pub rounds: Vec<Round>,
    /// In round order, then by slot ID, matching the simulator's slot numbers.
    pub slots: Vec<Slot>,
    /// Certified seeds, best first. Empty when final seeds are unresolved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seeds: Vec<usize>,
    /// Known playoff matches (recorded results and published unplayed matches).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matches: Vec<PlayoffMatch>,
    /// Recorded eliminations kept even when odds are withheld.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eliminated: Vec<Eliminated>,
    pub models: Vec<Model>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Qualifier {
    pub team: usize,
    /// Official standings rank (from 1), used to break ties even when seeds
    /// are unresolved.
    pub seed: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub id: String,
    pub label: String,
    pub singular: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub id: String,
    pub label: String,
    pub round: usize,
    pub sides: Sides,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Eliminated {
    pub team: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<usize>,
}

/// A forecast model fitted to the regular season.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The model a forecast address without one means.
    #[serde(default, skip_serializing_if = "is_default")]
    pub default: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub seed: u64,
    /// See [`BracketRequest::advance`]. Empty when odds are withheld.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub advance: Vec<Vec<f64>>,
    /// See [`BracketRequest::strengths`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strengths: Option<Strengths>,
    /// See [`forecast::Request::spread`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spread: Vec<f64>,
}

/// An unplayed match with known participants that a visitor can assume a
/// winner for.
#[derive(Clone, Copy, Debug)]
pub struct EligibleMatch {
    pub home: usize,
    pub away: usize,
}

impl Lab {
    /// Checks what drawing relies on. The forecast checks the rest.
    pub fn check(&self) -> Result<(), String> {
        let teams = self.teams.len();
        let rounds = self.rounds.len();
        let slots = self.slots.len();
        if rounds == 0 || slots == 0 {
            return Err("playoff forecast needs at least one round and slot".into());
        }
        if self.qualifiers.iter().any(|q| q.team >= teams) {
            return Err("a qualifier has an unknown team".into());
        }
        if self.seeds.iter().any(|&t| t >= teams) {
            return Err("a seed has an unknown team".into());
        }
        for (at, slot) in self.slots.iter().enumerate() {
            if slot.round >= rounds {
                return Err(format!("slot {at} has an unknown round"));
            }
            match slot.sides {
                Sides::Seeds(pair) => {
                    if pair.iter().any(|&s| s == 0 || s > self.playoff_places) {
                        return Err(format!("slot {at} has an out-of-range seed"));
                    }
                }
                Sides::Winners(from) => {
                    if from
                        .iter()
                        .any(|&s| s >= at || self.slots[s].round >= slot.round)
                    {
                        return Err(format!("slot {at} references a later or missing slot"));
                    }
                }
            }
        }
        let mut seen_slots = vec![false; slots];
        for m in &self.matches {
            if m.slot >= slots
                || m.home >= teams
                || m.away >= teams
                || m.home == m.away
                || m.winner.is_some_and(|w| w != m.home && w != m.away)
            {
                return Err("a playoff match has an unknown slot or team".into());
            }
            if std::mem::replace(&mut seen_slots[m.slot], true) {
                return Err(format!("playoff slot {} is listed twice", m.slot));
            }
        }
        for e in &self.eliminated {
            if e.team >= teams || e.round.is_some_and(|r| r >= rounds) {
                return Err("a recorded elimination has an unknown team or round".into());
            }
        }
        Ok(())
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }

    /// Recorded playoff matches indexed by slot number.
    pub fn recorded(&self) -> Vec<Option<PlayoffMatch>> {
        let mut by_slot = vec![None; self.slots.len()];
        for &m in &self.matches {
            by_slot[m.slot] = Some(m);
        }
        by_slot
    }

    /// Slots a visitor can assume a winner for: unplayed matches whose
    /// participants come from certified seeds or recorded advancement.
    pub fn eligible_slots(&self) -> Vec<Option<EligibleMatch>> {
        if !self.warning.is_empty() {
            return vec![None; self.slots.len()];
        }
        let recorded = self.recorded();
        self.slots
            .iter()
            .enumerate()
            .map(|(at, slot)| {
                if recorded[at].and_then(|m| m.winner).is_some() {
                    return None;
                }
                if let Some(actual) = recorded[at] {
                    return Some(EligibleMatch {
                        home: actual.home,
                        away: actual.away,
                    });
                }
                match slot.sides {
                    Sides::Seeds([a, b]) => self
                        .seeds
                        .get(a - 1)
                        .copied()
                        .zip(self.seeds.get(b - 1).copied())
                        .map(|(home, away)| EligibleMatch { home, away }),
                    Sides::Winners([a, b]) => recorded[a]
                        .and_then(|m| m.winner)
                        .zip(recorded[b].and_then(|m| m.winner))
                        .map(|(home, away)| EligibleMatch { home, away }),
                }
            })
            .collect()
    }

    /// Certified seed (1-based) for each team, if known.
    pub fn seed_of(&self, team: usize) -> Option<usize> {
        self.seeds.iter().position(|&t| t == team).map(|i| i + 1)
    }

    /// Asks for a model's playoff forecast with some assumed winners.
    pub fn question(&self, model: &Model, assumed: &Assumed) -> forecast::Request {
        let slots = self
            .slots
            .iter()
            .map(|s| SlotRequest {
                round: s.round,
                sides: s.sides,
            })
            .collect();
        let assumed = assumed
            .iter()
            .map(|(&slot, m)| PlayoffMatch {
                slot,
                home: m.home,
                away: m.away,
                winner: Some(m.winner),
                hosted: false,
            })
            .collect();
        forecast::Request {
            teams: self.teams.len(),
            matches: vec![],
            playoff_places: self.playoff_places,
            iterations: self.iterations,
            seed: model.seed,
            bracket: Some(BracketRequest {
                rounds: self.rounds.len(),
                slots,
                advance: model.advance.clone(),
                strengths: model.strengths.clone(),
                progress: Some(Progress {
                    seeds: self.seeds.clone(),
                    matches: self.matches.clone(),
                    assumed,
                }),
            }),
            seed_pairs: vec![],
            deductions: vec![],
            spread: model.spread.clone(),
        }
    }
}
