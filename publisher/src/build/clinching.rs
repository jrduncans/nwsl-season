//! Which season outcomes each team has settled, and what the next matchday can settle.
//! The engine's [`clinching`](nwsl_engine::clinching) does the proving; this gives it
//! the season and reads its answers.
//!
//! Each answer has the evidence behind it, which is more than pages need.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use jiff::{SignedDuration, Timestamp};
use nwsl_engine::clinching::{self, Played, Request, WithoutHelp};
use nwsl_engine::standings::Place;
use serde::Serialize;

use super::{match_list, standings};
use crate::catalog::{League, Size, Stage};
use crate::records::{self, Match, Status};

/// A regular season's answers. Teams are in order of ID, each with one answer for
/// each of the league's outcomes, in its order.
pub struct Clinching<'a> {
    pub statuses: Vec<Standing<'a>>,
    /// None when a match is abandoned, or has a result without a score.
    pub matchday: Option<Matchday<'a>>,
}

/// Whether a team has settled an outcome.
#[derive(Debug, PartialEq, Eq)]
pub struct Standing<'a> {
    pub team: &'a String,
    pub places: usize,
    pub status: Settled,
    pub method: Method,
    pub reason: &'static str,
    /// How many rivals finish ahead, and how many at least level.
    pub ahead: Count,
    pub level: Count,
    pub without_help: NoHelp<'a>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Settled {
    Clinched,
    NotClinched,
    Unresolved,
}

/// How the answer was found.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    CheapBound,
    PointsOptimization,
    AccessibleTiebreak,
    MissingDisciplinaryRule,
    UnprovedScoreTiebreak,
    IncompleteSchedule,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    pub value: usize,
    pub kind: Bound,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Bound {
    Exact,
    LowerBound,
    UpperBound,
}

/// What winning its own matches does for a team that hasn't clinched.
#[derive(Debug, PartialEq, Eq)]
pub struct NoHelp<'a> {
    pub state: NoHelpState,
    /// The matches it has to win, when that's enough.
    pub matches: Vec<&'a String>,
    pub reason: &'static str,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NoHelpState {
    NotApplicable,
    Guaranteed,
    Impossible,
    Unresolved,
}

/// What the next matchday can settle.
pub struct Matchday<'a> {
    /// None when no match is left.
    pub slate: Option<Slate<'a>>,
    /// Whether the slate is the rest of the season. The clinching page then works
    /// out what each result clinches itself, so only eliminations are here.
    pub decision_day: bool,
    /// In the same order as `statuses`.
    pub opportunities: Vec<Opportunity<'a>>,
}

/// The matches of the next matchday.
#[derive(Debug, PartialEq, Eq)]
pub struct Slate<'a> {
    /// In order of kickoff.
    pub matches: Vec<&'a String>,
    /// The matchday, where ASA's numbers can be trusted. Otherwise the slate is
    /// every match in the 120 hours from the next kickoff, until `cutoff`.
    pub matchday: Option<u32>,
    pub starts: Timestamp,
    pub latest: Timestamp,
    pub cutoff: Timestamp,
}

/// What the next matchday can do for a team and an outcome.
#[derive(Debug, PartialEq, Eq)]
pub struct Opportunity<'a> {
    pub team: &'a String,
    pub places: usize,
    pub state: Chance,
    /// Every widest set of results that clinches.
    pub clauses: Vec<Clause<'a>>,
    pub limitation: &'static str,
    /// Combinations of results: all of them, those that clinch, and those that leave
    /// it to a tiebreak.
    pub total: u64,
    pub certified: u64,
    pub unresolved: u64,
    /// Only for the playoffs.
    pub already_eliminated: bool,
    pub eliminations: Vec<Clause<'a>>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Chance {
    AlreadyClinched,
    CanClinch,
    CannotClinch,
    TiebreakDependent,
    Unresolved,
}

/// The results a scenario needs in some of the matchday's matches. A match it
/// doesn't list can end any way.
pub type Clause<'a> = Vec<Condition<'a>>;

#[derive(Debug, PartialEq, Eq)]
pub struct Condition<'a> {
    pub game: &'a String,
    /// The results it allows, home win first: one or two of them.
    pub outcomes: Vec<Played>,
}

const TIEBREAK: &str = "a points-level completion requires an unproved score tiebreak";
const INCOMPLETE: &str = "fixture inventory is incomplete";
const WINS_NOT_ENOUGH: &str =
    "even winning every remaining target fixture does not guarantee the achievement";
const STEP_LIMIT: &str = "the search reached its step limit";
const DECISION_DAY: &str = "decision day: the page works out what each result clinches";

impl<'a> Clinching<'a> {
    /// The answers for a regular season, which has to have a league.
    pub fn new(stage: &Stage, record: &'a records::Stage) -> Result<Self, String> {
        let league = stage.league.as_ref().ok_or("a stage without a table")?;
        let season = Season::new(league, record);
        let statuses = season.statuses(stage, league, record)?;
        let matchday = if season.is_safe() {
            Some(season.matchday(league, &statuses)?)
        } else {
            None
        };
        Ok(Self { statuses, matchday })
    }

    /// Whether a team has clinched an outcome.
    pub fn has_clinched(&self, team: &str, places: usize) -> bool {
        let mut statuses = self.statuses.iter();
        statuses.any(|s| s.team == team && s.places == places && s.status == Settled::Clinched)
    }
}

impl Opportunity<'_> {
    /// Whether the search stopped before it finished, so that scenarios may exist
    /// that it lacks.
    pub fn is_incomplete(&self) -> bool {
        self.limitation == STEP_LIMIT
    }
}

/// Whether the matches left are few enough to answer for the rest of the season:
/// some, over at most two matchdays.
pub fn is_rest_of_season(record: &records::Stage) -> bool {
    let left: Vec<_> = record
        .matches
        .iter()
        .filter(|m| m.status == Status::PreMatch)
        .collect();
    let left: Vec<_> = left.iter().collect();
    !left.is_empty() && matchdays_left(&left) <= 2
}

/// A season as the engine takes it.
struct Season<'a> {
    /// The teams with matches, in order of ID.
    teams: Vec<&'a String>,
    /// Those played, then those to play in order of kickoff.
    matches: Vec<&'a Match>,
    request: Vec<clinching::Match>,
    deductions: Vec<u32>,
    record: &'a records::Stage,
}

impl<'a> Season<'a> {
    fn new(league: &League, record: &'a records::Stage) -> Self {
        let teams: BTreeSet<_> = record
            .matches
            .iter()
            .flat_map(|m| [&m.home, &m.away])
            .collect();
        let teams: Vec<_> = teams.into_iter().collect();
        let (mut left, played): (Vec<_>, Vec<_>) = record
            .matches
            .iter()
            .partition(|m| m.status == Status::PreMatch);
        left.sort_by_key(|m| (m.kickoff, &m.id));
        let matches: Vec<_> = played.into_iter().chain(left).collect();
        let number = |id: &String| teams.binary_search(&id).expect("every team is listed");
        let request = matches
            .iter()
            .map(|m| clinching::Match {
                home: number(&m.home),
                away: number(&m.away),
                result: result(m),
            })
            .collect();
        Self {
            deductions: league.deducted(teams.iter().copied()),
            teams,
            matches,
            request,
            record,
        }
    }

    /// Whether each match either has a result and a score, or is still to play.
    fn is_safe(&self) -> bool {
        self.record.matches.iter().all(|m| match m.status {
            Status::FullTime => m.score.is_some(),
            Status::PreMatch => m.score.is_none(),
            Status::Abandoned => false,
        })
    }

    fn is_finished(&self) -> bool {
        self.request.iter().all(|m| m.result.is_some())
    }

    /// Whether the season has the matches the catalog says it will. Where teams play
    /// each other twice, each has to be at home once.
    fn is_complete(&self, stage: &Stage) -> bool {
        let Size::Even {
            teams,
            matches_each,
            ..
        } = stage.size
        else {
            return false;
        };
        if self.teams.len() != teams || self.matches.len() != teams * matches_each / 2 {
            return false;
        }
        let mut each = vec![0; teams];
        let mut directed = BTreeMap::new();
        for m in &self.request {
            each[m.home] += 1;
            each[m.away] += 1;
            *directed.entry((m.home, m.away)).or_insert(0) += 1;
        }
        if each.iter().any(|&n| n != matches_each) {
            return false;
        }
        matches_each != 2 * (teams - 1)
            || (0..teams).all(|home| {
                (0..teams).all(|away| home == away || directed.get(&(home, away)) == Some(&1))
            })
    }

    fn engine_request(&self, team: usize, places: Vec<usize>) -> Request {
        Request {
            teams: self.teams.len(),
            matches: self.request.clone(),
            team,
            places,
            eliminations: vec![],
            matchday: vec![],
            deductions: self.deductions.clone(),
        }
    }

    fn statuses(
        &self,
        stage: &Stage,
        league: &League,
        record: &'a records::Stage,
    ) -> Result<Vec<Standing<'a>>, String> {
        let places: Vec<_> = league.outcomes.iter().map(|o| o.places).collect();
        if !self.is_complete(stage) || !self.is_safe() {
            let each = self.teams.iter().flat_map(|&team| {
                places.iter().map(move |&places| Standing {
                    team,
                    places,
                    status: Settled::Unresolved,
                    method: Method::IncompleteSchedule,
                    reason: INCOMPLETE,
                    ahead: lower(0),
                    level: lower(0),
                    without_help: NoHelp {
                        state: NoHelpState::Unresolved,
                        matches: vec![],
                        reason: INCOMPLETE,
                    },
                })
            });
            return Ok(each.collect());
        }
        if self.is_finished() {
            let (ids, table) = standings::table(stage, league, record);
            return Ok(self.read_table(&places, &ids, &table));
        }
        let mut out = Vec::with_capacity(self.teams.len() * places.len());
        for (number, &team) in self.teams.iter().enumerate() {
            let answer = clinching::status(&self.engine_request(number, places.clone()))?;
            for outcome in answer.outcomes {
                let mut standing = settle(team, outcome);
                if standing.status == Settled::NotClinched
                    && let Some(without_help) = outcome.without_help
                {
                    standing.without_help = self.no_help(team, without_help);
                }
                out.push(standing);
            }
        }
        Ok(out)
    }

    /// A finished season's answers come from its table.
    fn read_table(
        &self,
        places: &[usize],
        ids: &[&'a String],
        table: &[Place],
    ) -> Vec<Standing<'a>> {
        let mut out = Vec::with_capacity(self.teams.len() * places.len());
        for &team in &self.teams {
            let at = table.iter().position(|p| ids[p.team] == team);
            let at = at.expect("every team is in the table");
            // The teams the rules can't separate from this one, as places.
            let first = table[at].first;
            let last = first + table.iter().filter(|p| p.first == first).count() - 1;
            for &places in places {
                let mut standing = Standing {
                    team,
                    places,
                    status: Settled::Unresolved,
                    method: Method::AccessibleTiebreak,
                    reason: "",
                    ahead: exact(at),
                    level: exact(at),
                    without_help: not_applicable(),
                };
                if table[at].level {
                    standing.ahead = lower(first);
                    standing.level = upper(last);
                    if first >= places {
                        standing.status = Settled::NotClinched;
                    } else if last < places {
                        standing.status = Settled::Clinched;
                    } else {
                        standing.method = Method::MissingDisciplinaryRule;
                        standing.reason = "least disciplinary points are unavailable";
                    }
                } else if at >= places {
                    standing.status = Settled::NotClinched;
                } else {
                    standing.status = Settled::Clinched;
                }
                if standing.status == Settled::NotClinched {
                    standing.without_help = self.no_help(team, WithoutHelp::Impossible);
                }
                out.push(standing);
            }
        }
        out
    }

    /// Names the matches behind the engine's count of a team's own wins.
    fn no_help(&self, team: &String, without_help: WithoutHelp) -> NoHelp<'a> {
        match without_help {
            WithoutHelp::Wins(wins) => {
                let left = self.matches.iter().filter(|m| m.status == Status::PreMatch);
                let own = left.filter(|m| m.home == *team || m.away == *team);
                NoHelp {
                    state: NoHelpState::Guaranteed,
                    matches: own.take(wins).map(|m| &m.id).collect(),
                    reason: "",
                }
            }
            WithoutHelp::Tiebreak => NoHelp {
                state: NoHelpState::Unresolved,
                matches: vec![],
                reason: TIEBREAK,
            },
            WithoutHelp::Impossible => NoHelp {
                state: NoHelpState::Impossible,
                matches: vec![],
                reason: WINS_NOT_ENOUGH,
            },
        }
    }

    fn matchday(&self, league: &League, statuses: &[Standing<'a>]) -> Result<Matchday<'a>, String> {
        let slate = slate(&self.matches);
        let decision_day = slate
            .as_ref()
            .is_some_and(|slate| self.is_decision_day(slate));
        let playoffs = league.playoff_places();
        let total = slate.as_ref().map_or(0, |slate| {
            3_u64.pow(u32::try_from(slate.matches.len()).expect("a matchday is short"))
        });
        let mut out = Vec::with_capacity(statuses.len());
        for (number, team) in statuses.chunk_by(|a, b| a.team == b.team).enumerate() {
            let mut open = vec![];
            for standing in team {
                let mut opportunity = Opportunity {
                    team: standing.team,
                    places: standing.places,
                    state: Chance::Unresolved,
                    clauses: vec![],
                    limitation: "",
                    total,
                    certified: 0,
                    unresolved: 0,
                    already_eliminated: false,
                    eliminations: vec![],
                };
                match (standing.status, &slate) {
                    (Settled::Clinched, _) => {
                        opportunity.state = Chance::AlreadyClinched;
                    }
                    (Settled::Unresolved, _)
                        if standing.method != Method::UnprovedScoreTiebreak =>
                    {
                        opportunity.limitation = if standing.reason.is_empty() {
                            method_name(standing.method)
                        } else {
                            standing.reason
                        };
                    }
                    (_, None) => opportunity.state = Chance::CannotClinch,
                    _ if decision_day => {
                        opportunity.limitation = DECISION_DAY;
                        if standing.places == playoffs {
                            open.push(out.len());
                        }
                    }
                    _ => open.push(out.len()),
                }
                out.push(opportunity);
            }
            let Some(slate) = &slate else { continue };
            if open.is_empty() {
                continue;
            }
            let mut request =
                self.engine_request(number, open.iter().map(|&at| out[at].places).collect());
            if request.places.contains(&playoffs) {
                request.eliminations = vec![playoffs];
            }
            // With no matches to decide, the engine answers only what is already
            // settled.
            if !decision_day {
                request.matchday = slate
                    .matches
                    .iter()
                    .map(|id| {
                        self.matches
                            .iter()
                            .position(|m| m.id == **id)
                            .expect("a match of the season")
                    })
                    .collect();
            }
            let answer = clinching::matchday(&request)?;
            for (at, value) in open.into_iter().zip(answer.outcomes) {
                if value.already_clinched {
                    return Err(format!(
                        "{} has already clinched a top {}, but its status says otherwise",
                        out[at].team, out[at].places
                    ));
                }
                finish(&mut out[at], &value, slate, decision_day);
            }
        }
        Ok(Matchday {
            slate,
            decision_day,
            opportunities: out,
        })
    }

    /// Whether the slate is every match left, and no more than two matchdays are.
    fn is_decision_day(&self, slate: &Slate) -> bool {
        let left: Vec<_> = self
            .matches
            .iter()
            .filter(|m| m.status == Status::PreMatch)
            .collect();
        left.len() == slate.matches.len()
            && left.iter().all(|m| slate.matches.contains(&&m.id))
            && matchdays_left(&left) <= 2
    }
}

/// How a match ended, or None if it's still to play.
fn result(m: &Match) -> Option<Played> {
    let [home, away] = m.score.filter(|_| m.status != Status::PreMatch)?;
    Some(match home.cmp(&away) {
        std::cmp::Ordering::Greater => Played::HomeWin,
        std::cmp::Ordering::Equal => Played::Draw,
        std::cmp::Ordering::Less => Played::AwayWin,
    })
}

/// The engine's answer, with the counts of rivals that back it.
fn settle(team: &String, outcome: clinching::StatusOutcome) -> Standing<'_> {
    let places = outcome.places;
    let mut standing = Standing {
        team,
        places,
        status: Settled::NotClinched,
        method: Method::PointsOptimization,
        reason: "",
        ahead: lower(places),
        level: lower(places),
        without_help: not_applicable(),
    };
    match outcome.status {
        clinching::Clinched::NotClinched => {
            if outcome.ahead >= places {
                standing.method = Method::CheapBound;
                (standing.ahead, standing.level) = (lower(outcome.ahead), lower(outcome.ahead));
            }
        }
        clinching::Clinched::Clinched => {
            standing.status = Settled::Clinched;
            if outcome.within_reach < places {
                standing.method = Method::CheapBound;
                (standing.ahead, standing.level) =
                    (upper(outcome.ahead), upper(outcome.within_reach));
            } else {
                (standing.ahead, standing.level) = (upper(places - 1), upper(places - 1));
            }
        }
        clinching::Clinched::Tiebreak => {
            standing.status = Settled::Unresolved;
            standing.method = Method::UnprovedScoreTiebreak;
            standing.reason = TIEBREAK;
            (standing.ahead, standing.level) = (upper(places - 1), lower(places));
        }
    }
    standing
}

/// Records the engine's answer about a matchday.
fn finish<'a>(
    out: &mut Opportunity<'a>,
    value: &clinching::MatchdayOutcome,
    slate: &Slate<'a>,
    decision_day: bool,
) {
    out.already_eliminated = value.already_eliminated;
    if decision_day && !value.already_eliminated && !value.stopped {
        return; // The page works out the rest.
    }
    (out.state, out.limitation) = if value.stopped {
        (Chance::Unresolved, STEP_LIMIT)
    } else if value.clinching_results > 0 {
        let limitation = if value.tiebreak_results > 0 {
            "additional paths may depend on score or unavailable tiebreak data; no outcome-only path is published"
        } else {
            ""
        };
        (Chance::CanClinch, limitation)
    } else if value.tiebreak_results > 0 {
        (
            Chance::TiebreakDependent,
            "a clinch may depend on score or unavailable tiebreak data; no outcome-only path is published",
        )
    } else {
        (Chance::CannotClinch, "")
    };
    out.certified = value.clinching_results;
    out.unresolved = value.tiebreak_results;
    out.clauses = clauses(&value.clinches, &slate.matches);
    out.eliminations = clauses(&value.eliminates, &slate.matches);
}

const ANY: u8 = 0b111;

/// Scenarios with the fewest conditions first, then those that allow the most
/// combinations of results.
fn clauses<'a>(scenarios: &[Vec<u8>], matches: &[&'a String]) -> Vec<Clause<'a>> {
    let mut rows: Vec<_> = scenarios
        .iter()
        .map(|scenario| {
            let combinations: u32 = scenario
                .iter()
                .map(|allowed| allowed.count_ones())
                .product();
            let clause: Clause = scenario
                .iter()
                .zip(matches)
                .filter(|(allowed, _)| **allowed != ANY)
                .map(|(&allowed, &game)| Condition {
                    game,
                    outcomes: outcomes(allowed),
                })
                .collect();
            let key = key(&clause);
            (clause, combinations, key)
        })
        .collect();
    rows.sort_by(|a, b| (a.0.len(), Reverse(a.1), &a.2).cmp(&(b.0.len(), Reverse(b.1), &b.2)));
    rows.into_iter().map(|(clause, ..)| clause).collect()
}

fn outcomes(allowed: u8) -> Vec<Played> {
    let each = [Played::HomeWin, Played::Draw, Played::AwayWin];
    each.into_iter()
        .filter(|&p| allowed & (1 << p as u8) != 0)
        .collect()
}

/// A result's name in data files and keys.
pub fn outcome_name(played: Played) -> &'static str {
    match played {
        Played::HomeWin => "home_win",
        Played::Draw => "draw",
        Played::AwayWin => "away_win",
    }
}

/// Identifies conditions whatever order they're in, to break ties.
fn key(clause: &Clause) -> String {
    let mut parts: Vec<_> = clause
        .iter()
        .map(|c| {
            let names: Vec<_> = c.outcomes.iter().map(|&p| outcome_name(p)).collect();
            format!("{}={}", c.game, names.join("|"))
        })
        .collect();
    parts.sort();
    parts.join(";")
}

fn method_name(method: Method) -> &'static str {
    match method {
        Method::CheapBound => "cheap_bound",
        Method::PointsOptimization => "points_optimization",
        Method::AccessibleTiebreak => "accessible_tiebreak",
        Method::MissingDisciplinaryRule => "missing_disciplinary_rule",
        Method::UnprovedScoreTiebreak => "unproved_score_tiebreak",
        Method::IncompleteSchedule => "incomplete_schedule",
    }
}

/// The next matchday's matches, from the matches in the order `Season` keeps them. If
/// the matchday has no number, or other matches are played during it, they are every
/// match in the five days from the next kickoff instead. Postponed matches without a
/// new date are left out, unless no others are left. None if no match is left.
fn slate<'a>(matches: &[&'a Match]) -> Option<Slate<'a>> {
    let latest = matches
        .iter()
        .filter(|m| m.status == Status::FullTime)
        .map(|m| m.kickoff)
        .max();
    let (postponed, dated): (Vec<&&Match>, Vec<&&Match>) = matches
        .iter()
        .filter(|m| m.status == Status::PreMatch)
        .partition(|m| match_list::is_postponed(m.kickoff, latest));
    let left = if dated.is_empty() { postponed } else { dated };
    let next = left.first()?;
    let matchday = next.matchday.filter(|&n| n > 0);
    let mut selected: Vec<&&Match> = vec![];
    let mut reliable = false;
    if let Some(number) = matchday {
        let of_it = matches.iter().filter(|m| m.matchday == Some(number));
        let kickoffs = of_it.map(|m| m.kickoff);
        let first = kickoffs.clone().min().expect("the next match is one");
        let last = kickoffs.max().expect("the next match is one");
        selected.extend(left.iter().filter(|m| m.matchday == Some(number)));
        reliable = !left
            .iter()
            .any(|m| m.matchday != Some(number) && first <= m.kickoff && m.kickoff <= last);
    }
    let mut cutoff = None;
    if !reliable {
        let end = next.kickoff + SignedDuration::from_hours(120);
        cutoff = Some(end);
        selected = left.iter().copied().filter(|m| m.kickoff < end).collect();
    }
    selected.sort_by_key(|m| (m.kickoff, &m.id));
    let ids = selected.iter().map(|m| &m.id).collect();
    let starts = selected
        .first()
        .expect("the next match is selected")
        .kickoff;
    let latest = selected.last().expect("the next match is selected").kickoff;
    Some(Slate {
        matches: ids,
        matchday: matchday.filter(|_| reliable),
        starts,
        latest,
        cutoff: cutoff.unwrap_or(latest),
    })
}

/// How many matchdays are left: the number of them, or if a match has none, the most
/// matches any team has left.
fn matchdays_left(left: &[&&Match]) -> usize {
    let numbers: Option<BTreeSet<_>> = left.iter().map(|m| m.matchday.filter(|&n| n > 0)).collect();
    if let Some(numbers) = numbers {
        return numbers.len();
    }
    let mut each: BTreeMap<&String, usize> = BTreeMap::new();
    for m in left {
        *each.entry(&m.home).or_default() += 1;
        *each.entry(&m.away).or_default() += 1;
    }
    each.into_values().max().unwrap_or(0)
}

const fn exact(value: usize) -> Count {
    Count {
        value,
        kind: Bound::Exact,
    }
}

const fn lower(value: usize) -> Count {
    Count {
        value,
        kind: Bound::LowerBound,
    }
}

const fn upper(value: usize) -> Count {
    Count {
        value,
        kind: Bound::UpperBound,
    }
}

const fn not_applicable<'a>() -> NoHelp<'a> {
    NoHelp {
        state: NoHelpState::NotApplicable,
        matches: vec![],
        reason: "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(id: &str, day: i64, matchday: u32, status: Status) -> Match {
        Match {
            id: id.into(),
            kickoff: Timestamp::from_second(day * 24 * 60 * 60).expect("valid day"),
            matchday: Some(matchday),
            home: "a".into(),
            away: "b".into(),
            stadium: None,
            status,
            score: (status == Status::FullTime).then_some([1, 0]),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        }
    }

    #[test]
    fn slate_skips_postponed_matches() {
        let postponed = fixture("postponed", 1, 1, Status::PreMatch);
        let played = fixture("played", 10, 2, Status::FullTime);
        let upcoming = fixture("upcoming", 17, 3, Status::PreMatch);
        let found = slate(&[&played, &postponed, &upcoming]).expect("upcoming slate");
        assert_eq!(found.matchday, Some(3));
        assert_eq!(found.matches, vec![&upcoming.id]);
    }
}
