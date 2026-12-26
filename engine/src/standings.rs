//! Ranks a table by the NWSL's rules, for totals or for what each team averages a
//! match.
//!
//! `forecast::table` ranks only totals by only the rules since 2022, but fast
//! enough for simulations.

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
    /// Points the league took away.
    pub deducted: i32,
}

impl Record {
    pub fn points(&self) -> i32 {
        3 * self.wins + self.draws - self.deducted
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

/// How teams that are level on points are separated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rules {
    /// The matches between them come first.
    Through2021,
    /// Goal difference comes first.
    Since2022,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub team: usize,
    /// The rules ran out before separating this team from a neighbor. What was
    /// left needs more than results: a coin toss through 2021, and disciplinary
    /// points since.
    pub level: bool,
    /// The first place, from 0, of the teams it is level with. Two ties can be next to
    /// each other, and this tells them apart.
    pub first: usize,
}

#[derive(Clone, Copy)]
enum Venue {
    Any,
    Away,
    Home,
}

/// The tiebreaks through 2021 in order: each measure over every match, then over
/// away matches, then over home matches.
const VENUES: [Venue; 3] = [Venue::Any, Venue::Away, Venue::Home];

/// Every team's record, in the order of the teams.
pub fn records(teams: usize, games: &[Game]) -> Vec<Record> {
    let mut records = vec![Record::default(); teams];
    for game in games {
        let [home, away] = game.goals;
        // Teams that aren't listed have no record to add to.
        if let Some(record) = records.get_mut(game.home) {
            record.add(home, away);
        }
        if let Some(record) = records.get_mut(game.away) {
            record.add(away, home);
        }
    }
    records
}

/// The table, first to last, from [`records`] with any deductions added. Teams
/// the rules can't separate stay in the order they were given.
pub fn rank(rules: Rules, order: Order, records: &[Record], games: &[Game]) -> Vec<Place> {
    let ranking = Ranking {
        games,
        records,
        rules,
        order,
    };
    let teams = records.len();
    let points = |team: usize| {
        let record = &ranking.records[team];
        ranking.value(record.points(), record.played)
    };
    let mut table = Vec::with_capacity(teams);
    let mut values: Vec<_> = (0..teams).map(|team| (team, points(team))).collect();
    for group in split(&mut values) {
        ranking.separate(group, 0, &mut table);
    }
    table
}

struct Ranking<'a> {
    games: &'a [Game],
    records: &'a [Record],
    rules: Rules,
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

    /// Adds a group to the table. It comes in the order of its teams, each with its value
    /// for the last measure, which this replaces.
    fn separate(&self, group: &mut [(usize, Value)], tiebreak: usize, table: &mut Vec<Place>) {
        let tiebreaks = match self.rules {
            Rules::Through2021 => VENUES.len() * 3,
            Rules::Since2022 => 5,
        };
        if group.len() == 1 || tiebreak == tiebreaks {
            let level = group.len() > 1;
            let first = table.len();
            table.extend(group.iter().map(|&(team, _)| Place { team, level, first }));
            return;
        }
        let size = group.len();
        for at in 0..size {
            let team = group[at].0;
            group[at].1 = match self.rules {
                Rules::Through2021 => self.through_2021(team, group, tiebreak),
                Rules::Since2022 => self.since_2022(team, group, tiebreak),
            };
        }
        for level in split(group) {
            // Through 2021, once only two of several teams were still level, the
            // two-team rules started again from the first.
            let again = self.rules == Rules::Through2021 && size > 2 && level.len() == 2;
            let next = if again { 0 } else { tiebreak + 1 };
            self.separate(level, next, table);
        }
    }

    fn since_2022(&self, team: usize, group: &[(usize, Value)], tiebreak: usize) -> Value {
        let overall = &self.records[team];
        let (total, played) = match tiebreak {
            0 => (overall.goal_difference(), overall.played),
            1 => (overall.wins, overall.played),
            2 => (overall.goals_for, overall.played),
            _ => {
                let between = record(team, self.games, Venue::Any, |other| is_in(group, other));
                let points = tiebreak == 3;
                let total = if points {
                    between.points()
                } else {
                    between.goals_for
                };
                (total, between.played)
            }
        };
        self.value(total, played)
    }

    fn through_2021(&self, team: usize, group: &[(usize, Value)], tiebreak: usize) -> Value {
        let venue = VENUES[tiebreak / 3];
        let measure = tiebreak % 3;
        if measure == 0 {
            let between = record(team, self.games, venue, |other| is_in(group, other));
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
    if played == 0 {
        (total, 1)
    } else {
        (total, played)
    }
}

fn is_in(group: &[(usize, Value)], team: usize) -> bool {
    group.iter().any(|&(other, _)| other == team)
}

/// Sorts teams by value, best first, into groups that share one, each in the order of its
/// teams.
fn split(teams: &mut [(usize, Value)]) -> impl Iterator<Item = &mut [(usize, Value)]> {
    teams.sort_unstable_by(|a, b| better_first(a.1, b.1).then(a.0.cmp(&b.0)));
    teams.chunk_by_mut(|a, b| better_first(a.1, b.1).is_eq())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_match_order_counts_deductions_before_first_match() {
        let records = [
            Record {
                deducted: 3,
                ..Record::default()
            },
            Record::default(),
        ];
        let table = rank(Rules::Since2022, Order::PerMatch, &records, &[]);
        assert_eq!(table.len(), 2);
        assert_eq!((table[0].team, table[0].first), (1, 0));
        assert_eq!((table[1].team, table[1].first), (0, 1));
    }
}
