//! Ranks a finished table by the rules the NWSL used through 2021, when teams
//! level on points were separated by the matches between them first.
//!
//! `forecast::table` has the rules since 2022, which put goal difference first.

use std::cmp::{Ordering, Reverse};

/// A finished match between two teams, named by their places in the list.
#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub home: usize,
    pub away: usize,
    pub goals: [i32; 2],
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Record {
    pub played: i32,
    pub wins: i32,
    pub draws: i32,
    pub losses: i32,
    pub goals_for: i32,
    pub goals_against: i32,
}

impl Record {
    pub fn points(&self) -> i32 {
        3 * self.wins + self.draws
    }

    pub fn goal_difference(&self) -> i32 {
        self.goals_for - self.goals_against
    }

    fn add(&mut self, scored: i32, allowed: i32) {
        self.played += 1;
        self.goals_for += scored;
        self.goals_against += allowed;
        match scored.cmp(&allowed) {
            Ordering::Greater => self.wins += 1,
            Ordering::Equal => self.draws += 1,
            Ordering::Less => self.losses += 1,
        }
    }
}

/// Whether to rank by totals, or by what each team averages a match.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    Total,
    PerMatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub team: usize,
    /// The rules ran out before separating this team from a neighbor. Only a
    /// coin toss or a drawing of lots was left.
    pub level: bool,
}

#[derive(Clone, Copy)]
enum Venue {
    Any,
    Away,
    Home,
}

/// The tiebreaks in order: each measure over every match, then over away
/// matches, then over home matches.
const VENUES: [Venue; 3] = [Venue::Any, Venue::Away, Venue::Home];
const TIEBREAKS: usize = VENUES.len() * 3;

/// Every team's record, in the order of the teams.
pub fn records(teams: usize, games: &[Game]) -> Vec<Record> {
    (0..teams)
        .map(|team| record(team, games, Venue::Any, |_| true))
        .collect()
}

/// The table through 2021, first to last. Teams the rules can't separate stay
/// in the order they were given.
pub fn rank_through_2021(teams: usize, games: &[Game], order: Order) -> Vec<Place> {
    let ranking = Ranking {
        games,
        records: records(teams, games),
        order,
    };
    let points = |team: usize| {
        let record = &ranking.records[team];
        ranking.value(record.points(), record.played)
    };
    let mut table = Vec::with_capacity(teams);
    for group in split((0..teams).collect(), points) {
        ranking.separate(group, 0, &mut table);
    }
    table
}

struct Ranking<'a> {
    games: &'a [Game],
    records: Vec<Record>,
    order: Order,
}

/// A fraction, compared exactly.
type Value = (i32, i32);

fn better_first(a: Value, b: Value) -> Ordering {
    (Reverse(a.0 * b.1)).cmp(&Reverse(b.0 * a.1))
}

impl Ranking<'_> {
    fn value(&self, total: i32, played: i32) -> Value {
        match self.order {
            Order::PerMatch => per_match(total, played),
            Order::Total => (total, 1),
        }
    }

    fn separate(&self, group: Vec<usize>, tiebreak: usize, table: &mut Vec<Place>) {
        if group.len() == 1 || tiebreak == TIEBREAKS {
            let level = group.len() > 1;
            let mut group = group;
            group.sort_unstable();
            table.extend(group.into_iter().map(|team| Place { team, level }));
            return;
        }
        let size = group.len();
        let values: Vec<_> = group
            .iter()
            .map(|&team| (team, self.tiebreak(team, &group, tiebreak)))
            .collect();
        let value = |team: usize| {
            let found = values.iter().find(|(at, _)| *at == team);
            found.expect("every team in the group has a value").1
        };
        for level in split(group, value) {
            // Once only two of several teams are still level, the two-team
            // rules start again from the first.
            let next = if size > 2 && level.len() == 2 {
                0
            } else {
                tiebreak + 1
            };
            self.separate(level, next, table);
        }
    }

    fn tiebreak(&self, team: usize, group: &[usize], tiebreak: usize) -> Value {
        let venue = VENUES[tiebreak / 3];
        let measure = tiebreak % 3;
        if measure == 0 {
            let between = record(team, self.games, venue, |other| group.contains(&other));
            return if group.len() > 2 || self.order == Order::PerMatch {
                per_match(between.points(), between.played)
            } else {
                // Two teams compare wins less losses, which differs from points
                // when one hosted more of their matches.
                (between.wins - between.losses, 1)
            };
        }
        let record = record(team, self.games, venue, |_| true);
        let total = if measure == 1 {
            record.goal_difference()
        } else {
            record.goals_for
        };
        self.value(total, record.played)
    }
}

fn per_match(total: i32, played: i32) -> Value {
    if played == 0 { (0, 1) } else { (total, played) }
}

/// Sorts teams by value, best first, into groups that share one.
fn split(mut teams: Vec<usize>, value: impl Fn(usize) -> Value) -> Vec<Vec<usize>> {
    teams.sort_by(|&a, &b| better_first(value(a), value(b)).then(a.cmp(&b)));
    teams
        .chunk_by(|&a, &b| better_first(value(a), value(b)).is_eq())
        .map(<[usize]>::to_vec)
        .collect()
}

fn record(team: usize, games: &[Game], venue: Venue, against: impl Fn(usize) -> bool) -> Record {
    let mut record = Record::default();
    for game in games {
        let [home, away] = game.goals;
        if game.home == team && !matches!(venue, Venue::Away) && against(game.away) {
            record.add(home, away);
        }
        if game.away == team && !matches!(venue, Venue::Home) && against(game.home) {
            record.add(away, home);
        }
    }
    record
}
