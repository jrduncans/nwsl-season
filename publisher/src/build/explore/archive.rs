//! What Explore counts in each regular season, on either basis.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::Serialize;

use super::payload::rounded;
use crate::build::numbers::percentage;
use crate::catalog::Stage;
use crate::records::{Passes, Status, Thirds, Xg};

/// The most a team can expect to earn from a match.
const MOST_EXPECTED_POINTS: f64 = 3.0;

/// The fewest matches that a season needs for the league's charts.
pub const FEWEST_MATCHES: usize = 20;

/// Which goals and xG are counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Basis {
    /// Every shot, penalties included.
    All,
    /// Without ASA's penalty goals and penalty xG. Points never change.
    NonPenalty,
}

/// A regular season, as Explore is given it.
#[derive(Serialize)]
pub struct Season<'a> {
    pub year: &'static str,
    // These two are from the catalog, and a change to it draws every page again.
    #[serde(skip)]
    pub regular: &'static Stage,
    #[serde(skip)]
    pub playoffs: Option<&'static Stage>,
    /// Whether it is the newest season, which may still be underway.
    pub current: bool,
    /// How many matches the catalog says it has.
    pub size: usize,
    /// Each team that has a match in it, by ID.
    pub names: BTreeMap<&'a str, &'a str>,
    pub matches: Vec<Played<'a>>,
    /// The matches with xG in the two regular seasons before, and their home and
    /// away teams' xG, if there were two.
    pub before: (u32, [f64; 2]),
}

/// What Explore uses of a match.
#[derive(Serialize)]
pub struct Played<'a> {
    pub id: &'a str,
    pub kickoff: Timestamp,
    pub home: &'a str,
    pub away: &'a str,
    pub zone: Option<&'static str>,
    pub status: Status,
    pub score: Option<[u32; 2]>,
    pub xg: Option<&'a Xg>,
    /// Whether each side was ahead at any time, home first. None without its shots.
    pub led: Option<[bool; 2]>,
    /// How many passes each side tried, home first.
    pub passes: Option<[u32; 2]>,
    /// The same passes by third, and how many were completed.
    pub thirds: Option<[Thirds; 2]>,
}

/// One season on one basis.
pub struct Summary<'a> {
    pub season: &'a Season<'a>,
    pub played: usize,
    pub pending: usize,
    /// Played matches whose goals count. Without a penalty split, a match's goals
    /// don't count on the non-penalty basis.
    pub goals_covered: usize,
    pub exclusions: Vec<&'static str>,
    /// Ordered by ID.
    pub teams: Vec<TeamScoring<'a>>,
}

/// A team's results in a season.
#[derive(Default)]
pub struct TeamScoring<'a> {
    pub id: &'a str,
    pub played: usize,
    pub points: u32,
    pub goals_covered: usize,
    pub xg_covered: usize,
    pub xpoints_covered: usize,
    pub goals_for: i64,
    pub goals_against: i64,
    /// Only when every match has it.
    pub xg_for: Option<f64>,
    pub xg_against: Option<f64>,
    pub xpoints: Option<f64>,
    /// The passes it tried, as a percentage of both teams' in its matches.
    pub share_of_passes: Option<f64>,
    /// Its passes by third, and then its opponents'.
    pub thirds: Option<[Thirds; 2]>,
    /// In order of kickoff, then ID.
    pub matches: Vec<TeamMatch<'a>>,
}

impl TeamScoring<'_> {
    /// The passes it tried from its final third, as a percentage of those that both teams
    /// in its matches tried from theirs.
    pub fn share_of_final_third(&self) -> Option<f64> {
        let [[.., own], [.., other]] = self.thirds?;
        percentage(own.tried, own.tried + other.tried)
    }

    /// The percentage of its passes that were completed.
    pub fn pass_completion(&self) -> Option<f64> {
        let [own, _] = self.thirds?;
        let all: Passes = own.into_iter().sum();
        percentage(all.completed, all.tried)
    }
}

/// A team's match, from its side.
#[derive(Clone, Copy)]
pub struct TeamMatch<'a> {
    pub id: &'a str,
    pub kickoff: Timestamp,
    pub opponent: &'a str,
    pub zone: Option<&'static str>,
    pub home: bool,
    /// Whether its goals count on the basis.
    pub goals_covered: bool,
    /// On the basis. Without coverage, the official score.
    pub goals: [i64; 2],
    /// The official score, which earns the points.
    pub score: [i64; 2],
    /// This and its xPoints are as the data files have them, so that adding them up gives
    /// what the script gets.
    pub xg: Option<[f64; 2]>,
    pub points: u32,
    pub xpoints: Option<f64>,
    /// Whether the team was ahead at any time, and whether it was behind.
    pub led: Option<[bool; 2]>,
    /// How many passes it tried, and then its opponent.
    pub passes: Option<[u32; 2]>,
    /// The same by third.
    pub thirds: Option<[Thirds; 2]>,
}

impl TeamMatch<'_> {
    /// The points it won from behind and dropped from ahead, unless who led is
    /// unknown. A match can have both.
    pub fn lead_points(&self) -> Option<[u32; 2]> {
        let [ahead, behind] = self.led?;
        let dropped = [3, 2, 0, 0][self.points as usize];
        Some([
            if behind { self.points } else { 0 },
            if ahead { dropped } else { 0 },
        ])
    }
}

impl Summary<'_> {
    /// Whether it may still change.
    pub fn in_progress(&self) -> bool {
        self.season.current && !self.has_final_results()
    }

    /// Whether every match it will have has a result.
    pub fn has_final_results(&self) -> bool {
        self.is_complete() && self.pending == 0 && self.invalid() == 0
    }

    /// Whether ASA lists every match the catalog says it has.
    fn is_complete(&self) -> bool {
        self.season.matches.len() >= self.season.size
    }

    /// Matches that finished without a score.
    fn invalid(&self) -> usize {
        let matches = self.season.matches.iter();
        let invalid = matches.filter(|m| m.status == Status::FullTime && m.score.is_none());
        invalid.count()
    }

    /// Whether the league's charts show it.
    pub fn is_plotted(&self) -> bool {
        self.exclusions.is_empty()
    }

    /// Whether teams can be compared within it, from its first result.
    pub fn compares_teams(&self) -> bool {
        self.played > 0
            && self
                .exclusions
                .iter()
                .all(|e| *e == "below_minimum_matches")
    }
}

/// Every season on a basis, oldest first.
pub fn summaries<'a>(seasons: &'a [Season<'a>], basis: Basis) -> Vec<Summary<'a>> {
    seasons
        .iter()
        .map(|season| summary(season, basis))
        .collect()
}

fn summary<'a>(season: &'a Season<'a>, basis: Basis) -> Summary<'a> {
    let mut summary = Summary {
        season,
        played: 0,
        pending: 0,
        goals_covered: 0,
        exclusions: Vec::new(),
        teams: Vec::new(),
    };
    let mut teams: BTreeMap<&str, Totals> = BTreeMap::new();
    for m in &season.matches {
        let score = match (m.status, m.score) {
            (Status::FullTime, Some(score)) => score.map(i64::from),
            (Status::FullTime, None) | (Status::Abandoned, _) => continue,
            (Status::PreMatch, _) => {
                summary.pending += 1;
                continue;
            }
        };
        summary.played += 1;
        let xg =
            m.xg.filter(|xg| xg.all.iter().all(|value| is_nonnegative(*value)));
        let mut goals = score;
        let mut covered_xg = xg.map(|xg| xg.all);
        let covered = match basis {
            Basis::All => true,
            Basis::NonPenalty => {
                let split = xg.and_then(|xg| xg.penalty.as_ref());
                let split = split.filter(|split| {
                    let goals = [0, 1].map(|side| i64::from(split.goals[side]));
                    goals
                        .iter()
                        .zip(score)
                        .all(|(penalties, all)| *penalties <= all)
                        && split.xg.iter().all(|value| is_nonnegative(*value))
                });
                covered_xg = None;
                if let Some(split) = split {
                    goals = [0, 1].map(|side| score[side] - i64::from(split.goals[side]));
                    let all = xg.map_or([0.0; 2], |xg| xg.all);
                    covered_xg = Some([0, 1].map(|side| (all[side] - split.xg[side]).max(0.0)));
                }
                split.is_some()
            }
        };
        let covered_xg = covered_xg.map(|xg| xg.map(rounded));
        // Valid xPoints count without valid xG.
        let xpoints = m.xg.and_then(|xg| xg.points);
        let xpoints = xpoints.filter(|pair| pair.iter().all(|value| is_expected_points(*value)));
        let xpoints = xpoints.map(|pair| pair.map(rounded));
        for (side, id) in [m.home, m.away].into_iter().enumerate() {
            let team = teams.entry(id).or_default();
            let flip = |pair: [i64; 2]| if side == 0 { pair } else { [pair[1], pair[0]] };
            let led = m.led.map(|led| [led[side], led[1 - side]]);
            let passes = m.passes.map(|passes| [passes[side], passes[1 - side]]);
            let thirds = m.thirds.map(|thirds| [thirds[side], thirds[1 - side]]);
            let score = flip(score);
            let points = match score[0].cmp(&score[1]) {
                std::cmp::Ordering::Greater => 3,
                std::cmp::Ordering::Equal => 1,
                std::cmp::Ordering::Less => 0,
            };
            let xg = covered_xg.map(|xg| if side == 0 { xg } else { [xg[1], xg[0]] });
            let xpoints = xpoints.map(|pair| pair[side]);
            team.add(TeamMatch {
                id: m.id,
                kickoff: m.kickoff,
                opponent: if side == 0 { m.away } else { m.home },
                zone: m.zone,
                home: side == 0,
                goals_covered: covered,
                goals: if covered { flip(goals) } else { score },
                score,
                xg,
                points,
                xpoints,
                led,
                passes,
                thirds,
            });
        }
        if covered {
            summary.goals_covered += 1;
        }
    }
    summary.exclusions = exclusions(&summary, basis);
    summary.teams = teams
        .into_iter()
        .map(|(id, totals)| totals.finish(id))
        .collect();
    summary
}

/// What keeps a season off the league's charts.
fn exclusions(summary: &Summary, basis: Basis) -> Vec<&'static str> {
    let mut exclusions = Vec::new();
    if !summary.is_complete() {
        exclusions.push("inventory_incomplete");
    }
    if !summary.season.current && summary.pending > 0 {
        exclusions.push("historical_results_incomplete");
    }
    if summary.invalid() > 0 {
        exclusions.push("invalid_completed_results");
    }
    if basis == Basis::NonPenalty && summary.goals_covered < summary.played {
        exclusions.push("incomplete_non_penalty_data");
    }
    if summary.played < FEWEST_MATCHES {
        exclusions.push("below_minimum_matches");
    }
    exclusions
}

#[derive(Default)]
struct Totals<'a> {
    team: TeamScoring<'a>,
    xg: [f64; 2],
    xpoints: f64,
    passes: [u32; 2],
    passes_covered: usize,
    thirds: [Thirds; 2],
    thirds_covered: usize,
}

impl<'a> Totals<'a> {
    fn add(&mut self, m: TeamMatch<'a>) {
        let team = &mut self.team;
        team.played += 1;
        team.points += m.points;
        if m.goals_covered {
            team.goals_covered += 1;
            team.goals_for += m.goals[0];
            team.goals_against += m.goals[1];
        }
        if let Some(xg) = m.xg {
            team.xg_covered += 1;
            self.xg[0] += xg[0];
            self.xg[1] += xg[1];
        }
        if let Some(xpoints) = m.xpoints {
            team.xpoints_covered += 1;
            self.xpoints += xpoints;
        }
        if let Some([own, other]) = m.passes {
            self.passes_covered += 1;
            self.passes[0] += own;
            self.passes[1] += other;
        }
        if let Some(thirds) = m.thirds {
            self.thirds_covered += 1;
            let added = |side: usize| {
                std::array::from_fn(|third| self.thirds[side][third] + thirds[side][third])
            };
            self.thirds = [added(0), added(1)];
        }
        team.matches.push(m);
    }

    fn finish(self, id: &'a str) -> TeamScoring<'a> {
        let mut team = self.team;
        team.id = id;
        team.matches
            .sort_by(|a, b| a.kickoff.cmp(&b.kickoff).then(a.id.cmp(b.id)));
        if team.xg_covered == team.played {
            [team.xg_for, team.xg_against] = self.xg.map(Some);
        }
        if team.xpoints_covered == team.played {
            team.xpoints = Some(self.xpoints);
        }
        let [own, other] = self.passes.map(f64::from);
        if self.passes_covered == team.played && own + other > 0.0 {
            team.share_of_passes = Some(100.0 * own / (own + other));
        }
        if self.thirds_covered == team.played {
            team.thirds = Some(self.thirds);
        }
        team
    }
}

fn is_nonnegative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

fn is_expected_points(value: f64) -> bool {
    is_nonnegative(value) && value <= MOST_EXPECTED_POINTS
}

#[cfg(test)]
mod tests {
    use crate::records::Penalty;

    use super::*;
    use crate::catalog::{Catalog, STAGES};

    fn xg(penalty: Option<Penalty>) -> Xg {
        Xg {
            all: [2.0, 0.5],
            points: Some([2.25, 0.5]),
            penalty,
        }
    }

    fn played<'a>(
        id: &'a str,
        status: Status,
        score: Option<[u32; 2]>,
        xg: Option<&'a Xg>,
    ) -> Played<'a> {
        Played {
            id,
            kickoff: Timestamp::UNIX_EPOCH,
            home: "home",
            away: "away",
            zone: None,
            status,
            score,
            xg,
            led: None,
            passes: None,
            thirds: None,
        }
    }

    fn season(current: bool, matches: Vec<Played<'_>>) -> Season<'_> {
        Season {
            year: "2016",
            regular: Catalog::new(STAGES).season("2016").next().unwrap(),
            playoffs: None,
            current,
            size: 4,
            names: BTreeMap::new(),
            matches,
            before: (0, [0.0; 2]),
        }
    }

    #[test]
    fn points_won_from_behind_and_dropped_from_ahead() {
        let matches = [
            ("a", [2, 1], Some([true, true])),
            ("b", [2, 2], Some([true, true])),
            ("c", [1, 0], Some([true, false])),
            ("d", [0, 0], None),
        ];
        let matches = matches.map(|(id, score, led)| Played {
            led,
            ..played(id, Status::FullTime, Some(score), None)
        });
        let season = season(false, matches.into());
        let summary = summary(&season, Basis::All);
        let points = |team: usize| -> Vec<_> {
            let matches = summary.teams[team].matches.iter();
            matches.map(TeamMatch::lead_points).collect()
        };
        // The teams are in order of ID, so the away team is first.
        assert_eq!(points(1), [Some([3, 0]), Some([1, 2]), Some([0, 0]), None]);
        assert_eq!(points(0), [Some([0, 3]), Some([1, 2]), Some([0, 0]), None]);
    }

    #[test]
    fn a_share_of_passes_needs_every_match_and_counts_each_pass_once() {
        let with = |second| {
            let matches = [("a", Some([300, 100])), ("b", second)];
            let matches = matches.map(|(id, passes)| Played {
                passes,
                ..played(id, Status::FullTime, Some([1, 0]), None)
            });
            let season = season(false, matches.into());
            let bases = [Basis::All, Basis::NonPenalty].map(|basis| {
                let teams = summary(&season, basis).teams;
                [teams[1].share_of_passes, teams[0].share_of_passes]
            });
            // Penalties change nothing.
            assert_eq!(bases[0], bases[1]);
            bases[0]
        };
        // 600 of 1,000, which isn't the average of 75% and 50%.
        assert_eq!(with(Some([300, 300])), [Some(60.0), Some(40.0)]);
        assert_eq!(with(None), [None, None]);
    }

    #[test]
    fn passes_by_third_need_every_match_and_add_up_before_dividing() {
        let thirds =
            |each: [[u32; 2]; 3]| each.map(|[tried, completed]| Passes { tried, completed });
        let (few, many) = (
            thirds([[10, 9], [20, 10], [10, 1]]),
            thirds([[100, 90], [200, 180], [90, 60]]),
        );
        let with = |second| {
            let matches = [("a", Some([few, many])), ("b", second)];
            let matches = matches.map(|(id, thirds)| Played {
                thirds,
                ..played(id, Status::FullTime, Some([1, 0]), None)
            });
            let season = season(false, matches.into());
            let teams = summary(&season, Basis::All).teams;
            [&teams[1], &teams[0]].map(|team| (team.share_of_final_third(), team.pass_completion()))
        };
        // Both teams tried 100 from the final third, and the home team 430 in all.
        let home = (Some(50.0), Some(100.0 * 350.0 / 430.0));
        let twice = with(Some([many, few]));
        assert_eq!((twice[0], twice[1]), (home, home));
        assert_eq!(with(None), [(None, None); 2]);
        assert_eq!(percentage(0, 0), None);
    }

    #[test]
    fn non_penalty_goals_need_a_split() {
        let split = xg(Some(Penalty {
            xg: [0.75, 0.0],
            goals: [1, 0],
        }));
        let unsplit = xg(None);
        let matches = vec![
            played("a", Status::FullTime, Some([2, 0]), Some(&split)),
            played("b", Status::FullTime, Some([2, 0]), Some(&unsplit)),
        ];
        let season = season(false, matches);
        let all = summary(&season, Basis::All);
        let home = &all.teams[1];
        assert_eq!(
            (home.id, home.goals_for, home.xg_for),
            ("home", 4, Some(4.0))
        );
        assert!(!all.exclusions.contains(&"incomplete_non_penalty_data"));

        let non_penalty = summary(&season, Basis::NonPenalty);
        assert_eq!(non_penalty.goals_covered, 1);
        assert!(
            non_penalty
                .exclusions
                .contains(&"incomplete_non_penalty_data")
        );
        let home = &non_penalty.teams[1];
        // Only the split match counts its goals, less the penalty.
        assert_eq!((home.goals_covered, home.goals_for), (1, 1));
        // Without every match's xG, there is no total.
        assert_eq!((home.xg_covered, home.xg_for), (1, None));
        // Points and xPoints don't depend on the basis.
        assert_eq!((home.points, home.xpoints), (6, Some(4.5)));
        let unsplit = home.matches.iter().find(|m| m.id == "b").unwrap();
        assert_eq!((unsplit.goals_covered, unsplit.goals), (false, [2, 0]));
    }

    #[test]
    fn a_match_has_the_numbers_of_the_data_files() {
        let long = Xg {
            all: [1.124_999_9, 0.5],
            points: Some([2.374_999_9, 0.5]),
            penalty: None,
        };
        let matches = vec![played("a", Status::FullTime, Some([1, 0]), Some(&long))];
        let season = season(false, matches);
        let home = &summary(&season, Basis::All).teams[1].matches[0];
        assert_eq!((home.xg, home.xpoints), (Some([1.125, 0.5]), Some(2.375)));
    }

    #[test]
    fn a_penalty_split_larger_than_the_score_is_ignored() {
        let impossible = xg(Some(Penalty {
            xg: [0.75, 0.0],
            goals: [3, 0],
        }));
        let matches = vec![played(
            "a",
            Status::FullTime,
            Some([2, 0]),
            Some(&impossible),
        )];
        let season = season(false, matches);
        assert_eq!(summary(&season, Basis::NonPenalty).goals_covered, 0);
    }

    #[test]
    fn abandoned_and_scoreless_matches_are_not_played() {
        let matches = vec![
            played("a", Status::Abandoned, None, None),
            played("b", Status::FullTime, None, None),
            played("c", Status::PreMatch, None, None),
            played("d", Status::FullTime, Some([1, 1]), None),
        ];
        let current = season(true, matches);
        let summary = summary(&current, Basis::All);
        assert_eq!((summary.played, summary.pending), (1, 1));
        assert_eq!(
            summary.exclusions,
            ["invalid_completed_results", "below_minimum_matches"]
        );
        assert!(summary.in_progress());
        assert!(!summary.compares_teams());
        assert_eq!(summary.teams[0].xg_for, None);
    }

    #[test]
    fn a_past_season_with_matches_left_is_incomplete() {
        let matches = vec![
            played("a", Status::PreMatch, None, None),
            played("b", Status::FullTime, Some([1, 0]), None),
        ];
        let past = season(false, matches);
        let summary = summary(&past, Basis::All);
        assert_eq!(
            summary.exclusions,
            [
                "inventory_incomplete",
                "historical_results_incomplete",
                "below_minimum_matches"
            ]
        );
        assert!(!summary.in_progress());
    }
}
