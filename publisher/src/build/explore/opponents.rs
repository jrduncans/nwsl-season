//! How each team's opponents rate, for adjusting its matches to an average one.

use std::collections::BTreeMap;

use nwsl_engine::forecast_models::{self, Scored, opponents};
use serde::Serialize;

use super::archive::Season;
use crate::build::match_list;
use crate::records::Status;

/// A season's adjustment.
pub struct Adjustment<'a> {
    pub coverage: Coverage,
    /// Each finished match's factors, by ID, home side first: scored, allowed, and
    /// expected points.
    pub factors: BTreeMap<&'a str, [[f64; 3]; 2]>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    /// The finished matches with xG, which alone rate the opponents.
    pub xg_matches: usize,
    pub completed: usize,
    /// An average team's expected points in the season's average match.
    pub average_points: f64,
}

/// None if no match has xG, so that there's nothing to rate opponents by.
pub fn adjustment<'a>(season: &Season<'a>) -> Option<Adjustment<'a>> {
    let ids: Vec<&str> = season.names.keys().copied().collect();
    let number = |id: &str| ids.iter().position(|other| *other == id);
    let mut matches: Vec<_> = season
        .matches
        .iter()
        .filter(|m| m.status != Status::Abandoned)
        .collect();
    matches.sort_by_key(|m| m.kickoff);
    let latest = matches
        .iter()
        .filter(|m| m.status == Status::FullTime)
        .map(|m| m.kickoff)
        .max();
    let mut fitted = Vec::new();
    for m in &matches {
        let finished = m.status == Status::FullTime;
        let postponed = m.status == Status::PreMatch && match_list::is_postponed(m.kickoff, latest);
        fitted.push(forecast_models::Match {
            teams: [number(m.home)?, number(m.away)?],
            kickoff: (!postponed).then_some(m.kickoff.as_second()),
            goals: m
                .score
                .filter(|_| finished)
                .map(|score| score.map(u32::cast_signed)),
            xg: m.xg.filter(|_| finished).map(|xg| xg.all),
        });
    }
    let before = Scored {
        matches: season.before.0,
        total: season.before.1,
    };
    let rated = opponents(ids.len(), &fitted, &before)?;
    let sides = matches.iter().zip(rated.factors);
    let factors = sides.filter_map(|(m, pair)| {
        let pair = pair?.map(|side| [side.scored, side.allowed, side.expected_points]);
        Some((m.id, pair))
    });
    Some(Adjustment {
        coverage: Coverage {
            xg_matches: rated.xg_matches,
            completed: rated.finished,
            average_points: rated.average_points,
        },
        factors: factors.collect(),
    })
}
