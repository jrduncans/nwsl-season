//! Season state: completed totals and remaining matches whose results can be
//! fixed and cleared during the search.

use crate::league::{MAX_MATCHES_PER_TEAM, MAX_TEAMS, Played, deducted};

use super::Request;

/// Bounds the remaining matches. Two matchdays of a 16-team league is 16
/// matches; postponements add a few.
const MAX_SEASON_FIXTURES: usize = 84;
/// Bounds total matches and completed-match goals to prevent `i32` overflow.
const MAX_SEASON_MATCHES: usize = MAX_TEAMS * MAX_MATCHES_PER_TEAM;
const MAX_COMPLETED_GOALS: i32 = 1_000;

/// A remaining match, pointing back to its index in `Request::matches`.
#[derive(Clone, Copy, Debug)]
pub struct SeasonGame {
    pub match_index: usize,
    pub home: usize,
    pub away: usize,
}

/// The season so far plus the remaining results fixed while answers are worked
/// out.
pub struct SeasonState {
    pub target: usize,
    pub teams: usize,
    /// Remaining matches in the request's order, and each one's fixed result.
    pub games: Vec<SeasonGame>,
    pub outcome: Vec<Option<Played>>,
    /// Points and wins include completed matches and fixed results, and points what the
    /// league took.
    pub points: Vec<i32>,
    pub wins: Vec<i32>,
    /// Completed-match totals.
    pub gd_now: Vec<i32>,
    pub gf_now: Vec<i32>,
    /// Completed-match points `a` earned against `b`.
    pub h2h_points: Vec<Vec<i32>>,
    /// Completed-match goals `a` scored against `b`.
    pub h2h_goals: Vec<Vec<i32>>,
    /// Indices into `games` for each team's remaining matches, in request order.
    pub team_games: Vec<Vec<usize>>,
}

impl SeasonState {
    pub fn new(request: &Request) -> Result<Self, String> {
        let n = request.teams;
        if !(1..=MAX_TEAMS).contains(&n) {
            return Err(format!("{n} teams; expected 1 to {MAX_TEAMS}"));
        }
        if request.team >= n {
            return Err(format!("team {} of {n}", request.team));
        }
        let deducted = deducted(n, &request.deductions)?;
        let mut s = Self {
            target: request.team,
            teams: n,
            games: Vec::new(),
            outcome: Vec::new(),
            points: deducted[..n].iter().map(|points| -points).collect(),
            wins: vec![0; n],
            gd_now: vec![0; n],
            gf_now: vec![0; n],
            h2h_points: vec![vec![0; n]; n],
            h2h_goals: vec![vec![0; n]; n],
            team_games: vec![Vec::new(); n],
        };
        if request.matches.len() > MAX_SEASON_MATCHES {
            return Err(format!("too many matches: {}", request.matches.len()));
        }
        for (at, m) in request.matches.iter().enumerate() {
            if m.home >= n || m.away >= n || m.home == m.away {
                return Err(format!(
                    "match {at} has unknown teams {} and {}",
                    m.home, m.away
                ));
            }
            match (m.score, m.assumed) {
                (Some([home_score, away_score]), None) => {
                    if home_score < 0 || away_score < 0 {
                        return Err(format!(
                            "match {at} has negative score {home_score}-{away_score}"
                        ));
                    }
                    if home_score > MAX_COMPLETED_GOALS || away_score > MAX_COMPLETED_GOALS {
                        return Err(format!(
                            "match {at} has score over {MAX_COMPLETED_GOALS}: {home_score}-{away_score}"
                        ));
                    }
                    s.add_completed(m.home, m.away, home_score, away_score);
                }
                (Some(_), Some(_)) => {
                    return Err(format!(
                        "completed match {at} cannot have an assumed result"
                    ));
                }
                (None, _) => {
                    let idx = s.games.len();
                    s.team_games[m.home].push(idx);
                    s.team_games[m.away].push(idx);
                    s.games.push(SeasonGame {
                        match_index: at,
                        home: m.home,
                        away: m.away,
                    });
                    s.outcome.push(None);
                }
            }
        }
        if s.games.len() > MAX_SEASON_FIXTURES {
            return Err(format!("too many remaining matches: {}", s.games.len()));
        }
        Ok(s)
    }

    fn add_completed(&mut self, home: usize, away: usize, home_score: i32, away_score: i32) {
        self.gd_now[home] += home_score - away_score;
        self.gd_now[away] += away_score - home_score;
        self.gf_now[home] += home_score;
        self.gf_now[away] += away_score;
        let (home_points, away_points) = match home_score.cmp(&away_score) {
            std::cmp::Ordering::Greater => {
                self.wins[home] += 1;
                (3, 0)
            }
            std::cmp::Ordering::Less => {
                self.wins[away] += 1;
                (0, 3)
            }
            std::cmp::Ordering::Equal => (1, 1),
        };
        self.points[home] += home_points;
        self.points[away] += away_points;
        self.h2h_points[home][away] += home_points;
        self.h2h_points[away][home] += away_points;
        self.h2h_goals[home][away] += home_score;
        self.h2h_goals[away][home] += away_score;
    }

    pub fn set(&mut self, index: usize, outcome: Played) {
        self.outcome[index] = Some(outcome);
        self.apply_outcome(self.games[index], outcome, 1);
    }

    pub fn clear(&mut self, index: usize) {
        if let Some(outcome) = self.outcome[index].take() {
            self.apply_outcome(self.games[index], outcome, -1);
        }
    }

    fn apply_outcome(&mut self, game: SeasonGame, outcome: Played, sign: i32) {
        match outcome {
            Played::HomeWin => {
                self.points[game.home] += 3 * sign;
                self.wins[game.home] += sign;
            }
            Played::Draw => {
                self.points[game.home] += sign;
                self.points[game.away] += sign;
            }
            Played::AwayWin => {
                self.points[game.away] += 3 * sign;
                self.wins[game.away] += sign;
            }
        }
    }

    /// Points `team` earned against `opponent` in completed matches and fixed
    /// outcomes.
    pub fn head_to_head_points(&self, team: usize, opponent: usize) -> i32 {
        let mut points = self.h2h_points[team][opponent];
        for &index in &self.team_games[team] {
            let game = self.games[index];
            if (game.home == opponent || game.away == opponent)
                && let Some(outcome) = self.outcome[index]
            {
                points += outcome.points_for(game.home == team);
            }
        }
        points
    }
}

/// Returns 1 for a win, 0 for a draw and -1 for a loss by `team`.
pub fn team_result(game: SeasonGame, outcome: Played, team: usize) -> i32 {
    outcome.result_for(game.home == team)
}
