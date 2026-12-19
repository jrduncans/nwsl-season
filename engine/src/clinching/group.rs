//! The one hard question everything reduces to: can `need` teams all stay
//! within their budgets?
//!
//! Each pair of chosen teams plays some matches, and every match costs its
//! teams something: 3 to one of them, or the cost of a draw to both. A match
//! against a team outside the group costs nothing, because it can simply be
//! won (to catch the team) or lost (to stay below it).
//!
//! - To catch the team, a budget is how many points a rival can drop and still
//!   get there. A loss drops 3 and a draw 2.
//! - To stay below it, a budget is how many points a rival can gain. A win
//!   gains 3 and a draw 1.

use super::season::{MAX_MATCHES_PER_TEAM, MAX_TEAMS, PerTeam, WIN};
use super::share::Group;
use super::steps::{OutOfSteps, Steps};
use crate::hash::Map;

const _: () = assert!(WIN as usize * MAX_MATCHES_PER_TEAM <= i8::MAX as usize + 1);

/// How many matches each pair of teams has.
pub type Pairs = [[u8; MAX_TEAMS]; MAX_TEAMS];

/// Budgets small enough to matter, for remembering answers by.
type Key = [i8; MAX_TEAMS];

/// A set of teams, one bit each.
pub type Teams = u32;

/// Group questions over one set of matches, and the answers so far.
pub struct Groups {
    matches: Pairs,
    draw: i32,
    known: Map<(Teams, u8, Key), bool>,
}

pub fn members(set: Teams) -> impl Iterator<Item = usize> {
    std::iter::successors(Some(set), |s| Some(s & s.wrapping_sub(1)))
        .take_while(|&s| s != 0)
        .map(|s| s.trailing_zeros() as usize)
}

impl Groups {
    pub fn new(matches: &Pairs, draw: i32) -> Self {
        Self {
            matches: *matches,
            draw,
            known: Map::default(),
        }
    }

    /// Whether some `need` teams with budgets of zero or more can all stay
    /// within them.
    pub fn exists(
        &mut self,
        budgets: &PerTeam,
        need: i32,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        steps.work.questions += 1;
        let able = (0..MAX_TEAMS)
            .filter(|&t| budgets[t] >= 0)
            .fold(0, |set, t| set | 1 << t);
        self.choose(able, need, budgets, steps)
    }

    /// The most a team can spend on its matches within `set`.
    fn exposure(&self, team: usize, set: Teams) -> i32 {
        let matches: i32 = members(set).map(|t| i32::from(self.matches[team][t])).sum();
        WIN * matches
    }

    /// `set` is every team still allowed in the group.
    fn choose(
        &mut self,
        mut set: Teams,
        mut need: i32,
        budgets: &PerTeam,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        steps.take()?;
        // A team that can afford to lose every match within the set is free: it
        // costs the others nothing, so some best group includes it. Counting it
        // and removing it may make others free.
        loop {
            if need <= 0 {
                return Ok(true);
            }
            if (set.count_ones() as i32) < need {
                return Ok(false);
            }
            let Some(free) = members(set).find(|&t| budgets[t] >= self.exposure(t, set)) else {
                break;
            };
            set &= !(1 << free);
            need -= 1;
        }
        let key = (set, need as u8, key(set, budgets));
        if let Some(&known) = self.known.get(&key) {
            steps.work.remembered += 1;
            return Ok(known);
        }
        let answer = if !self.payable(set, need, budgets) {
            false
        } else if set.count_ones() as i32 == need {
            let mut group = Group {
                set,
                draw: self.draw,
                matches: self.matches,
                budgets: *budgets,
            };
            group.affordable(steps)?
        } else {
            self.leave_one_out(set, need, budgets, steps)?
        };
        self.known.insert(key, answer);
        Ok(answer)
    }

    /// Whether any group of `need` from the set could pay for its matches in
    /// total, if its teams pooled their budgets.
    fn payable(&self, set: Teams, need: i32, budgets: &PerTeam) -> bool {
        // A team plays at least its fewest matches against `need - 1` others,
        // and is charged half of each.
        let others = need as usize - 1;
        let mut spare = [0i32; MAX_TEAMS];
        let mut spare_len = 0;
        let mut matches = [0u8; MAX_TEAMS];
        for t in members(set) {
            let mut m_len = 0;
            for other in members(set & !(1 << t)) {
                matches[m_len] = self.matches[t][other];
                m_len += 1;
            }
            matches[..m_len].sort_unstable();
            let fewest: i32 = matches[..others].iter().map(|&n| i32::from(n)).sum();
            spare[spare_len] = 2 * budgets[t] - self.least() * fewest;
            spare_len += 1;
        }
        spare[..spare_len].sort_unstable_by(|a, b| b.cmp(a));
        spare[..need as usize].iter().sum::<i32>() >= 0
    }

    /// A match costs its two teams at least this much between them.
    fn least(&self) -> i32 {
        WIN.min(2 * self.draw)
    }

    /// Some team has to go. Tries the most constrained first.
    fn leave_one_out(
        &mut self,
        set: Teams,
        need: i32,
        budgets: &PerTeam,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        let mut order = [(0i32, 0usize); MAX_TEAMS];
        let mut len = 0;
        for t in members(set) {
            order[len] = (budgets[t] - self.exposure(t, set), t);
            len += 1;
        }
        order[..len].sort_unstable_by_key(|&(slack, _)| slack);
        for &(_, t) in &order[..len] {
            if self.choose(set & !(1 << t), need, budgets, steps)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The budgets of the teams in `set`. Each is below its team's exposure, which
/// the limit on matches per team keeps within range.
fn key(set: Teams, budgets: &PerTeam) -> Key {
    let mut key = [0; MAX_TEAMS];
    for t in members(set) {
        key[t] = budgets[t] as i8;
    }
    key
}
