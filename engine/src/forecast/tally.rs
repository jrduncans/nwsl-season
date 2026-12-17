//! Adds up the runs.
#![allow(clippy::cast_precision_loss)] // Counts are far below 2^53.

use serde::{Deserialize, Serialize};

use crate::clinching::{MAX_TEAMS, Played};
use crate::hash::Map;

use super::bracket::Bracket;
use super::request::{Request, Season};
use super::scores::outcome;
use super::table::{Table, points};

/// Chances run from 0 to 1. Teams, rounds and slots are in the request's order.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Forecast {
    pub teams: Vec<TeamForecast>,
    /// Each team's chance to be on each side of each bracket slot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<[Vec<f64>; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seedings: Vec<Seeding>,
}

/// Teams level on everything known share the places between them equally.
#[derive(Serialize, Deserialize, Clone, Debug)]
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

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct PointsChance {
    pub points: usize,
    pub chance: f64,
}

/// A team's playoffs so far, with any assumed winners.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Run {
    pub champion: bool,
    pub contending: bool,
    pub reached: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lost: Option<usize>,
}

/// The chance of one seed, first opponent and set of own results for a team.
/// Runs where either team's place is left level aren't counted.
#[derive(Serialize, Deserialize, Clone, Debug)]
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

type PerTeam = [u32; MAX_TEAMS];

/// Counts of playoff runs, by team.
#[derive(Default)]
pub struct Playoffs {
    pub missed: PerTeam,
    pub champion: PerTeam,
    /// By round.
    pub reached: Vec<PerTeam>,
    pub lost: Vec<PerTeam>,
    /// By slot and side.
    pub sides: Vec<[PerTeam; 2]>,
}

pub struct Tally {
    teams: usize,
    places: usize,
    points: Vec<Vec<u32>>,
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
        let (rounds, slots) = bracket.map_or((0, 0), |b| (b.rounds(), b.slots()));
        let pairs = &request.seed_pairs;
        Ok(Self {
            teams: request.teams,
            places: request.playoff_places,
            points: vec![vec![]; request.teams],
            positions: [[0.0; MAX_TEAMS]; MAX_TEAMS],
            playoffs: Playoffs {
                reached: vec![[0; MAX_TEAMS]; rounds],
                lost: vec![[0; MAX_TEAMS]; rounds],
                sides: vec![[[0; MAX_TEAMS]; 2]; slots],
                ..Default::default()
            },
            seedings: if pairs.is_empty() {
                None
            } else {
                Some(Seedings::new(pairs, season)?)
            },
        })
    }

    pub fn add_table(&mut self, table: &Table, season: &Season) {
        for (team, counts) in self.points.iter_mut().enumerate() {
            let points = points(season.records[team]);
            if counts.len() <= points {
                counts.resize(points + 1, 0);
            }
            counts[points] += 1;
        }
        let mut level = 0u32;
        for group in &table.level {
            for place in group.clone() {
                level |= 1 << place;
                let team = table.places[place];
                for shared in group.clone() {
                    self.positions[team][shared] += 1.0 / group.len() as f64;
                }
            }
        }
        for (place, &team) in table.places.iter().enumerate() {
            if level >> place & 1 == 0 {
                self.positions[team][place] += 1.0;
            }
        }
        if let Some(seedings) = &mut self.seedings {
            seedings.add(table, level, season);
        }
    }

    pub fn finish(self, runs: usize, bracket: Option<&Bracket>) -> Forecast {
        let runs = runs as f64;
        let share = |count: u32| f64::from(count) / runs;
        let playoffs = &self.playoffs;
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
                let by_round =
                    |counts: &[PerTeam]| counts.iter().map(|round| share(round[team])).collect();
                TeamForecast {
                    expected_points: mean(by_points()),
                    points_range: range(&by_points()),
                    expected_position: mean(by_place()),
                    position_range: range(&by_place()),
                    shield: positions[0],
                    top_four: top(4),
                    playoffs: top(self.places),
                    reach: by_round(&playoffs.reached),
                    lose: by_round(&playoffs.lost),
                    miss: share(playoffs.missed[team]),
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
            seedings: self.seedings.map_or_else(Vec::new, |s| s.finish(runs)),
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

/// How a team's season ended: its seed, its opponent plus one, and its own
/// results, two bits each with the first match highest.
type Finish = (u8, u8, u8, u128);

struct Seedings {
    /// The place each place meets in the first round.
    partners: Vec<usize>,
    /// Each team's matches still to play.
    own: Vec<Vec<usize>>,
    counts: Map<Finish, u32>,
}

impl Seedings {
    fn new(pairs: &[[usize; 2]], season: &Season) -> Result<Self, String> {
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
        for pending in &season.pending {
            let game = season.games[pending.at];
            own[game.home].push(pending.at);
            own[game.away].push(pending.at);
        }
        Ok(Self {
            partners,
            own,
            counts: Map::default(),
        })
    }

    fn add(&mut self, table: &Table, level: u32, season: &Season) {
        let is_level = |place: usize| level >> place & 1 != 0;
        for (place, &team) in table.places.iter().enumerate() {
            let partner = self.partners.get(place);
            if is_level(place) || partner.is_some_and(|&p| is_level(p)) {
                continue;
            }
            let (seed, opponent) = partner.map_or((0, 0), |&p| (place + 1, table.places[p] + 1));
            let own = self.own[team].iter().fold(0, |own, &at| {
                own << 2 | outcome(season.games[at].goals) as u128
            });
            let finish = (team as u8, seed as u8, opponent as u8, own);
            *self.counts.entry(finish).or_default() += 1;
        }
    }

    fn finish(self, runs: f64) -> Vec<Seeding> {
        let mut counts: Vec<_> = self.counts.into_iter().collect();
        counts.sort_unstable();
        counts
            .into_iter()
            .map(|((team, seed, opponent, own), count)| {
                let team = usize::from(team);
                let matches = self.own[team].len();
                Seeding {
                    team,
                    seed: seed.into(),
                    opponent: usize::from(opponent).checked_sub(1),
                    own: (0..matches)
                        .rev()
                        .map(|at| match own >> (2 * at) & 3 {
                            0 => Played::HomeWin,
                            1 => Played::Draw,
                            _ => Played::AwayWin,
                        })
                        .collect(),
                    chance: f64::from(count) / runs,
                }
            })
            .collect()
    }
}
