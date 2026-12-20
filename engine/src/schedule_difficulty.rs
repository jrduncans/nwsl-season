//! How hard each team's remaining matches are, from how many points a match their
//! opponents have won.

use crate::exp::exp;
use crate::standings::Record;

/// A match left to play, with its teams named by their places in the list.
#[derive(Clone, Copy, Debug)]
pub struct Fixture {
    /// Home first, as every pair here is.
    pub teams: [usize; 2],
    /// From [`schedule_load::loads`](crate::schedule_load::loads).
    pub loads: [f64; 2],
}

/// The points that home and away teams won over some matches.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Venue {
    pub matches: i32,
    pub points: [i32; 2],
}

/// An opponent's points a match, with more taken into account each time.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Measures {
    pub raw: f64,
    /// Opponents win more at home.
    pub venue: f64,
    /// And they win more against a team with more recent matches than theirs.
    pub venue_and_load: f64,
}

#[derive(Debug)]
pub struct Opponent {
    pub team: usize,
    /// Whether the match is at home for the team whose opponent this is.
    pub at_home: bool,
    /// What the two teams' loads multiply the difficulty by. It is over 1 if that
    /// team has more than its opponent.
    pub load_factor: f64,
    /// None until the opponent has played.
    pub difficulty: Option<Measures>,
}

#[derive(Debug)]
pub struct Team {
    /// In the order of the matches.
    pub opponents: Vec<Opponent>,
    /// The average over its matches. None without a match left, or if one is
    /// against an opponent that hasn't played.
    pub difficulty: Option<Measures>,
}

#[derive(Debug)]
pub struct Difficulty {
    /// In the order of the records.
    pub teams: Vec<Team>,
    /// The average of the teams with matches left. None if any of those has no
    /// difficulty, because leaving it out would change what the rest are compared
    /// with, or if there is only one.
    pub average: Option<Measures>,
}

impl Venue {
    /// Adds a match, by its goals.
    pub fn add(&mut self, [home, away]: [u32; 2]) {
        self.matches += 1;
        let [for_home, for_away] = match home.cmp(&away) {
            std::cmp::Ordering::Greater => [3, 0],
            std::cmp::Ordering::Equal => [1, 1],
            std::cmp::Ordering::Less => [0, 3],
        };
        self.points[0] += for_home;
        self.points[1] += for_away;
    }

    /// The points a match that home teams and away teams won.
    pub fn per_match(&self) -> [f64; 2] {
        self.points.map(|points| ratio(points, self.matches))
    }

    /// How many more points a match home teams won.
    pub fn gap(&self) -> f64 {
        let [home, away] = self.per_match();
        home - away
    }
}

/// Works it out from each team's record and the matches left, which have to be in
/// order of kickoff.
pub fn difficulty(records: &[Record], fixtures: &[Fixture], venue: &Venue) -> Difficulty {
    let half_gap = venue.gap() / 2.0;
    let opponent = |team: usize, fixture: &Fixture| {
        let side = fixture.teams.iter().position(|other| *other == team)?;
        let opponent = fixture.teams[1 - side];
        let load_factor = exp(fixture.loads[side] - fixture.loads[1 - side]);
        let record = &records[opponent];
        let raw = ratio(record.points(), record.played);
        let at_venue = if side == 0 {
            raw - half_gap
        } else {
            raw + half_gap
        };
        Some(Opponent {
            team: opponent,
            at_home: side == 0,
            load_factor,
            difficulty: (record.played > 0).then_some(Measures {
                raw,
                venue: at_venue,
                venue_and_load: at_venue * load_factor,
            }),
        })
    };
    let teams: Vec<_> = (0..records.len())
        .map(|team| {
            let opponents = fixtures.iter().filter_map(|f| opponent(team, f));
            let opponents: Vec<_> = opponents.collect();
            Team {
                difficulty: average_match(&opponents),
                opponents,
            }
        })
        .collect();
    Difficulty {
        average: average_team(&teams),
        teams,
    }
}

fn average_match(opponents: &[Opponent]) -> Option<Measures> {
    let mut sum = Measures::default();
    for opponent in opponents {
        let difficulty = opponent.difficulty?;
        sum.raw += difficulty.raw;
        sum.venue += difficulty.venue;
        // Adds `venue_and_load`, but Go rounds once here, not twice.
        sum.venue_and_load = difficulty
            .venue
            .mul_add(opponent.load_factor, sum.venue_and_load);
    }
    (!opponents.is_empty()).then(|| sum.over(opponents.len()))
}

fn average_team(teams: &[Team]) -> Option<Measures> {
    let playing = teams.iter().filter(|team| !team.opponents.is_empty());
    let mut sum = Measures::default();
    let mut count = 0;
    for team in playing {
        let difficulty = team.difficulty?;
        sum.raw += difficulty.raw;
        sum.venue += difficulty.venue;
        sum.venue_and_load += difficulty.venue_and_load;
        count += 1;
    }
    (count > 1).then(|| sum.over(count))
}

impl Measures {
    fn over(self, count: usize) -> Self {
        let count = f64::from(count as i32);
        Self {
            raw: self.raw / count,
            venue: self.venue / count,
            venue_and_load: self.venue_and_load / count,
        }
    }
}

fn ratio(total: i32, matches: i32) -> f64 {
    if matches == 0 {
        0.0
    } else {
        f64::from(total) / f64::from(matches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::standings::{Game, records};

    const VENUE: Venue = Venue {
        matches: 10,
        points: [20, 10],
    };

    fn fixture(home: usize, away: usize) -> Fixture {
        Fixture {
            teams: [home, away],
            loads: [0.0; 2],
        }
    }

    /// Team 0 beat team 1, and team 2 drew with team 3.
    fn played(teams: usize) -> Vec<Record> {
        let game = |home, away, goals| Game { home, away, goals };
        records(teams, &[game(0, 1, [1, 0]), game(2, 3, [1, 1])])
    }

    #[test]
    #[allow(clippy::float_cmp, reason = "halves are exact")]
    fn a_match_is_harder_away_and_after_more_matches() {
        let tired = Fixture {
            loads: [0.115, 0.0],
            ..fixture(2, 0)
        };
        let found = difficulty(&played(4), &[fixture(1, 0), tired], &VENUE);
        let [first, second] = &found.teams[0].opponents[..] else {
            panic!("{found:?}");
        };
        let first = first.difficulty.unwrap();
        assert_eq!(
            [first.raw, first.venue, first.venue_and_load],
            [0.0, 0.5, 0.5]
        );
        let second = second.difficulty.unwrap();
        assert_eq!([second.raw, second.venue], [1.0, 1.5]);
        assert!(second.venue_and_load < 1.5);
        let average = found.teams[0].difficulty.unwrap();
        assert_eq!([average.raw, average.venue], [0.5, 1.0]);

        let hosts = found.teams[2].difficulty.unwrap();
        assert_eq!([hosts.raw, hosts.venue], [3.0, 2.5]);
        assert!(hosts.venue_and_load > 2.5);
    }

    #[test]
    fn teams_are_compared_only_if_every_one_can_be() {
        let compared = |teams, fixtures: &[Fixture]| {
            let found = difficulty(&played(teams), fixtures, &VENUE);
            let known = found.teams.iter().map(|team| team.difficulty.is_some());
            (known.collect::<Vec<_>>(), found.average.is_some())
        };
        // Teams that have finished don't count.
        assert_eq!(
            compared(4, &[fixture(0, 1)]),
            (vec![true, true, false, false], true)
        );
        // Team 4 hasn't played, so team 0's schedule can't be measured.
        assert_eq!(
            compared(5, &[fixture(0, 1), fixture(0, 4)]),
            (vec![false, true, false, false, true], false)
        );
        assert_eq!(compared(4, &[]), (vec![false; 4], false));
    }

    #[test]
    #[allow(clippy::float_cmp, reason = "these are exact")]
    fn the_venue_counts_points() {
        let mut venue = Venue::default();
        assert_eq!(venue.gap(), 0.0);
        for goals in [[2, 1], [0, 0], [3, 0], [0, 1]] {
            venue.add(goals);
        }
        assert_eq!(venue.points, [7, 4]);
        assert_eq!(venue.gap(), 0.75);
    }
}
