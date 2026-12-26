//! Chances of every finish, from playing the rest of the season many times.
//!
//! The caller has already reduced its forecast model to numbers: the goals
//! each side is expected to score in each remaining match, and each side's
//! chance to advance in every possible playoff pairing. [`request`] checks
//! them, [`scores`] draws results, or [`unsure`] for a model that isn't sure of its
//! numbers, [`table`] ranks teams, [`bracket`] plays the playoffs, and [`tally`] adds it
//! all up. `docs/forecast-lab-guide.md`
//! explains the models and the rules.

mod bracket;
mod random;
mod request;
mod scores;
mod table;
mod tally;
mod unsure;

pub use bracket::{BracketRequest, PlayoffMatch, Progress, Sides, SlotRequest, Strengths};
pub use random::Random;
pub use request::{Match, Request};
pub use tally::{Forecast, PointsChance, Run, Seeding, TeamForecast};

use bracket::Bracket;
use request::Season;
use table::Table;
use tally::{Seedings, Tally};

/// Plays the season `request.iterations` times.
pub fn forecast(request: &Request) -> Result<Forecast, String> {
    let mut season = Season::new(request)?;
    let bracket = Bracket::new(request)?;
    let mut random = Random::new(request.seed);
    let mut tally = Tally::new(request, &season, bracket.as_ref())?;
    let mut table = Table::default();
    // With nothing left to draw, every run would be the same.
    let drawn = !season.pending.is_empty() || bracket.as_ref().is_some_and(Bracket::has_unsettled);
    let runs = if drawn { request.iterations } else { 1 };
    if season.pending.is_empty() {
        season.rank(&mut table);
        tally.add_table(&table, &season, runs as u32);
        if let Some(bracket) = &bracket {
            for _ in 0..runs {
                season.draw_strengths(&mut random);
                bracket.play(
                    &table,
                    season.unsure.as_ref(),
                    &mut random,
                    &mut tally.playoffs,
                );
            }
        }
    } else {
        for _ in 0..runs {
            play(
                &mut season,
                bracket.as_ref(),
                &mut random,
                &mut table,
                &mut tally,
            );
        }
    }
    Ok(tally.finish(runs, bracket.as_ref()))
}

/// Only one team's [`Forecast::seedings`], from the same runs as [`forecast`], which
/// takes much longer to count everything. For a request without a bracket.
pub fn seedings(request: &Request, team: usize) -> Result<Vec<Seeding>, String> {
    if request.bracket.is_some() {
        return Err("seedings alone leave out the playoffs".into());
    }
    if request.seed_pairs.is_empty() {
        return Ok(vec![]);
    }
    let mut season = Season::new(request)?;
    let mut seedings = Seedings::new(&request.seed_pairs, &season, Some(team))?;
    let mut random = Random::new(request.seed);
    let mut table = Table::default();
    let drawn = !season.pending.is_empty();
    let runs = if drawn { request.iterations } else { 1 };
    for _ in 0..runs {
        play_seedings(&mut season, &mut random, &mut table, &mut seedings);
    }
    Ok(seedings.finish(runs))
}

/// Not inlined, for the reason that [`play`] gives.
#[inline(never)]
fn play_seedings(
    season: &mut Season,
    random: &mut Random,
    table: &mut Table,
    seedings: &mut Seedings,
) {
    season.play(random);
    season.rank(table);
    seedings.add(table, table.level_places(), season, 1);
}

/// Plays the season once.
///
/// Never inlined, because browsers start with a quick, slow compilation of each function
/// and switch to an optimized one only when it is next called. Inside the loop above, a
/// visitor's first forecast would run the slow one to the end.
#[inline(never)]
fn play(
    season: &mut Season,
    bracket: Option<&Bracket>,
    random: &mut Random,
    table: &mut Table,
    tally: &mut Tally,
) {
    season.play(random);
    season.rank(table);
    tally.add_table(table, season, 1);
    if let Some(bracket) = bracket {
        bracket.play(table, season.unsure.as_ref(), random, &mut tally.playoffs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forecast_models::outcomes;

    /// Four teams who each host the others, with a bracket for all of them.
    fn small(spread: Vec<f64>) -> Request {
        let strengths = Strengths {
            venue: [1.5, 1.2],
            attack: vec![1.3, 1.0, 1.0, 0.8],
            defense: vec![0.8, 1.0, 1.0, 1.2],
        };
        let expected = |home: usize, away: usize| {
            [
                1.5 * strengths.attack[home] * strengths.defense[away],
                1.2 * strengths.attack[away] * strengths.defense[home],
            ]
        };
        let pairs = (0..4).flat_map(|home| (0..4).map(move |away| (home, away)));
        let matches = pairs.clone().filter(|(home, away)| home != away);
        let matches = matches.map(|(home, away)| Match {
            home,
            away,
            score: None,
            expected: Some(expected(home, away)),
            assumed: None,
        });
        let advance = |home| {
            let each = (0..4).map(|away| outcomes(expected(home, away)).home_advances());
            each.collect()
        };
        let slot = |round, sides| SlotRequest { round, sides };
        Request {
            teams: 4,
            matches: matches.collect(),
            playoff_places: 4,
            iterations: 200_000,
            seed: 1,
            bracket: Some(BracketRequest {
                rounds: 2,
                slots: vec![
                    slot(0, Sides::Seeds([1, 4])),
                    slot(0, Sides::Seeds([2, 3])),
                    slot(1, Sides::Winners([0, 1])),
                ],
                advance: (0..4).map(advance).collect(),
                strengths: Some(strengths),
                progress: None,
            }),
            seed_pairs: vec![],
            deductions: vec![],
            spread,
        }
    }

    #[test]
    fn a_model_that_is_hardly_unsure_agrees_with_one_that_is_sure() {
        let [sure, unsure] = [vec![], vec![0.0; 4]].map(|spread| forecast(&small(spread)).unwrap());
        for (sure, unsure) in sure.teams.iter().zip(&unsure.teams) {
            assert!((sure.expected_points - unsure.expected_points).abs() < 0.05);
            assert!((sure.shield - unsure.shield).abs() < 0.006);
            assert!((sure.champion - unsure.champion).abs() < 0.006);
        }
    }

    #[test]
    #[allow(clippy::cast_precision_loss, reason = "points are small")]
    fn a_model_that_is_unsure_gives_more_points_a_chance() {
        let spread = |spread: Vec<f64>| {
            let found = forecast(&small(spread)).unwrap();
            let team = &found.teams[1];
            let squares = team
                .points
                .iter()
                .map(|p| p.chance * (p.points as f64 - team.expected_points).powi(2));
            squares.sum::<f64>()
        };
        assert!(spread(vec![0.3; 4]) > 1.1 * spread(vec![]));
    }

    #[test]
    fn a_model_that_is_unsure_needs_strengths_for_the_playoffs() {
        let mut request = small(vec![0.2; 4]);
        let bracket = request.bracket.as_mut().unwrap();
        // It has no use for the chances.
        bracket.advance.clear();
        assert!(forecast(&request).is_ok());
        request.bracket.as_mut().unwrap().strengths = None;
        assert!(forecast(&request).is_err());
    }

    #[test]
    fn a_deduction_counts_in_every_season() {
        let ask = |deductions: Vec<u32>| {
            let played = |home, away, score| Match {
                home,
                away,
                score: Some(score),
                expected: None,
                assumed: None,
            };
            let left = |home, away| Match {
                home,
                away,
                score: None,
                expected: Some([1.4, 1.1]),
                assumed: None,
            };
            let request = Request {
                spread: vec![],
                teams: 3,
                matches: vec![
                    played(0, 1, [2, 0]),
                    played(2, 0, [0, 1]),
                    left(1, 2),
                    left(2, 1),
                ],
                playoff_places: 1,
                iterations: 5_000,
                seed: 7,
                bracket: None,
                seed_pairs: vec![],
                deductions,
            };
            forecast(&request)
        };
        let before = ask(vec![]).unwrap();
        assert!((before.teams[0].expected_points - 6.0).abs() < 1e-9);
        let after = ask(vec![3, 0, 1]).unwrap();
        assert!((after.teams[0].expected_points - 3.0).abs() < 1e-9);
        assert!(after.teams[0].shield < before.teams[0].shield);
        // The same seasons, so the others move only by what was taken from them.
        let same = |team: usize| before.teams[team].expected_points;
        assert!((after.teams[1].expected_points - same(1)).abs() < 1e-9);
        // Team 2 has no points in some seasons, and shows none rather than fewer.
        assert!(after.teams[2].points.iter().all(|p| p.points <= 5));
        assert!(after.teams[2].expected_points > same(2) - 1.0);
        assert!(ask(vec![3]).is_err());
    }
}
