//! Decides which tiebreaks a line states, assumes against the score record, or
//! leaves out.

use std::cmp::Ordering;

use crate::league::Played;

use super::season::SeasonState;
use super::season_tiebreak::{PairCounts, PairVerdict};
use super::{LevelRule, ScoreRecord, SingleMatch, Tiebreak};

/// How the target and one rival are ordered if they finish level on points.
/// An assumed verdict is the only one that scorelines within the record give;
/// `past` marks that a bigger gain, and not only a level one, gives the other.
#[derive(Clone, Debug)]
pub struct TiebreakOrder {
    pub rival: usize,
    pub games: Vec<usize>,
    pub verdict: PairVerdict,
    pub assumed: bool,
    pub past: bool,
    pub detail: Tiebreak,
}

/// The orders some scorelines give: the target ahead, the rival ahead, or a tie
/// the cached rules cannot prove either way.
#[derive(Clone, Copy, Default, Debug)]
struct FoundOrders {
    ahead: bool,
    behind: bool,
    unproved: bool,
}

impl FoundOrders {
    fn add(&mut self, other: Self) {
        self.ahead |= other.ahead;
        self.behind |= other.behind;
        self.unproved |= other.unproved;
    }
}

/// How two teams are separated with their results fixed, once level on goal
/// difference. `order` is 0 when scores still decide.
#[derive(Clone, Copy, Debug)]
struct LevelOrder {
    order: i32,
    rule: LevelRule,
    head_to_head: i32,
}

/// The least or most the rival can gain. `open` means no limit.
#[derive(Clone, Copy, Default, Debug)]
struct GainBound {
    at: i32,
    open: bool,
}

impl GainBound {
    /// Widens a bound toward `side` (-1 or 1) to cover `other`.
    fn outer(self, other: Self, side: i32) -> Self {
        if self.open || other.open {
            return Self { at: 0, open: true };
        }
        if side * other.at > side * self.at {
            other
        } else {
            self
        }
    }
}

/// Fixes every set of the rival's free results that leaves it level on points
/// with the target.
pub fn each_level(
    season: &mut SeasonState,
    rival: usize,
    free: &[usize],
    visit: &mut impl FnMut(&SeasonState),
) {
    let need = season.points[season.target] - season.points[rival];
    if need < 0 || need > 3 * free.len() as i32 {
        return;
    }
    if free.is_empty() {
        visit(season);
        return;
    }
    let game = free[0];
    for outcome in [Played::HomeWin, Played::Draw, Played::AwayWin] {
        season.set(game, outcome);
        each_level(season, rival, &free[1..], visit);
        season.clear(game);
    }
}

/// Reports whether the rival can stay level with the target through goals
/// scored, so that head-to-head decides.
pub fn can_finish_level(season: &mut SeasonState, rival: usize, free: &[usize]) -> bool {
    let mut level = false;
    each_level(season, rival, free, &mut |s| {
        if s.level(rival).is_some() {
            level = true;
        }
    });
    level
}

/// Decides the order of two teams level on points. An order that takes a
/// scoreline outside `record` is assumed not to happen.
pub fn tiebreak(
    season: &mut SeasonState,
    record: ScoreRecord,
    rival: usize,
    free: &[usize],
    games: Vec<usize>,
    multiway: bool,
) -> TiebreakOrder {
    let t = season.target;
    let mut out = TiebreakOrder {
        rival,
        games,
        verdict: PairVerdict::Either,
        assumed: false,
        past: false,
        detail: Tiebreak {
            gain: 0,
            team_goal_difference: season.gd_now[t],
            rival_goal_difference: season.gd_now[rival],
            team_goals: season.gf_now[t],
            rival_goals: season.gf_now[rival],
            rule: LevelRule::Wins,
            undecided: false,
            head_to_head: 0,
            goals_only: false,
            fewest_goals: 0,
            single: None,
        },
    };
    let mut possible = FoundOrders::default();
    let mut recorded = FoundOrders::default();
    let mut recorded_level = FoundOrders::default();
    let mut settled = Vec::new();
    let mut low = GainBound::default();
    let mut high = GainBound::default();
    let mut first = true;

    each_level(season, rival, free, &mut |s| {
        let counts = s.pair_counts(rival);
        possible.add(possible_orders(s, rival, multiway));
        settled.push(level_order(s, rival, counts, multiway));
        let (all, level) = recorded_orders(s, record, rival, multiway);
        recorded.add(all);
        recorded_level.add(level);
        let (l, h) = rival_gain(counts);
        if first {
            low = l;
            high = h;
            first = false;
        } else {
            low = low.outer(l, -1);
            high = high.outer(h, 1);
        }
        out.detail.single = single_match(counts);
    });

    if !possible.behind && !possible.unproved {
        out.verdict = PairVerdict::Ahead;
        return out;
    }
    if !possible.ahead && !possible.unproved {
        out.verdict = PairVerdict::Behind;
        return out;
    }
    settle(&mut out.detail, record, &settled, recorded_level, recorded);
    let lead = out.detail.level_gain();
    if !low.open
        && !high.open
        && low.at == lead
        && high.at == lead
        && out.detail.rule == LevelRule::Goals
    {
        out.detail.goals_only = true;
        out.detail.undecided = out.detail.head_to_head == 0;
    }
    if recorded.unproved || recorded.ahead == recorded.behind {
        out
    } else if recorded.ahead {
        out.verdict = PairVerdict::Ahead;
        out.assumed = true;
        out.past = high.open || high.at > lead || (high.at == lead && !out.detail.undecided);
        out
    } else {
        out.verdict = PairVerdict::Behind;
        out.assumed = true;
        out.past = low.open || low.at < lead || (low.at == lead && !out.detail.undecided);
        out
    }
}

fn level_order(
    season: &SeasonState,
    rival: usize,
    counts: PairCounts,
    multiway: bool,
) -> LevelOrder {
    let t = season.target;
    let wins = sign(season.wins[t].cmp(&season.wins[rival]));
    if wins != 0 {
        return LevelOrder {
            order: wins,
            rule: LevelRule::Wins,
            head_to_head: 0,
        };
    }
    let mut out = LevelOrder {
        order: 0,
        rule: LevelRule::Goals,
        head_to_head: 0,
    };
    let goals_now = season.h2h_goals[t][rival] - season.h2h_goals[rival][t];
    if !multiway {
        out.head_to_head = sign(
            season
                .head_to_head_points(t, rival)
                .cmp(&season.head_to_head_points(rival, t)),
        );
        if out.head_to_head == 0 && counts.cw + counts.cl == 0 {
            out.head_to_head = sign(goals_now.cmp(&0));
        }
    }
    if counts.only_head_to_head() {
        // Their margins against each other add twice to goal difference and
        // once to goals scored, so finishing level on one fixes the other.
        // An odd goal-difference gap can never finish level.
        let gap = season.gd_now[rival] - season.gd_now[t];
        if gap % 2 != 0 {
            return LevelOrder {
                order: 1,
                rule: LevelRule::NeverLevel,
                head_to_head: 0,
            };
        }
        let margin = gap / 2;
        let goals = sign((season.gf_now[t] - season.gf_now[rival] + margin).cmp(&0));
        if goals != 0 {
            out.order = goals;
            return out;
        }
        if !multiway && out.head_to_head == 0 {
            out.head_to_head = sign((goals_now + margin).cmp(&0));
        }
        out.order = out.head_to_head;
        out.rule = LevelRule::HeadToHead;
    }
    out
}

/// Sets what happens when the two finish level on goal difference, and so the
/// most the rival can gain with the target still ahead.
fn settle(
    detail: &mut Tiebreak,
    record: ScoreRecord,
    settled: &[LevelOrder],
    recorded_level: FoundOrders,
    recorded: FoundOrders,
) {
    let first = settled[0];
    detail.rule = first.rule;
    detail.head_to_head = first.head_to_head;
    detail.undecided = first.order == 0;
    let mut usual = first.order;
    for &other in &settled[1..] {
        if other.order != first.order {
            detail.undecided = true;
        }
        if other.rule != first.rule {
            detail.rule = LevelRule::Wins; // the sets of results differ in wins
        }
        if other.head_to_head != first.head_to_head {
            detail.head_to_head = 0;
        }
    }
    if detail.undecided {
        let lead = sign(detail.team_goals.cmp(&detail.rival_goals));
        usual = first_nonzero(&[lead, detail.head_to_head, -1]);
        let one_way = !recorded_level.unproved && recorded_level.ahead != recorded_level.behind;
        if one_way && recorded_level.ahead {
            usual = 1;
        } else if one_way {
            usual = -1;
        } else if recorded.ahead && !recorded.behind && !recorded.unproved {
            usual = 1;
        } else if recorded.behind && !recorded.ahead && !recorded.unproved {
            usual = -1;
        }
        // The winner of one match against a beaten rival needs at least this
        // many goals, as the loser may score none.
        if one_way
            && let Some(single) = detail.single
            && !single.shared
            && detail.rule == LevelRule::Goals
            && single.own == -usual
            && single.rival == usual
        {
            let mut need = usual * (detail.team_goals - detail.rival_goals);
            if detail.head_to_head != -usual {
                need += 1;
            }
            if need > record.goals {
                detail.fewest_goals = need;
            }
        }
    }
    detail.gain = detail.level_gain();
    if usual < 0 {
        detail.gain -= 1;
    }
}

/// Bounds what the rival gains on the target over any scores.
fn rival_gain(c: PairCounts) -> (GainBound, GainBound) {
    let up = c.al + c.bw + 2 * c.cl;
    let down = c.aw + c.bl + 2 * c.cw;
    let low = GainBound {
        at: up - down,
        open: down > 0,
    };
    let high = GainBound {
        at: up - down,
        open: up > 0,
    };
    (low, high)
}

/// Gives the two results when neither team has more than one match.
fn single_match(c: PairCounts) -> Option<SingleMatch> {
    let own = c.aw + c.cw - c.al - c.cl;
    let rival = c.bw + c.cl - c.bl - c.cw;
    let shared = c.cw + c.cl + c.cd > 0;
    let mine = c.aw + c.al + c.ad + c.cw + c.cl + c.cd;
    let theirs = c.bw + c.bl + c.bd + c.cw + c.cl + c.cd;
    if mine > 1 || theirs > 1 {
        return None;
    }
    Some(SingleMatch { shared, own, rival })
}

/// Reports which orders some scoreline gives, with both teams' results fixed.
/// A multiway tie leaves head-to-head unproved.
fn possible_orders(season: &SeasonState, rival: usize, multiway: bool) -> FoundOrders {
    let Some(lr) = season.level(rival) else {
        return match season.pair(rival) {
            PairVerdict::Ahead => FoundOrders {
                ahead: true,
                behind: false,
                unproved: false,
            },
            PairVerdict::Behind => FoundOrders {
                ahead: false,
                behind: true,
                unproved: false,
            },
            PairVerdict::Either => FoundOrders {
                ahead: true,
                behind: true,
                unproved: false,
            },
        };
    };
    let points = season.head_to_head_points(season.target, rival)
        - season.head_to_head_points(rival, season.target);
    if multiway {
        return FoundOrders {
            ahead: lr.ahead,
            behind: lr.behind,
            unproved: true,
        };
    }
    if points > 0 {
        return FoundOrders {
            ahead: true,
            behind: lr.behind,
            unproved: false,
        };
    }
    if points < 0 {
        return FoundOrders {
            ahead: lr.ahead,
            behind: true,
            unproved: false,
        };
    }
    FoundOrders {
        ahead: lr.ahead || lr.h2h_high > 0,
        behind: lr.behind || lr.h2h_low < 0,
        unproved: lr.h2h_low <= 0 && lr.h2h_high >= 0,
    }
}

/// Finds every order that scorelines within `record` give with both teams'
/// results fixed, and those where they finish level on goal difference. Without
/// a record it finds none.
///
/// For non-head-to-head matches, every reachable goal-difference gain has a
/// contiguous interval `[min_scored, max_scored]` of reachable goals-scored
/// gains, so a 1D interval DP replaces a 3D `HashSet` Minkowski sum. Head-to-head
/// matches depend only on their total margin sum `m` (`gd += 2m`, `gf += m`,
/// `h2h += m`), which also forms a single contiguous interval.
fn recorded_orders(
    season: &SeasonState,
    record: ScoreRecord,
    rival: usize,
    multiway: bool,
) -> (FoundOrders, FoundOrders) {
    let mut all = FoundOrders::default();
    let mut level = FoundOrders::default();
    if record.margin < 1 || record.goals < 1 {
        return (all, level);
    }
    let max_m = record.margin.min(record.goals);
    let max_g = record.goals;
    let t = season.target;

    // 1D DP over non-H2H goal-difference gain: `dp[d - min_d] = Some((min_s, max_s))`.
    let mut min_d = 0i32;
    let mut dp: Vec<Option<(i32, i32)>> = vec![Some((0, 0))];
    let mut h2h_lo = 0i32;
    let mut h2h_hi = 0i32;

    let games = season.team_games[t].iter().copied().chain(
        season.team_games[rival]
            .iter()
            .copied()
            .filter(|&i| season.games[i].home != t && season.games[i].away != t),
    );
    for index in games {
        let game = season.games[index];
        let Some(fixed) = season.outcome[index] else {
            return (all, level);
        };
        let is_h2h =
            (game.home == t && game.away == rival) || (game.away == t && game.home == rival);
        if is_h2h {
            match fixed.result_for(game.home == t) {
                1 => {
                    h2h_lo += 1;
                    h2h_hi += max_m;
                }
                -1 => {
                    h2h_lo -= max_m;
                    h2h_hi -= 1;
                }
                _ => {}
            }
            continue;
        }
        let is_target = game.home == t || game.away == t;
        let res = if is_target {
            fixed.result_for(game.home == t)
        } else {
            fixed.result_for(game.home == rival)
        };
        (min_d, dp) = step_non_h2h(min_d, &dp, is_target, res, max_m, max_g);
    }

    let diff_base = season.gd_now[t] - season.gd_now[rival];
    let wins_diff = season.wins[t] - season.wins[rival];
    let goals_base = season.gf_now[t] - season.gf_now[rival];
    let h2h_points = season.head_to_head_points(t, rival) - season.head_to_head_points(rival, t);
    let h2h_goals_base = season.h2h_goals[t][rival] - season.h2h_goals[rival][t];

    for (i, slot) in dp.iter().enumerate() {
        let Some((s_lo, s_hi)) = *slot else {
            continue;
        };
        let d_non_h2h = min_d + i as i32;
        for m in h2h_lo..=h2h_hi {
            let difference = diff_base + d_non_h2h + 2 * m;
            if difference != 0 {
                all.add(FoundOrders {
                    ahead: difference > 0,
                    behind: difference < 0,
                    unproved: false,
                });
                continue;
            }
            let found = if wins_diff != 0 {
                FoundOrders {
                    ahead: wins_diff > 0,
                    behind: wins_diff < 0,
                    unproved: false,
                }
            } else {
                let gf_lo = goals_base + m + s_lo;
                let gf_hi = goals_base + m + s_hi;
                let mut found = FoundOrders {
                    ahead: gf_hi > 0,
                    behind: gf_lo < 0,
                    unproved: false,
                };
                if gf_lo <= 0 && gf_hi >= 0 {
                    let lead = if multiway {
                        0
                    } else {
                        first_nonzero(&[h2h_points, h2h_goals_base + m])
                    };
                    found.add(FoundOrders {
                        ahead: lead > 0,
                        behind: lead < 0,
                        unproved: lead == 0,
                    });
                }
                found
            };
            all.add(found);
            level.add(found);
        }
    }
    (all, level)
}

fn step_non_h2h(
    min_d: i32,
    dp: &[Option<(i32, i32)>],
    is_target: bool,
    res: i32,
    max_m: i32,
    max_g: i32,
) -> (i32, Vec<Option<(i32, i32)>>) {
    let (step_lo, step_hi) = match (is_target, res) {
        (true, 1) | (false, -1) => (1, max_m),
        (true, -1) | (false, 1) => (-max_m, -1),
        _ => (0, 0),
    };
    let new_min_d = min_d + step_lo;
    let new_max_d = min_d + dp.len() as i32 - 1 + step_hi;
    let mut next: Vec<Option<(i32, i32)>> = vec![None; (new_max_d - new_min_d + 1) as usize];
    for (i, slot) in dp.iter().enumerate() {
        let Some((s_lo, s_hi)) = *slot else {
            continue;
        };
        let d0 = min_d + i as i32;
        for d in step_lo..=step_hi {
            let (ms_lo, ms_hi) = match (is_target, res) {
                (true, 1) => (d, max_g),
                (true, -1) => (0, max_g + d),
                (true, _) => (0, max_g),
                (false, 1) => (-max_g, d),
                (false, -1) => (-(max_g - d), 0),
                (false, _) => (-max_g, 0),
            };
            let idx = (d0 + d - new_min_d) as usize;
            let lo = s_lo + ms_lo;
            let hi = s_hi + ms_hi;
            next[idx] = Some(match next[idx] {
                Some((cur_lo, cur_hi)) => (cur_lo.min(lo), cur_hi.max(hi)),
                None => (lo, hi),
            });
        }
    }
    (new_min_d, next)
}

fn sign(ord: Ordering) -> i32 {
    match ord {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

fn first_nonzero(values: &[i32]) -> i32 {
    values.iter().copied().find(|&v| v != 0).unwrap_or(0)
}
