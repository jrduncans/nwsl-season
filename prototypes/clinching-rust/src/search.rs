//! What the next matchday can settle for one team.

use crate::cubes::{self, Cube, Table};
use crate::group::{Budgets, Groups, Matches, TEAMS};
use serde::Deserialize;

#[derive(Deserialize, Clone, Copy)]
pub struct Game {
    pub home: usize,
    pub away: usize,
    /// 0 home win, 1 draw, 2 away win, -1 not played.
    pub result: i8,
    /// Position in the matchday, or -1.
    pub slate: i32,
}

const POINTS: [(i32, i32); 3] = [(3, 0), (1, 1), (0, 3)];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Verdict {
    Clinched,
    Tiebreak,
    Open,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Answer {
    pub state: &'static str,
    pub certified: usize,
    pub unresolved: usize,
    pub clauses: Vec<Cube>,
    pub already_eliminated: bool,
    pub elimination: Vec<Cube>,
}

#[derive(Default, Clone, Copy)]
pub struct Work {
    pub nodes: u64,
    pub asked: u64,
    pub searched: u64,
}

struct Walk<'a> {
    team: usize,
    top_k: i32,
    slate: &'a [(usize, usize)],
    /// Questions over matches after the matchday, and over those plus the
    /// matchday's last `n` matches.
    clinch: Vec<Groups>,
    out: Vec<Groups>,
    /// The team's matches after the matchday, by opponent, and in all.
    later_own: [i32; TEAMS],
    later_own_total: i32,
    degree: Vec<[i32; TEAMS]>,
    verdicts: Vec<Verdict>,
    eliminated: Table,
    nodes: u64,
}

pub fn team(games: &[Game], team: usize, top_k: usize, eliminations: bool) -> (Answer, Work) {
    let mut points = [0i32; TEAMS];
    let mut slate = vec![];
    let mut later: Matches = [[0; TEAMS]; TEAMS];
    let mut later_own = [0; TEAMS];
    for g in games {
        if g.result >= 0 {
            let (home, away) = POINTS[g.result as usize];
            points[g.home] += home;
            points[g.away] += away;
        } else if g.slate >= 0 {
            slate.push((g.slate, (g.home, g.away)));
        } else if g.home == team || g.away == team {
            later_own[g.home + g.away - team] += 1;
        } else {
            later[g.home][g.away] += 1;
            later[g.away][g.home] += 1;
        }
    }
    slate.sort();
    let slate: Vec<(usize, usize)> = slate.into_iter().map(|(_, g)| g).collect();

    // open[n] is the matches between rivals with the matchday's last n open.
    let mut open = vec![later];
    for &(home, away) in slate.iter().rev() {
        let mut next = *open.last().unwrap();
        if home != team && away != team {
            next[home][away] += 1;
            next[away][home] += 1;
        }
        open.push(next);
    }
    let size = 3usize.pow(slate.len() as u32);
    let mut walk = Walk {
        team,
        top_k: top_k as i32,
        slate: &slate,
        clinch: open.iter().map(|m| Groups::new(*m, 2)).collect(),
        out: open.iter().map(|m| Groups::new(*m, 1)).collect(),
        later_own,
        later_own_total: later_own.iter().sum(),
        degree: open
            .iter()
            .map(|m| std::array::from_fn(|t| m[t].iter().map(|&n| i32::from(n)).sum()))
            .collect(),
        verdicts: vec![Verdict::Open; size],
        eliminated: vec![false; size],
        nodes: 0,
    };
    walk.visit(0, 0, &mut points, true, eliminations);

    let all = |v: Verdict| walk.verdicts.iter().all(|&x| x == v);
    let already_eliminated = eliminations && walk.eliminated.iter().all(|&x| x);
    let mut answer = Answer {
        state: "",
        certified: 0,
        unresolved: 0,
        clauses: vec![],
        already_eliminated,
        elimination: vec![],
    };
    if all(Verdict::Clinched) {
        answer.state = "already_clinched";
    } else {
        let certified: Table = walk
            .verdicts
            .iter()
            .map(|&v| v == Verdict::Clinched)
            .collect();
        answer.certified = certified.iter().filter(|&&x| x).count();
        answer.unresolved = walk
            .verdicts
            .iter()
            .filter(|&&v| v == Verdict::Tiebreak)
            .count();
        answer.clauses = cubes::widest(&certified);
        answer.state = match (answer.certified, answer.unresolved) {
            (0, 0) => "cannot_clinch",
            (0, _) => "tiebreak_dependent",
            _ => "can_clinch",
        };
        if !already_eliminated {
            answer.elimination = cubes::widest(&walk.eliminated);
        }
    }
    let groups = || walk.clinch.iter().chain(&walk.out);
    let work = Work {
        nodes: walk.nodes,
        asked: groups().map(|g| g.asked).sum(),
        searched: groups().map(|g| g.searched).sum(),
    };
    (answer, work)
}

impl Walk<'_> {
    /// Can `top_k` rivals finish at least `margin` points past the team, with
    /// the team losing everything still open after the matchday?
    ///
    /// `kind` says how to treat the matchday's undecided matches: as bad as
    /// possible for the team, or as good.
    fn caught(&mut self, points: &[i32; TEAMS], left: usize, margin: i32, worst: bool) -> bool {
        let (own, slate_own) = self.undecided_own(left);
        let open = if worst { left } else { 0 };
        let target = points[self.team] + if worst { 0 } else { 3 * own } + margin;
        let mut budgets: Budgets = [-1; TEAMS];
        for t in (0..TEAMS).filter(|&t| t != self.team) {
            let from_team = self.later_own[t] + if worst { slate_own[t] } else { 0 };
            budgets[t] = points[t] + 3 * from_team + 3 * self.degree[open][t] - target;
        }
        self.clinch[open].exists(&budgets, self.top_k)
    }

    /// Can few enough rivals finish above the team's best possible total, so
    /// that it stays in? `worst` and not are as for `caught`.
    fn survives(&mut self, points: &[i32; TEAMS], left: usize, worst: bool) -> bool {
        let (own, slate_own) = self.undecided_own(left);
        let open = if worst { 0 } else { left };
        let ceiling =
            points[self.team] + 3 * self.later_own_total + if worst { 0 } else { 3 * own };
        let mut budgets: Budgets = [-1; TEAMS];
        for t in (0..TEAMS).filter(|&t| t != self.team) {
            // The worst case hands every undecided match to both its teams.
            let gained = if worst {
                3 * (self.degree[left][t] - self.degree[0][t] + slate_own[t])
            } else {
                0
            };
            budgets[t] = ceiling - points[t] - gained;
        }
        self.out[open].exists(&budgets, TEAMS as i32 - self.top_k)
    }

    /// The team's own undecided matches in the matchday: how many, and by opponent.
    fn undecided_own(&self, left: usize) -> (i32, [i32; TEAMS]) {
        let mut by = [0; TEAMS];
        let mut own = 0;
        for &(home, away) in &self.slate[self.slate.len() - left..] {
            if home == self.team || away == self.team {
                own += 1;
                by[home + away - self.team] += 1;
            }
        }
        (own, by)
    }

    /// Settles every set of results that starts with those already chosen.
    /// `first` is where they start in the tables.
    fn visit(
        &mut self,
        depth: usize,
        first: usize,
        points: &mut [i32; TEAMS],
        mut clinching: bool,
        mut eliminating: bool,
    ) {
        self.nodes += 1;
        let left = self.slate.len() - depth;
        let span = 3usize.pow(left as u32);
        if clinching {
            let settled = if self.caught(points, left, 1, false) {
                Some(Verdict::Open)
            } else if !self.caught(points, left, 0, true) {
                Some(Verdict::Clinched)
            } else if self.caught(points, left, 0, false) && !self.caught(points, left, 1, true) {
                Some(Verdict::Tiebreak)
            } else {
                None
            };
            if let Some(verdict) = settled {
                self.verdicts[first..first + span].fill(verdict);
                clinching = false;
            }
        }
        if eliminating {
            if self.survives(points, left, true) {
                eliminating = false;
            } else if !self.survives(points, left, false) {
                self.eliminated[first..first + span].fill(true);
                eliminating = false;
            }
        }
        if !clinching && !eliminating {
            return;
        }
        let (home, away) = self.slate[depth];
        for (r, (home_points, away_points)) in POINTS.into_iter().enumerate() {
            points[home] += home_points;
            points[away] += away_points;
            self.visit(
                depth + 1,
                first + r * span / 3,
                points,
                clinching,
                eliminating,
            );
            points[home] -= home_points;
            points[away] -= away_points;
        }
    }
}
