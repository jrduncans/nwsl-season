//! Chances of every finish, from playing the rest of the season many times.
//!
//! The caller has already reduced its forecast model to numbers: the goals
//! each side is expected to score in each remaining match, and each side's
//! chance to advance in every possible playoff pairing. [`request`] checks
//! them, [`scores`] draws results, [`table`] ranks teams, [`bracket`] plays the
//! playoffs, and [`tally`] adds it all up. `docs/forecast-lab-guide.md`
//! explains the models and the rules.

mod bracket;
mod random;
mod request;
mod scores;
mod table;
mod tally;

pub use bracket::{BracketRequest, PlayoffMatch, Progress, Sides, SlotRequest};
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
                bracket.play(&table, &mut random, &mut tally.playoffs);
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
        bracket.play(table, random, &mut tally.playoffs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
