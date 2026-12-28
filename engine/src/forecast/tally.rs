//! Adds up the runs.
#![allow(clippy::cast_precision_loss)] // Counts are far below 2^53.

use serde::Serialize;

use crate::hash::Map;
use crate::league::{MAX_MATCHES_PER_TEAM, MAX_TEAMS, Played, WIN};

const MAX_POINTS: usize = WIN as usize * MAX_MATCHES_PER_TEAM + 1;
const _: () = assert!(MAX_TEAMS <= 32 && 2 * MAX_MATCHES_PER_TEAM <= 104);

use super::bracket::{Bracket, ByRound};
use super::request::{Request, Season};
use super::scores::outcome;
use super::table::{Table, points};

/// Chances run from 0 to 1. Teams, rounds and slots are in the request's order.
#[derive(Serialize, Clone, Debug)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct Forecast {
    pub teams: Vec<TeamForecast>,
    /// Each team's chance to be on each side of each bracket slot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<[Vec<f64>; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seedings: Vec<Seeding>,
}

/// Teams level on everything known share the places between them equally.
#[derive(Serialize, Clone, Debug)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct TeamForecast {
    pub expected_points: f64,
    /// One run in ten is at or below the first, and one in ten at or above the
    /// second, near enough.
    pub points_range: [usize; 2],
    /// Every total that came up, fewest first.
    pub points: Vec<PointsChance>,
    pub expected_position: f64,
    pub position_range: [usize; 2],
    /// The chance of each place, from first.
    pub positions: Vec<f64>,
    pub shield: f64,
    pub top_four: f64,
    pub playoffs: f64,
    /// The rest are for a request with a bracket: the chance to play in each
    /// round, to go out in each, to miss the playoffs, and to win them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reach: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lose: Vec<f64>,
    pub miss: f64,
    pub champion: f64,
    /// What is already settled, once the playoff field is final.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled: Option<Run>,
}

#[derive(Serialize, Clone, Copy, Debug)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct PointsChance {
    pub points: usize,
    pub chance: f64,
}

/// A team's playoffs so far, with any assumed winners.
#[derive(Serialize, Clone, Default, Debug)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct Run {
    pub champion: bool,
    pub contending: bool,
    pub reached: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lost: Option<usize>,
}

/// The chance of one seed, first opponent and set of own results for a team.
/// Runs where either team's place is left level aren't counted.
#[derive(Serialize, Clone, Debug)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct Seeding {
    pub team: usize,
    /// 0 for a team that misses the first round, which then has no opponent.
    pub seed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opponent: Option<usize>,
    /// The results of the team's matches still to play, in the request's order.
    pub own: Vec<Played>,
    pub chance: f64,
}

pub type PerTeam = [u32; MAX_TEAMS];

/// Counts of playoff runs, by team. [`Bracket::by_round`] works out the rest from them.
pub struct Playoffs {
    pub champion: PerTeam,
    /// By slot and side.
    pub sides: Vec<[PerTeam; 2]>,
}

pub struct Tally {
    teams: usize,
    places: usize,
    points: Vec<[u32; MAX_POINTS]>,
    positions: [[f64; MAX_TEAMS]; MAX_TEAMS],
    pub playoffs: Playoffs,
    seedings: Option<Seedings>,
}

impl Tally {
    pub fn new(
        request: &Request,
        season: &Season,
        bracket: Option<&Bracket>,
    ) -> Result<Self, String> {
        let slots = bracket.map_or(0, Bracket::slots);
        let pairs = &request.seed_pairs;
        Ok(Self {
            teams: request.teams,
            places: request.playoff_places,
            points: vec![[0; MAX_POINTS]; request.teams],
            positions: [[0.0; MAX_TEAMS]; MAX_TEAMS],
            playoffs: Playoffs {
                champion: [0; MAX_TEAMS],
                sides: vec![[[0; MAX_TEAMS]; 2]; slots],
            },
            seedings: if pairs.is_empty() {
                None
            } else {
                Some(Seedings::new(pairs, season, None)?)
            },
        })
    }

    pub fn add_table(&mut self, table: &Table, season: &Season, weight: u32) {
        for (team, counts) in self.points.iter_mut().enumerate() {
            counts[points(season.records[team])] += weight;
        }
        let weight_f64 = f64::from(weight);
        let level = table.level_places();
        for group in &table.level {
            let share = weight_f64 / group.len() as f64;
            for place in group.clone() {
                let team = table.places[place];
                for shared in group.clone() {
                    self.positions[team][shared] += share;
                }
            }
        }
        for (place, &team) in table.places.iter().enumerate() {
            if level >> place & 1 == 0 {
                self.positions[team][place] += weight_f64;
            }
        }
        if let Some(seedings) = &mut self.seedings {
            seedings.add(table, level, season, weight);
        }
    }

    pub fn finish(self, runs: usize, bracket: Option<&Bracket>) -> Forecast {
        let playoffs = &self.playoffs;
        let by_round = bracket.map(|b| b.by_round(playoffs, runs as u32));
        let seedings = self.seedings.map_or_else(Vec::new, |s| s.finish(runs));
        let runs = runs as f64;
        let share = |count: u32| f64::from(count) / runs;
        let teams = (0..self.teams)
            .map(|team| {
                let positions: Vec<f64> = self.positions[team][..self.teams]
                    .iter()
                    .map(|count| count / runs)
                    .collect();
                let points: Vec<PointsChance> = (0..)
                    .zip(&self.points[team])
                    .filter(|&(_, &count)| count > 0)
                    .map(|(points, &count)| PointsChance {
                        points,
                        chance: share(count),
                    })
                    .collect();
                let by_points = || points.iter().map(|p| (p.points, p.chance));
                let by_place = || (1..).zip(positions.iter().copied());
                let top = |places: usize| positions.iter().take(places).sum();
                let rounds = |of: fn(&ByRound) -> &Vec<PerTeam>| {
                    let counts = by_round.iter().flat_map(of);
                    counts.map(|round| share(round[team])).collect()
                };
                TeamForecast {
                    expected_points: mean(by_points()),
                    points_range: range(&by_points()),
                    expected_position: mean(by_place()),
                    position_range: range(&by_place()),
                    shield: positions[0],
                    top_four: top(4),
                    playoffs: top(self.places),
                    reach: rounds(|all| &all.reached),
                    lose: rounds(|all| &all.lost),
                    miss: by_round.as_ref().map_or(0.0, |all| share(all.missed[team])),
                    champion: share(playoffs.champion[team]),
                    settled: bracket.and_then(|b| b.settled(team)),
                    points,
                    positions,
                }
            })
            .collect();
        let side = |counts: &PerTeam| counts[..self.teams].iter().map(|&c| share(c)).collect();
        Forecast {
            teams,
            slots: playoffs
                .sides
                .iter()
                .map(|s| [side(&s[0]), side(&s[1])])
                .collect(),
            seedings,
        }
    }
}

fn mean(chances: impl Iterator<Item = (usize, f64)>) -> f64 {
    chances.map(|(value, chance)| value as f64 * chance).sum()
}

/// The first values by which a tenth and nine tenths of the runs are covered.
fn range(chances: &(impl Iterator<Item = (usize, f64)> + Clone)) -> [usize; 2] {
    [0.1, 0.9].map(|target| {
        let mut covered = 0.0;
        let mut last = 0;
        for (value, chance) in chances.clone().filter(|c| c.1 > 0.0) {
            covered += chance;
            last = value;
            if covered + 1e-9 >= target {
                break;
            }
        }
        last
    })
}

/// How a team's season ended, packed into one `u128` (preserving lexicographic
/// sort order `(team, seed, opponent, own)`):
/// bits 120..128 team, 112..120 seed, 104..112 opponent+1, 0..104 own results
/// (two bits per match, first match highest).
type Finish = u128;

fn pack_finish(team: usize, seed: usize, opponent: usize, own: u128) -> Finish {
    (u128::from(team as u8) << 120)
        | (u128::from(seed as u8) << 112)
        | (u128::from(opponent as u8) << 104)
        | own
}

fn unpack_finish(finish: Finish) -> (usize, usize, usize, u128) {
    let team = ((finish >> 120) & 0xff) as usize;
    let seed = ((finish >> 112) & 0xff) as usize;
    let opponent = ((finish >> 104) & 0xff) as usize;
    let own = finish & ((1u128 << 104) - 1);
    (team, seed, opponent, own)
}

pub struct Seedings {
    /// The only team to count, or all of them.
    only: Option<usize>,
    /// The place each place meets in the first round.
    partners: Vec<usize>,
    /// Each team's matches still to play.
    own: Vec<Vec<usize>>,
    counts: Map<Finish, u32>,
}

impl Seedings {
    pub fn new(pairs: &[[usize; 2]], season: &Season, only: Option<usize>) -> Result<Self, String> {
        let mut partners = vec![usize::MAX; 2 * pairs.len()];
        for &[a, b] in pairs {
            let free = |seed: usize| {
                (1..=season.teams).contains(&seed) && partners.get(seed - 1) == Some(&usize::MAX)
            };
            if a == b || !free(a) || !free(b) {
                return Err(format!("seed pair {a} and {b}"));
            }
            partners[a - 1] = b - 1;
            partners[b - 1] = a - 1;
        }
        let mut own = vec![vec![]; season.teams];
        for at in season.pending_games() {
            let game = season.games[at];
            own[game.home].push(at);
            own[game.away].push(at);
        }
        Ok(Self {
            only,
            partners,
            own,
            counts: Map::default(),
        })
    }

    pub fn add(&mut self, table: &Table, level: u32, season: &Season, weight: u32) {
        let is_level = |place: usize| level >> place & 1 != 0;
        for (place, &team) in table.places.iter().enumerate() {
            if self.only.is_some_and(|only| only != team) {
                continue;
            }
            let partner = self.partners.get(place);
            if is_level(place) || partner.is_some_and(|&p| is_level(p)) {
                continue;
            }
            let (seed, opponent) = partner.map_or((0, 0), |&p| (place + 1, table.places[p] + 1));
            let own = self.own[team].iter().fold(0u128, |own, &at| {
                own << 2 | u128::from(outcome(season.games[at].goals).code())
            });
            let finish = pack_finish(team, seed, opponent, own);
            *self.counts.entry(finish).or_default() += weight;
        }
    }

    pub fn finish(self, runs: usize) -> Vec<Seeding> {
        let runs = runs as f64;
        let mut counts: Vec<_> = self.counts.into_iter().collect();
        counts.sort_unstable();
        counts
            .into_iter()
            .map(|(finish, count)| {
                let (team, seed, opponent, own) = unpack_finish(finish);
                let matches = self.own[team].len();
                Seeding {
                    team,
                    seed,
                    opponent: opponent.checked_sub(1),
                    own: (0..matches)
                        .rev()
                        .map(|at| Played::from_code(((own >> (2 * at)) & 3) as u8))
                        .collect(),
                    chance: f64::from(count) / runs,
                }
            })
            .collect()
    }
}
