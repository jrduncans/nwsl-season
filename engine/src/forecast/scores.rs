//! Draws a match's score.

use crate::exp::exp;
use crate::league::Played;

use super::random::Random;
use super::table::{Record, record};

#[derive(Clone, Copy, Debug)]
pub struct Score {
    pub goals: [i32; 2],
    /// What the score adds to the home and away team's records.
    pub records: [Record; 2],
}

/// Every score a match can have. Each side's goals follow a Poisson
/// distribution of their own; an assumed result keeps only the scores that
/// give it, in the same proportions.
pub struct Scores {
    /// Cumulative thresholds for each score, likeliest first, stored separately
    /// from `scores` so 8 thresholds fit in one 64-byte cache line.
    thresholds: Vec<f64>,
    scores: Vec<Score>,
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
                    let goals = [h, a];
                    entries.push((chance, Score { goals, records }));
                }
            }
        }
        entries.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Sum smallest-first for better tail precision.
        let total: f64 = entries.iter().rev().map(|s| s.0).sum();
        let mut thresholds = Vec::with_capacity(entries.len());
        let mut scores = Vec::with_capacity(entries.len());
        let mut so_far = 0.0;
        for (chance, score) in entries {
            so_far += chance / total;
            thresholds.push(so_far);
            scores.push(score);
        }
        // Rounding can leave the total just short of 1.
        *thresholds.last_mut()? = 1.0;
        Some(Self { thresholds, scores })
    }

    pub fn draw(&self, random: &mut Random) -> Score {
        let at = random.fraction();
        let idx = self
            .thresholds
            .iter()
            .position(|&up_to| at < up_to)
            .expect("the last score covers every fraction");
        self.scores[idx]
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

    fn shares(scores: &Scores) -> HashMap<[i32; 2], f64> {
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
                let got = shares.get(&[h, a]).copied().unwrap_or_default();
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
