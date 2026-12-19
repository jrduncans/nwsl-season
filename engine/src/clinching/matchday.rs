//! What the next matchday can settle for one team.

use serde::Serialize;

use super::group::Pairs;
use super::results::{Diagram, NO, Node, Scenario, YES};
use super::season::{MAX_TEAMS, POINTS, PerTeam, Request, Season, WIN};
use super::status::Rivals;
use super::steps::{OutOfSteps, Steps, Work};

#[derive(Serialize, Clone, Debug)]
pub struct Matchday {
    /// One for each place threshold asked about, in the same order.
    pub outcomes: Vec<MatchdayOutcome>,
    pub work: Work,
}

/// What the matchday's results settle by its end, whatever follows it. Only
/// points count: a result that leaves a tiebreak to decide settles nothing.
#[derive(Serialize, Clone, Default, PartialEq, Eq, Debug)]
pub struct MatchdayOutcome {
    pub places: usize,
    /// Settled before the matchday. The rest of an outcome is then empty. The
    /// fields about elimination are too unless the request asked for it.
    pub already_clinched: bool,
    pub already_eliminated: bool,
    /// Every widest set of results that clinches. Each leaves out no result it
    /// could allow.
    pub clinches: Vec<Scenario>,
    /// How many combinations of results clinch, and how many leave the team
    /// safe on points but for tiebreaks.
    pub clinching_results: u64,
    pub tiebreak_results: u64,
    pub eliminates: Vec<Scenario>,
    /// The calculation reached its step limit, so nothing but the two
    /// `already` fields is known.
    pub stopped: bool,
}

/// What a set of results does for clinching: `NO`, `YES`, or this.
const TIEBREAK: Node = 2;

pub fn matchday(request: &Request) -> Result<Matchday, String> {
    let season = Season::new(request)?;
    let mut steps = Steps::new();
    let mut walk = Walk::new(&season);
    let outcomes = request
        .places
        .iter()
        .map(|&places| {
            steps.renew();
            walk.outcome(places, request.eliminations.contains(&places), &mut steps)
        })
        .collect();
    Ok(Matchday {
        outcomes,
        work: steps.work,
    })
}

struct Walk {
    team: usize,
    teams: usize,
    /// The place threshold being answered for.
    places: usize,
    points: PerTeam,
    matchday: Vec<(usize, usize)>,
    /// Distinct `Rivals` caches for open rival matches after the matchday.
    open: Vec<Rivals>,
    /// Index into `open` for `left` undecided matchday matches (shared when a
    /// matchday match involves `self.team`, since rival pairs don't change).
    open_index: Vec<usize>,
    /// The team's own matches after the matchday, by opponent.
    later: PerTeam,
    later_total: i32,
    diagram: Diagram,
}

/// Which way the matchday's undecided matches go.
#[derive(Clone, Copy, PartialEq)]
enum Undecided {
    BestForTeam,
    WorstForTeam,
}
use Undecided::{BestForTeam, WorstForTeam};

impl Walk {
    fn new(season: &Season) -> Self {
        let request = season.request;
        let mut pairs: Pairs = [[0; MAX_TEAMS]; MAX_TEAMS];
        let mut later = [0; MAX_TEAMS];
        let count = |pairs: &mut Pairs, at: usize| {
            if season.opponent(at).is_none() {
                let (home, away) = season.teams_in(at);
                pairs[home][away] += 1;
                pairs[away][home] += 1;
            }
        };
        for &at in season
            .pending
            .iter()
            .filter(|p| !request.matchday.contains(p))
        {
            if let Some(opponent) = season.opponent(at) {
                later[opponent] += 1;
            }
            count(&mut pairs, at);
        }
        let mut open = vec![Rivals::new(request.team, request.teams, &pairs)];
        let mut open_index = Vec::with_capacity(request.matchday.len() + 1);
        open_index.push(0);
        for &at in request.matchday.iter().rev() {
            if season.opponent(at).is_none() {
                count(&mut pairs, at);
                open.push(Rivals::new(request.team, request.teams, &pairs));
            }
            open_index.push(open.len() - 1);
        }
        let later_total = later.iter().sum();
        Self {
            team: request.team,
            teams: request.teams,
            places: 0,
            points: season.points,
            matchday: request
                .matchday
                .iter()
                .map(|&at| season.teams_in(at))
                .collect(),
            open,
            open_index,
            later,
            later_total,
            diagram: Diagram::default(),
        }
    }

    fn outcome(&mut self, places: usize, eliminations: bool, steps: &mut Steps) -> MatchdayOutcome {
        self.places = places;
        let mut outcome = MatchdayOutcome {
            places,
            ..MatchdayOutcome::default()
        };
        if self.fill(&mut outcome, eliminations, steps).is_err() {
            outcome = MatchdayOutcome {
                places,
                stopped: true,
                ..MatchdayOutcome::default()
            };
        }
        outcome
    }

    fn fill(
        &mut self,
        outcome: &mut MatchdayOutcome,
        eliminations: bool,
        steps: &mut Steps,
    ) -> Result<(), OutOfSteps> {
        let all = self.matchday.len();
        outcome.already_clinched = !self.caught(all, 0, WorstForTeam, steps)?;
        if outcome.already_clinched {
            return Ok(());
        }
        outcome.already_eliminated = eliminations && !self.survives(all, BestForTeam, steps)?;
        if outcome.already_eliminated {
            return Ok(());
        }
        let (clinching, eliminating) =
            self.visit(all, None, (!eliminations).then_some(NO), steps)?;
        outcome.clinching_results = self.diagram.count(clinching, YES, all);
        outcome.tiebreak_results = self.diagram.count(clinching, TIEBREAK, all);
        let clinching = self.diagram.only(clinching, YES);
        outcome.clinches = self.diagram.scenarios(clinching, all, steps)?;
        outcome.eliminates = self.diagram.scenarios(eliminating, all, steps)?;
        Ok(())
    }

    /// Every team's points with the matchday's last `left` matches undecided.
    /// `WorstForTeam` gives its undecided opponents their wins, and leaves the
    /// rivals' own matches open; `BestForTeam` gives the team its wins.
    fn assume(&self, left: usize, undecided: Undecided) -> PerTeam {
        let mut points = self.points;
        for &(home, away) in &self.matchday[self.matchday.len() - left..] {
            if home != self.team && away != self.team {
                continue;
            }
            let winner = match undecided {
                BestForTeam => self.team,
                WorstForTeam => home + away - self.team,
            };
            points[winner] += WIN;
        }
        points
    }

    /// Can enough rivals to keep the team out finish at least `margin` points
    /// past it, if it loses everything after the matchday?
    fn caught(
        &mut self,
        left: usize,
        margin: i32,
        undecided: Undecided,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        let mut points = self.assume(left, undecided);
        let target = points[self.team] + margin;
        for (points, matches) in points.iter_mut().zip(self.later) {
            *points += WIN * matches;
        }
        // At best for the team, its rivals gain nothing from each other.
        let open = if undecided == WorstForTeam {
            self.open_index[left]
        } else {
            0
        };
        self.open[open].can_reach(&points, target, self.places, steps)
    }

    /// Can enough rivals finish with no more than the team's best total, so
    /// that it isn't out on points?
    fn survives(
        &mut self,
        left: usize,
        undecided: Undecided,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        let mut points = self.assume(left, undecided);
        let ceiling = points[self.team] + WIN * self.later_total;
        let open = if undecided == BestForTeam {
            self.open_index[left]
        } else {
            // At worst for the team, both rivals in an undecided match win it.
            for &(home, away) in &self.matchday[self.matchday.len() - left..] {
                if home != self.team && away != self.team {
                    points[home] += WIN;
                    points[away] += WIN;
                }
            }
            0
        };
        self.open[open].can_stay_below(&points, ceiling, self.teams - self.places, steps)
    }

    /// What every completion of the results so far does for the team's
    /// clinching, if they all do the same.
    fn clinching(&mut self, left: usize, steps: &mut Steps) -> Result<Option<Node>, OutOfSteps> {
        if left == 0 {
            return Ok(Some(if self.caught(0, 1, BestForTeam, steps)? {
                NO
            } else if !self.caught(0, 0, WorstForTeam, steps)? {
                YES
            } else {
                TIEBREAK
            }));
        }
        Ok(if self.caught(left, 1, BestForTeam, steps)? {
            Some(NO)
        } else if !self.caught(left, 0, WorstForTeam, steps)? {
            Some(YES)
        } else if self.caught(left, 0, BestForTeam, steps)?
            && !self.caught(left, 1, WorstForTeam, steps)?
        {
            Some(TIEBREAK)
        } else {
            None
        })
    }

    fn eliminating(&mut self, left: usize, steps: &mut Steps) -> Result<Option<Node>, OutOfSteps> {
        if left == 0 {
            return Ok(Some(if self.survives(0, WorstForTeam, steps)? {
                NO
            } else {
                YES
            }));
        }
        Ok(if self.survives(left, WorstForTeam, steps)? {
            Some(NO)
        } else if !self.survives(left, BestForTeam, steps)? {
            Some(YES)
        } else {
            None
        })
    }

    /// Answers for every way the matchday's last `left` matches can end, after
    /// the results already in `points`. An answer that is already settled is
    /// passed down.
    fn visit(
        &mut self,
        left: usize,
        mut clinching: Option<Node>,
        mut eliminating: Option<Node>,
        steps: &mut Steps,
    ) -> Result<(Node, Node), OutOfSteps> {
        steps.take()?;
        steps.work.visited += 1;
        steps.work.visited_complete += u64::from(left == 0);
        if clinching.is_none() {
            clinching = self.clinching(left, steps)?;
        }
        if eliminating.is_none() {
            eliminating = self.eliminating(left, steps)?;
        }
        if let (Some(clinching), Some(eliminating)) = (clinching, eliminating) {
            return Ok((clinching, eliminating));
        }
        let (home, away) = self.matchday[self.matchday.len() - left];
        let mut children = ([NO; 3], [NO; 3]);
        for (r, (home_points, away_points)) in POINTS.into_iter().enumerate() {
            self.points[home] += home_points;
            self.points[away] += away_points;
            let below = self.visit(left - 1, clinching, eliminating, steps);
            // Put back even when stopping: the next outcome starts from here.
            self.points[home] -= home_points;
            self.points[away] -= away_points;
            (children.0[r], children.1[r]) = below?;
        }
        Ok((self.diagram.join(children.0), self.diagram.join(children.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::season::Match;
    use super::*;

    /// Four teams, each with one match on the matchday and one after it.
    fn league() -> Request {
        let pending = |home, away| Match {
            home,
            away,
            result: None,
        };
        Request {
            teams: 4,
            matches: vec![pending(0, 1), pending(2, 3), pending(0, 2), pending(1, 3)],
            team: 0,
            places: vec![2],
            eliminations: vec![2],
            matchday: vec![0, 1],
        }
    }

    #[test]
    fn stopping_reports_only_what_is_settled() {
        let request = league();
        let season = Season::new(&request).unwrap();
        let mut walk = Walk::new(&season);
        let whole = walk.outcome(2, true, &mut Steps::new());
        assert!(!whole.stopped);
        let mut stopped = 0;
        for end in 0.. {
            let cut = walk.outcome(2, true, &mut Steps::at_most(end));
            if !cut.stopped {
                break;
            }
            stopped += 1;
            let nothing = MatchdayOutcome {
                places: 2,
                stopped: true,
                ..MatchdayOutcome::default()
            };
            assert_eq!(cut, nothing);
        }
        assert!(stopped > 0);
        // A stopped calculation leaves nothing behind.
        assert_eq!(walk.outcome(2, true, &mut Steps::new()), whole);
    }
}
