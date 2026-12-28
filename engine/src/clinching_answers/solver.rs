//! Finds the shortest flat list of rivals for every season outcome and exact
//! finish over every combination of remaining results.

use std::cmp::Ordering;

use crate::hash::{self, Map, Set};
use crate::league::{MAX_TEAMS, Played};
use crate::small_sort::SmallSort;

use super::season::{SeasonState, team_result};
use super::season_tiebreak::PairVerdict;
use super::tiebreak::{TiebreakOrder, can_finish_level, tiebreak};
use super::{
    Answer, AnswerKind, AnswerRow, Answers, AssumedTiebreak, FinishAnswer, LineAnswer, LineState,
    MAX_ANSWER_RIVALS, MAX_FINISH_RIVALS, OpponentShare, Request, RivalLimit,
};

/// Bounds on the matches one team may have left. Answers apply in the last two
/// matchdays, so real slates stay well inside them.
const MAX_ANSWER_OWN_MATCHES: usize = 4;
const MAX_ANSWER_RIVAL_MATCHES: usize = 5;
const MAX_RECORD_GOALS: i32 = 50;

// `AnswerWorld` packs one bit per rival in `u32`, and `State.points` packs
// 4 bits per rival in `u128` (max `3 * MAX_ANSWER_RIVAL_MATCHES` points).
const _: () = assert!(MAX_TEAMS <= 32 && 3 * MAX_ANSWER_RIVAL_MATCHES <= 15);

pub fn answer(request: &Request) -> Result<Answers, String> {
    if request.places > request.teams {
        return Err(format!("invalid number of finishes {}", request.places));
    }
    if request.record.margin < 0
        || request.record.goals < 0
        || request.record.margin > MAX_RECORD_GOALS
        || request.record.goals > MAX_RECORD_GOALS
    {
        return Err(format!(
            "invalid score record ({}, {})",
            request.record.margin, request.record.goals
        ));
    }
    for &top_k in &request.achievements {
        if top_k < 1 || top_k > request.teams {
            return Err(format!("invalid season outcome threshold {top_k}"));
        }
        if request.finishes.is_some() && top_k > request.places {
            return Err(format!("simulated finishes do not cover top {top_k}"));
        }
    }
    if let Some(finishes) = &request.finishes {
        for finish in finishes {
            if !finish.share.is_finite() || finish.share < 0.0 {
                return Err(format!("invalid finish share {}", finish.share));
            }
            if finish.place > request.teams {
                return Err(format!(
                    "finish place {} among {} teams",
                    finish.place, request.teams
                ));
            }
            if let Some(opponent) = finish.opponent
                && (opponent >= request.teams || opponent == request.team)
            {
                return Err(format!("finish opponent {opponent} of {}", request.teams));
            }
        }
    }

    let season = SeasonState::new(request)?;
    let mut order: Vec<usize> = (0..season.teams).collect();
    order.small_sort_by(|&x, &y| {
        season.points[y]
            .cmp(&season.points[x])
            .then_with(|| season.gd_now[y].cmp(&season.gd_now[x]))
            .then_with(|| season.gf_now[y].cmp(&season.gf_now[x]))
            .then_with(|| x.cmp(&y))
    });

    let mut builder = AnswerBuilder {
        request,
        season,
        order,
        own: Vec::new(),
    };
    builder.fix()?;
    if let Some(finishes) = &request.finishes {
        let want = builder.own.len();
        for finish in finishes {
            if finish.own.len() != want {
                return Err(format!(
                    "finish has {} own results; expected {want}",
                    finish.own.len()
                ));
            }
        }
    }
    builder.build()
}

struct AnswerBuilder<'a> {
    request: &'a Request,
    season: SeasonState,
    /// Teams as the table stands before assumed results, for a stable list of
    /// rivals.
    order: Vec<usize>,
    /// Indices into `season.games` of the target team's un-assumed remaining
    /// matches.
    own: Vec<usize>,
}

/// One set of own results with every way the rest can go.
struct AnswerCase {
    own: Vec<Played>,
    points: i32,
    /// Teams certain to finish ahead of the target.
    ahead: usize,
    rivals: Vec<AnswerRival>,
    worlds: Vec<AnswerWorld>,
}

/// A team that can finish ahead of or behind the target once the target's own
/// results are fixed. From its free matches it finishes ahead with more than
/// `tie` points and behind with fewer.
struct AnswerRival {
    team: usize,
    free: Vec<usize>,
    tie: i32,
    order: TiebreakOrder,
}

/// One way the rest of the season can go, reduced to which rivals finish behind
/// the target. `flip` marks rivals level with it on points whose order was
/// assumed, so the other order is possible but unlikely.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
struct AnswerWorld {
    behind: u32,
    flip: u32,
}

/// The number of teams that may finish ahead of the target.
#[derive(Clone, Copy)]
struct Question {
    low: usize,
    high: usize,
    signed: bool,
    limit: usize,
    /// Asks for rivals finishing ahead, as missing an outcome does.
    past: bool,
}

impl Question {
    fn holds(self, ahead: usize) -> bool {
        ahead >= self.low && ahead <= self.high
    }
}

impl AnswerBuilder<'_> {
    fn fix(&mut self) -> Result<(), String> {
        for index in 0..self.season.games.len() {
            let match_index = self.season.games[index].match_index;
            if let Some(assumed) = self.request.matches[match_index].assumed {
                self.season.set(index, assumed);
            }
        }
        self.own = self.free(self.season.target);
        if self.own.len() > MAX_ANSWER_OWN_MATCHES {
            return Err(format!("team has {} matches left", self.own.len()));
        }
        Ok(())
    }

    /// A team's matches with no result yet, in the request's match order.
    fn free(&self, team: usize) -> Vec<usize> {
        self.season.team_games[team]
            .iter()
            .copied()
            .filter(|&i| self.season.outcome[i].is_none())
            .collect()
    }

    fn match_indices(&self, games: &[usize]) -> Vec<usize> {
        games
            .iter()
            .map(|&game| self.season.games[game].match_index)
            .collect()
    }

    fn build(&mut self) -> Result<Answers, String> {
        let mut cases = Vec::new();
        self.visit_own(0, &mut cases)?;
        // Best results first, keeping different ways to earn the same points together.
        cases.small_sort_by(|a, b| b.points.cmp(&a.points));

        let lines = self
            .request
            .achievements
            .iter()
            .map(|&top_k| self.line(&cases, top_k))
            .collect();
        let finishes = (1..=self.request.places)
            .filter_map(|place| self.finish(&cases, place))
            .collect();

        Ok(Answers {
            team: self.request.team,
            games: self.match_indices(&self.own),
            lines,
            finishes,
        })
    }

    fn visit_own(&mut self, i: usize, cases: &mut Vec<AnswerCase>) -> Result<(), String> {
        if i == self.own.len() {
            cases.push(self.new_case()?);
            return Ok(());
        }
        let game_idx = self.own[i];
        let away_target = self.season.games[game_idx].away == self.season.target;
        // Wins first, then draws, then losses.
        let order = if away_target {
            [Played::AwayWin, Played::Draw, Played::HomeWin]
        } else {
            [Played::HomeWin, Played::Draw, Played::AwayWin]
        };
        for outcome in order {
            self.season.set(game_idx, outcome);
            let res = self.visit_own(i + 1, cases);
            self.season.clear(game_idx);
            res?;
        }
        Ok(())
    }

    fn line(&self, cases: &[AnswerCase], top_k: usize) -> LineAnswer {
        let mut q = Question {
            low: 0,
            high: top_k - 1,
            signed: false,
            limit: MAX_ANSWER_RIVALS,
            past: false,
        };
        let mut can = false;
        let mut can_miss = false;
        for c in cases {
            let (hit, miss) = c.reachable(q);
            can |= hit;
            can_miss |= miss;
        }
        let state = if !can_miss {
            LineState::Clinched
        } else if !can {
            LineState::Impossible
        } else {
            LineState::Open
        };
        let misses = if self.request.complete {
            q.limit = self.order.len();
            let miss_q = Question {
                low: top_k,
                high: self.order.len() - 1,
                signed: false,
                limit: q.limit,
                past: true,
            };
            Some(self.rows(cases, miss_q))
        } else {
            None
        };
        LineAnswer {
            top_k,
            state,
            chance: self.chance(q, None),
            rows: self.rows(cases, q),
            misses,
        }
    }

    fn finish(&self, cases: &[AnswerCase], place: usize) -> Option<FinishAnswer> {
        let q = Question {
            low: place - 1,
            high: place - 1,
            signed: true,
            limit: MAX_FINISH_RIVALS,
            past: false,
        };
        if !cases.iter().any(|c| c.reachable(q).0) {
            return None;
        }
        let mut finish = FinishAnswer {
            place,
            chance: self.chance(q, None),
            opponents: self.opponents(place),
            rows: Vec::new(),
            rare: Vec::new(),
        };
        let mut rows = Vec::new();
        let mut rare = Vec::new();
        for row in self.rows(cases, q) {
            if row.answer.kind == AnswerKind::Many {
                return Some(finish);
            }
            if row.answer.kind != AnswerKind::No {
                rows.push(row);
            } else if !row.answer.assumed.is_empty() {
                rare.push(row);
            }
        }
        finish.rows = rows;
        finish.rare = rare;
        Some(finish)
    }

    fn rows(&self, cases: &[AnswerCase], q: Question) -> Vec<AnswerRow> {
        let mut rows: Vec<AnswerRow> = Vec::new();
        let mut keys: Vec<i32> = Vec::new();
        for c in cases {
            let answer = c.answer(q);
            if let Some(i) = rows
                .iter()
                .enumerate()
                .position(|(i, row)| keys[i] == c.points && row.answer == answer)
            {
                rows[i].own.push(c.own.clone());
            } else {
                keys.push(c.points);
                rows.push(AnswerRow {
                    own: vec![c.own.clone()],
                    chance: None,
                    answer,
                });
            }
        }
        for row in &mut rows {
            row.chance = self.chance(q, Some(&row.own));
        }
        rows
    }

    /// Share of simulated seasons meeting `q`, among those with one of `own`,
    /// or among all of them when `own` is `None`.
    fn chance(&self, q: Question, own: Option<&[Vec<Played>]>) -> Option<f64> {
        let finishes = self.request.finishes.as_deref()?;
        let mut hit = 0.0;
        let mut total = 0.0;
        for finish in finishes {
            if let Some(allowed) = own
                && !allowed.iter().any(|results| results == &finish.own)
            {
                continue;
            }
            total += finish.share;
            if finish.place > 0 && q.holds(finish.place - 1) {
                hit += finish.share;
            }
        }
        if total == 0.0 {
            None
        } else {
            Some(hit / total)
        }
    }

    fn opponents(&self, place: usize) -> Vec<OpponentShare> {
        let Some(finishes) = self.request.finishes.as_deref() else {
            return Vec::new();
        };
        let mut shares: Map<usize, f64> = Map::default();
        let mut total = 0.0;
        for finish in finishes {
            if finish.place == place
                && let Some(opponent) = finish.opponent
            {
                *shares.entry(opponent).or_insert(0.0) += finish.share;
                total += finish.share;
            }
        }
        if total == 0.0 {
            return Vec::new();
        }
        let mut out: Vec<OpponentShare> = shares
            .into_iter()
            .map(|(team, share)| OpponentShare {
                team,
                share: share / total,
            })
            .collect();
        out.small_sort_by(|a, b| {
            b.share
                .total_cmp(&a.share)
                .then_with(|| a.team.cmp(&b.team))
        });
        out
    }

    /// Compares the target, whose results are all fixed, with every team.
    fn new_case(&mut self) -> Result<AnswerCase, String> {
        let mut own = Vec::with_capacity(self.own.len());
        let mut points = 0;
        for &i in &self.own {
            let game = self.season.games[i];
            let outcome = self.season.outcome[i].expect("own result is fixed");
            own.push(outcome);
            points += match team_result(game, outcome, self.season.target) {
                1 => 3,
                0 => 1,
                _ => 0,
            };
        }

        let mut ahead = 0;
        let mut contenders: Vec<(usize, Vec<usize>, i32)> = Vec::new();
        let mut levels = 0;
        for &team in &self.order {
            if team == self.season.target {
                continue;
            }
            let free = self.free(team);
            let tie = self.season.points[self.season.target] - self.season.points[team];
            if tie < 0 {
                ahead += 1;
                continue;
            }
            if tie > 3 * free.len() as i32 {
                continue;
            }
            if free.len() > MAX_ANSWER_RIVAL_MATCHES {
                return Err(format!("team {team} has {} matches left", free.len()));
            }
            if can_finish_level(&mut self.season, team, &free) {
                levels += 1;
            }
            contenders.push((team, free, tie));
        }

        let mut rivals = Vec::with_capacity(contenders.len());
        for (team, free, tie) in contenders {
            // With two or more rivals able to finish level through goals
            // scored, head-to-head could be among three teams, so no pair
            // settles it.
            let games = self.match_indices(&free);
            let order = tiebreak(
                &mut self.season,
                self.request.record,
                team,
                &free,
                games,
                levels > 1,
            );
            rivals.push(AnswerRival {
                team,
                free,
                tie,
                order,
            });
        }
        let worlds = self.worlds(&rivals);
        Ok(AnswerCase {
            own,
            points,
            ahead,
            rivals,
            worlds,
        })
    }

    /// Lists every distinct world over all results of the rivals' matches,
    /// playing one match at a time and forgetting a rival's points once its
    /// matches are done.
    fn worlds(&self, rivals: &[AnswerRival]) -> Vec<AnswerWorld> {
        let mut position = vec![None; self.season.teams];
        let mut left = vec![0usize; rivals.len()];
        let mut games = Vec::new();
        for (i, rival) in rivals.iter().enumerate() {
            position[rival.team] = Some(i);
            left[i] = rival.free.len();
            for &game in &rival.free {
                if !games.contains(&game) {
                    games.push(game);
                }
            }
        }

        let mut states = Set::default();
        states.insert(WorldState::default());

        let initially_done: Vec<usize> = left
            .iter()
            .enumerate()
            .filter_map(|(i, &rem)| (rem == 0).then_some(i))
            .collect();
        if !initially_done.is_empty() {
            states = settle_world_states(rivals, states, &initially_done);
        }

        while !games.is_empty() {
            // Prefer a match that finishes off a rival already under way.
            let mut pick = 0;
            let mut fewest = usize::MAX;
            for (i, &game_idx) in games.iter().enumerate() {
                let game = self.season.games[game_idx];
                let remaining = position[game.home].map_or(0, |at| left[at])
                    + position[game.away].map_or(0, |at| left[at]);
                if remaining < fewest {
                    pick = i;
                    fewest = remaining;
                }
            }
            let game = self.season.games[games.remove(pick)];
            let home = position[game.home];
            let away = position[game.away];
            let mut next = hash::set(3 * states.len());
            for st in states {
                for (hp, ap) in [(3u128, 0u128), (1, 1), (0, 3)] {
                    let mut played = st;
                    if let Some(at) = home {
                        played.points += hp << (4 * at);
                    }
                    if let Some(at) = away {
                        played.points += ap << (4 * at);
                    }
                    next.insert(played);
                }
            }
            states = next;
            let mut finished = [0usize; 2];
            let mut finished_len = 0;
            for side in [home, away].into_iter().flatten() {
                left[side] -= 1;
                if left[side] == 0 {
                    finished[finished_len] = side;
                    finished_len += 1;
                }
            }
            if finished_len > 0 {
                states = settle_world_states(rivals, states, &finished[..finished_len]);
            }
        }

        let mut out: Vec<AnswerWorld> = states.into_iter().map(|st| st.world).collect();
        // One for each way the season can end, so too many for `SmallSort`.
        out.sort_by(|x, y| x.behind.cmp(&y.behind).then_with(|| x.flip.cmp(&y.flip)));
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
struct WorldState {
    world: AnswerWorld,
    /// Four bits per rival still playing.
    points: u128,
}

fn settle_world_states(
    rivals: &[AnswerRival],
    states: Set<WorldState>,
    finished: &[usize],
) -> Set<WorldState> {
    let mut next = hash::set(states.len());
    let mut buf = Vec::with_capacity(4);
    let mut tmp = Vec::with_capacity(4);
    for st in states {
        buf.clear();
        buf.push(st);
        for &i in finished {
            tmp.clear();
            let rival = &rivals[i];
            let bit = 1u32 << i;
            let shift = 4 * i;
            for &s in &buf {
                let mut s = s;
                let points = ((s.points >> shift) & 15) as i32;
                s.points &= !(15u128 << shift);
                let mut ahead = s;
                let mut behind = s;
                behind.world.behind |= bit;
                match points.cmp(&rival.tie) {
                    Ordering::Less => tmp.push(behind),
                    Ordering::Greater => tmp.push(ahead),
                    Ordering::Equal => {
                        let verdict = rival.order.verdict;
                        if rival.order.assumed {
                            ahead.world.flip |= bit;
                            behind.world.flip |= bit;
                        }
                        if verdict != PairVerdict::Behind {
                            tmp.push(behind);
                        }
                        if verdict != PairVerdict::Ahead {
                            tmp.push(ahead);
                        }
                    }
                }
            }
            std::mem::swap(&mut buf, &mut tmp);
        }
        next.extend(buf.iter().copied());
    }
    next
}

impl AnswerCase {
    fn ahead_in(&self, w: AnswerWorld) -> usize {
        self.ahead + self.rivals.len() - w.behind.count_ones() as usize
    }

    /// Reports whether the outcome can happen, and can fail to, with no
    /// tiebreak order assumed.
    fn reachable(&self, q: Question) -> (bool, bool) {
        let mut hit = false;
        let mut miss = false;
        for &w in &self.worlds {
            let ahead = self.ahead_in(w);
            let low = ahead - (w.flip & !w.behind).count_ones() as usize;
            let high = ahead + (w.flip & w.behind).count_ones() as usize;
            for n in low..=high {
                if q.holds(n) {
                    hit = true;
                } else {
                    miss = true;
                }
            }
        }
        (hit, miss)
    }

    fn answer(&self, q: Question) -> Answer {
        let assumed = self.assumptions(q);
        let mut hit = false;
        let mut miss = false;
        for &w in &self.worlds {
            if q.holds(self.ahead_in(w)) {
                hit = true;
            } else {
                miss = true;
            }
        }
        if !miss {
            return Answer {
                kind: AnswerKind::Yes,
                need: 0,
                rivals: Vec::new(),
                matter: 0,
                assumed,
            };
        }
        if !hit {
            return Answer {
                kind: AnswerKind::No,
                need: 0,
                rivals: Vec::new(),
                matter: 0,
                assumed,
            };
        }
        if let Some((need, rivals)) = self.fit(q) {
            return Answer {
                kind: AnswerKind::Needs,
                need,
                rivals,
                matter: 0,
                assumed,
            };
        }
        Answer {
            kind: AnswerKind::Many,
            need: 0,
            rivals: Vec::new(),
            matter: self.matter(q),
            assumed: Vec::new(),
        }
    }

    /// Lists the assumed orders that, if wrong, would change the answer in some
    /// world.
    fn assumptions(&self, q: Question) -> Vec<AssumedTiebreak> {
        let mut used = 0u32;
        for &w in &self.worlds {
            if w.flip == 0 {
                continue;
            }
            let ahead = self.ahead_in(w);
            let up = w.flip & w.behind;
            let down = w.flip & !w.behind;
            let holds = q.holds(ahead);
            for n in 1..=up.count_ones() as usize {
                if q.holds(ahead + n) != holds {
                    used |= up;
                }
            }
            for n in 1..=down.count_ones() as usize {
                if q.holds(ahead - n) != holds {
                    used |= down;
                }
            }
        }
        let mut out = Vec::new();
        for (i, rival) in self.rivals.iter().enumerate() {
            if used & (1u32 << i) != 0 {
                out.push(AssumedTiebreak {
                    rival: rival.order.rival,
                    games: rival.order.games.clone(),
                    points: rival.tie,
                    team_ahead: rival.order.verdict == PairVerdict::Ahead,
                    past: rival.order.past,
                    tiebreak: rival.order.detail,
                });
            }
        }
        out
    }

    /// Looks for the fewest rivals that decide the answer in every world, with
    /// one flat rule: all of, any of, or at least some number of them. Ties go
    /// to the list with the fewest tiebreak conditions, then the one nearest
    /// the top of the table.
    fn fit(&self, q: Question) -> Option<(usize, Vec<RivalLimit>)> {
        let max_size = q.limit.min(self.rivals.len());
        for size in 1..=max_size {
            let mut best: Option<(usize, usize, Vec<RivalLimit>)> = None;
            let mut chosen = Vec::with_capacity(size);
            self.choose(q, size, 0, &mut chosen, &mut best);
            if let Some((_, need, rivals)) = best {
                return Some((need, rivals));
            }
        }
        None
    }

    fn choose(
        &self,
        q: Question,
        size: usize,
        start: usize,
        chosen: &mut Vec<usize>,
        best: &mut Option<(usize, usize, Vec<RivalLimit>)>,
    ) {
        if chosen.len() == size {
            let Some((ahead, need)) = self.rule(q, chosen) else {
                return;
            };
            let mut limits = Vec::with_capacity(size);
            let mut cost = 0;
            for (i, &at) in chosen.iter().enumerate() {
                let limit = self.rivals[at].limit(ahead & (1u32 << i) != 0);
                if limit.tiebreak.is_some() {
                    cost += 1;
                }
                limits.push(limit);
            }
            if best
                .as_ref()
                .is_none_or(|(best_cost, _, _)| cost < *best_cost)
            {
                *best = Some((cost, need, limits));
            }
            return;
        }
        for i in start..self.rivals.len() {
            chosen.push(i);
            self.choose(q, size, i + 1, chosen, best);
            chosen.pop();
        }
    }

    /// Finds a rule over the chosen rivals that gives the answer in every
    /// world. `ahead` marks chosen rivals that must finish ahead, not behind.
    fn rule(&self, q: Question, chosen: &[usize]) -> Option<(u32, usize)> {
        const HIT: u8 = 1;
        const MISS: u8 = 2;
        let count = 1usize << chosen.len();
        let mut stack_patterns = [0u8; 8];
        let mut heap_patterns;
        let patterns: &mut [u8] = if count <= stack_patterns.len() {
            &mut stack_patterns[..count]
        } else {
            heap_patterns = vec![0u8; count];
            &mut heap_patterns
        };
        for &w in &self.worlds {
            let mut pattern = 0usize;
            for (i, &at) in chosen.iter().enumerate() {
                if w.behind & (1u32 << at) != 0 {
                    pattern |= 1usize << i;
                }
            }
            patterns[pattern] |= if q.holds(self.ahead_in(w)) { HIT } else { MISS };
            if patterns[pattern] == HIT | MISS {
                return None;
            }
        }
        let all = (1u32 << chosen.len()) - 1;
        let (first, last) = if q.past {
            (all, all)
        } else if q.signed {
            (0, all)
        } else {
            (0, 0)
        };
        // "All of" reads most simply, then "any of", then a count.
        let needs = std::iter::once(chosen.len())
            .chain((chosen.len() > 1).then_some(1))
            .chain((2..chosen.len()).rev());
        for need in needs {
            for ahead in first..=last {
                let mut matches = true;
                for (pattern, &seen) in patterns.iter().enumerate() {
                    if seen == 0 {
                        continue;
                    }
                    let holds = ((pattern as u32) ^ ahead).count_ones() as usize >= need;
                    if (seen == HIT && !holds) || (seen == MISS && holds) {
                        matches = false;
                        break;
                    }
                }
                if matches {
                    return Some((ahead, need));
                }
            }
        }
        None
    }

    /// Drops every rival that cannot change the answer and counts the rest.
    fn matter(&self, q: Question) -> usize {
        let mut keep = (1u32 << self.rivals.len()) - 1;
        let mut seen: Map<u32, bool> = hash::map(self.worlds.len());
        for i in (0..self.rivals.len()).rev() {
            let trial = keep & !(1u32 << i);
            seen.clear();
            let mut same = true;
            for &w in &self.worlds {
                let holds = q.holds(self.ahead_in(w));
                if let Some(&prior) = seen.get(&(w.behind & trial)) {
                    if prior != holds {
                        same = false;
                        break;
                    }
                } else {
                    seen.insert(w.behind & trial, holds);
                }
            }
            if same {
                keep = trial;
            }
        }
        keep.count_ones() as usize
    }
}

impl AnswerRival {
    /// States what the rival must do to finish behind the target, or ahead.
    fn limit(&self, ahead: bool) -> RivalLimit {
        let mut points = self.tie;
        let matches = self.free.len() as i32;
        let (wrong_way, step) = if ahead {
            (PairVerdict::Ahead, 1)
        } else {
            (PairVerdict::Behind, -1)
        };
        if self.order.verdict == wrong_way {
            points += step;
        }
        while !earnable(points, matches) && points > 0 && points < 3 * matches {
            points += step;
        }
        let tiebreak = if self.order.verdict == PairVerdict::Either && points == self.tie {
            Some(self.order.detail)
        } else {
            None
        };
        RivalLimit {
            rival: self.order.rival,
            games: self.order.games.clone(),
            ahead,
            points,
            tiebreak,
        }
    }
}

/// Reports whether some results of `n` matches earn exactly `points`.
fn earnable(points: i32, n: i32) -> bool {
    points >= 0 && points <= 3 * n && points != 3 * n - 1
}
