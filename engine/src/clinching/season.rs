//! Reads and checks a request.

use serde::Deserialize;

use crate::league::deducted;
pub use crate::league::{
    MAX_MATCHDAY, MAX_MATCHES_PER_TEAM, MAX_TEAMS, POINTS, PerTeam, Played, WIN,
};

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
    /// Points that the league took from each team. Empty for none.
    #[serde(default)]
    pub deductions: Vec<u32>,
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
        for (i, places) in request.places.iter().enumerate() {
            if request.places[..i].contains(places) {
                return Err(format!("place threshold {places} is repeated"));
            }
        }
        let mut points = deducted(teams, &request.deductions)?.map(|points| -points);
        let mut played = [0; MAX_TEAMS];
        let mut pending = vec![];
        for (at, m) in request.matches.iter().enumerate() {
            if m.home >= teams || m.away >= teams || m.home == m.away {
                return Err(format!("match {at} has teams {} and {}", m.home, m.away));
            }
            played[m.home] += 1;
            played[m.away] += 1;
            if played[m.home] > MAX_MATCHES_PER_TEAM {
                return Err(format!(
                    "team {} has over {MAX_MATCHES_PER_TEAM} matches",
                    m.home
                ));
            }
            if played[m.away] > MAX_MATCHES_PER_TEAM {
                return Err(format!(
                    "team {} has over {MAX_MATCHES_PER_TEAM} matches",
                    m.away
                ));
            }
            if let Some(result) = m.result {
                let (home, away) = result.points();
                points[m.home] += home;
                points[m.away] += away;
            } else {
                pending.push(at);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> Request {
        Request {
            teams: 2,
            matches: vec![Match {
                home: 0,
                away: 1,
                result: None,
            }],
            team: 0,
            places: vec![1],
            eliminations: vec![1],
            matchday: vec![0],
            deductions: vec![],
        }
    }

    #[test]
    fn season_rejects_invalid_requests() {
        assert!(Season::new(&valid()).is_ok());

        let mut bad = valid();
        bad.teams = 1;
        assert!(Season::new(&bad).is_err());

        let mut bad = valid();
        bad.team = 2;
        assert!(Season::new(&bad).is_err());

        let mut bad = valid();
        bad.places = vec![1, 1];
        assert!(Season::new(&bad).is_err());

        let mut bad = valid();
        bad.matches[0].away = 0;
        assert!(Season::new(&bad).is_err());

        let mut bad = valid();
        bad.matches = vec![
            Match {
                home: 0,
                away: 1,
                result: Some(Played::HomeWin),
            };
            MAX_MATCHES_PER_TEAM + 1
        ];
        bad.matchday = vec![];
        assert!(Season::new(&bad).is_err());

        let mut bad = valid();
        bad.matchday = vec![0, 0];
        assert!(Season::new(&bad).is_err());

        let mut bad = valid();
        bad.matches[0].result = Some(Played::Draw);
        assert!(Season::new(&bad).is_err());

        for deductions in [vec![3], vec![0, 121]] {
            let bad = Request {
                deductions,
                ..valid()
            };
            assert!(Season::new(&bad).is_err());
        }
    }
}
