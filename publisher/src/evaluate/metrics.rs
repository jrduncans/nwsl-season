//! How far forecasts were from what happened. Lower is better for each score, except those
//! of the range of points.
//!
//! Each `mul_add` rounds once, not twice. Writing one out changes the last digit of
//! answers, and so what the tests have recorded.

use nwsl_engine::forecast::{PointsChance, TeamForecast};
use nwsl_engine::forecast_models::Outcomes;

use super::report::{Metrics, Score};

/// What a forecast that ruled out the result is taken to have given it.
const LEAST_CHANCE: f64 = 1e-15;

/// The scores of some forecasts, added up.
#[derive(Clone, Default)]
pub struct Sums {
    match_log_loss: Sum,
    playoff_brier: Sum,
    shield_brier: Sum,
    points_mae: Sum,
    points_crps: Sum,
    position_mae: Sum,
    position_rps: Sum,
    in_range: Sum,
    range_chance: Sum,
}

#[derive(Clone, Copy, Default)]
struct Sum {
    total: f64,
    count: usize,
}

impl Sum {
    fn add(&mut self, value: f64) {
        self.total += value;
        self.count += 1;
    }

    fn add_square(&mut self, value: f64) {
        self.total = value.mul_add(value, self.total);
        self.count += 1;
    }

    fn add_all(&mut self, other: Self) {
        self.total += other.total;
        self.count += other.count;
    }

    fn score(self) -> Score {
        Score {
            mean: divide(self.total, self.count),
            count: self.count,
        }
    }
}

/// 0 if there is nothing to divide by.
#[expect(clippy::cast_precision_loss, reason = "counts are small")]
pub fn divide(total: f64, count: usize) -> f64 {
    if count == 0 {
        0.0
    } else {
        total / count as f64
    }
}

impl Sums {
    pub fn add_match(&mut self, chances: &Outcomes, [home, away]: [i32; 2]) {
        let chance = match home.cmp(&away) {
            std::cmp::Ordering::Greater => chances.home_win,
            std::cmp::Ordering::Equal => chances.draw,
            std::cmp::Ordering::Less => chances.away_win,
        };
        self.match_log_loss.add(-chance.max(LEAST_CHANCE).ln());
    }

    /// Adds one team's forecast, given the points and the place it finished with.
    pub fn add_team(&mut self, team: &TeamForecast, points: i32, place: usize, playoffs: usize) {
        let (made_playoffs, won_shield) = (place <= playoffs, place == 1);
        let missed_by = |chance: f64, happened| chance - f64::from(u8::from(happened));
        self.playoff_brier
            .add_square(missed_by(team.playoffs, made_playoffs));
        self.shield_brier
            .add_square(missed_by(team.shield, won_shield));

        let each = team.points.iter().map(|p| (whole(p.points), p.chance));
        self.points_mae.add((mean(each) - f64::from(points)).abs());
        self.points_crps.add(points_crps(&team.points, points));
        let [low, high] = team.points_range;
        let is_in = |points: &usize| (low..=high).contains(points);
        let is_right = usize::try_from(points).is_ok_and(|points| is_in(&points));
        self.in_range.add(f64::from(u8::from(is_right)));
        let each = team.points.iter().filter(|p| is_in(&p.points));
        self.range_chance.add(each.map(|p| p.chance).sum());
        let each = (1..).zip(&team.positions);
        let expected = mean(each.map(|(place, chance)| (f64::from(place), *chance)));
        self.position_mae.add((expected - whole(place)).abs());
        self.position_rps.add(position_rps(&team.positions, place));
    }

    pub fn add_all(&mut self, other: &Self) {
        self.match_log_loss.add_all(other.match_log_loss);
        self.playoff_brier.add_all(other.playoff_brier);
        self.shield_brier.add_all(other.shield_brier);
        self.points_mae.add_all(other.points_mae);
        self.points_crps.add_all(other.points_crps);
        self.position_mae.add_all(other.position_mae);
        self.position_rps.add_all(other.position_rps);
        self.in_range.add_all(other.in_range);
        self.range_chance.add_all(other.range_chance);
    }

    /// Its mean, without the rest of [`Self::metrics`].
    pub fn points_crps(&self) -> f64 {
        self.points_crps.score().mean
    }

    pub fn metrics(&self) -> Metrics {
        Metrics {
            match_log_loss: self.match_log_loss.score(),
            playoff_brier: self.playoff_brier.score(),
            shield_brier: self.shield_brier.score(),
            points_mae: self.points_mae.score(),
            points_crps: self.points_crps.score(),
            position_mae: self.position_mae.score(),
            position_rps: self.position_rps.score(),
            in_range: self.in_range.score(),
            range_chance: self.range_chance.score(),
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "points and places are small")]
fn whole(number: usize) -> f64 {
    number as f64
}

fn mean(chances: impl Iterator<Item = (f64, f64)>) -> f64 {
    chances.fold(0.0, |sum, (value, chance)| value.mul_add(chance, sum))
}

/// The continuous ranked probability score: at each number of points, how far the
/// chance of having at most that many was from what happened.
fn points_crps(chances: &[PointsChance], actual: i32) -> f64 {
    let actual = usize::try_from(actual).expect("no team loses points here");
    let (Some(fewest), Some(most)) = (chances.first(), chances.last()) else {
        return 0.0;
    };
    let mut left = chances.iter().peekable();
    let (mut at_most, mut sum) = (0.0, 0.0);
    for points in fewest.points.min(actual)..=most.points.max(actual) {
        while let Some(next) = left.next_if(|next| next.points <= points) {
            at_most += next.chance;
        }
        let missed_by = at_most - f64::from(u8::from(points >= actual));
        sum = missed_by.mul_add(missed_by, sum);
    }
    sum
}

/// The ranked probability score: the same for places, as a share of the most it can be.
fn position_rps(chances: &[f64], actual: usize) -> f64 {
    let (mut at_most, mut sum) = (0.0, 0.0);
    let but_last = &chances[..chances.len() - 1];
    for (place, chance) in (1..).zip(but_last) {
        at_most += chance;
        let missed_by = at_most - f64::from(u8::from(place >= actual));
        sum = missed_by.mul_add(missed_by, sum);
    }
    divide(sum, but_last.len())
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "they are exact")]
mod tests {
    use super::*;

    fn chance(points: usize, chance: f64) -> PointsChance {
        PointsChance { points, chance }
    }

    #[test]
    fn a_ruled_out_result_has_a_finite_loss() {
        let mut sums = Sums::default();
        let certain = Outcomes {
            home_win: 1.0,
            draw: 0.0,
            away_win: 0.0,
        };
        sums.add_match(&certain, [2, 1]);
        assert_eq!(sums.match_log_loss.total, 0.0);
        sums.add_match(&certain, [1, 1]);
        assert!((sums.match_log_loss.total - 34.538_776).abs() < 1e-6);
    }

    #[test]
    fn a_range_is_checked_against_the_points_that_a_team_had() {
        let team = TeamForecast {
            expected_points: 4.0,
            points_range: [3, 4],
            points: vec![chance(3, 0.5), chance(4, 0.375), chance(6, 0.125)],
            expected_position: 1.0,
            position_range: [1, 1],
            positions: vec![1.0, 0.0],
            shield: 1.0,
            top_four: 1.0,
            playoffs: 1.0,
            reach: vec![],
            lose: vec![],
            miss: 0.0,
            champion: 0.0,
            settled: None,
        };
        let mut sums = Sums::default();
        for points in [2, 3, 4, 5] {
            sums.add_team(&team, points, 1, 1);
        }
        let found = sums.metrics();
        assert_eq!(found.in_range.mean, 0.5);
        assert_eq!(found.range_chance.mean, 0.875);
    }

    #[test]
    fn points_are_scored_by_how_far_off_every_chance_was() {
        assert_eq!(points_crps(&[chance(3, 1.0)], 3), 0.0);
        assert_eq!(points_crps(&[chance(3, 1.0)], 5), 2.0);
        assert_eq!(points_crps(&[chance(3, 1.0)], 1), 2.0);
        assert_eq!(points_crps(&[chance(3, 0.5), chance(5, 0.5)], 3), 0.5);
    }

    #[test]
    fn places_are_scored_by_how_far_off_every_chance_was() {
        assert_eq!(position_rps(&[1.0, 0.0, 0.0], 1), 0.0);
        assert_eq!(position_rps(&[1.0, 0.0, 0.0], 3), 1.0);
        assert_eq!(position_rps(&[0.5, 0.5, 0.0], 1), 0.125);
    }
}
