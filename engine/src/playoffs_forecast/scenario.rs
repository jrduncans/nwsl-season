//! A visitor's playoff scenario: a model to compare with, and assumed winners.

use std::collections::{BTreeMap, HashSet};

use crate::forecast_lab::{MAX_ASSUMED, OUT_OF_DATE, escape};

use super::Request;
use super::lab::{EligibleMatch, Lab, Model};

#[derive(Clone, Copy, Debug)]
pub struct AssumedWinner {
    pub home: usize,
    pub away: usize,
    pub winner: usize,
}

/// Assumed playoff winners, by slot number.
pub type Assumed = BTreeMap<usize, AssumedWinner>;

pub struct Scenario<'a> {
    lab: &'a Lab,
    pub model: &'a Model,
    pub comparison: Option<&'a Model>,
    pub eligible: Vec<Option<EligibleMatch>>,
    pub assumed: Assumed,
}

impl<'a> Scenario<'a> {
    /// Reads a request's scenario. The inner error is for the visitor.
    pub fn read(request: &'a Request) -> Result<Result<Self, String>, String> {
        let lab = &request.lab;
        let model = lab
            .model(&request.model)
            .ok_or_else(|| format!("no model {:?}", request.model))?;
        Ok(Self::choices(request, model))
    }

    fn choices(request: &'a Request, model: &'a Model) -> Result<Self, String> {
        let lab = &request.lab;
        let comparison = match request.comparison.as_str() {
            "" => None,
            id => Some(
                lab.model(id)
                    .filter(|m| m.id != model.id)
                    .ok_or_else(|| format!("invalid comparison forecast model {id:?}"))?,
            ),
        };
        if request.assumed.len() > MAX_ASSUMED {
            return Err(format!("at most {MAX_ASSUMED} fixed results are allowed"));
        }
        // Check syntax and duplicates before staleness, matching forecaststate.ParsePlayoffs.
        let mut parsed = Vec::with_capacity(request.assumed.len());
        let mut seen = HashSet::with_capacity(request.assumed.len());
        for choice in &request.assumed {
            let mut parts = choice.split(':');
            let Some((slot_id, winner_id, a_id, b_id)) = (|| {
                let slot_id = parts.next()?;
                let winner_id = parts.next()?;
                let a_id = parts.next()?;
                let b_id = parts.next()?;
                if parts.next().is_some() {
                    return None;
                }
                Some((slot_id, winner_id, a_id, b_id))
            })() else {
                return Err(format!("invalid playoff selection {choice:?}"));
            };
            if slot_id.is_empty()
                || a_id.is_empty()
                || b_id.is_empty()
                || a_id == b_id
                || (winner_id != a_id && winner_id != b_id)
            {
                return Err(format!("invalid playoff selection {choice:?}"));
            }
            if !seen.insert(slot_id) {
                return Err(format!("duplicate playoff selection {slot_id:?}"));
            }
            parsed.push((slot_id, winner_id, a_id, b_id));
        }
        let eligible = lab.eligible_slots();
        let team_index = |id: &str| lab.teams.iter().position(|t| t.id == id);
        let mut assumed = Assumed::new();
        for (slot_id, winner_id, a_id, b_id) in parsed {
            let slot = lab
                .slots
                .iter()
                .position(|s| s.id == slot_id)
                .ok_or(OUT_OF_DATE)?;
            let current = eligible[slot].ok_or(OUT_OF_DATE)?;
            let (Some(winner), Some(a), Some(b)) =
                (team_index(winner_id), team_index(a_id), team_index(b_id))
            else {
                return Err(OUT_OF_DATE.into());
            };
            let same_pair = (current.home == a && current.away == b)
                || (current.home == b && current.away == a);
            if !same_pair || (winner != current.home && winner != current.away) {
                return Err(OUT_OF_DATE.into());
            }
            assumed.insert(
                slot,
                AssumedWinner {
                    home: current.home,
                    away: current.away,
                    winner,
                },
            );
        }
        Ok(Self {
            lab,
            model,
            comparison,
            eligible,
            assumed,
        })
    }

    /// The page's model, then the one it is compared with.
    pub fn models(&self) -> Vec<&'a Model> {
        [Some(self.model), self.comparison]
            .into_iter()
            .flatten()
            .collect()
    }

    /// What follows `#` in a link to this scenario with other assumed winners,
    /// spelled as `forecaststate.State.Query` does.
    pub fn link(&self, assumed: &Assumed) -> String {
        let mut choices: Vec<_> = assumed
            .iter()
            .map(|(&slot, &choice)| {
                let slot_id = self.lab.slots[slot].id.as_str();
                (
                    slot_id,
                    selection_value(self.lab, slot, choice.winner, choice.home, choice.away),
                )
            })
            .collect();
        choices.sort_unstable_by_key(|(slot_id, _)| *slot_id);
        let comparison = self.comparison.map(|m| format!("c={}", escape(&m.id)));
        let choices = choices
            .into_iter()
            .map(|(_, value)| format!("p={}", escape(&value)));
        comparison
            .into_iter()
            .chain(choices)
            .collect::<Vec<_>>()
            .join("&")
    }

    pub fn without(&self, slot: usize) -> String {
        let mut rest = self.assumed.clone();
        rest.remove(&slot);
        self.link(&rest)
    }
}

/// Canonical `p=` value for a playoff winner: `slot:winner:first:second`, with
/// the two participant IDs sorted lexicographically.
pub fn selection_value(lab: &Lab, slot: usize, winner: usize, home: usize, away: usize) -> String {
    let slot_id = &lab.slots[slot].id;
    let winner_id = &lab.teams[winner].id;
    let home_id = &lab.teams[home].id;
    let away_id = &lab.teams[away].id;
    let (first, second) = if home_id <= away_id {
        (home_id, away_id)
    } else {
        (away_id, home_id)
    };
    format!("{slot_id}:{winner_id}:{first}:{second}")
}
