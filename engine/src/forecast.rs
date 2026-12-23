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

use serde::Serialize;

pub use bracket::{BracketRequest, PlayoffMatch, Progress, Sides, SlotRequest};
pub use random::Random;
pub use request::{Match, Request};
pub use tally::{Forecast, PointsChance, Run, Seeding, TeamForecast};

use bracket::Bracket;
use request::Season;
use table::Table;
use tally::Tally;

/// Plays the season `request.iterations` times.
pub fn forecast(request: &Request) -> Result<Forecast, String> {
    let mut season = Season::new(request)?;
    let bracket = Bracket::new(request)?;
    if let Some(bracket) = &bracket {
        bracket.check_chances()?;
    }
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
            season.play(&mut random);
            season.rank(&mut table);
            tally.add_table(&table, &season, 1);
            if let Some(bracket) = &bracket {
                bracket.play(&table, &mut random, &mut tally.playoffs);
            }
        }
    }
    Ok(tally.finish(runs, bracket.as_ref()))
}

/// The answer to [`check`], which has nothing more to say.
#[derive(Serialize, Clone, Copy, Debug)]
pub struct Followed {}

/// Whether [`forecast`] could follow the request's bracket and its progress.
/// The chances to advance may be missing.
pub fn check(request: &Request) -> Result<Followed, String> {
    Season::new(request)?;
    Bracket::new(request)?;
    Ok(Followed {})
}
