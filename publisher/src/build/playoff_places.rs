//! The places a regular season has in its Playoffs: which each team is certain of, and
//! how they fill the bracket.

use std::collections::BTreeMap;

use nwsl_engine::forecast::{BracketRequest, Sides, SlotRequest};

use super::clinching::Clinching;
use crate::catalog::{self, Catalog, Entrant, Kind, League, Round};
use crate::records::{self, Status, Team};

/// For each team, in order of ID, the numbers of places: 1 for first, and so on.
pub type Places = Vec<Vec<usize>>;

/// The places each team is certain to reach, and certain to miss, in order of ID: what
/// the standings mark, and the places a team can't reach even by winning every match
/// left.
pub fn certain(
    clinching: &Clinching,
    league: &League,
    record: &records::Stage,
    teams: &BTreeMap<&String, &Team>,
) -> (Places, Places) {
    let opportunities = clinching.matchday.iter().flat_map(|m| &m.opportunities);
    let out: Vec<&String> = opportunities
        .filter(|o| o.places == league.playoff_places() && o.already_eliminated)
        .map(|o| o.team)
        .collect();
    let taken = league.deducted(teams.keys().copied());
    let taken = teams.keys().zip(taken);
    let mut points: BTreeMap<&String, i32> = taken
        .map(|(id, taken)| (*id, -taken.cast_signed()))
        .collect();
    let mut most = BTreeMap::new();
    for m in &record.matches {
        let score = m.score.filter(|_| m.status == Status::FullTime);
        let Some([home, away]) = score else {
            *most.entry(&m.home).or_default() += 3;
            *most.entry(&m.away).or_default() += 3;
            continue;
        };
        let [home_points, away_points] = match home.cmp(&away) {
            std::cmp::Ordering::Greater => [3, 0],
            std::cmp::Ordering::Equal => [1, 1],
            std::cmp::Ordering::Less => [0, 3],
        };
        *points.entry(&m.home).or_default() += home_points;
        *points.entry(&m.away).or_default() += away_points;
    }
    let mut clinched = vec![];
    let mut eliminated = vec![];
    for id in teams.keys() {
        let reach = points.get(id).copied().unwrap_or(0) + most.get(id).copied().unwrap_or(0);
        let ahead = teams.keys().filter(|other| other != &id);
        let ahead = ahead
            .filter(|other| points.get(*other).copied().unwrap_or(0) > reach)
            .count();
        let mut places: Vec<usize> = league.outcomes.iter().map(|o| o.places).collect();
        places.sort_unstable();
        places.dedup();
        let has = |places: &usize| clinching.has_clinched(id, *places);
        clinched.push(places.iter().copied().filter(has).collect());
        let mut out_of: Vec<usize> = places.iter().copied().filter(|&p| ahead >= p).collect();
        if out.contains(id) && !out_of.contains(&league.playoff_places()) {
            out_of.push(league.playoff_places());
            out_of.sort_unstable();
        }
        eliminated.push(out_of);
    }
    (clinched, eliminated)
}

/// The season's Playoffs, if every first-round match pairs two seeds and every
/// later one two winners, for all the places.
pub fn bracket(catalog: Catalog, season: &str, places: usize) -> Option<(usize, Vec<SlotRequest>)> {
    let mut stages = catalog.season(season);
    let playoffs = stages.find(|stage| stage.kind == Kind::Playoffs)?;
    sides(playoffs.bracket()?, places)
}

/// The same, for a forecast to fill in with the chances to advance.
pub fn bracket_request(catalog: Catalog, season: &str, places: usize) -> Option<BracketRequest> {
    let (rounds, slots) = bracket(catalog, season, places)?;
    Some(BracketRequest {
        strengths: None,
        rounds,
        slots,
        advance: vec![],
        progress: None,
    })
}

/// A bracket's slots, as [`bracket`] has them, if they fit.
pub fn sides(bracket: &[catalog::Slot], places: usize) -> Option<(usize, Vec<SlotRequest>)> {
    let mut rounds: Vec<Round> = vec![];
    let mut slots = vec![];
    let mut seeds = 0;
    for slot in bracket {
        if rounds.last() != Some(&slot.round) {
            rounds.push(slot.round);
        }
        let sides = match slot.from {
            [Entrant::Seed(a), Entrant::Seed(b)] => {
                seeds += 2;
                Sides::Seeds([a, b])
            }
            [Entrant::Winner(a), Entrant::Winner(b)] => Sides::Winners([a, b]),
            _ => return None,
        };
        slots.push(SlotRequest {
            round: rounds.len() - 1,
            sides,
        });
    }
    (seeds == places).then_some((rounds.len(), slots))
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use jiff::civil::date;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_rival_that_lost_points_may_not_be_ahead() {
        static DOCKED: [catalog::Deduction; 1] = [catalog::Deduction {
            team: "ash",
            from: date(1970, 1, 1),
            points: 3,
        }];
        let teams = ["ash", "birch"].map(|id| {
            let name = id.to_owned();
            let team = Team {
                name: name.clone(),
                short_name: name.clone(),
                code: name.clone(),
            };
            (name, team)
        });
        let teams: BTreeMap<_, _> = teams.iter().map(|(id, team)| (id, team)).collect();
        let result = records::Match {
            status: Status::FullTime,
            score: Some([1, 0]),
            ..records::Match::scheduled("match", Timestamp::UNIX_EPOCH, ["ash", "birch"])
        };
        let record = records::Stage {
            changed: Timestamp::UNIX_EPOCH,
            matches: vec![result],
        };
        let mut stages = Catalog::new(catalog::STAGES).season("2026");
        let stage = stages.find(|stage| stage.league.is_some()).unwrap();
        // Birch can't come first unless the league takes ash's points.
        let out_of_first = |deductions| {
            let league = League {
                deductions,
                ..stage.league.unwrap()
            };
            let clinching = Clinching::new(stage, &record).unwrap();
            let (_, eliminated) = certain(&clinching, &league, &record, &teams);
            eliminated[1].contains(&1)
        };
        assert!(out_of_first(&[]));
        assert!(!out_of_first(&DOCKED));
    }

    #[test]
    fn only_a_bracket_that_starts_with_every_seed_is_used() {
        let catalog = Catalog::new(catalog::STAGES);
        let (rounds, slots) = bracket(catalog, "2026", 8).unwrap();
        assert_eq!(rounds, 3);
        let json = serde_json::to_value(&slots).unwrap();
        assert_eq!(json[0], json!({"round": 0, "sides": {"seeds": [1, 8]}}));
        assert_eq!(json[4], json!({"round": 1, "sides": {"winners": [0, 1]}}));
        assert_eq!(json[6], json!({"round": 2, "sides": {"winners": [4, 5]}}));
        // Not every place has a seed in it.
        assert!(bracket(catalog, "2026", 10).is_none());
        // Seeds 1 and 2 skip the quarterfinals.
        assert!(bracket(catalog, "2022", 6).is_none());
    }
}
