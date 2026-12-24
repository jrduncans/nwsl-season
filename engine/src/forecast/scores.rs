//! Draws a match's score.
#![allow(clippy::cast_precision_loss)] // `PARTS` is a power of 2, so it fits exactly.

use crate::exp::exp;
use crate::league::Played;

use super::random::{PARTS, Random};
use super::table::{Record, record};

/// How many equal ranges [`Scores`] divides the random numbers into.
const RANGES: usize = 256;

#[derive(Clone, Copy, Debug)]
pub struct Score {
    pub goals: [i16; 2],
    /// What the score adds to the home and away team's records.
    pub records: [Record; 2],
}

/// Every score a match can have. Each side's goals follow a Poisson
/// distribution of their own; an assumed result keeps only the scores that
/// give it, in the same proportions.
pub struct Scores {
    /// Likeliest first. Each has the draws below its number that no earlier one has, in
    /// [`Random::parts`].
    scores: Vec<(u64, Score)>,
    /// The first score that a draw in each range can give, so that finding one rarely
    /// takes more than a step or two.
    first: [u8; RANGES],
}

impl Scores {
    /// `None` if no score gives the assumed result.
    pub fn new(expected: [f64; 2], assumed: Option<Played>) -> Option<Self> {
        let [home, away] = expected.map(goal_chances);
        let mut entries = vec![];
        for (h, home_chance) in (0..).zip(&home) {
            for (a, away_chance) in (0..).zip(&away) {
                let chance = home_chance * away_chance;
                if chance > 0.0 && assumed.is_none_or(|result| result == outcome([h, a])) {
                    let records = [record(h, a), record(a, h)];
                    let goals = [h as i16, a as i16];
                    entries.push((chance, Score { goals, records }));
                }
            }
        }
        entries.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Sum smallest-first for better tail precision.
        let total: f64 = entries.iter().rev().map(|s| s.0).sum();
        let mut scores = Vec::with_capacity(entries.len());
        let mut so_far = 0.0;
        for (chance, score) in entries {
            so_far += chance / total;
            // A whole number is below this one just when its fraction is below `so_far`.
            scores.push(((so_far * PARTS as f64).ceil() as u64, score));
        }
        // Rounding can leave the total just short of 1.
        scores.last_mut()?.0 = PARTS;
        let mut at = 0;
        let first = std::array::from_fn(|range| {
            while scores[at].0 <= range as u64 * (PARTS / RANGES as u64) {
                at += 1;
            }
            // Starting too early only takes more steps.
            at.min(u8::MAX.into()) as u8
        });
        Some(Self { scores, first })
    }

    pub fn draw(&self, random: &mut Random) -> &Score {
        let at = random.parts();
        let first = self.first[(at / (PARTS / RANGES as u64)) as usize];
        self.scores[first.into()..]
            .iter()
            .find(|&&(up_to, _)| at < up_to)
            .map(|(_, score)| score)
            .expect("the last score covers every draw")
    }
}

pub fn outcome([home, away]: [i32; 2]) -> Played {
    match home.cmp(&away) {
        std::cmp::Ordering::Greater => Played::HomeWin,
        std::cmp::Ordering::Equal => Played::Draw,
        std::cmp::Ordering::Less => Played::AwayWin,
    }
}

/// The chance of 0 goals, 1 goal and so on, until the rest barely matter.
fn goal_chances(expected: f64) -> Vec<f64> {
    let mut chances = vec![exp(-expected)];
    if expected == 0.0 {
        return chances;
    }
    let mut rest = 1.0 - chances[0];
    for goal in 1..=60 {
        if goal > 1 && rest < 1e-12 {
            break;
        }
        let chance = chances[chances.len() - 1] * expected / f64::from(goal);
        rest -= chance;
        chances.push(chance);
    }
    chances
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const RUNS: u32 = 400_000;

    fn shares(scores: &Scores) -> HashMap<[i16; 2], f64> {
        let mut random = Random::new(1);
        let mut counts = HashMap::new();
        for _ in 0..RUNS {
            *counts.entry(scores.draw(&mut random).goals).or_default() += 1.0 / f64::from(RUNS);
        }
        counts
    }

    fn poisson(expected: f64, goals: i32) -> f64 {
        let factorial: f64 = (1..=goals).map(f64::from).product();
        (-expected).exp() * expected.powi(goals) / factorial
    }

    #[test]
    fn scores_come_up_as_often_as_they_should() {
        for assumed in [
            None,
            Some(Played::HomeWin),
            Some(Played::Draw),
            Some(Played::AwayWin),
        ] {
            let shares = shares(&Scores::new([1.6, 0.9], assumed).unwrap());
            let fits = |h, a| assumed.is_none_or(|result| result == outcome([h, a]));
            let chance = |h, a| poisson(1.6, h) * poisson(0.9, a);
            let every = || (0..30).flat_map(|h| (0..30).map(move |a| (h, a)));
            let total: f64 = every()
                .filter(|&(h, a)| fits(h, a))
                .map(|(h, a)| chance(h, a))
                .sum();
            for (h, a) in every() {
                let want = if fits(h, a) {
                    chance(h, a) / total
                } else {
                    0.0
                };
                let got = shares
                    .get(&[h as i16, a as i16])
                    .copied()
                    .unwrap_or_default();
                let error = (want * (1.0 - want) / f64::from(RUNS)).sqrt();
                assert!(
                    (got - want).abs() <= 5.0 * error,
                    "{h}-{a}: {got}, not {want}"
                );
            }
        }
    }

    #[test]
    fn certain_and_impossible_scores() {
        let mut random = Random::new(1);
        let nil = Scores::new([0.0, 0.0], None).unwrap();
        assert!((0..100).all(|_| nil.draw(&mut random).goals == [0, 0]));
        assert!(Scores::new([0.0, 1.0], Some(Played::HomeWin)).is_none());
        // Tiny positive expected goals still allow a 1-0 home win.
        let tiny = Scores::new([1e-13, 1.0], Some(Played::HomeWin)).expect("1-0 is possible");
        assert_eq!(tiny.draw(&mut random).goals, [1, 0]);
    }
}
