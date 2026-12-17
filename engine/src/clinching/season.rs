//! Reads and checks a request.

use serde::{Deserialize, Serialize};

/// Room for the league to grow; it has 16 teams.
pub const MAX_TEAMS: usize = 20;
/// Keeps every points difference within the `i8` that `group` stores.
pub const MAX_MATCHES_PER_TEAM: usize = 40;
/// The widest scenarios pack three bits per match into 64.
pub const MAX_MATCHDAY: usize = 20;

/// A number for each team.
pub type PerTeam = [i32; MAX_TEAMS];

pub const WIN: i32 = 3;

/// The points each result gives the home and away team: home win, draw, away win.
pub const POINTS: [(i32, i32); 3] = [(WIN, 0), (1, 1), (0, WIN)];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Played {
    HomeWin,
    Draw,
    AwayWin,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub home: usize,
    pub away: usize,
    /// Missing for a match still to play.
    pub result: Option<Played>,
}

/// One team's question. Teams and matches are numbered from 0.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub teams: usize,
    /// Every match of the season, in kickoff order.
    pub matches: Vec<Match>,
    pub team: usize,
    /// The place threshold of each season outcome to answer for.
    pub places: Vec<usize>,
    /// The ones to find elimination scenarios for too.
    #[serde(default)]
    pub eliminations: Vec<usize>,
    /// The unplayed matches of the next matchday, by their position in
    /// `matches`. Scenarios list results in this order.
    #[serde(default)]
    pub matchday: Vec<usize>,
}

/// A checked request, with the results so far added up.
pub struct Season<'a> {
    pub request: &'a Request,
    pub points: PerTeam,
    /// Every match still to play, in kickoff order.
    pub pending: Vec<usize>,
}

impl<'a> Season<'a> {
    pub fn new(request: &'a Request) -> Result<Self, String> {
        let teams = request.teams;
        if !(2..=MAX_TEAMS).contains(&teams) {
            return Err(format!("{teams} teams; expected 2 to {MAX_TEAMS}"));
        }
        if request.team >= teams {
            return Err(format!("team {} of {teams}", request.team));
        }
        if let Some(places) = request
            .places
            .iter()
            .chain(&request.eliminations)
            .find(|p| !(1..=teams).contains(p))
        {
            return Err(format!("place threshold {places} among {teams} teams"));
        }
        let mut points = [0; MAX_TEAMS];
        let mut played = [0; MAX_TEAMS];
        let mut pending = vec![];
        for (at, m) in request.matches.iter().enumerate() {
            if m.home >= teams || m.away >= teams || m.home == m.away {
                return Err(format!("match {at} has teams {} and {}", m.home, m.away));
            }
            played[m.home] += 1;
            played[m.away] += 1;
            if let Some(result) = m.result {
                let (home, away) = POINTS[result as usize];
                points[m.home] += home;
                points[m.away] += away;
            } else {
                pending.push(at);
            }
        }
        if let Some(team) = played.iter().position(|&n| n > MAX_MATCHES_PER_TEAM) {
            return Err(format!(
                "team {team} has over {MAX_MATCHES_PER_TEAM} matches"
            ));
        }
        let matchday = &request.matchday;
        if matchday.len() > MAX_MATCHDAY {
            return Err(format!("{} matches in a matchday", matchday.len()));
        }
        for (i, at) in matchday.iter().enumerate() {
            if pending.binary_search(at).is_err() || matchday[..i].contains(at) {
                return Err(format!("matchday match {at} is repeated or not pending"));
            }
        }
        Ok(Self {
            request,
            points,
            pending,
        })
    }

    pub fn teams_in(&self, at: usize) -> (usize, usize) {
        let m = &self.request.matches[at];
        (m.home, m.away)
    }

    /// The team's opponent in a match, if it plays in it.
    pub fn opponent(&self, at: usize) -> Option<usize> {
        let (home, away) = self.teams_in(at);
        match self.request.team {
            t if t == home => Some(away),
            t if t == away => Some(home),
            _ => None,
        }
    }
}
