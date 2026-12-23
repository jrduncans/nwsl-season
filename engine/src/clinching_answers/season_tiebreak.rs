//! Pairwise tiebreak feasibility over every possible scoreline with both teams'
//! results fixed.

use super::season::{SeasonState, team_result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PairVerdict {
    Behind,
    Ahead,
    /// The scores decide.
    Either,
}

/// Stands in for an unbounded margin. Sums of a few of them stay far from
/// overflow and compare correctly with any real goal count.
const INFINITY: i64 = 1 << 40;

/// How the target can finish against a rival before head-to-head, over every
/// scoreline: ahead of it, behind it, or level on goal difference, wins and
/// goals scored. When they finish level, `level` bounds the head-to-head goal
/// difference between the two, and every value within the bounds can happen.
#[derive(Clone, Copy, Debug)]
pub struct PairOrders {
    pub ahead: bool,
    pub behind: bool,
    pub level: Option<(i64, i64)>,
}

/// Tallies the target's and a rival's fixed remaining results: the target's
/// other matches (`a`), the rival's other matches (`b`) and their matches
/// against each other (`c`), as wins, losses and draws from the target's or
/// rival's side.
#[derive(Clone, Copy, Default, Debug)]
pub struct PairCounts {
    pub aw: i32,
    pub al: i32,
    pub ad: i32,
    pub bw: i32,
    pub bl: i32,
    pub bd: i32,
    pub cw: i32,
    pub cl: i32,
    pub cd: i32,
}

/// Feasible goal-difference gains: every integer in `[low, high]`, or only the
/// even ones when just head-to-head margins vary.
#[derive(Clone, Copy, Debug)]
struct GainSet {
    variable: bool,
    low: i64,
    high: i64,
}

/// Every sum of the target's margins against the rival from `low` to `high`.
#[derive(Clone, Copy, Debug)]
struct Margins {
    low: i64,
    high: i64,
}

impl SeasonState {
    /// Compares the target with a rival, with both teams' results fixed.
    pub fn pair(&self, rival: usize) -> PairOrders {
        let t = self.target;
        let counts = self.pair_counts(rival);
        let gd = i64::from(self.gd_now[t]) - i64::from(self.gd_now[rival]);
        let goals = i64::from(self.gf_now[t]) - i64::from(self.gf_now[rival]);
        let h2h = i64::from(self.h2h_goals[t][rival]) - i64::from(self.h2h_goals[rival][t]);
        let gains = counts.gains();
        let level_gd = counts.level_margins(gd);
        let wins = self.wins[t].cmp(&self.wins[rival]);
        // Level on goal difference and wins, goals scored decide.
        let on_goals = |margins: Margins| wins.is_eq() && !margins.is_empty();
        PairOrders {
            ahead: gains.any_above(-gd)
                || (wins.is_gt() && !level_gd.is_empty())
                || on_goals(level_gd.and(counts.margins_scoring_at_least(gd, 1 - goals))),
            behind: gains.any_below(-gd)
                || (wins.is_lt() && !level_gd.is_empty())
                || on_goals(level_gd.and(counts.margins_scoring_at_most(gd, -1 - goals))),
            level: Some(
                level_gd
                    .and(counts.margins_scoring_at_least(gd, -goals))
                    .and(counts.margins_scoring_at_most(gd, -goals)),
            )
            .filter(|&margins| on_goals(margins))
            .map(|margins| (h2h + margins.low, h2h + margins.high)),
        }
    }

    pub fn pair_counts(&self, rival: usize) -> PairCounts {
        let t = self.target;
        let mut c = PairCounts::default();
        for &index in &self.team_games[t] {
            let game = self.games[index];
            let Some(outcome) = self.outcome[index] else {
                continue;
            };
            let result = team_result(game, outcome, t);
            if game.home == rival || game.away == rival {
                match result {
                    1 => c.cw += 1,
                    -1 => c.cl += 1,
                    _ => c.cd += 1,
                }
            } else {
                match result {
                    1 => c.aw += 1,
                    -1 => c.al += 1,
                    _ => c.ad += 1,
                }
            }
        }
        for &index in &self.team_games[rival] {
            let game = self.games[index];
            if game.home == t || game.away == t {
                continue;
            }
            let Some(outcome) = self.outcome[index] else {
                continue;
            };
            match team_result(game, outcome, rival) {
                1 => c.bw += 1,
                -1 => c.bl += 1,
                _ => c.bd += 1,
            }
        }
        c
    }
}

impl PairCounts {
    /// Reports whether the pair's only remaining matches are against each other.
    pub fn only_head_to_head(self) -> bool {
        self.aw + self.al + self.ad + self.bw + self.bl + self.bd == 0
    }

    /// Bounds the sum of the target's margins against the rival.
    fn head_to_head_margins(self) -> (i64, i64) {
        let low = if self.cl > 0 {
            -INFINITY
        } else {
            i64::from(self.cw)
        };
        let high = if self.cw > 0 {
            INFINITY
        } else {
            i64::from(-self.cl)
        };
        (low, high)
    }

    /// Bounds the target's margins in its other matches minus the rival's in
    /// theirs; the sum is fixed at 0 when all of them are draws.
    fn other_margins(self) -> (i64, i64, bool) {
        let low = if self.al > 0 || self.bw > 0 {
            -INFINITY
        } else {
            i64::from(self.aw + self.bl)
        };
        let high = if self.aw > 0 || self.bl > 0 {
            INFINITY
        } else {
            i64::from(-self.al - self.bw)
        };
        (low, high, self.aw + self.al + self.bw + self.bl > 0)
    }

    /// The head-to-head margins that can leave the two level on goal
    /// difference, when the target is `gd` ahead now.
    fn level_margins(self, gd: i64) -> Margins {
        let (low, high) = self.head_to_head_margins();
        let (lo_ab, hi_ab, _) = self.other_margins();
        // The other matches must gain `-gd - 2m`.
        Margins { low, high }.and(Margins {
            low: -(gd + hi_ab).div_euclid(2),
            high: (-gd - lo_ab).div_euclid(2),
        })
    }

    /// Of the margins that leave the two level on goal difference, those where
    /// the target can gain at most `gain` on the rival in goals scored.
    ///
    /// A rival with other matches can score any number in them, whatever its
    /// margins. Otherwise the target gains the head-to-head margin `m` and its
    /// goals in its other matches, whose margins add up to `-gd - 2m`. There it
    /// scores at least once in each win, and at least that sum and the margins
    /// of its losses, which are at least one each.
    fn margins_scoring_at_most(self, gd: i64, gain: i64) -> Margins {
        if self.bw + self.bl + self.bd > 0 {
            return Margins::ANY;
        }
        Margins {
            low: i64::from(self.al) - gd - gain,
            high: gain - i64::from(self.aw),
        }
    }

    /// Like [`Self::margins_scoring_at_most`], for a gain of at least `gain`:
    /// the same from the rival's side.
    fn margins_scoring_at_least(self, gd: i64, gain: i64) -> Margins {
        if self.aw + self.al + self.ad > 0 {
            return Margins::ANY;
        }
        Margins {
            low: gain + i64::from(self.bw),
            high: -gd - gain - i64::from(self.bl),
        }
    }

    /// The set of feasible goal-difference gains for the target.
    fn gains(self) -> GainSet {
        let (lo_c, hi_c) = self.head_to_head_margins();
        let (lo_ab, hi_ab, variable) = self.other_margins();
        if variable {
            GainSet {
                variable: true,
                low: lo_ab + 2 * lo_c,
                high: hi_ab + 2 * hi_c,
            }
        } else {
            GainSet {
                variable: false,
                low: 2 * lo_c,
                high: 2 * hi_c,
            }
        }
    }
}

impl Margins {
    const ANY: Self = Self {
        low: -INFINITY,
        high: INFINITY,
    };

    fn and(self, other: Self) -> Self {
        Self {
            low: self.low.max(other.low),
            high: self.high.min(other.high),
        }
    }

    fn is_empty(self) -> bool {
        self.low > self.high
    }
}

impl GainSet {
    // Only one step past `v` can miss a set of even numbers.
    fn any_above(self, v: i64) -> bool {
        let step = if self.variable || v % 2 != 0 { 1 } else { 2 };
        self.high >= v + step
    }

    fn any_below(self, v: i64) -> bool {
        let step = if self.variable || v % 2 != 0 { 1 } else { 2 };
        self.low <= v - step
    }
}
