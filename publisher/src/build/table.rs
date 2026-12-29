//! A regular season's table: how its teams are ordered, before anything is drawn.

use std::collections::{BTreeMap, BTreeSet};

use nwsl_engine::standings::{Game, Order, Place, Record, Rules, rank, records};

use crate::catalog::{League, Stage};
use crate::records::{self, Status, Team};

/// How a season separates teams that are level on points.
pub fn rules(season: &str) -> Rules {
    if season < "2022" {
        Rules::Through2021
    } else {
        Rules::Since2022
    }
}

/// Each team's record, and the matches behind them, with the teams numbered as in
/// `ids`. They include the league's own decisions.
pub fn results<'a>(
    stage: &Stage,
    league: &League,
    ids: &[&String],
    played: impl Iterator<Item = (&'a String, &'a String, [u32; 2])>,
) -> (Vec<Record>, Vec<Game>) {
    let number = |team: &str| ids.iter().position(|id| *id == team);
    let awarded = stage.awarded().iter().map(|m| (m.home, m.away, m.score));
    let games: Vec<_> = played
        .map(|(home, away, score)| (home.as_str(), away.as_str(), score))
        .chain(awarded)
        .filter_map(|(home, away, score)| {
            Some(Game {
                home: number(home)?,
                away: number(away)?,
                goals: score.map(u32::cast_signed),
            })
        })
        .collect();
    let mut records = records(ids.len(), &games);
    for deduction in league.deductions {
        if let Some(team) = number(deduction.team) {
            records[team].deducted += deduction.points.cast_signed();
        }
    }
    (records, games)
}

/// The teams in the order of the table per match, from the results so far.
pub fn per_match_order<'a>(
    stage: &Stage,
    league: &League,
    record: &records::Stage,
    teams: &BTreeMap<&'a String, &Team>,
) -> Vec<&'a String> {
    let mut ids: Vec<&String> = teams.keys().copied().collect();
    // Teams that are level are listed by name.
    ids.sort_by_key(|id| (&teams[*id].name, *id));
    let played = record
        .matches
        .iter()
        .filter(|m| m.status == Status::FullTime);
    let played = played.filter_map(|m| Some((&m.home, &m.away, m.score?)));
    let (records, games) = results(stage, league, &ids, played);
    let table = rank(rules(stage.season), Order::PerMatch, &records, &games);
    table.iter().map(|place| ids[place.team]).collect()
}

/// Each team's place in a final table. One that the rules couldn't separate from
/// another has none, and nor does any team until the table is final.
pub fn places<'a>(
    stage: &Stage,
    league: &League,
    record: &'a records::Stage,
) -> BTreeMap<&'a String, usize> {
    if !record.has_final_table() {
        return BTreeMap::new();
    }
    let (ids, table) = table(stage, league, record);
    table
        .iter()
        .enumerate()
        .filter(|(_, place)| !place.level)
        .map(|(at, place)| (ids[place.team], at + 1))
        .collect()
}

/// The table by totals, from the results so far, with the teams numbered in order
/// of ID.
pub fn table<'a>(
    stage: &Stage,
    league: &League,
    record: &'a records::Stage,
) -> (Vec<&'a String>, Vec<Place>) {
    let ids: BTreeSet<_> = record
        .matches
        .iter()
        .flat_map(|m| [&m.home, &m.away])
        .collect();
    let ids: Vec<_> = ids.into_iter().collect();
    let played = record.matches.iter();
    let played = played.filter_map(|m| Some((&m.home, &m.away, m.score?)));
    let (records, games) = results(stage, league, &ids, played);
    let table = rank(rules(stage.season), Order::Total, &records, &games);
    (ids, table)
}
