//! Ranks teams by the NWSL's regular-season rules: points, goal difference,
//! wins, goals scored, then points and goals in the matches between the teams
//! still level. After that the league counts disciplinary points, which
//! nothing here knows, so those teams stay level.

use std::cmp::Reverse;
use std::ops::Range;

use crate::clinching::MAX_TEAMS;

#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub home: usize,
    pub away: usize,
    pub goals: [i32; 2],
}

/// Points, goal difference, wins and goals, 16 bits each with points highest.
/// So adding two records adds each number, and the better record is larger.
pub type Record = i64;

/// Goal difference starts halfway, which keeps it above zero.
pub const NO_MATCHES: Record = 1 << 47;

/// What a match adds to a team's record.
pub fn record(scored: i32, allowed: i32) -> Record {
    let [points, difference, win, goals] = [
        match_points(scored, allowed),
        scored - allowed,
        i32::from(scored > allowed),
        scored,
    ]
    .map(i64::from);
    (points << 48) + (difference << 32) + (win << 16) + goals
}

fn match_points(scored: i32, allowed: i32) -> i32 {
    match scored.cmp(&allowed) {
        std::cmp::Ordering::Greater => 3,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Less => 0,
    }
}

/// The points in a whole season's record. What one match adds can have a
/// negative goal difference, which borrows from the points above it.
pub fn points(record: Record) -> usize {
    (record >> 48) as usize
}

/// Teams from first to last. Reused between runs.
#[derive(Default)]
pub struct Table {
    pub places: Vec<usize>,
    /// Places whose teams are level on everything known. They are listed in
    /// team order, which means nothing.
    pub level: Vec<Range<usize>>,
}

/// What each goes by, in turn, in the matches between teams still level.
const BETWEEN_THEM: [fn(i32, i32) -> i32; 2] = [match_points, |scored, _| scored];

impl Table {
    pub fn rank(&mut self, records: &[Record], games: &[Game]) {
        self.places.clear();
        self.places.extend(0..records.len());
        self.level.clear();
        self.places
            .sort_unstable_by_key(|&t| (Reverse(records[t]), t));
        self.each_tie(
            0..records.len(),
            |t| records[t],
            |table, tie| table.split(tie, games, &BETWEEN_THEM),
        );
    }

    /// Calls `next` for each run of places with the same value.
    fn each_tie<V: PartialEq>(
        &mut self,
        group: Range<usize>,
        value: impl Fn(usize) -> V,
        mut next: impl FnMut(&mut Self, Range<usize>),
    ) {
        let mut start = group.start;
        while start < group.end {
            let same = value(self.places[start]);
            let mut end = start + 1;
            while end < group.end && value(self.places[end]) == same {
                end += 1;
            }
            if end - start > 1 {
                next(self, start..end);
            }
            start = end;
        }
    }

    /// Orders a group by its total for the first rule, over the matches inside
    /// it. Teams still level go on to the next rule as a group of their own.
    fn split(&mut self, group: Range<usize>, games: &[Game], rules: &[fn(i32, i32) -> i32]) {
        let Some((worth, later)) = rules.split_first() else {
            self.level.push(group);
            return;
        };
        let places = &mut self.places[group.clone()];
        let inside = places.iter().fold(0u32, |set, t| set | 1 << t);
        let mut totals = [0; MAX_TEAMS];
        for game in games {
            if inside >> game.home & inside >> game.away & 1 != 0 {
                let [home, away] = game.goals;
                totals[game.home] += worth(home, away);
                totals[game.away] += worth(away, home);
            }
        }
        places.sort_unstable_by_key(|&t| (Reverse(totals[t]), t));
        self.each_tie(
            group,
            |t| totals[t],
            |table, tie| table.split(tie, games, later),
        );
    }
}
