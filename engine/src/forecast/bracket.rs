//! Plays a fixed playoff bracket, from what has already happened in it.
#![allow(clippy::cast_precision_loss)] // `PARTS` is a power of 2, so it fits exactly.

use serde::{Deserialize, Serialize};

use crate::league::MAX_TEAMS;
use crate::web::is_default;

use super::random::{PARTS, Random};
use super::request::Request;
use super::table::Table;
use super::tally::{PerTeam, Playoffs, Run};
use super::unsure::Unsure;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct BracketRequest {
    pub rounds: usize,
    /// In round order, so the final is last.
    pub slots: Vec<SlotRequest>,
    /// Each home team's chance to advance against each away team: a row for
    /// every home team. The entry for a team against itself isn't read. Empty for a model
    /// that is unsure of its teams, which needs `strengths` in its place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub advance: Vec<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strengths: Option<Strengths>,
    /// Missing before the playoff field is final.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
}

/// What a model expects of any two teams. The home team's goals are the first of `venue`,
/// times its attack, times the away team's defense.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Strengths {
    /// What an average home team and away team score against each other.
    pub venue: [f64; 2],
    /// By team, where 1 is average.
    pub attack: Vec<f64>,
    /// What each team allows, in the same way.
    pub defense: Vec<f64>,
}

impl Strengths {
    fn check(&self, teams: usize) -> Result<(), String> {
        let mut each = self.venue.iter().chain(&self.attack).chain(&self.defense);
        let fits = self.attack.len() == teams
            && self.defense.len() == teams
            && each.all(|value| value.is_finite() && *value >= 0.0);
        fits.then_some(())
            .ok_or_else(|| "needs every team's strengths for the playoffs".into())
    }

    /// The goals that each side is expected to score, home first.
    fn expected(&self, [home, away]: [usize; 2]) -> [f32; 2] {
        [
            self.venue[0] * self.attack[home] * self.defense[away],
            self.venue[1] * self.attack[away] * self.defense[home],
        ]
        .map(|goals| goals as f32)
    }
}

/// One match of the bracket.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SlotRequest {
    pub round: usize,
    pub sides: Sides,
}

/// Who meets in a slot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Sides {
    Seeds([usize; 2]),
    /// The winners of two earlier slots.
    Winners([usize; 2]),
}

/// The final playoff field, and the matches known so far.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    /// The team with each seed, best first.
    pub seeds: Vec<usize>,
    #[serde(default)]
    pub matches: Vec<PlayoffMatch>,
    /// A visitor's winners, for matches whose teams are known but not the
    /// result.
    #[serde(default)]
    pub assumed: Vec<PlayoffMatch>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct PlayoffMatch {
    pub slot: usize,
    pub home: usize,
    pub away: usize,
    /// Missing for a match still to play.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winner: Option<usize>,
    /// The final is at the home team's own stadium, so it isn't neutral.
    #[serde(default, skip_serializing_if = "is_default")]
    pub hosted: bool,
}

impl PlayoffMatch {
    fn is_between(&self, teams: [usize; 2]) -> bool {
        [self.home, self.away] == teams || [self.away, self.home] == teams
    }

    fn loser(&self) -> Option<usize> {
        self.winner
            .map(|w| if w == self.home { self.away } else { self.home })
    }
}

/// The home team's chance to advance against each away team.
type Chances = [[f64; MAX_TEAMS]; MAX_TEAMS];

/// A slot, ready to play.
struct Slot {
    round: usize,
    /// Where each side comes from: a seed, from 0, or the number of places plus an
    /// earlier slot.
    sides: [usize; 2],
    /// The team that is known or assumed to win.
    winner: Option<usize>,
    /// The home team of a known match.
    home: Option<usize>,
    /// Whether playing at home counts.
    hosted: bool,
}

/// How many runs each team missed the playoffs in, and reached and lost in each round.
pub struct ByRound {
    pub missed: PerTeam,
    pub reached: Vec<PerTeam>,
    pub lost: Vec<PerTeam>,
}

/// A checked bracket.
pub struct Bracket<'a> {
    teams: usize,
    places: usize,
    request: &'a BracketRequest,
    /// What is known or assumed about each slot.
    known: Vec<Option<PlayoffMatch>>,
    /// The same, with the shape of the bracket.
    slots: Vec<Slot>,
    hosted: Chances,
    /// A neutral match averages both ways round, which takes out the advantage of being
    /// at home.
    neutral: Chances,
    /// In place of those chances, the goals that a model which is unsure of its teams
    /// expects, home first: a row for every home team.
    expected: Vec<[[f32; 2]; MAX_TEAMS]>,
}

impl<'a> Bracket<'a> {
    /// `None` when the request leaves the playoffs out.
    pub fn new(request: &'a Request) -> Result<Option<Self>, String> {
        let (teams, places) = (request.teams, request.playoff_places);
        let Some(bracket) = &request.bracket else {
            return Ok(None);
        };
        check_shape(bracket, places)?;
        let mut checked = Self {
            teams,
            places,
            request: bracket,
            known: vec![None; bracket.slots.len()],
            slots: vec![],
            hosted: [[0.0; MAX_TEAMS]; MAX_TEAMS],
            neutral: [[0.0; MAX_TEAMS]; MAX_TEAMS],
            expected: vec![],
        };
        if let Some(progress) = &bracket.progress {
            if request.matches.iter().any(|m| m.score.is_none()) {
                return Err("playoff progress before the regular season is over".into());
            }
            checked.follow(progress)?;
        }
        if request.spread.is_empty() {
            checked.read_chances()?;
        } else {
            checked.read_strengths()?;
        }
        checked.read_slots();
        Ok(Some(checked))
    }

    pub fn has_unsettled(&self) -> bool {
        self.known
            .iter()
            .any(|k| k.and_then(|m| m.winner).is_none())
    }

    fn read_slots(&mut self) {
        let last = self.known.len() - 1;
        let slots = self.request.slots.iter().zip(&self.known).enumerate();
        self.slots = slots
            .map(|(at, (slot, known))| Slot {
                round: slot.round,
                sides: match slot.sides {
                    Sides::Seeds(pair) => pair.map(|seed| seed - 1),
                    Sides::Winners(from) => from.map(|earlier| self.places + earlier),
                },
                winner: known.and_then(|m| m.winner),
                home: known.map(|m| m.home),
                hosted: at < last || known.is_some_and(|m| m.hosted),
            })
            .collect();
    }

    fn read_chances(&mut self) -> Result<(), String> {
        let advance = &self.request.advance;
        let complete = advance.len() == self.teams && advance.iter().all(|r| r.len() == self.teams);
        if !complete || advance.iter().flatten().any(|c| !(0.0..=1.0).contains(c)) {
            return Err("needs a chance to advance for every playoff pairing".into());
        }
        for home in 0..self.teams {
            for away in 0..self.teams {
                self.hosted[home][away] = advance[home][away];
                self.neutral[home][away] =
                    f64::midpoint(advance[home][away], 1.0 - advance[away][home]);
            }
        }
        Ok(())
    }

    fn read_strengths(&mut self) -> Result<(), String> {
        let strengths = self.request.strengths.as_ref();
        let strengths = strengths.ok_or("needs the teams' strengths for the playoffs")?;
        strengths.check(self.teams)?;
        let row = |home| {
            let expected = |away| strengths.expected([home, away]);
            std::array::from_fn(|away| {
                if away < self.teams {
                    expected(away)
                } else {
                    [0.0; 2]
                }
            })
        };
        self.expected = (0..self.teams).map(row).collect();
        Ok(())
    }

    pub fn rounds(&self) -> usize {
        self.request.rounds
    }

    pub fn slots(&self) -> usize {
        self.known.len()
    }

    /// Checks what is known against the seeds and earlier winners.
    fn follow(&mut self, progress: &Progress) -> Result<(), String> {
        let seeds = &progress.seeds;
        let distinct =
            (0..seeds.len()).all(|i| seeds[i] < self.teams && !seeds[..i].contains(&seeds[i]));
        if seeds.len() != self.places || !distinct {
            return Err(format!(
                "playoff progress needs {} different seeds",
                self.places
            ));
        }
        let matches = by_slot(&progress.matches, self.slots())?;
        let assumed = by_slot(&progress.assumed, self.slots())?;
        // Only recorded winners let a later match be known or assumed.
        let mut winners = vec![None; self.slots()];
        for (at, slot) in self.request.slots.iter().enumerate() {
            let teams = match slot.sides {
                Sides::Seeds(pair) => Some(pair.map(|seed| seeds[seed - 1])),
                Sides::Winners([a, b]) => winners[a].zip(winners[b]).map(|(a, b)| [a, b]),
            };
            let fits = |m: &PlayoffMatch| {
                teams.is_some_and(|t| m.is_between(t) && m.winner.is_none_or(|w| t.contains(&w)))
            };
            if matches[at].is_some_and(|m| !fits(&m)) {
                return Err(format!("playoff match {at} disagrees with the bracket"));
            }
            winners[at] = matches[at].and_then(|m| m.winner);
            self.known[at] = matches[at];
            if let Some(assumed) = assumed[at] {
                if winners[at].is_some() || assumed.winner.is_none() || !fits(&assumed) {
                    return Err(format!(
                        "the assumed winner of playoff match {at} is out of date"
                    ));
                }
                self.known[at] = Some(assumed);
            }
        }
        Ok(())
    }

    /// Plays every match whose winner isn't known. A model that is `unsure` of its teams
    /// plays them with the strengths that they had in the run's regular season.
    ///
    /// Never inlined, for the same WASM tier-up reason as [`super::play`]: when no
    /// regular-season matches remain, the forecast loop calls this directly.
    #[inline(never)]
    pub fn play(
        &self,
        table: &Table,
        unsure: Option<&Unsure>,
        random: &mut Random,
        counts: &mut Playoffs,
    ) {
        let mut drawn = [0; MAX_TEAMS];
        let seeds = if let Some(progress) = &self.request.progress {
            &progress.seeds[..]
        } else if table.level.is_empty() {
            &table.places[..]
        } else {
            let drawn = &mut drawn[..self.teams];
            drawn.copy_from_slice(&table.places);
            // Teams that stay level share their places by lot.
            for level in &table.level {
                let group = &mut drawn[level.clone()];
                for last in (1..group.len()).rev() {
                    group.swap(last, random.below(last + 1));
                }
            }
            &*drawn
        };
        // Who can be on a side of a slot, as places in `seeds`: each seed, then the
        // winner of each slot.
        let mut entrants = [0usize; 2 * MAX_TEAMS];
        for (seed, slot) in entrants[..self.places].iter_mut().enumerate() {
            *slot = seed;
        }
        for (at, (slot, sides)) in self.slots.iter().zip(&mut counts.sides).enumerate() {
            let [a, b] = slot.sides.map(|from| entrants[from]);
            sides[0][seeds[a]] += 1;
            sides[1][seeds[b]] += 1;
            let (better, worse) = (a.min(b), a.max(b));
            // Always consume one draw per slot so assuming one match's winner
            // never shifts the random draws of unrelated matches.
            let draw = random.parts();
            let better_wins = if let Some(winner) = slot.winner {
                winner == seeds[better]
            } else {
                // The better seed hosts unless a known match says otherwise.
                let swapped = slot.home.is_some_and(|home| home != seeds[better]);
                let (home, away) = if swapped {
                    (worse, better)
                } else {
                    (better, worse)
                };
                let teams = [seeds[home], seeds[away]];
                let home_wins = if let Some(unsure) = unsure {
                    let expected = |[home, away]: [usize; 2]| self.expected[home][away];
                    unsure.home_advances(teams, expected, !slot.hosted, draw)
                } else {
                    let chances = if slot.hosted {
                        &self.hosted
                    } else {
                        &self.neutral
                    };
                    (draw as f64 / PARTS as f64) < chances[teams[0]][teams[1]]
                };
                home_wins != swapped
            };
            entrants[self.places + at] = if better_wins { better } else { worse };
        }
        counts.champion[seeds[entrants[self.places + self.slots.len() - 1]]] += 1;
    }

    /// How many of the runs each team missed the playoffs in, and reached and lost in
    /// each round. All of it follows from who was on each side of each slot.
    pub fn by_round(&self, counts: &Playoffs, runs: u32) -> ByRound {
        let mut all = ByRound {
            missed: [runs; MAX_TEAMS],
            reached: vec![[0; MAX_TEAMS]; self.rounds()],
            lost: vec![[0; MAX_TEAMS]; self.rounds()],
        };
        // Who won each slot is who was on the side it leads to.
        let mut won = vec![&counts.champion; self.slots()];
        for (slot, sides) in self.slots.iter().zip(&counts.sides) {
            for (from, side) in slot.sides.into_iter().zip(sides) {
                if let Some(earlier) = from.checked_sub(self.places) {
                    won[earlier] = side;
                }
            }
        }
        for ((slot, sides), won) in self.slots.iter().zip(&counts.sides).zip(won) {
            for team in 0..self.teams {
                let there = sides[0][team] + sides[1][team];
                all.reached[slot.round][team] += there;
                all.lost[slot.round][team] += there - won[team];
                for (from, side) in slot.sides.into_iter().zip(sides) {
                    if from < self.places {
                        all.missed[team] -= side[team];
                    }
                }
            }
        }
        all
    }

    /// What the known and assumed matches settle for a team. `None` before the
    /// playoff field is final.
    pub fn settled(&self, team: usize) -> Option<Run> {
        let seeds = &self.request.progress.as_ref()?.seeds;
        let winner = |slot: usize| self.known[slot].and_then(|m| m.winner);
        let mut run = Run {
            champion: winner(self.slots() - 1) == Some(team),
            contending: seeds.contains(&team),
            ..Default::default()
        };
        for (at, slot) in self.request.slots.iter().enumerate() {
            let reached = match slot.sides {
                Sides::Seeds(pair) => pair.iter().any(|&seed| seeds[seed - 1] == team),
                Sides::Winners(from) => from.iter().any(|&s| winner(s) == Some(team)),
            };
            if reached {
                run.reached.push(slot.round);
            }
            if self.known[at].and_then(|m| m.loser()) == Some(team) {
                run.lost = Some(slot.round);
                run.contending = false;
            }
        }
        Some(run)
    }
}

/// Every seed plays once, every winner but the last advances once, and the
/// rounds are in order.
fn check_shape(bracket: &BracketRequest, places: usize) -> Result<(), String> {
    let slots = &bracket.slots;
    if places < 2 || slots.len() != places - 1 {
        return Err(format!(
            "{} playoff matches for {places} teams",
            slots.len()
        ));
    }
    if bracket.rounds == 0 || bracket.rounds > slots.len() {
        return Err(format!(
            "{} playoff rounds for {} matches",
            bracket.rounds,
            slots.len()
        ));
    }
    let mut seeded = vec![false; places];
    let mut advanced = vec![false; slots.len()];
    for (at, slot) in slots.iter().enumerate() {
        let fits = match slot.sides {
            Sides::Seeds(pair) => pair.iter().all(|&seed| {
                (1..=places).contains(&seed) && !std::mem::replace(&mut seeded[seed - 1], true)
            }),
            Sides::Winners(from) => from.iter().all(|&s| {
                s < at && slots[s].round < slot.round && !std::mem::replace(&mut advanced[s], true)
            }),
        };
        if !fits || slot.round >= bracket.rounds {
            return Err(format!("playoff match {at} doesn't fit the bracket"));
        }
    }
    // With every seed playing once, the count above leaves one final, and only
    // the last match can be it.
    if !seeded.iter().all(|&s| s) || slots[places - 2].round + 1 != bracket.rounds {
        return Err("the bracket leaves out a seed or its final round".into());
    }
    Ok(())
}

fn by_slot(matches: &[PlayoffMatch], slots: usize) -> Result<Vec<Option<PlayoffMatch>>, String> {
    let mut found = vec![None; slots];
    for m in matches {
        match found.get_mut(m.slot) {
            Some(place @ None) => *place = Some(*m),
            _ => return Err(format!("playoff match {} is repeated or unknown", m.slot)),
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forecast::{Match, Request};

    #[test]
    fn rejects_unbounded_rounds_and_detects_settled_bracket() {
        let bad = Request {
            spread: vec![],
            deductions: vec![],
            teams: 2,
            matches: vec![Match {
                home: 0,
                away: 1,
                score: Some([1, 0]),
                expected: None,
                assumed: None,
            }],
            playoff_places: 2,
            iterations: 10,
            seed: 1,
            bracket: Some(BracketRequest {
                strengths: None,
                rounds: 1_000_000_000,
                slots: vec![SlotRequest {
                    round: 999_999_999,
                    sides: Sides::Seeds([1, 2]),
                }],
                advance: vec![vec![0.5; 2]; 2],
                progress: None,
            }),
            seed_pairs: vec![],
        };
        assert!(Bracket::new(&bad).is_err());

        let settled = Request {
            bracket: Some(BracketRequest {
                strengths: None,
                rounds: 1,
                slots: vec![SlotRequest {
                    round: 0,
                    sides: Sides::Seeds([1, 2]),
                }],
                advance: vec![vec![0.5; 2]; 2],
                progress: Some(Progress {
                    seeds: vec![0, 1],
                    matches: vec![PlayoffMatch {
                        slot: 0,
                        home: 0,
                        away: 1,
                        winner: Some(0),
                        hosted: false,
                    }],
                    assumed: vec![],
                }),
            }),
            ..bad
        };
        let b = Bracket::new(&settled).unwrap().unwrap();
        assert!(!b.has_unsettled());
    }
}
