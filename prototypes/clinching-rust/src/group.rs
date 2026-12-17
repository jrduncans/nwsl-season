//! The one hard question everything reduces to: can `need` teams all stay
//! within their budgets?
//!
//! Each pair of chosen teams plays some matches, and every match costs its
//! teams something: `LOSS` to the loser, or `draw` to each. A match against a
//! team outside the group costs nothing, because it can simply be won (or, for
//! elimination, lost).
//!
//! - Clinching: a budget is how many points a rival can drop and still catch
//!   the team. A loss drops 3 and a draw 2.
//! - Elimination: a budget is how many points a rival can gain and still not
//!   pass the team. A win gains 3 and a draw 1. "Loser" reads as "winner".

use std::collections::HashMap;

pub const TEAMS: usize = 16;
const LOSS: i32 = 3;

pub type Matches = [[u8; TEAMS]; TEAMS];
pub type Budgets = [i32; TEAMS];

/// Answers group questions for one set of remaining matches.
pub struct Groups {
    matches: Matches,
    draw: i32,
    memo: HashMap<(u16, u8, [i8; TEAMS]), bool>,
    pub asked: u64,
    pub searched: u64,
}

fn members(set: u16) -> impl Iterator<Item = usize> {
    (0..TEAMS).filter(move |t| set & (1 << t) != 0)
}

impl Groups {
    pub fn new(matches: Matches, draw: i32) -> Self {
        Self {
            matches,
            draw,
            memo: HashMap::new(),
            asked: 0,
            searched: 0,
        }
    }

    fn degree(&self, team: usize, set: u16) -> i32 {
        members(set)
            .map(|other| i32::from(self.matches[team][other]))
            .sum()
    }

    /// Whether some `need` teams with budgets of zero or more can all stay
    /// within them.
    pub fn exists(&mut self, budgets: &Budgets, need: i32) -> bool {
        self.asked += 1;
        let able = (0..TEAMS)
            .filter(|&t| budgets[t] >= 0)
            .fold(0u16, |set, t| set | 1 << t);
        self.choose(able, need, budgets)
    }

    /// `set` is every team still allowed in the group.
    fn choose(&mut self, mut set: u16, mut need: i32, budgets: &Budgets) -> bool {
        // A team that can afford to lose every match within the set is free:
        // it costs the others nothing, so some best group includes it.
        // Removing it may make others free.
        loop {
            if need <= 0 {
                return true;
            }
            if (set.count_ones() as i32) < need {
                return false;
            }
            let Some(free) = members(set).find(|&t| budgets[t] >= LOSS * self.degree(t, set))
            else {
                break;
            };
            set &= !(1 << free);
            need -= 1;
        }
        let mut key = [0i8; TEAMS];
        for t in members(set) {
            key[t] = budgets[t] as i8;
        }
        let key = (set, need as u8, key);
        if let Some(&known) = self.memo.get(&key) {
            return known;
        }
        self.searched += 1;
        let answer = if set.count_ones() as i32 == need {
            self.affordable(set, budgets)
        } else {
            // Some team has to go. Try the most constrained first.
            self.leave_out(set, need, budgets)
        };
        self.memo.insert(key, answer);
        answer
    }

    fn leave_out(&mut self, set: u16, need: i32, budgets: &Budgets) -> bool {
        let mut order: Vec<usize> = members(set).collect();
        order.sort_by_key(|&t| budgets[t] - LOSS * self.degree(t, set));
        order
            .into_iter()
            .any(|t| self.choose(set & !(1 << t), need, budgets))
    }

    /// Whether every team in `set` can stay within its budget at once.
    fn affordable(&self, set: u16, budgets: &Budgets) -> bool {
        let mut pairs = Vec::new();
        for a in members(set) {
            for b in members(set).filter(|&b| b > a) {
                pairs.extend((0..self.matches[a][b]).map(|_| (a, b)));
            }
        }
        // A match costs its two teams at least this much between them.
        let least = LOSS.min(2 * self.draw);
        if members(set).map(|t| budgets[t]).sum::<i32>() < least * pairs.len() as i32 {
            return false;
        }
        pairs.sort_by_key(|&(a, b)| (budgets[a].min(budgets[b]), a, b));
        let mut left = *budgets;
        let mut failed = std::collections::HashSet::new();
        self.assign(&pairs, 0, &mut left, &mut failed)
    }

    fn assign(
        &self,
        pairs: &[(usize, usize)],
        at: usize,
        left: &mut Budgets,
        failed: &mut std::collections::HashSet<(usize, Budgets)>,
    ) -> bool {
        let Some(&(a, b)) = pairs.get(at) else {
            return true;
        };
        if failed.contains(&(at, *left)) {
            return false;
        }
        for (cost_a, cost_b) in [(LOSS, 0), (0, LOSS), (self.draw, self.draw)] {
            if left[a] < cost_a || left[b] < cost_b {
                continue;
            }
            left[a] -= cost_a;
            left[b] -= cost_b;
            let ok = self.assign(pairs, at + 1, left, failed);
            left[a] += cost_a;
            left[b] += cost_b;
            if ok {
                return true;
            }
        }
        failed.insert((at, *left));
        false
    }
}
