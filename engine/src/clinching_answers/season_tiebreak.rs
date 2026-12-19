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

/// A rival that can finish level with the target through goals scored.
/// `ahead` and `behind` say whether the target can also finish ahead of it or
/// behind it before head-to-head. Once level, the head-to-head goal difference
/// between the two lies in `[h2h_low, h2h_high]`.
#[derive(Clone, Copy, Debug)]
pub struct LevelRival {
    pub ahead: bool,
    pub behind: bool,
    pub h2h_low: i64,
    pub h2h_high: i64,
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

impl SeasonState {
    /// Compares the target with a rival that cannot finish level with it on
    /// goal difference, wins and goals scored, so head-to-head never applies
    /// (see [`Self::level`] for the others).
    pub fn pair(&self, rival: usize) -> PairVerdict {
        let t = self.target;
        let d_w = i64::from(self.wins[t]) - i64::from(self.wins[rival]);
        let counts = self.pair_counts(rival);
        let d0 = i64::from(self.gd_now[t]) - i64::from(self.gd_now[rival]);
        if counts.only_head_to_head() {
            let (low, high) = counts.head_to_head_margins();
            return head_to_head_only(
                d0,
                d_w,
                i64::from(self.gf_now[t]) - i64::from(self.gf_now[rival]),
                low,
                high,
            );
        }
        let gaps = counts.gains();
        let minimum = if d_w > 0 {
            -d0 // level goal difference, then more wins
        } else {
            -d0 + 1 // a goal-difference gain that finishes strictly ahead
        };
        verdict_of(gaps.any_at_least(minimum), !gaps.all_at_least(minimum))
    }

    /// Reports whether a rival can finish level with the target on goal
    /// difference, wins and goals scored, and if so describes what else can
    /// happen. Wins must already be equal.
    pub fn level(&self, rival: usize) -> Option<LevelRival> {
        let t = self.target;
        if self.wins[t] != self.wins[rival] {
            return None;
        }
        let counts = self.pair_counts(rival);
        let d0 = i64::from(self.gd_now[t]) - i64::from(self.gd_now[rival]);
        let f0 = i64::from(self.gf_now[t]) - i64::from(self.gf_now[rival]);
        let h0 = i64::from(self.h2h_goals[t][rival]) - i64::from(self.h2h_goals[rival][t]);
        let (low, high) = counts.head_to_head_margins();
        if counts.only_head_to_head() {
            // Every gain follows the margin sum m of their matches against each
            // other: goal difference 2m and goals scored m. Level needs one m.
            if d0 != 2 * f0 || -f0 < low || -f0 > high {
                return None;
            }
            let m = -f0;
            return Some(LevelRival {
                ahead: high > m,
                behind: low < m,
                h2h_low: h0 + m,
                h2h_high: h0 + m,
            });
        }
        if !counts.gains().contains(-d0) {
            return None;
        }
        let (h2h_low, h2h_high) = if counts.cw + counts.cl > 0 {
            (h0 + low, h0 + high)
        } else {
            (h0, h0)
        };
        Some(LevelRival {
            ahead: true,
            behind: true,
            h2h_low,
            h2h_high,
        })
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

/// Handles a pair whose only remaining matches are against each other and who
/// cannot finish level. Every gain follows the margin sum `m` of those matches:
/// goal difference `2m` and goals scored `m`. Because `(d0 + 2m, d_w, f0 + m)`
/// is monotonically non-decreasing in `m`, checking `low` and `high` suffices.
fn head_to_head_only(d0: i64, d_w: i64, f0: i64, low: i64, high: i64) -> PairVerdict {
    if low > high {
        return verdict_of(false, false);
    }
    let eval = |m: i64| {
        (d0 + 2 * m)
            .cmp(&0)
            .then_with(|| d_w.cmp(&0))
            .then_with(|| (f0 + m).cmp(&0))
    };
    let ahead = high >= INFINITY || eval(high).is_gt();
    let behind = low <= -INFINITY || !eval(low).is_gt();
    verdict_of(ahead, behind)
}

fn verdict_of(ahead: bool, behind: bool) -> PairVerdict {
    if !ahead {
        PairVerdict::Behind
    } else if !behind {
        PairVerdict::Ahead
    } else {
        PairVerdict::Either
    }
}

impl GainSet {
    fn contains(self, v: i64) -> bool {
        if v < self.low || v > self.high {
            return false;
        }
        self.variable || v % 2 == 0
    }

    fn all_at_least(self, v: i64) -> bool {
        self.low >= v
    }

    fn any_at_least(self, v: i64) -> bool {
        if self.high < v {
            return false;
        }
        if self.variable {
            return true;
        }
        let mut first = v.max(self.low);
        if first % 2 != 0 {
            first += 1;
        }
        first <= self.high
    }
}
