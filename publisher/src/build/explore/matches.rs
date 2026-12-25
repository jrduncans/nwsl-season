//! Matches: every regular-season match, ranked by each measure. `explore.js` ranks one
//! season's by the same rules, and ranks without penalties. A match page says where its
//! match ranks.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::Serialize;

use super::archive::Summary;
use super::venues;
use crate::build::numbers::ordinal;
use crate::build::stage::{logo, match_pages};

/// The lowest rank that a match page mentions, and the most ranks that it does.
const MENTIONED: usize = 10;
const MOST_LINES: usize = 2;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Measure {
    /// The xG margin of a team that didn't win.
    Edge,
    /// The xG margin, whatever the result.
    AnyEdge,
    /// Both teams' xG.
    Xg,
    /// The goal margin, and then the winner's goals.
    Wins,
    /// Both teams' goals.
    Goals,
}

pub struct Match<'a> {
    pub id: &'a str,
    /// The address of its page.
    pub path: String,
    pub season: &'a str,
    kickoff: Timestamp,
    /// Where it was played, if its time zone is known.
    pub date: Option<String>,
    /// Home first, as the season named them.
    pub teams: [Team<'a>; 2],
    pub score: [i64; 2],
    pub xg: Option<[f64; 2]>,
}

pub struct Team<'a> {
    pub name: &'a str,
    pub logo: String,
}

impl Match<'_> {
    /// The team with more xG, and its margin.
    pub fn edge(&self) -> Option<(usize, f64)> {
        let [home, away] = self.xg?;
        let margin = rounded(home - away);
        (margin != 0.0).then(|| (usize::from(margin < 0.0), margin.abs()))
    }

    /// What a measure ranks it by, most first, or none if the measure leaves it out.
    fn values(&self, measure: Measure) -> Option<[f64; 2]> {
        let [home, away] = self.score;
        #[expect(clippy::cast_precision_loss, reason = "a match has few goals")]
        let goals = |goals: i64| goals as f64;
        match measure {
            Measure::Edge => {
                let (side, margin) = self.edge()?;
                let has_won = self.score[side] > self.score[1 - side];
                (!has_won).then_some([margin, 0.0])
            }
            Measure::AnyEdge => Some([self.edge()?.1, 0.0]),
            Measure::Xg => {
                let [home, away] = self.xg?;
                Some([rounded(home + away), 0.0])
            }
            Measure::Wins => {
                (home != away).then(|| [goals((home - away).abs()), goals(home.max(away))])
            }
            Measure::Goals => Some([goals(home + away), 0.0]),
        }
    }
}

/// Without the noise of adding. The data files keep six decimal places, so that ties are
/// the same there.
fn rounded(xg: f64) -> f64 {
    (xg * 1e6).round() / 1e6
}

pub struct Ranked<'m, 'a> {
    /// Tied matches share a rank, and the next one skips.
    pub rank: usize,
    pub of: &'m Match<'a>,
}

/// Every match in the view. The summaries are of regular seasons on the all-shots basis.
pub fn matches<'a>(all: &[Summary<'a>]) -> Vec<Match<'a>> {
    let mut matches = Vec::new();
    for summary in all.iter().filter(|summary| summary.compares_teams()) {
        let season = summary.season;
        let team = |id: &'a str| Team {
            name: season.names.get(id).copied().unwrap_or(id),
            logo: logo(id),
        };
        for home in &summary.teams {
            let own = home.matches.iter().filter(|m| m.home);
            matches.extend(own.map(|m| Match {
                id: m.id,
                path: match_pages(season.regular) + m.id,
                season: season.year,
                kickoff: m.kickoff,
                date: m.zone.map(|zone| venues::date(m.kickoff, zone)),
                teams: [team(home.id), team(m.opponent)],
                score: m.score,
                xg: m.xg,
            }));
        }
    }
    matches
}

/// The matches that a measure ranks, in order. The newest of tied matches comes first.
pub fn rank<'m, 'a>(matches: &'m [Match<'a>], measure: Measure) -> Vec<Ranked<'m, 'a>> {
    let measured = matches.iter().filter_map(|m| Some((m.values(measure)?, m)));
    let mut measured: Vec<_> = measured.collect();
    measured.sort_by(|(a, m), (b, n)| {
        let order = b[0].total_cmp(&a[0]).then(b[1].total_cmp(&a[1]));
        order.then_with(|| Reverse((m.kickoff, m.id)).cmp(&Reverse((n.kickoff, n.id))))
    });
    let mut ranked: Vec<Ranked> = Vec::with_capacity(measured.len());
    let mut previous = None;
    for (at, (values, of)) in measured.into_iter().enumerate() {
        let rank = match ranked.last() {
            Some(last) if previous == Some(values) => last.rank,
            _ => at + 1,
        };
        previous = Some(values);
        ranked.push(Ranked { rank, of });
    }
    ranked
}

/// Where a match ranks in a measure, for its page.
#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
pub struct Record {
    rank: usize,
    measure: Measure,
    is_tied: bool,
}

impl Record {
    pub fn text(&self) -> String {
        let (most, what) = match self.measure {
            Measure::Edge => ("biggest", "xG edge without a win in a regular-season match"),
            Measure::AnyEdge => ("biggest", "xG edge in a regular-season match"),
            Measure::Xg => ("most", "xG in a regular-season match"),
            Measure::Wins => ("biggest", "regular-season win"),
            Measure::Goals => ("most", "goals in a regular-season match"),
        };
        let most = match self.rank {
            1 => most[..1].to_uppercase() + &most[1..],
            rank => format!("{}-{most}", ordinal(rank)),
        };
        let tied = if self.is_tied { " (tied)" } else { "" };
        format!("{most} {what} since 2016{tied}")
    }

    /// The view, with the measure.
    pub fn address(&self) -> &'static str {
        match self.measure {
            Measure::Edge => "/explore/matches",
            Measure::AnyEdge => "/explore/matches#matches-measure=any-edge",
            Measure::Xg => "/explore/matches#matches-measure=xg",
            Measure::Wins => "/explore/matches#matches-measure=wins",
            Measure::Goals => "/explore/matches#matches-measure=goals",
        }
    }
}

/// The best ranks of each match that has one in the first ten, by ID. Matches whose tie
/// runs past tenth have none for it. An edge without a win says more than the same edge.
pub fn records(matches: &[Match]) -> BTreeMap<String, Vec<Record>> {
    let mut records: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    let measures = [
        Measure::Edge,
        Measure::AnyEdge,
        Measure::Xg,
        Measure::Wins,
        Measure::Goals,
    ];
    for measure in measures {
        let ranked = rank(matches, measure);
        for tied in ranked.chunk_by(|a, b| a.rank == b.rank) {
            let rank = tied[0].rank;
            if rank + tied.len() - 1 > MENTIONED {
                break;
            }
            for m in tied {
                records.entry(m.of.id.into()).or_default().push(Record {
                    rank,
                    measure,
                    is_tied: tied.len() > 1,
                });
            }
        }
    }
    for own in records.values_mut() {
        if own.iter().any(|record| record.measure == Measure::Edge) {
            own.retain(|record| record.measure != Measure::AnyEdge);
        }
        own.sort_by_key(|record| (record.rank, record.measure));
        own.truncate(MOST_LINES);
    }
    records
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

    fn xg(all: [f64; 2]) -> Xg {
        Xg {
            all,
            points: None,
            penalty: None,
        }
    }

    fn ranks<'a>(ranked: &[Ranked<'_, 'a>]) -> Vec<(usize, &'a str)> {
        ranked.iter().map(|m| (m.rank, m.of.id)).collect()
    }

    #[test]
    fn an_edge_is_ranked_only_if_the_team_with_more_xg_did_not_win() {
        let [home, away, level] = [[2.5, 0.3], [0.2, 3.1], [1.1, 1.1]].map(xg);
        let seasons = [season(
            "2024",
            vec![
                played("lost", 1, [0, 1], Some(&home)),
                played("drew", 2, [1, 1], Some(&away)),
                played("won", 3, [2, 0], Some(&home)),
                played("level", 4, [0, 1], Some(&level)),
                played("unknown", 5, [0, 1], None),
            ],
        )];
        let summaries = summaries(&seasons, Basis::All);
        let matches = matches(&summaries);
        let ranked = rank(&matches, Measure::Edge);
        assert_eq!(ranks(&ranked), [(1, "drew"), (2, "lost")]);
        assert_eq!(ranked[0].of.edge(), Some((1, 2.9)));
        let any = [(1, "drew"), (2, "won"), (2, "lost")];
        assert_eq!(ranks(&rank(&matches, Measure::AnyEdge)), any);
        let total = [(1, "drew"), (2, "won"), (2, "lost"), (4, "level")];
        assert_eq!(ranks(&rank(&matches, Measure::Xg)), total);
        assert_eq!(ranked[0].of.date.as_deref(), Some("Jun 2, 2024"));
        assert_eq!(
            ranked[0].of.teams.each_ref().map(|team| team.name),
            ["Home FC", "Away FC"]
        );
        assert!(ranked[0].of.path.ends_with("/matches/drew"));
    }

    #[test]
    fn ties_are_exact_and_the_newest_match_comes_first() {
        let tied = xg([0.3, 2.5]);
        // It looks the same to two decimal places.
        let close = xg([0.301, 2.5]);
        let older = season(
            "2023",
            vec![
                played("close", 9, [1, 0], Some(&close)),
                played("oldest", 1, [1, 0], Some(&tied)),
                played("nowhere", 2, [1, 0], Some(&tied)),
            ],
        );
        let newer = season("2024", vec![played("newest", 3, [1, 0], Some(&tied))]);
        let seasons = [older, newer];
        let summaries = summaries(&seasons, Basis::All);
        let matches = matches(&summaries);
        let ranked = rank(&matches, Measure::Edge);
        let expected = [(1, "newest"), (1, "nowhere"), (1, "oldest"), (4, "close")];
        assert_eq!(ranks(&ranked), expected);
        assert_eq!(ranked[1].of.date, None);
    }

    #[test]
    fn wins_and_goals_need_only_a_score() {
        let seasons = [season(
            "2024",
            vec![
                played("three", 1, [3, 0], None),
                played("four-one", 2, [1, 4], None),
                played("draw", 3, [3, 3], None),
                played("also-three", 4, [0, 3], None),
            ],
        )];
        let summaries = summaries(&seasons, Basis::All);
        let matches = matches(&summaries);
        let wins = [(1, "four-one"), (2, "also-three"), (2, "three")];
        assert_eq!(ranks(&rank(&matches, Measure::Wins)), wins);
        let goals = [
            (1, "draw"),
            (2, "four-one"),
            (3, "also-three"),
            (3, "three"),
        ];
        assert_eq!(ranks(&rank(&matches, Measure::Goals)), goals);
    }

    #[test]
    fn a_match_has_its_best_two_records_and_none_from_a_tie_past_tenth() {
        let edge = xg([0.1, 2.0]);
        let ids = [
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "best",
        ];
        let each = ids.iter().zip(1..).map(|(id, day)| match *id {
            "best" => played(id, day, [6, 0], Some(&edge)),
            "a" | "b" => played(id, day, [2, 1], None),
            _ => played(id, day, [1, 0], None),
        });
        let seasons = [season("2024", each.collect())];
        let summaries = summaries(&seasons, Basis::All);
        let records = records(&matches(&summaries));
        // The nine 1–0 wins are tied from fourth to twelfth.
        assert_eq!(records.keys().collect::<Vec<_>>(), ["a", "b", "best"]);
        let texts = |id| -> Vec<_> { records[id].iter().map(Record::text).collect() };
        assert_eq!(
            texts("best"),
            [
                "Biggest xG edge without a win in a regular-season match since 2016",
                "Most xG in a regular-season match since 2016"
            ]
        );
        assert_eq!(
            texts("a"),
            [
                "2nd-biggest regular-season win since 2016 (tied)",
                "2nd-most goals in a regular-season match since 2016 (tied)"
            ]
        );
    }
}
