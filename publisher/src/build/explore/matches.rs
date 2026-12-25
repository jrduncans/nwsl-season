//! Matches: every regular-season match, ranked by how far one team's points were from
//! its xPoints, above or below. `explore.js` ranks one season's by the same rules, and ranks matches by
//! goal margin and by goals.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::Timestamp;

use super::archive::Summary;
use super::venues;
use crate::build::stage::{logo, match_pages};

/// Every ranked match, and how many couldn't be ranked.
pub struct Ranking<'a> {
    pub ranked: Vec<Ranked<'a>>,
    /// Those without xPoints.
    pub unranked: usize,
}

pub struct Ranked<'a> {
    /// Tied matches share a rank, and the next one skips.
    pub rank: usize,
    pub id: &'a str,
    /// The address of its page.
    pub path: String,
    pub season: &'a str,
    kickoff: Timestamp,
    /// Where it was played, if its time zone is known.
    pub date: Option<String>,
    /// Home first.
    pub sides: [Side<'a>; 2],
    pub score: [i64; 2],
    /// Which side's points were further from its xPoints. If both were as far, it's
    /// the one above, or else the home side.
    pub furthest: usize,
}

pub struct Side<'a> {
    /// As the season named it.
    pub name: &'a str,
    pub logo: String,
    pub points: u32,
    pub xpoints: f64,
}

impl Side<'_> {
    /// Its points less its xPoints, without the noise of subtracting. The data files
    /// keep six decimal places, so that ties are the same there.
    pub fn gap(&self) -> f64 {
        ((f64::from(self.points) - self.xpoints) * 1e6).round() / 1e6
    }
}

impl Ranked<'_> {
    fn distance(&self) -> f64 {
        self.sides[self.furthest].gap().abs()
    }
}

/// The summaries are of regular seasons on the all-shots basis.
pub fn by_distance<'a>(all: &[Summary<'a>]) -> Ranking<'a> {
    let mut ranked = Vec::new();
    let mut unranked = 0;
    for summary in all.iter().filter(|summary| summary.compares_teams()) {
        let season = summary.season;
        let matches = || {
            let teams = summary.teams.iter();
            teams.flat_map(|team| team.matches.iter().map(|m| (team.id, m)))
        };
        let visitors = matches().filter(|(_, m)| !m.home);
        let visitors: BTreeMap<_, _> = visitors.map(|(_, m)| (m.id, m)).collect();
        for (home, m) in matches().filter(|(_, m)| m.home) {
            let visitor = visitors[m.id];
            let Some((own, other)) = m.xpoints.zip(visitor.xpoints) else {
                unranked += 1;
                continue;
            };
            let side = |id: &'a str, points, xpoints| Side {
                name: season.names.get(id).copied().unwrap_or(id),
                logo: logo(id),
                points,
                xpoints,
            };
            let sides = [
                side(home, m.points, own),
                side(m.opponent, visitor.points, other),
            ];
            ranked.push(Ranked {
                rank: 0,
                id: m.id,
                path: match_pages(season.regular) + m.id,
                season: season.year,
                kickoff: m.kickoff,
                date: m.zone.map(|zone| venues::date(m.kickoff, zone)),
                furthest: furthest(&sides),
                sides,
                score: m.score,
            });
        }
    }
    ranked.sort_by(|a, b| {
        let newest_first = |m: &Ranked<'a>| Reverse((m.kickoff, m.id));
        let order = b.distance().total_cmp(&a.distance());
        order.then_with(|| newest_first(a).cmp(&newest_first(b)))
    });
    let mut previous = None;
    let mut rank = 0;
    for (at, m) in ranked.iter_mut().enumerate() {
        if previous != Some(m.distance()) {
            rank = at + 1;
        }
        m.rank = rank;
        previous = Some(m.distance());
    }
    Ranking { ranked, unranked }
}

fn furthest(sides: &[Side; 2]) -> usize {
    let [home, away] = sides.each_ref().map(Side::gap);
    let order = away.abs().total_cmp(&home.abs());
    usize::from(order.then(away.total_cmp(&home)).is_gt())
}

#[cfg(test)]
mod tests {
    use super::super::archive::{Basis, Played, Season, summaries};
    use super::*;
    use crate::catalog::STAGES;
    use crate::records::{Status, Xg};

    /// A match between "home" and "away", on a day of June 2024.
    fn played<'a>(id: &'a str, day: i64, score: [u32; 2], xg: Option<&'a Xg>) -> Played<'a> {
        let june: Timestamp = "2024-06-01T18:00:00Z".parse().unwrap();
        Played {
            id,
            kickoff: june + jiff::SignedDuration::from_hours(24 * (day - 1)),
            home: "home",
            away: "away",
            zone: (id != "nowhere").then_some("America/New_York"),
            status: Status::FullTime,
            score: Some(score),
            xg,
            led: None,
        }
    }

    fn season<'a>(year: &'static str, matches: Vec<Played<'a>>) -> Season<'a> {
        let regular = STAGES.iter().find(|stage| stage.league.is_some());
        Season {
            year,
            regular: regular.unwrap(),
            playoffs: None,
            current: false,
            size: matches.len(),
            names: [("home", "Home FC"), ("away", "Away FC")].into(),
            matches,
            before: (0, [0.0; 2]),
        }
    }

    fn xg(points: Option<[f64; 2]>) -> Xg {
        Xg {
            all: [0.4, 1.9],
            points,
            penalty: None,
        }
    }

    fn ranks<'a>(ranking: &Ranking<'a>) -> Vec<(usize, &'a str)> {
        ranking.ranked.iter().map(|m| (m.rank, m.id)).collect()
    }

    #[test]
    fn matches_are_ranked_by_the_team_furthest_from_its_xpoints() {
        let [few, fewer, away] = [[0.5, 2.3], [0.4, 2.4], [2.6, 0.2]].map(|p| xg(Some(p)));
        // Each team is half a point from its own.
        let either = xg(Some([1.5, 0.5]));
        let level = xg(Some([1.3, 1.3]));
        let seasons = [season(
            "2024",
            vec![
                played("few", 1, [1, 0], Some(&few)),
                played("away", 2, [0, 2], Some(&away)),
                played("fewer", 3, [3, 2], Some(&fewer)),
                played("draw", 4, [1, 1], Some(&fewer)),
                played("away-draw", 5, [1, 1], Some(&away)),
                played("expected", 6, [0, 1], Some(&fewer)),
                played("level", 7, [0, 0], Some(&level)),
                played("either", 8, [0, 0], Some(&either)),
            ],
        )];
        let ranking = by_distance(&summaries(&seasons, Basis::All));
        let expected = [
            (1, "away"),
            (2, "fewer"),
            (3, "few"),
            // These teams had more xPoints than a draw is worth.
            (4, "away-draw"),
            (5, "draw"),
            (6, "expected"),
            (7, "either"),
            (8, "level"),
        ];
        assert_eq!(ranks(&ranking), expected);
        assert_eq!(ranking.unranked, 0);
        let furthest: Vec<_> = ranking.ranked.iter().map(|m| m.furthest).collect();
        assert_eq!(furthest, [1, 0, 0, 0, 1, 1, 1, 0]);
        assert_eq!(ranking.ranked[3].sides[0].gap(), -1.6);

        // The home team comes first, whichever side is ranked.
        let first = &ranking.ranked[0];
        assert_eq!(first.score, [0, 2]);
        assert_eq!(
            first.sides.each_ref().map(|side| side.name),
            ["Home FC", "Away FC"]
        );
        assert_eq!(first.sides.each_ref().map(|side| side.points), [0, 3]);
        assert_eq!(first.sides.each_ref().map(Side::gap), [-2.6, 2.8]);
        assert_eq!(first.date.as_deref(), Some("Jun 2, 2024"));
        assert!(first.path.ends_with("/matches/away"));
    }

    #[test]
    fn ties_are_exact_and_the_newest_match_comes_first() {
        let tied = xg(Some([0.3, 2.5]));
        // It looks the same to two decimal places.
        let close = xg(Some([0.301, 2.5]));
        let last = xg(Some([0.9, 1.8]));
        let older = season(
            "2023",
            vec![
                played("close", 9, [1, 0], Some(&close)),
                played("oldest", 1, [1, 0], Some(&tied)),
                played("nowhere", 2, [1, 0], Some(&tied)),
            ],
        );
        let newer = season(
            "2024",
            vec![
                played("last", 4, [1, 0], Some(&last)),
                played("newest", 3, [1, 0], Some(&tied)),
            ],
        );
        let seasons = [older, newer];
        let ranking = by_distance(&summaries(&seasons, Basis::All));
        assert_eq!(
            ranks(&ranking),
            [
                (1, "newest"),
                (1, "nowhere"),
                (1, "oldest"),
                (4, "close"),
                (5, "last")
            ]
        );
        assert_eq!(ranking.ranked[1].date, None);
    }

    #[test]
    fn a_match_without_valid_xpoints_is_counted_and_not_ranked() {
        let whole = xg(Some([0.5, 2.3]));
        let without = xg(None);
        let invalid = xg(Some([0.1, 3.2]));
        let seasons = [season(
            "2024",
            vec![
                played("whole", 1, [1, 0], Some(&whole)),
                played("without", 2, [1, 0], Some(&without)),
                played("invalid", 3, [1, 0], Some(&invalid)),
                played("no-xg", 4, [1, 0], None),
                played("draw", 5, [0, 0], None),
            ],
        )];
        let ranking = by_distance(&summaries(&seasons, Basis::All));
        assert_eq!(ranks(&ranking), [(1, "whole")]);
        assert_eq!(ranking.unranked, 4);
    }
}
