//! Ranks teams by the NWSL's regular-season rules: points, goal difference,
//! wins, goals scored, then points and goals in the matches between the teams
//! still level. After that the league counts disciplinary points, which
//! nothing here knows, so those teams stay level.

use std::cmp::Reverse;
use std::ops::Range;

use crate::league::{MAX_MATCHES_PER_TEAM, MAX_TEAMS};

const _: () = assert!(MAX_TEAMS <= 32);
// Goal difference stays within 16 signed bits (`±32768`) for up to 99 goals/match.
const _: () = assert!(MAX_MATCHES_PER_TEAM * 99 < 32_768);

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

/// More than any record: the points of a whole season take 8 bits.
const RECORD_END: Record = 1 << 56;
const _: () = assert!(3 * MAX_MATCHES_PER_TEAM < 256);
const TEAM_BITS: u32 = 5;
const _: () = assert!(MAX_TEAMS <= 1 << TEAM_BITS);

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

/// What taking points from a team takes from its record.
pub fn deduction(points: i32) -> Record {
    i64::from(points) << 48
}

fn match_points(scored: i32, allowed: i32) -> i32 {
    match scored.cmp(&allowed) {
        std::cmp::Ordering::Greater => 3,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Less => 0,
    }
}

/// The points in a whole season's record. What one match adds can have a
/// negative goal difference, which borrows from the points above it. A team that a
/// deduction leaves below zero counts as having none, though it ranks by what it has.
pub fn points(record: Record) -> usize {
    (record >> 48).max(0) as usize
}

/// Teams from first to last. Reused between runs.
#[derive(Default)]
pub struct Table {
    pub places: Vec<usize>,
    /// Places whose teams are level on everything known. They are listed in
    /// team order, which means nothing.
    pub level: Vec<Range<usize>>,
}

#[derive(Clone, Copy)]
enum H2hRule {
    Points,
    Goals,
}

/// Match indices grouped by unordered team pair `(min(a, b), max(a, b))`, built once
/// per season so head-to-head tiebreaks only visit the meetings between tied teams.
pub struct PairGames {
    /// Start and end offset in `indices` for pair `(lo, hi)` at `lo * MAX_TEAMS + hi`.
    ranges: [(u16, u16); MAX_TEAMS * MAX_TEAMS],
    indices: Vec<u16>,
}

impl PairGames {
    pub fn new(games: &[Game]) -> Self {
        let mut counts = [0u16; MAX_TEAMS * MAX_TEAMS];
        for game in games {
            let (lo, hi) = (game.home.min(game.away), game.home.max(game.away));
            counts[lo * MAX_TEAMS + hi] += 1;
        }
        let mut ranges = [(0u16, 0u16); MAX_TEAMS * MAX_TEAMS];
        let mut offset = 0u16;
        for (slot, &count) in counts.iter().enumerate() {
            ranges[slot] = (offset, offset + count);
            offset += count;
        }
        let mut indices = vec![0u16; games.len()];
        let mut next = [0u16; MAX_TEAMS * MAX_TEAMS];
        for (slot, &(start, _)) in ranges.iter().enumerate() {
            next[slot] = start;
        }
        for (at, game) in games.iter().enumerate() {
            let (lo, hi) = (game.home.min(game.away), game.home.max(game.away));
            let slot = lo * MAX_TEAMS + hi;
            indices[usize::from(next[slot])] = at as u16;
            next[slot] += 1;
        }
        Self { ranges, indices }
    }

    fn between(&self, a: usize, b: usize) -> &[u16] {
        let (lo, hi) = (a.min(b), a.max(b));
        let (start, end) = self.ranges[lo * MAX_TEAMS + hi];
        &self.indices[usize::from(start)..usize::from(end)]
    }
}

impl Table {
    pub fn rank(&mut self, records: &[Record], games: &[Game], pairs: &PairGames) {
        // The best record first, with its team in the low bits, which also puts level
        // teams in team order.
        let mut order = [0; MAX_TEAMS];
        let order = &mut order[..records.len()];
        for (team, (key, &record)) in order.iter_mut().zip(records).enumerate() {
            *key = (RECORD_END - record) << TEAM_BITS | team as i64;
        }
        order.sort_unstable();
        self.places.clear();
        self.places.extend(
            order
                .iter()
                .map(|key| (key & ((1 << TEAM_BITS) - 1)) as usize),
        );
        self.level.clear();
        self.each_tie(
            0..records.len(),
            |t| records[t],
            |table, tie| table.split(tie, games, pairs, Some(H2hRule::Points)),
        );
    }

    /// The places in `level`, as bits.
    pub fn level_places(&self) -> u32 {
        let places = self.level.iter().cloned().flatten();
        places.fold(0, |set, place| set | 1 << place)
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

    /// Orders a group by its total for `rule`, over the matches inside it.
    /// Teams still level go on to the next rule as a group of their own.
    fn split(
        &mut self,
        group: Range<usize>,
        games: &[Game],
        pairs: &PairGames,
        rule: Option<H2hRule>,
    ) {
        let Some(rule) = rule else {
            self.level.push(group);
            return;
        };
        // A 2-team tie cannot shrink to a smaller subgroup, so compute both
        // head-to-head points and goals in a single pass over their meetings.
        if group.len() == 2 && matches!(rule, H2hRule::Points) {
            let a = self.places[group.start];
            let b = self.places[group.start + 1];
            let (mut pa, mut pb, mut ga, mut gb) = (0, 0, 0, 0);
            for &at in pairs.between(a, b) {
                let game = &games[usize::from(at)];
                let [h, aw] = game.goals;
                if game.home == a {
                    pa += match_points(h, aw);
                    pb += match_points(aw, h);
                    ga += h;
                    gb += aw;
                } else {
                    pb += match_points(h, aw);
                    pa += match_points(aw, h);
                    gb += h;
                    ga += aw;
                }
            }
            match (pa, ga).cmp(&(pb, gb)) {
                std::cmp::Ordering::Greater => {}
                std::cmp::Ordering::Less => self.places.swap(group.start, group.start + 1),
                std::cmp::Ordering::Equal => self.level.push(group),
            }
            return;
        }
        let places = &mut self.places[group.clone()];
        let mut totals = [0; MAX_TEAMS];
        for i in 0..places.len() {
            let a = places[i];
            for &b in &places[i + 1..] {
                for &at in pairs.between(a, b) {
                    let game = &games[usize::from(at)];
                    let [home, away] = game.goals;
                    match rule {
                        H2hRule::Points => {
                            totals[game.home] += match_points(home, away);
                            totals[game.away] += match_points(away, home);
                        }
                        H2hRule::Goals => {
                            totals[game.home] += home;
                            totals[game.away] += away;
                        }
                    }
                }
            }
        }
        places.sort_unstable_by_key(|&t| (Reverse(totals[t]), t));
        let next_rule = match rule {
            H2hRule::Points => Some(H2hRule::Goals),
            H2hRule::Goals => None,
        };
        self.each_tie(
            group,
            |t| totals[t],
            |table, tie| table.split(tie, games, pairs, next_rule),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank_games(teams: usize, games: &[Game]) -> Table {
        let mut records = vec![NO_MATCHES; teams];
        for g in games {
            records[g.home] += record(g.goals[0], g.goals[1]);
            records[g.away] += record(g.goals[1], g.goals[0]);
        }
        let mut table = Table::default();
        let pairs = PairGames::new(games);
        table.rank(&records, games, &pairs);
        table
    }

    #[test]
    fn two_team_head_to_head_breaks_on_points_then_goals_then_stays_level() {
        // Points decide: teams 0 and 1 tie on 3 pts, 0 GD, 1 W, 1 GF; team 1 won H2H.
        let h2h_points = [
            Game {
                home: 0,
                away: 1,
                goals: [0, 1],
            },
            Game {
                home: 0,
                away: 2,
                goals: [1, 0],
            },
            Game {
                home: 1,
                away: 3,
                goals: [0, 1],
            },
        ];
        let t = rank_games(4, &h2h_points);
        assert_eq!(t.places, [3, 1, 0, 2]);
        assert_eq!(t.level, []);

        // Goals decide: teams 0 and 1 tie on 6 pts, 0 GD, 2 W, 4 GF and split H2H 3-3 pts,
        // with team 1 ahead 3-2 on H2H goals.
        let h2h_goals = [
            Game {
                home: 0,
                away: 1,
                goals: [1, 0],
            },
            Game {
                home: 1,
                away: 0,
                goals: [3, 1],
            },
            Game {
                home: 0,
                away: 2,
                goals: [2, 1],
            },
            Game {
                home: 1,
                away: 2,
                goals: [1, 0],
            },
            Game {
                home: 2,
                away: 1,
                goals: [2, 0],
            },
        ];
        let t = rank_games(3, &h2h_goals);
        assert_eq!(t.places, [1, 0, 2]);
        assert_eq!(t.level, []);

        // Still level: teams 0 and 1 split H2H 1-0 and 2-1 (H2H pts 3-3, H2H GF 2-2).
        let level_pair = [
            Game {
                home: 0,
                away: 1,
                goals: [1, 0],
            },
            Game {
                home: 1,
                away: 0,
                goals: [2, 1],
            },
        ];
        let t = rank_games(2, &level_pair);
        assert_eq!(t.level, vec![0..2]);
    }

    #[test]
    fn three_way_tie_orders_by_subgroup_head_to_head() {
        // Teams 0, 1, 2 all finish on 7 pts, +1 GD, 2 W, 4 GF.
        // Among {0, 1, 2}: team 2 has 4 H2H pts, team 0 has 3, team 1 has 1.
        let balanced = [
            Game {
                home: 0,
                away: 1,
                goals: [1, 0],
            },
            Game {
                home: 1,
                away: 2,
                goals: [1, 1],
            },
            Game {
                home: 0,
                away: 2,
                goals: [0, 1],
            },
            // Team 0 vs 3: W 2-1, D 1-1 -> total 7 pts, +1 GD, 2 W, 4 GF
            Game {
                home: 0,
                away: 3,
                goals: [2, 1],
            },
            Game {
                home: 3,
                away: 0,
                goals: [1, 1],
            },
            // Team 1 vs 3: W 2-1, W 1-0 -> total 7 pts, +1 GD, 2 W, 4 GF
            Game {
                home: 1,
                away: 3,
                goals: [2, 1],
            },
            Game {
                home: 3,
                away: 1,
                goals: [0, 1],
            },
            // Team 2 vs 3: W 1-0, L 1-2 -> total 7 pts, +1 GD, 2 W, 4 GF
            Game {
                home: 2,
                away: 3,
                goals: [1, 0],
            },
            Game {
                home: 3,
                away: 2,
                goals: [2, 1],
            },
        ];
        let t = rank_games(4, &balanced);
        assert_eq!(&t.places[..3], &[2, 0, 1]);
        assert_eq!(t.level, []);

        // Cyclic 3-way tie stays level on all known tiebreakers.
        let cyclic = [
            Game {
                home: 0,
                away: 1,
                goals: [1, 0],
            },
            Game {
                home: 1,
                away: 2,
                goals: [1, 0],
            },
            Game {
                home: 2,
                away: 0,
                goals: [1, 0],
            },
        ];
        let t = rank_games(3, &cyclic);
        assert_eq!(t.level, vec![0..3]);
    }

    /// `standings` ranks real results and this ranks simulated ones, so both have to
    /// give the same table. The seasons have few goals, and half have only 1-0 wins,
    /// so many teams finish level or are split by their own matches.
    #[test]
    fn ranks_like_the_standings() {
        use crate::standings;

        let mut state = 1_u64;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let (mut still_level, mut split_by_own_matches) = (0, 0);
        for season in 0..3000 {
            let teams = 2 + below(15);
            let games: Vec<_> = (0..below(6 * teams))
                .map(|_| {
                    let home = below(teams);
                    let away = (home + 1 + below(teams - 1)) % teams;
                    let goals = match (season % 2, below(2)) {
                        (0, 0) => [1, 0],
                        (0, _) => [0, 1],
                        _ => [below(3) as i32, below(3) as i32],
                    };
                    Game { home, away, goals }
                })
                .collect();
            let table = rank_games(teams, &games);

            let games: Vec<_> = games
                .iter()
                .map(|&Game { home, away, goals }| standings::Game { home, away, goals })
                .collect();
            let records = standings::records(teams, &games);
            let (rules, order) = (standings::Rules::Since2022, standings::Order::Total);
            let expected = standings::rank(rules, order, &records, &games);

            let places: Vec<_> = expected.iter().map(|place| place.team).collect();
            assert_eq!(table.places, places, "season {season}: {games:?}");
            let level: Vec<_> = expected.iter().map(|place| place.level).collect();
            let ours: Vec<_> = (0..teams)
                .map(|place| table.level.iter().any(|tie| tie.contains(&place)))
                .collect();
            assert_eq!(ours, level, "season {season}: {games:?}");

            still_level += level.iter().filter(|level| **level).count();
            let overall = |place: usize| {
                let r = records[places[place]];
                (r.points(), r.goal_difference(), r.wins, r.goals_for)
            };
            split_by_own_matches += (1..teams)
                .filter(|&place| !level[place] && overall(place) == overall(place - 1))
                .count();
        }
        // Otherwise the last rules weren't really tested.
        assert!(still_level > 1000, "{still_level}");
        assert!(split_by_own_matches > 400, "{split_by_own_matches}");
    }
}
