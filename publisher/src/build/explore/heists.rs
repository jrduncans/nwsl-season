//! Heists and hard-luck losses: wins by the team with fewer xPoints, ranked by how
//! few the winner had. The two teams' xPoints nearly mirror each other, so ranking
//! by how many the loser had would list almost the same matches. `explore.js` ranks
//! each season's, and draws, by the same rules.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::Timestamp;

use super::archive::Summary;
use super::venues;
use crate::build::stage::{logo, match_pages};

/// Every ranked win, and how many wins couldn't be ranked.
pub struct Heists<'a> {
    pub ranked: Vec<Heist<'a>>,
    /// Those without xPoints.
    pub unranked: usize,
}

pub struct Heist<'a> {
    /// Tied matches share a rank, and the next one skips.
    pub rank: usize,
    pub id: &'a str,
    /// The address of its page.
    pub path: String,
    pub season: &'a str,
    kickoff: Timestamp,
    /// Where it was played, if its time zone is known.
    pub date: Option<String>,
    pub winner: Side<'a>,
    pub loser: Side<'a>,
}

pub struct Side<'a> {
    /// As the season named it.
    pub name: &'a str,
    pub logo: String,
    pub goals: i64,
    pub xpoints: f64,
    pub xg: Option<f64>,
}

/// The summaries are of regular seasons on the all-shots basis.
pub fn heists<'a>(all: &[Summary<'a>]) -> Heists<'a> {
    let mut ranked = Vec::new();
    let mut unranked = 0;
    for summary in all.iter().filter(|summary| summary.compares_teams()) {
        let season = summary.season;
        let matches = || {
            let teams = summary.teams.iter();
            teams.flat_map(|team| team.matches.iter().map(|m| (team.id, m)))
        };
        let losers = matches().map(|(_, m)| m).filter(|m| m.points == 0);
        let losers: BTreeMap<_, _> = losers.map(|m| (m.id, m.xpoints)).collect();
        for (winner, m) in matches().filter(|(_, m)| m.points == 3) {
            let xpoints = m.xpoints.zip(losers.get(m.id).copied().flatten());
            let Some((own, other)) = xpoints else {
                unranked += 1;
                continue;
            };
            if own >= other {
                continue;
            }
            let side = |id: &'a str, at: usize, xpoints| Side {
                name: season.names.get(id).copied().unwrap_or(id),
                logo: logo(id),
                goals: m.score[at],
                xpoints,
                xg: m.xg.map(|xg| xg[at]),
            };
            ranked.push(Heist {
                rank: 0,
                id: m.id,
                path: match_pages(season.regular) + m.id,
                season: season.year,
                kickoff: m.kickoff,
                date: m.zone.map(|zone| venues::date(m.kickoff, zone)),
                winner: side(winner, 0, own),
                loser: side(m.opponent, 1, other),
            });
        }
    }
    ranked.sort_by(|a, b| {
        let newest_first = |heist: &Heist<'a>| Reverse((heist.kickoff, heist.id));
        let order = a.winner.xpoints.total_cmp(&b.winner.xpoints);
        order.then_with(|| newest_first(a).cmp(&newest_first(b)))
    });
    let mut previous = None;
    let mut rank = 0;
    for (at, heist) in ranked.iter_mut().enumerate() {
        if previous != Some(heist.winner.xpoints) {
            rank = at + 1;
        }
        heist.rank = rank;
        previous = Some(heist.winner.xpoints);
    }
    Heists { ranked, unranked }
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

    fn ranks<'a>(heists: &Heists<'a>) -> Vec<(usize, &'a str)> {
        heists.ranked.iter().map(|h| (h.rank, h.id)).collect()
    }

    #[test]
    fn wins_with_fewer_xpoints_are_ranked_by_the_winner_s() {
        let [few, fewer, away] = [[0.5, 2.3], [0.4, 2.4], [2.6, 0.2]].map(|p| xg(Some(p)));
        let level = xg(Some([1.3, 1.3]));
        let seasons = [season(
            "2024",
            vec![
                played("few", 1, [1, 0], Some(&few)),
                played("away", 2, [0, 2], Some(&away)),
                played("fewer", 3, [3, 2], Some(&fewer)),
                played("draw", 4, [1, 1], Some(&fewer)),
                played("deserved", 5, [0, 1], Some(&fewer)),
                played("level", 6, [1, 0], Some(&level)),
            ],
        )];
        let heists = heists(&summaries(&seasons, Basis::All));
        assert_eq!(ranks(&heists), [(1, "away"), (2, "fewer"), (3, "few")]);
        assert_eq!(heists.unranked, 0);

        // The winner comes first, whichever side it was.
        let Heist { winner, loser, .. } = &heists.ranked[0];
        assert_eq!((winner.name, winner.goals), ("Away FC", 2));
        assert_eq!((winner.xpoints, winner.xg), (0.2, Some(1.9)));
        assert_eq!((loser.name, loser.goals), ("Home FC", 0));
        assert_eq!((loser.xpoints, loser.xg), (2.6, Some(0.4)));
        assert_eq!(heists.ranked[0].date.as_deref(), Some("Jun 2, 2024"));
        assert!(heists.ranked[0].path.ends_with("/matches/away"));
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
        let heists = heists(&summaries(&seasons, Basis::All));
        assert_eq!(
            ranks(&heists),
            [
                (1, "newest"),
                (1, "nowhere"),
                (1, "oldest"),
                (4, "close"),
                (5, "last")
            ]
        );
        assert_eq!(heists.ranked[1].date, None);
    }

    #[test]
    fn a_win_without_valid_xpoints_is_counted_and_not_ranked() {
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
        let heists = heists(&summaries(&seasons, Basis::All));
        assert_eq!(ranks(&heists), [(1, "whole")]);
        assert_eq!(heists.unranked, 3);
    }
}
