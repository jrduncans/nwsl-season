//! Reads and checks a request, and plays its remaining matches.

use serde::{Deserialize, Serialize};

use crate::league::{MAX_MATCHES_PER_TEAM, MAX_TEAMS, Played, deducted};

use super::bracket::BracketRequest;
use super::random::Random;
use super::scores::Scores;
use super::table::{Game, NO_MATCHES, PairGames, Record, Table, deduction, record};
use super::unsure::Unsure;

const MAX_GOALS: i32 = 99;
const MAX_EXPECTED_GOALS: f64 = 20.0;
/// A call can't be interrupted, so it must end by itself.
const MAX_ITERATIONS: usize = 2_000_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub home: usize,
    pub away: usize,
    /// Goals by the home and away team, for a match already played.
    pub score: Option<[i32; 2]>,
    /// The goals each is expected to score, for a match still to play.
    pub expected: Option<[f64; 2]>,
    /// A visitor's result for a match still to play.
    pub assumed: Option<Played>,
}

/// Teams, matches and bracket slots are numbered from 0, and seeds from 1.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub teams: usize,
    pub matches: Vec<Match>,
    pub playoff_places: usize,
    pub iterations: usize,
    pub seed: u64,
    /// Missing to leave out the playoffs.
    pub bracket: Option<BracketRequest>,
    /// First-round seed pairs to count each team's opponents under. Empty to
    /// leave that out.
    #[serde(default)]
    pub seed_pairs: Vec<[usize; 2]>,
    /// Points that the league took from each team. Empty for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deductions: Vec<u32>,
    /// How unsure the model is of each team: the standard deviation of the logarithm of its
    /// attack, and of its defense. Empty for a model that takes them as certain. With a
    /// bracket, it needs [`BracketRequest::strengths`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spread: Vec<f64>,
}

/// A checked request, and the scores of one run of it.
pub struct Season {
    pub teams: usize,
    /// Every match. Those in `pending` have the current run's scores.
    pub games: Vec<Game>,
    pairs: PairGames,
    pending: Pending,
    /// Each team's record from the matches already played, less any deduction.
    played: [Record; MAX_TEAMS],
    /// The same with the current run's scores.
    pub records: [Record; MAX_TEAMS],
    /// Each team's strengths in the current run, if the model is unsure of them.
    pub unsure: Option<Unsure>,
}

/// The matches still to play, with what each kind of model needs to draw them.
enum Pending {
    Sure(Vec<PendingSure>),
    Unsure(Vec<PendingUnsure>),
}

struct PendingSure {
    at: usize,
    scores: Scores,
}

struct PendingUnsure {
    at: usize,
    expected: [f32; 2],
    assumed: Option<Played>,
}

impl Season {
    pub fn new(request: &Request) -> Result<Self, String> {
        let teams = request.teams;
        if !(2..=MAX_TEAMS).contains(&teams) {
            return Err(format!("{teams} teams; expected 2 to {MAX_TEAMS}"));
        }
        let places = request.playoff_places;
        if !(1..=teams).contains(&places) {
            return Err(format!("{places} playoff places among {teams} teams"));
        }
        if !(1..=MAX_ITERATIONS).contains(&request.iterations) {
            return Err(format!(
                "{} iterations; expected 1 to {MAX_ITERATIONS}",
                request.iterations
            ));
        }
        let max_matches = teams * MAX_MATCHES_PER_TEAM / 2;
        if request.matches.len() > max_matches {
            return Err(format!(
                "{} matches; expected at most {max_matches}",
                request.matches.len()
            ));
        }
        let unsure = Unsure::new(teams, &request.spread)?;
        let pending = if unsure.is_some() {
            Pending::Unsure(vec![])
        } else {
            Pending::Sure(vec![])
        };
        let mut season = Self {
            teams,
            games: Vec::with_capacity(request.matches.len()),
            pairs: PairGames::new(&[]),
            pending,
            played: [NO_MATCHES; MAX_TEAMS],
            records: [NO_MATCHES; MAX_TEAMS],
            unsure,
        };
        let deducted = deducted(teams, &request.deductions)?;
        for (played, points) in season.played.iter_mut().zip(deducted) {
            *played -= deduction(points);
        }
        let mut matches = [0; MAX_TEAMS];
        for (at, m) in request.matches.iter().enumerate() {
            if m.home >= teams || m.away >= teams || m.home == m.away {
                return Err(format!("match {at} has teams {} and {}", m.home, m.away));
            }
            matches[m.home] += 1;
            matches[m.away] += 1;
            if matches[m.home] > MAX_MATCHES_PER_TEAM {
                return Err(format!(
                    "team {} has over {MAX_MATCHES_PER_TEAM} matches",
                    m.home
                ));
            }
            if matches[m.away] > MAX_MATCHES_PER_TEAM {
                return Err(format!(
                    "team {} has over {MAX_MATCHES_PER_TEAM} matches",
                    m.away
                ));
            }
            let goals = season.goals(at, m)?;
            season.games.push(Game {
                home: m.home,
                away: m.away,
                goals,
            });
        }
        season.pairs = PairGames::new(&season.games);
        season.records = season.played;
        Ok(season)
    }

    /// Adds a match's score to the records, or the match to those pending.
    fn goals(&mut self, at: usize, m: &Match) -> Result<[i32; 2], String> {
        match (m.score, m.expected) {
            (Some([home, away]), None) if m.assumed.is_none() => {
                if [home, away].iter().any(|g| !(0..=MAX_GOALS).contains(g)) {
                    return Err(format!("match {at} has the score {home}-{away}"));
                }
                self.played[m.home] += record(home, away);
                self.played[m.away] += record(away, home);
                Ok([home, away])
            }
            (None, Some(expected)) => {
                if expected
                    .iter()
                    .any(|e| !(0.0..=MAX_EXPECTED_GOALS).contains(e))
                {
                    return Err(format!("match {at} expects {expected:?} goals"));
                }
                match &mut self.pending {
                    Pending::Sure(pending) => {
                        let scores = Scores::new(expected, m.assumed)
                            .ok_or_else(|| format!("match {at} can't have its assumed result"))?;
                        pending.push(PendingSure { at, scores });
                    }
                    Pending::Unsure(pending) => {
                        if !can_have(expected, m.assumed) {
                            return Err(format!("match {at} can't have its assumed result"));
                        }
                        pending.push(PendingUnsure {
                            at,
                            expected: expected.map(|goals| goals as f32),
                            assumed: m.assumed,
                        });
                    }
                }
                Ok([0, 0])
            }
            _ => Err(format!("match {at} needs either a score or expected goals")),
        }
    }

    pub fn has_pending(&self) -> bool {
        match &self.pending {
            Pending::Sure(pending) => !pending.is_empty(),
            Pending::Unsure(pending) => !pending.is_empty(),
        }
    }

    pub fn pending_games(&self) -> impl Iterator<Item = usize> + '_ {
        let (sure, unsure) = match &self.pending {
            Pending::Sure(pending) => (pending.as_slice(), &[][..]),
            Pending::Unsure(pending) => (&[][..], pending.as_slice()),
        };
        sure.iter()
            .map(|pending| pending.at)
            .chain(unsure.iter().map(|pending| pending.at))
    }

    /// Draws each team's strengths for a run, if the model is unsure of them.
    pub fn draw_strengths(&mut self, random: &mut Random) {
        if let Some(unsure) = &mut self.unsure {
            unsure.draw(random);
        }
    }

    /// Draws a score for every match still to play.
    pub fn play(&mut self, random: &mut Random) {
        self.records = self.played;
        match &self.pending {
            Pending::Sure(pending) => {
                for pending in pending {
                    let score = pending.scores.draw(random);
                    let game = &mut self.games[pending.at];
                    game.goals = score.goals.map(i32::from);
                    self.records[game.home] += score.records[0];
                    self.records[game.away] += score.records[1];
                }
            }
            Pending::Unsure(_) => self.play_unsure(random),
        }
    }

    /// The same for a model that is unsure of its teams. On its own, it doesn't slow down
    /// the others.
    #[inline(never)]
    fn play_unsure(&mut self, random: &mut Random) {
        self.draw_strengths(random);
        let (Some(unsure), Pending::Unsure(pending)) = (&self.unsure, &self.pending) else {
            return;
        };
        for pending in pending {
            let game = &mut self.games[pending.at];
            let teams = [game.home, game.away];
            let (goals, records) = unsure.play(teams, pending.expected, pending.assumed, random);
            game.goals = goals;
            self.records[game.home] += records[0];
            self.records[game.away] += records[1];
        }
    }

    pub fn rank(&self, table: &mut Table) {
        table.rank(&self.records[..self.teams], &self.games, &self.pairs);
    }
}

/// Whether an unplayed match can have the assumed result.
fn can_have(expected: [f64; 2], assumed: Option<Played>) -> bool {
    match assumed {
        Some(Played::HomeWin) => expected[0] > 0.0,
        Some(Played::AwayWin) => expected[1] > 0.0,
        Some(Played::Draw) | None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_played_match_with_assumed_and_oversized_schedule() {
        let bad_assumed = Request {
            spread: vec![],
            teams: 2,
            matches: vec![Match {
                home: 0,
                away: 1,
                score: Some([1, 0]),
                expected: None,
                assumed: Some(Played::HomeWin),
            }],
            playoff_places: 1,
            iterations: 10,
            seed: 1,
            bracket: None,
            seed_pairs: vec![],
            deductions: vec![],
        };
        assert!(Season::new(&bad_assumed).is_err());

        let too_many = Request {
            matches: vec![
                Match {
                    home: 0,
                    away: 1,
                    score: Some([1, 0]),
                    expected: None,
                    assumed: None,
                };
                MAX_MATCHES_PER_TEAM + 1
            ],
            ..bad_assumed
        };
        assert!(Season::new(&too_many).is_err());

        let impossible_assumed = Request {
            spread: vec![0.2; 2],
            matches: vec![Match {
                home: 0,
                away: 1,
                score: None,
                expected: Some([0.0, 1.0]),
                assumed: Some(Played::HomeWin),
            }],
            ..too_many
        };
        assert!(Season::new(&impossible_assumed).is_err());
    }
}
