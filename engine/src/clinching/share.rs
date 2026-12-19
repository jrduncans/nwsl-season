//! Whether the teams of one group can all stay within their budgets.
//!
//! Every match costs its two teams something: `WIN` to one of them, or the cost
//! of a draw to both. Think of each match as two halves to bear. A team bears
//! both when it loses (or wins, whichever costs it), and one for a draw. Without
//! the budgets, sharing out halves is a flow problem, which is quick to solve.
//! So solve that with the most halves each team could bear by itself. If that
//! is impossible, so is the real question. If the solution fits the budgets,
//! the answer is yes. In between, fix the result of one match and try again.

use super::group::{Pairs, Teams, members};
use super::season::{MAX_TEAMS, PerTeam, WIN};
use super::steps::{OutOfSteps, Steps};

/// `halves[a][b]` is how many halves `a` bears of its matches with `b`.
type Halves = [[i32; MAX_TEAMS]; MAX_TEAMS];

#[derive(Clone)]
pub struct Group {
    pub set: Teams,
    /// What a draw costs each team.
    pub draw: i32,
    pub matches: Pairs,
    pub budgets: PerTeam,
}

impl Group {
    pub fn affordable(&mut self, steps: &mut Steps) -> Result<bool, OutOfSteps> {
        steps.take()?;
        let Some(mut halves) = self.share_out(steps)? else {
            return Ok(false);
        };
        let Some(over) = self.settle(&mut halves, steps)? else {
            return Ok(true);
        };
        let drawn = |&other: &usize| halves[over][other] % 2 == 1;
        let borne = |&other: &usize| halves[over][other] > 0;
        let other = members(self.set)
            .find(drawn)
            .or_else(|| members(self.set).find(borne))
            .expect("a team over its budget bears something");
        self.matches[over][other] -= 1;
        self.matches[other][over] -= 1;
        let before = self.budgets;
        for (cost, others) in [(0, WIN), (self.draw, self.draw), (WIN, 0)] {
            self.budgets[over] = before[over] - cost;
            self.budgets[other] = before[other] - others;
            if self.budgets[over] >= 0 && self.budgets[other] >= 0 && self.affordable(steps)? {
                return Ok(true);
            }
        }
        self.budgets = before;
        self.matches[over][other] += 1;
        self.matches[other][over] += 1;
        Ok(false)
    }

    fn draws_are_dear(&self) -> bool {
        2 * self.draw > WIN
    }

    /// The most halves a team could bear if it had its choice of results.
    fn room(&self, team: usize) -> i32 {
        let budget = self.budgets[team];
        let matches: i32 = members(self.set)
            .map(|other| i32::from(self.matches[team][other]))
            .sum();
        if self.draws_are_dear() {
            // Whole matches, and a draw if enough is left over.
            2 * (budget / WIN) + i32::from(budget % WIN >= self.draw)
        } else {
            let draw_cap = self.draw * matches;
            if budget <= draw_cap {
                budget / self.draw
            } else {
                // Draws, some of which have to become whole matches.
                matches + (budget - draw_cap) / (WIN - self.draw)
            }
        }
    }

    /// What a team pays for bearing `halves` of its matches with another, with
    /// as few draws as that allows if draws are dear and as many if not.
    fn cost(&self, team: usize, other: usize, halves: i32) -> i32 {
        let matches = i32::from(self.matches[team][other]);
        let draws = if self.draws_are_dear() {
            halves % 2
        } else {
            matches - (halves - matches).abs()
        };
        WIN * (halves - draws) / 2 + self.draw * draws
    }

    /// Shares out every half with no team over its room, if that is possible.
    fn share_out(&self, steps: &mut Steps) -> Result<Option<Halves>, OutOfSteps> {
        let mut room: PerTeam = [0; MAX_TEAMS];
        for t in members(self.set) {
            room[t] = self.room(t);
        }
        let mut halves = [[0; MAX_TEAMS]; MAX_TEAMS];
        for a in members(self.set) {
            for b in members(self.set).filter(|&b| b > a) {
                let all = 2 * i32::from(self.matches[a][b]);
                halves[a][b] = room[a].clamp(0, all);
                halves[b][a] = all - halves[a][b];
                room[a] -= halves[a][b];
                room[b] -= halves[b][a];
            }
        }
        for over in members(self.set) {
            while room[over] < 0 {
                steps.take()?;
                // Find a chain of teams to pass some on along, to one with room.
                let mut from = [None; MAX_TEAMS];
                let mut seen = 1 << over;
                let mut queue = [0usize; MAX_TEAMS];
                queue[0] = over;
                let mut head = 0;
                let mut tail = 1;
                let end = loop {
                    if head == tail {
                        return Ok(None);
                    }
                    let a = queue[head];
                    if room[a] > 0 {
                        break a;
                    }
                    head += 1;
                    for b in members(self.set & !seen) {
                        if halves[a][b] > 0 {
                            seen |= 1 << b;
                            from[b] = Some(a);
                            queue[tail] = b;
                            tail += 1;
                        }
                    }
                };
                let chain = || std::iter::successors(Some(end), |&b| from[b]);
                let links = || chain().skip(1).zip(chain());
                let most = links()
                    .map(|(a, b)| halves[a][b])
                    .fold(room[end].min(-room[over]), i32::min);
                for (a, b) in links() {
                    halves[a][b] -= most;
                    halves[b][a] += most;
                }
                room[over] += most;
                room[end] -= most;
            }
        }
        Ok(Some(halves))
    }

    /// How far each team is over its budget.
    fn over(&self, halves: &Halves) -> PerTeam {
        let mut over = [0; MAX_TEAMS];
        for t in members(self.set) {
            let cost: i32 = members(self.set)
                .map(|other| self.cost(t, other, halves[t][other]))
                .sum();
            over[t] = cost - self.budgets[t];
        }
        over
    }

    /// Brings teams within their budgets, by having one that is over pass a
    /// half along a chain of teams that can each take it. Returns a team that
    /// is still over when that no longer helps.
    fn settle(&self, halves: &mut Halves, steps: &mut Steps) -> Result<Option<usize>, OutOfSteps> {
        let total = |over: &PerTeam| over.iter().map(|&o| o.max(0)).sum::<i32>();
        let mut over = self.over(halves);
        loop {
            let mut stuck = None;
            let mut moved = false;
            for start in members(self.set) {
                if over[start] <= 0 {
                    continue;
                }
                stuck = Some(start);
                steps.take()?;
                let Some(chain) = self.chain(halves, &over, start) else {
                    continue;
                };
                for pair in chain.windows(2) {
                    halves[pair[0]][pair[1]] -= 1;
                    halves[pair[1]][pair[0]] += 1;
                }
                // A chain through one team twice may cost it more than either
                // part seemed to.
                let after = self.over(halves);
                if total(&after) < total(&over) {
                    over = after;
                    moved = true;
                } else {
                    for pair in chain.windows(2) {
                        halves[pair[0]][pair[1]] += 1;
                        halves[pair[1]][pair[0]] -= 1;
                    }
                }
            }
            if !moved {
                return Ok(stuck);
            }
        }
    }

    /// The shortest chain from `start` that can pass on one half, where every
    /// other team stays within its budget.
    fn chain(&self, halves: &Halves, over: &PerTeam, start: usize) -> Option<Vec<usize>> {
        let change = |t: usize, other: usize, by: i32| {
            let had = halves[t][other];
            self.cost(t, other, had + by) - self.cost(t, other, had)
        };
        // Each link of a chain so far: the team it reaches, the place in `links`
        // of the one before, and how far over its budget that puts the team.
        let mut links = vec![(start, None, over[start])];
        let mut seen = [0 as Teams; MAX_TEAMS];
        let mut at = 0;
        while at < links.len() {
            let (a, _, bears) = links[at];
            for b in members(self.set & !(1 << start) & !seen[a]) {
                if halves[a][b] == 0 {
                    continue;
                }
                if a != start && bears + change(a, b, -1) > 0 {
                    continue;
                }
                seen[a] |= 1 << b;
                let bears = over[b] + change(b, a, 1);
                links.push((b, Some(at), bears));
                if bears <= 0 {
                    let back = std::iter::successors(Some(links.len() - 1), |&at| links[at].1);
                    let mut chain: Vec<usize> = back.map(|at| links[at].0).collect();
                    chain.reverse();
                    return Some(chain);
                }
            }
            at += 1;
        }
        None
    }
}
