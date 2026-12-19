//! Whether a team has clinched already, and what it clinches by winning.

use serde::Serialize;

use super::group::{Groups, Pairs};
use super::season::{MAX_TEAMS, PerTeam, Request, Season, WIN};
use super::steps::{OutOfSteps, Steps, Work};

#[derive(Serialize, Clone, Debug)]
pub struct Status {
    /// One for each place threshold asked about, in the same order.
    pub outcomes: Vec<StatusOutcome>,
    pub work: Work,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Clinched {
    Clinched,
    /// Enough rivals can finish on more points.
    NotClinched,
    /// Enough rivals can finish level on points, but not all ahead.
    Tiebreak,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct StatusOutcome {
    pub places: usize,
    pub status: Clinched,
    /// If the team loses every remaining match: the rivals already sure to
    /// have more points, and those that could each reach as many.
    pub ahead: usize,
    pub within_reach: usize,
    /// Only for a team that has not clinched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub without_help: Option<WithoutHelp>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case", tag = "kind", content = "wins")]
pub enum WithoutHelp {
    /// Winning this many of its next matches clinches.
    Wins(usize),
    /// Winning out isn't enough.
    Impossible,
    /// Winning out leaves it to a tiebreak.
    Tiebreak,
}

/// The matches between a team's rivals that are still open, and the questions
/// about them.
pub struct Rivals {
    team: usize,
    teams: usize,
    matches: PerTeam,
    catch: Groups,
    stay: Groups,
}

impl Rivals {
    pub fn new(team: usize, teams: usize, pairs: &Pairs) -> Self {
        Self {
            team,
            teams,
            matches: std::array::from_fn(|t| pairs[t].iter().map(|&n| i32::from(n)).sum()),
            catch: Groups::new(pairs, 2),
            stay: Groups::new(pairs, 1),
        }
    }

    /// Each rival's points if it won every open match. `points` are what it
    /// has without them.
    fn best(&self, points: &PerTeam, t: usize) -> i32 {
        points[t] + WIN * self.matches[t]
    }

    /// A budget for each rival. Below zero keeps out the team itself, and the
    /// unused room in `PerTeam`.
    fn budgets(&self, budget: impl Fn(usize) -> i32) -> PerTeam {
        std::array::from_fn(|t| {
            if t < self.teams && t != self.team {
                budget(t)
            } else {
                -1
            }
        })
    }

    /// Can `need` rivals all finish with `target` points or more?
    pub fn can_reach(
        &mut self,
        points: &PerTeam,
        target: i32,
        need: usize,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        let budgets = self.budgets(|t| self.best(points, t) - target);
        self.catch.exists(&budgets, need as i32, steps)
    }

    /// Can `need` rivals all finish with `ceiling` points or fewer?
    pub fn can_stay_below(
        &mut self,
        points: &PerTeam,
        ceiling: i32,
        need: usize,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        let budgets = self.budgets(|t| ceiling - points[t]);
        self.stay.exists(&budgets, need as i32, steps)
    }
}

pub fn status(request: &Request) -> Result<Status, String> {
    let season = Season::new(request)?;
    let mut steps = Steps::new();
    let mut check = Check::new(&season);
    let outcomes = request
        .places
        .iter()
        .map(|&places| {
            steps.renew();
            check.outcome(places, &mut steps)
        })
        .collect::<Result<_, _>>()
        .map_err(|OutOfSteps| format!("stopped after {} steps", steps.work.steps))?;
    Ok(Status {
        outcomes,
        work: steps.work,
    })
}

struct Check {
    team: usize,
    teams: usize,
    points: PerTeam,
    /// The opponents in the team's own remaining matches, in kickoff order.
    opponents: Vec<usize>,
    rivals: Rivals,
}

impl Check {
    fn new(season: &Season) -> Self {
        let mut pairs: Pairs = [[0; MAX_TEAMS]; MAX_TEAMS];
        let mut opponents = vec![];
        for &at in &season.pending {
            if let Some(opponent) = season.opponent(at) {
                opponents.push(opponent);
            } else {
                let (home, away) = season.teams_in(at);
                pairs[home][away] += 1;
                pairs[away][home] += 1;
            }
        }
        Self {
            team: season.request.team,
            teams: season.request.teams,
            points: season.points,
            opponents,
            rivals: Rivals::new(season.request.team, season.request.teams, &pairs),
        }
    }

    /// Every team's points if this team wins its next `wins` matches and loses
    /// the rest, before any other match.
    fn after(&self, wins: usize) -> PerTeam {
        let mut points = self.points;
        points[self.team] += WIN * wins as i32;
        for &opponent in &self.opponents[wins..] {
            points[opponent] += WIN;
        }
        points
    }

    fn clinched(
        &mut self,
        wins: usize,
        places: usize,
        steps: &mut Steps,
    ) -> Result<Clinched, OutOfSteps> {
        let points = self.after(wins);
        self.clinched_from(&points, places, steps)
    }

    fn clinched_from(
        &mut self,
        points: &PerTeam,
        places: usize,
        steps: &mut Steps,
    ) -> Result<Clinched, OutOfSteps> {
        let own = points[self.team];
        Ok(if self.rivals.can_reach(points, own + 1, places, steps)? {
            Clinched::NotClinched
        } else if self.rivals.can_reach(points, own, places, steps)? {
            Clinched::Tiebreak
        } else {
            Clinched::Clinched
        })
    }

    fn outcome(&mut self, places: usize, steps: &mut Steps) -> Result<StatusOutcome, OutOfSteps> {
        let points = self.after(0);
        let own = points[self.team];
        let rivals = || (0..self.teams).filter(|&t| t != self.team);
        let ahead = rivals().filter(|&t| points[t] > own).count();
        let within_reach = rivals()
            .filter(|&t| self.rivals.best(&points, t) >= own)
            .count();
        let status = if ahead >= places {
            Clinched::NotClinched
        } else if within_reach < places {
            Clinched::Clinched
        } else {
            self.clinched_from(&points, places, steps)?
        };
        let without_help = match status {
            Clinched::NotClinched => Some(self.without_help(places, steps)?),
            _ => None,
        };
        Ok(StatusOutcome {
            places,
            status,
            ahead,
            within_reach,
            without_help,
        })
    }

    fn without_help(
        &mut self,
        places: usize,
        steps: &mut Steps,
    ) -> Result<WithoutHelp, OutOfSteps> {
        match self.clinched(self.opponents.len(), places, steps)? {
            Clinched::NotClinched => return Ok(WithoutHelp::Impossible),
            Clinched::Tiebreak => return Ok(WithoutHelp::Tiebreak),
            Clinched::Clinched => {}
        }
        // One more win never hurts, so the fewest that clinch can be halved to.
        let (mut too_few, mut enough) = (0, self.opponents.len());
        while too_few + 1 < enough {
            let wins = usize::midpoint(too_few, enough);
            let points = self.after(wins);
            let own = points[self.team];
            if self.rivals.can_reach(&points, own, places, steps)? {
                too_few = wins;
            } else {
                enough = wins;
            }
        }
        Ok(WithoutHelp::Wins(enough))
    }
}
