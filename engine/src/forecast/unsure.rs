//! Seasons that allow for how little is known of each team.
//!
//! Before each simulated season, every team's attack and defense are drawn from around
//! the model's estimates. The team keeps them in all of that season's matches, and in its
//! playoffs. docs/forecast-lab-guide.md explains it.
#![allow(clippy::cast_precision_loss)] // Every number here is small, or below 2^53.

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_2_SQRT_PI};
use std::sync::OnceLock;

use crate::exp::exp;
use crate::forecast_models::{FEWEST_GOALS, MOST_GOALS};
use crate::league::{MAX_TEAMS, Played};

use super::random::{PARTS, Random};
use super::scores::outcome;
use super::table::{Record, record};

/// Expected goals are rounded to this, to look up how many goals they give.
const STEP: f64 = 0.01;
const ROWS: usize = 512;
const _: () = assert!(MOST_GOALS / STEP + 1.0 < ROWS as f64);

/// How many numbers of goals a side can score, from 0. With as many goals expected as
/// can be, more would come up in 1 match in 50,000.
const GOAL_BITS: u32 = 4;
const MOST: usize = 1 << GOAL_BITS;
/// How finely a draw picks between the two numbers of goals in a column.
const SHARE_BITS: u32 = 20;
const SHARES: u32 = 1 << SHARE_BITS;
const SIDE_BITS: u32 = GOAL_BITS + SHARE_BITS;
/// A draw's highest bit, which decides who is at home at a neutral stadium.
const COIN: u32 = 52;
// The two sides' goals and the coin never use the same part of a draw.
const _: () = assert!(2 * SIDE_BITS <= COIN && 1 << COIN < PARTS && SIDE_BITS <= u32::BITS);

/// How many attacks, and how many defenses, each team can draw, all as likely.
const KINDS: usize = 1 << KIND_BITS;
const KIND_BITS: u32 = 10;
const ATTACK_AT: u32 = 10;
const DEFENSE_AT: u32 = 20;
// A team's attack and defense never use the same part of a draw.
const _: () = assert!(
    ATTACK_AT + KIND_BITS <= DEFENSE_AT && 1 << (DEFENSE_AT + KIND_BITS) <= PARTS,
    "attack and defense overlap"
);

/// The most that a team's strength can vary. Models use far less.
const MOST_SPREAD: f64 = 2.0;

struct Tables {
    /// How many goals a side scores: a row for each expected number, with a column for
    /// each number of goals, as likely as each other. A draw picks a column, and then that
    /// number or another one (Walker's alias method). The low bits are the other number,
    /// and the rest is how many of [`SHARES`] keep the column's own.
    goals: Box<[u32; ROWS * MOST]>,
    /// What each score adds to the two teams' records.
    records: Box<[[Record; 2]; MOST * MOST]>,
    /// The middles of [`KINDS`] equal shares of a normal distribution, lowest first.
    normal: [f64; KINDS],
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut goals = vec![0; ROWS * MOST];
        let first = row(FEWEST_GOALS as f32) / MOST;
        let last = row(MOST_GOALS as f32) / MOST;
        for at in first..=last {
            let start = at * MOST;
            goals[start..start + MOST].copy_from_slice(&columns(at as f64 * STEP));
        }
        Tables {
            goals: goals.try_into().expect("every row has its columns"),
            records: Box::new(std::array::from_fn(|at| {
                let [home, away] = score(at);
                [record(home, away), record(away, home)]
            })),
            normal: normal(),
        }
    })
}

pub struct Unsure {
    tables: &'static Tables,
    /// What each team's attack or defense can be multiplied by. They average 1.
    kinds: Vec<[f32; KINDS]>,
    /// What each team's attack and defense are multiplied by in the current season.
    drawn: [[f32; 2]; MAX_TEAMS],
}

impl Unsure {
    /// `spread` is how much each team's strength varies: the standard deviation of its
    /// logarithm. None if it is empty, for a model that takes its estimates as certain.
    pub fn new(teams: usize, spread: &[f64]) -> Result<Option<Self>, String> {
        if spread.is_empty() {
            return Ok(None);
        }
        if spread.len() != teams || spread.iter().any(|s| !(0.0..=MOST_SPREAD).contains(s)) {
            return Err(format!("needs a spread for each of {teams} teams"));
        }
        let tables = tables();
        let kinds = |spread: &f64| {
            let each = tables.normal.map(|x| exp(spread * x));
            let mean = each.iter().sum::<f64>() / KINDS as f64;
            each.map(|kind| (kind / mean) as f32)
        };
        Ok(Some(Self {
            tables,
            kinds: spread.iter().map(kinds).collect(),
            drawn: [[1.0; 2]; MAX_TEAMS],
        }))
    }

    /// Draws every team's strengths, for a new season.
    ///
    /// Never inlined, for the reason that [`super::play`] gives.
    #[inline(never)]
    pub fn draw(&mut self, random: &mut Random) {
        for (drawn, kinds) in self.drawn.iter_mut().zip(&self.kinds) {
            let bits = random.parts();
            let kind = |at: u32| kinds[(bits >> at) as usize % KINDS];
            *drawn = [kind(ATTACK_AT), kind(DEFENSE_AT)];
        }
    }

    /// Plays a match, given the goals that the model expects.
    #[inline]
    pub fn play(
        &self,
        teams: [usize; 2],
        expected: [f32; 2],
        assumed: Option<Played>,
        random: &mut Random,
    ) -> ([i32; 2], [Record; 2]) {
        let rows = self.rows(teams, expected);
        let bits = random.parts();
        let at = match assumed {
            None => self.score(rows, bits),
            Some(assumed) => self.assumed(rows, assumed, bits),
        };
        (score(at), self.tables.records[at])
    }

    /// Whether the home team goes on from a playoff match, given one draw and the goals
    /// that the model expects with either team at home. At a neutral stadium, each is as
    /// likely to have the advantage of it.
    ///
    /// A level match is played again. So each team takes draws in proportion to its chance
    /// to win, as [`Outcomes::home_advances`](crate::forecast_models::Outcomes::home_advances)
    /// has it.
    pub fn home_advances(
        &self,
        teams: [usize; 2],
        expected: impl Fn([usize; 2]) -> [f32; 2],
        neutral: bool,
        bits: u64,
    ) -> bool {
        let swapped = neutral && bits >> COIN & 1 == 1;
        let teams = if swapped { [teams[1], teams[0]] } else { teams };
        let rows = self.rows(teams, expected(teams));
        let [home, away] = score(self.score(rows, bits));
        let wins = if home == away {
            self.decided(rows, bits)
        } else {
            home > away
        };
        wins != swapped
    }

    /// Where the goals of each side start in [`Self::goals`], after its expected goals are
    /// adjusted and kept within the models' bounds.
    fn rows(&self, [home, away]: [usize; 2], expected: [f32; 2]) -> [usize; 2] {
        let (home, away) = (self.drawn[home], self.drawn[away]);
        [
            row(expected[0] * home[0] * away[1]),
            row(expected[1] * away[0] * home[1]),
        ]
    }

    /// The score that a draw gives, as [`score`] reads it.
    fn score(&self, rows: [usize; 2], bits: u64) -> usize {
        let goals = |row: usize, bits: u32| {
            let column = bits as usize % MOST;
            let entry = self.tables.goals[row + column];
            if (bits >> GOAL_BITS) % SHARES < entry >> GOAL_BITS {
                column
            } else {
                entry as usize % MOST
            }
        };
        let home = goals(rows[0], bits as u32);
        let away = goals(rows[1], (bits >> SIDE_BITS) as u32);
        home * MOST + away
    }

    /// Plays a match until it has the assumed result. The draws after the first are the
    /// match's own, so that every other match goes as it would have.
    #[inline(never)]
    fn assumed(&self, rows: [usize; 2], assumed: Played, bits: u64) -> usize {
        let mut own = Random::new(bits);
        // Even the least likely result comes up in 1 match in 500 or so.
        for _ in 0..5_000 {
            let at = self.score(rows, own.parts());
            if outcome(score(at)) == assumed {
                return at;
            }
        }
        match assumed {
            Played::HomeWin => MOST,
            Played::Draw => 0,
            Played::AwayWin => 1,
        }
    }

    /// Whether the home team wins a match that is played again while it's level.
    #[inline(never)]
    fn decided(&self, rows: [usize; 2], bits: u64) -> bool {
        let mut own = Random::new(bits);
        loop {
            let [home, away] = score(self.score(rows, own.parts()));
            if home != away {
                return home > away;
            }
        }
    }
}

/// The goals of the home and away side.
fn score(at: usize) -> [i32; 2] {
    [(at / MOST) as i32, (at % MOST) as i32]
}

fn row(expected: f32) -> usize {
    let bounded = expected.clamp(FEWEST_GOALS as f32, MOST_GOALS as f32);
    (bounded * (1.0 / STEP) as f32 + 0.5) as usize * MOST
}

/// A row of [`Unsure::goals`], for a Poisson distribution.
fn columns(expected: f64) -> [u32; MOST] {
    let mut chance = exp(-expected);
    let chances: [f64; MOST] = std::array::from_fn(|goals| {
        if goals > 0 {
            chance *= expected / goals as f64;
        }
        chance
    });
    let total: f64 = chances.iter().sum();
    // How many columns each number of goals still has to fill.
    let mut left = chances.map(|chance| chance / total * MOST as f64);
    let mut row = std::array::from_fn(|own| SHARES << GOAL_BITS | own as u32);
    let mut open = [true; MOST];
    // Each number that can't fill its own column shares it with the one that has the most
    // left. The last column is left with its own.
    for _ in 1..MOST {
        let of = |pick: fn(f64, f64) -> bool| {
            let open = (0..MOST).filter(|&at| open[at]);
            open.reduce(|best, at| if pick(left[at], left[best]) { at } else { best })
                .expect("one is open until the end")
        };
        let (least, most) = (of(|a, b| a < b), of(|a, b| a > b));
        if left[least] >= 1.0 {
            break;
        }
        let own = (left[least] * f64::from(SHARES)).round() as u32;
        row[least] = own << GOAL_BITS | most as u32;
        open[least] = false;
        left[most] -= 1.0 - left[least];
    }
    row
}

/// The middles of [`KINDS`] equal shares of a normal distribution, lowest first. It adds
/// up the curve, because the last digit of a logarithm differs between computers.
fn normal() -> [f64; KINDS] {
    const STEP: f64 = 1.0 / 256.0;
    let height = |x: f64| FRAC_2_SQRT_PI / 2.0 * FRAC_1_SQRT_2 * exp(-x * x / 2.0);
    let mut each = [0.0; KINDS];
    let (mut x, mut below) = (0.0, 0.5);
    for at in KINDS / 2..KINDS {
        let share = (at as f64 + 0.5) / KINDS as f64;
        let mut next = STEP * f64::midpoint(height(x), height(x + STEP));
        while below + next < share {
            below += next;
            x += STEP;
            next = STEP * f64::midpoint(height(x), height(x + STEP));
        }
        each[at] = x + STEP * (share - below) / next;
        each[KINDS - 1 - at] = -each[at];
    }
    each
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forecast_models::outcomes;

    const RUNS: u32 = 400_000;

    fn unsure(spread: f64) -> Unsure {
        Unsure::new(2, &[spread; 2]).unwrap().unwrap()
    }

    /// How often something happens in seasons of their own.
    fn share(unsure: &mut Unsure, mut happens: impl FnMut(&Unsure, &mut Random) -> bool) -> f64 {
        let mut random = Random::new(1);
        let mut count = 0;
        for _ in 0..RUNS {
            unsure.draw(&mut random);
            count += u32::from(happens(unsure, &mut random));
        }
        f64::from(count) / f64::from(RUNS)
    }

    #[track_caller]
    fn close(found: f64, chance: f64) {
        let error = (chance * (1.0 - chance) / f64::from(RUNS)).sqrt();
        assert!(
            (found - chance).abs() < 5.0 * error,
            "{found}, not {chance}"
        );
    }

    #[test]
    fn goals_come_up_as_often_as_they_should() {
        for expected in [FEWEST_GOALS, 1.0, 2.37, MOST_GOALS] {
            let row = columns(expected);
            let mut chances = [0.0; MOST];
            for (own, entry) in row.into_iter().enumerate() {
                let kept = f64::from(entry >> GOAL_BITS) / f64::from(SHARES);
                chances[own] += kept / MOST as f64;
                chances[entry as usize % MOST] += (1.0 - kept) / MOST as f64;
            }
            let mut chance = (-expected).exp();
            for (goals, found) in chances.into_iter().enumerate() {
                if goals > 0 {
                    chance *= expected / goals as f64;
                }
                assert!((found - chance).abs() < 3e-5, "{expected}: {goals}");
            }
        }
    }

    #[test]
    fn strengths_vary_as_much_as_they_should_and_average_1() {
        let normal = normal();
        // The usual tables have these.
        for (share, x) in [(0.841_344_7, 1.0), (0.977_249_9, 2.0), (0.998_650_1, 3.0)] {
            let at = (share * KINDS as f64 - 0.5) as usize;
            assert!(normal[at] <= x && normal[at + 1] >= x, "{x}");
        }
        for kinds in &unsure(0.3).kinds {
            let mean = kinds.iter().map(|&kind| f64::from(kind)).sum::<f64>() / KINDS as f64;
            assert!((mean - 1.0).abs() < 1e-6);
            let logs = kinds.map(|kind| f64::from(kind).ln());
            let middle = logs.iter().sum::<f64>() / KINDS as f64;
            let squares = logs.iter().map(|log| (log - middle).powi(2));
            let spread = (squares.sum::<f64>() / KINDS as f64).sqrt();
            assert!((spread - 0.3).abs() < 1e-3, "{spread}");
        }
    }

    #[test]
    fn a_team_draws_its_attack_and_defense_apart() {
        let mut unsure = unsure(0.3);
        let mut random = Random::new(1);
        let (mut both, mut squares) = (0.0, 0.0);
        for _ in 0..RUNS {
            unsure.draw(&mut random);
            let [attack, defense] = unsure.drawn[0].map(|kind| f64::from(kind) - 1.0);
            both += attack * defense;
            squares += attack * attack;
        }
        assert!((both / squares).abs() < 5.0 / f64::from(RUNS).sqrt());
    }

    #[test]
    fn expected_goals_stay_within_the_models_bounds() {
        let mut unsure = unsure(MOST_SPREAD);
        let [fewest, most] = [FEWEST_GOALS, MOST_GOALS].map(|goals| (goals / STEP).round());
        for (drawn, bound) in [(0.01, fewest), (100.0, most)] {
            unsure.drawn = [[drawn; 2]; MAX_TEAMS];
            let rows = unsure
                .rows([0, 1], [1.5, 1.2])
                .map(|row| (row / MOST) as f64);
            assert!(
                rows.iter().all(|row| (row - bound).abs() < 1e-9),
                "{rows:?}"
            );
        }
    }

    #[test]
    fn matches_go_as_the_model_expects_if_strengths_do_not_vary() {
        let expected = [1.6, 0.9];
        let chances = outcomes(expected);
        let mut unsure = unsure(0.0);
        for (result, chance) in [
            (Played::HomeWin, chances.home_win),
            (Played::Draw, chances.draw),
            (Played::AwayWin, chances.away_win),
        ] {
            let goals = expected.map(|goals| goals as f32);
            let happens = |unsure: &Unsure, random: &mut Random| {
                outcome(unsure.play([0, 1], goals, None, random).0) == result
            };
            close(share(&mut unsure, happens), chance);
            let assumed = |unsure: &Unsure, random: &mut Random| {
                outcome(unsure.play([0, 1], goals, Some(result), random).0) == result
            };
            assert!(share(&mut unsure, assumed) >= 1.0);
        }
    }

    #[test]
    fn playoff_matches_go_as_the_model_expects_if_strengths_do_not_vary() {
        let expected = [[1.6, 0.9], [1.1, 1.3]];
        let advances = expected.map(|goals| outcomes(goals).home_advances());
        let neutral = f64::midpoint(advances[0], 1.0 - advances[1]);
        let mut unsure = unsure(0.0);
        for (is_neutral, chance) in [(false, advances[0]), (true, neutral)] {
            let happens = |unsure: &Unsure, random: &mut Random| {
                let goals = |[home, _]: [usize; 2]| expected[home].map(|goals| goals as f32);
                unsure.home_advances([0, 1], goals, is_neutral, random.parts())
            };
            close(share(&mut unsure, happens), chance);
        }
    }

    #[test]
    fn a_team_keeps_its_strengths_in_the_playoffs() {
        let mut unsure = unsure(0.3);
        unsure.drawn[0] = [1.5, 0.8];
        let mut random = Random::new(1);
        let mut wins = 0;
        for _ in 0..RUNS {
            let bits = random.parts();
            wins += u32::from(unsure.home_advances([0, 1], |_| [1.4, 1.25], false, bits));
        }
        let expected = [1.4 * 1.5, 1.25 * 0.8];
        // Expected goals are rounded, but these need no rounding.
        close(
            f64::from(wins) / f64::from(RUNS),
            outcomes(expected).home_advances(),
        );
    }

    #[test]
    fn an_assumed_result_leaves_the_later_draws_alone() {
        let mut unsure = unsure(0.3);
        let next = |unsure: &mut Unsure, assumed| {
            let mut random = Random::new(7);
            unsure.draw(&mut random);
            unsure.play([0, 1], [1.5, 1.2], assumed, &mut random);
            random.parts()
        };
        let free = next(&mut unsure, None);
        for result in [Played::HomeWin, Played::Draw, Played::AwayWin] {
            assert_eq!(next(&mut unsure, Some(result)), free);
        }
    }

    #[test]
    fn a_spread_has_to_fit_the_teams() {
        assert!(Unsure::new(2, &[]).unwrap().is_none());
        for spread in [&[0.1][..], &[0.1, -0.1], &[0.1, f64::NAN], &[0.1, 3.0]] {
            assert!(Unsure::new(2, spread).is_err());
        }
    }
}
