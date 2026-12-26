//! One-line clinching answers and exact finishes for the rest of the season.
//!
//! [`season`] tracks completed and fixed results, [`season_tiebreak`] compares
//! one pair of teams over every scoreline, [`tiebreak`] decides which tiebreaks
//! an answer states or assumes against the score record, and [`solver`] finds
//! the shortest flat list of rivals for every season outcome and exact finish.
//! `docs/clinching-logic-guide.md` explains the rules.

mod season;
mod season_tiebreak;
mod solver;
mod tiebreak;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::clinching::Played;
use crate::web::is_default;

/// How many rivals a season-outcome answer may list.
pub const MAX_ANSWER_RIVALS: usize = 3;
/// How many conditions on other teams an exact finish may have.
pub const MAX_FINISH_RIVALS: usize = 3;

/// One match of a season. Teams are numbered from 0 in team-ID order.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub home: usize,
    pub away: usize,
    /// Goals by the home and away team, for a match already played.
    pub score: Option<[i32; 2]>,
    /// An assumed result for a match still to play.
    pub assumed: Option<Played>,
}

/// The most lopsided result and the most goals by one team in past matches.
/// Zero leaves every tiebreak that could go either way as a condition.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct ScoreRecord {
    #[serde(default, skip_serializing_if = "is_default")]
    pub margin: i32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub goals: i32,
}

/// The share of simulated seasons in which the target finished in `place`
/// (zero outside the playoffs) against `opponent` with `own` as its results
/// in its un-assumed remaining matches, in the request's match order.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct FinishShare {
    pub place: usize,
    pub opponent: Option<usize>,
    #[serde(default)]
    pub own: Vec<Played>,
    pub share: f64,
}

/// One team's question for the rest of the season.
///
/// Teams are numbered from 0 in team-ID order, and unplayed matches are in
/// kickoff order with ties broken by match ID.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub teams: usize,
    pub matches: Vec<Match>,
    pub team: usize,
    /// The place threshold of each season outcome to answer for.
    #[serde(default)]
    pub achievements: Vec<usize>,
    /// How many exact finishes to answer, from first.
    #[serde(default)]
    pub places: usize,
    #[serde(default)]
    pub record: ScoreRecord,
    /// Points that the league took from each team. Empty for none.
    #[serde(default)]
    pub deductions: Vec<u32>,
    /// Answers season outcomes with no limit on rivals, and adds `misses`.
    #[serde(default)]
    pub complete: bool,
    /// Simulated finishes under the same assumed results. Missing leaves every
    /// chance unset.
    #[serde(default)]
    pub finishes: Option<Vec<FinishShare>>,
}

/// Everything a team's clinching page says about its results.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Answers {
    pub team: usize,
    /// Indices in `request.matches` of the team's un-assumed remaining matches.
    pub games: Vec<usize>,
    pub lines: Vec<LineAnswer>,
    pub finishes: Vec<FinishAnswer>,
}

/// Whether a season outcome is already decided without any score assumption.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum LineState {
    Clinched,
    Impossible,
    Open,
}

/// One season outcome, with a row for each of the team's own results.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct LineAnswer {
    pub top_k: usize,
    pub state: LineState,
    pub chance: Option<f64>,
    pub rows: Vec<AnswerRow>,
    /// What rules the outcome out, populated only for `complete` requests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub misses: Option<Vec<AnswerRow>>,
}

/// One exact finish that is still possible.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct FinishAnswer {
    pub place: usize,
    pub chance: Option<f64>,
    pub opponents: Vec<OpponentShare>,
    pub rows: Vec<AnswerRow>,
    pub rare: Vec<AnswerRow>,
}

/// A first-round opponent's chance given the finish.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct OpponentShare {
    pub team: usize,
    pub share: f64,
}

/// The answer for one or more sets of own results that earn the same points
/// and have the same answer.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct AnswerRow {
    pub own: Vec<Vec<Played>>,
    pub chance: Option<f64>,
    pub answer: Answer,
}

/// The shape of an answer.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
pub enum AnswerKind {
    Yes,
    No,
    Needs,
    Many,
}

/// Whether the team gets the outcome, and the rivals that decide it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Answer {
    pub kind: AnswerKind,
    pub need: usize,
    pub rivals: Vec<RivalLimit>,
    pub matter: usize,
    pub assumed: Vec<AssumedTiebreak>,
}

/// One rival's limit: finishing behind the team (at most `points`) or ahead
/// (at least `points`) from `games`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RivalLimit {
    pub rival: usize,
    pub games: Vec<usize>,
    pub ahead: bool,
    pub points: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiebreak: Option<Tiebreak>,
}

/// A tiebreak order taken for granted because the other takes a scoreline
/// outside the record.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
pub struct AssumedTiebreak {
    pub rival: usize,
    pub games: Vec<usize>,
    pub points: i32,
    pub team_ahead: bool,
    pub past: bool,
    pub tiebreak: Tiebreak,
}

/// The tiebreaker that separates two teams level on points and goal difference.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum LevelRule {
    Wins,
    Goals,
    HeadToHead,
    /// Their remaining matches cannot leave them level on goal difference
    /// (for example, an odd goal-difference gap with only head-to-head left).
    NeverLevel,
}

/// The two teams' results (1 win, 0 draw or no match, -1 loss) when neither
/// has more than one match left. `shared` means they play each other.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SingleMatch {
    pub shared: bool,
    pub own: i32,
    pub rival: i32,
}

/// What separates the team from a rival level with it on points, as the goal
/// difference the rival gains on the team over both teams' remaining matches.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Tiebreak {
    pub gain: i32,
    pub team_goal_difference: i32,
    pub rival_goal_difference: i32,
    pub team_goals: i32,
    pub rival_goals: i32,
    pub rule: LevelRule,
    pub undecided: bool,
    pub head_to_head: i32,
    pub goals_only: bool,
    pub fewest_goals: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub single: Option<SingleMatch>,
}

impl Tiebreak {
    /// The gain that leaves the two teams level on goal difference.
    pub fn level_gain(self) -> i32 {
        self.team_goal_difference - self.rival_goal_difference
    }

    /// The most the rival can outscore the team by with the team still ahead,
    /// when `goals_only` is true.
    pub fn goals_margin(self) -> i32 {
        if self.head_to_head > 0 {
            self.team_goals - self.rival_goals
        } else {
            self.team_goals - self.rival_goals - 1
        }
    }
}

/// Works out what the target team needs for each season outcome and exact
/// finish, exact over every combination of remaining results.
pub fn answer(request: &Request) -> Result<Answers, String> {
    solver::answer(request)
}
