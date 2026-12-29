//! What a matchday can settle for a team, as scenarios: the combinations of results
//! that settle an outcome, made as few and as short as they can be. It knows
//! nothing of the words, which [`super::clinching_words`] adds. The order of the
//! steps decides what the page says, so a new order can change pages.
//!
//! A scenario is a list of requirements that together settle an outcome. Each
//! allows some results of one match, as a mask of [`HOME_WIN`], [`DRAW`], and
//! [`AWAY_WIN`], or asks for a team's points over two matches.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use serde::Serialize;

pub const HOME_WIN: u8 = 1;
pub const DRAW: u8 = 2;
pub const AWAY_WIN: u8 = 4;
pub const NOT_DRAW: u8 = HOME_WIN | AWAY_WIN;
pub const ANY: u8 = NOT_DRAW | DRAW;

/// A group's summary lists at most this many scenarios. Past it, it says what
/// they need another way.
const MAX_SUMMARY_PATHS: usize = 12;
/// Steps that compare every pair of scenarios give up past this many.
const MAX_PATHS: usize = 256;
const MAX_SUBTRACTIONS: usize = 65_536;
/// The most matches checked together for one list, at 3^8 combinations.
const MAX_FLAT_MATCHES: usize = 8;

/// A match that scenarios depend on.
#[derive(Serialize)]
pub struct Game<'a> {
    pub home: &'a String,
    pub away: &'a String,
    pub kickoff: Timestamp,
}

/// One requirement of a scenario.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requirement {
    pub game: String,
    pub mask: u8,
    /// For points over two matches: whose, the other match, and how many at least.
    pub team: String,
    pub second: String,
    pub points: u32,
    /// How it reads, which only orders scenarios of the same size.
    text: String,
}

impl Requirement {
    fn result(game: &str, mask: u8) -> Self {
        Self {
            game: game.into(),
            mask,
            ..Self::default()
        }
    }

    pub fn is_points(&self) -> bool {
        !self.second.is_empty()
    }

    /// Identifies a requirement by IDs alone.
    fn key(&self) -> String {
        format!(
            "\"{}\":{}:\"{}\":\"{}\":{}",
            self.game, self.mask, self.team, self.second, self.points
        )
    }
}

pub type Path = Vec<Requirement>;

/// Scenarios with shared requirements pulled out: the conditions, and then any one
/// of the alternatives.
#[derive(Clone, Debug, Default)]
pub struct Expression {
    pub conditions: Path,
    pub alternatives: Vec<Expression>,
}

impl Expression {
    /// Every scenario, in full.
    pub fn combinations(&self) -> Vec<Path> {
        if self.alternatives.is_empty() {
            return vec![self.conditions.clone()];
        }
        let mut out = vec![];
        for alternative in &self.alternatives {
            for combination in alternative.combinations() {
                out.push([self.conditions.clone(), combination].concat());
            }
        }
        unique(out)
    }

    fn size(&self) -> usize {
        self.conditions.len() + self.alternatives.iter().map(Self::size).sum::<usize>()
    }

    /// The labels people read, rather than IDs, so that repeated results sort
    /// together.
    fn display_key(&self) -> String {
        let mut labels: Vec<_> = self
            .conditions
            .iter()
            .map(|c| {
                if c.text.is_empty() {
                    c.key()
                } else {
                    c.text.clone()
                }
            })
            .collect();
        labels.sort();
        labels.join("\0")
    }

    fn key(&self) -> String {
        let mut alternatives: Vec<_> = self.alternatives.iter().map(Self::key).collect();
        alternatives.sort();
        format!(
            "{:?}[{}]",
            conjunction_key(&self.conditions),
            alternatives.join(",")
        )
    }

    /// Shortest alternatives first.
    fn ordered(mut self) -> Self {
        self.alternatives = self.alternatives.into_iter().map(Self::ordered).collect();
        self.alternatives
            .sort_by_key(|e| (e.size(), e.display_key()));
        self
    }

    fn is_empty(&self) -> bool {
        self.conditions.is_empty() && self.alternatives.is_empty()
    }
}

/// The results of one team in the matchday that need the same from the others.
#[derive(Clone, Debug, Default)]
pub struct Group {
    /// Two own matches whose results don't matter.
    pub unrestricted_own: Vec<String>,
    pub own: Path,
    /// The same two results the other way round.
    pub alternative_own: Path,
    pub summary: Expression,
    pub summary_overflow: bool,
    pub help: Expression,
    /// The summary's scenarios, kept when there are too many for it.
    pub paths: Vec<Path>,
}

impl Group {
    fn help_key(&self) -> String {
        self.help.key()
    }
}

/// The matches that the scenarios are about.
#[derive(Clone, Copy)]
pub struct Fixtures<'a> {
    pub games: &'a BTreeMap<&'a String, Game<'a>>,
}

impl<'a> Fixtures<'a> {
    pub fn game(self, id: &str) -> &'a Game<'a> {
        self.games
            .get(&id.to_owned())
            .expect("the scenarios have every match they name")
    }

    fn before(self, a: &str, b: &str) -> Ordering {
        let kickoff = |id: &str| self.games.get(&id.to_owned()).map(|g| g.kickoff);
        kickoff(a).cmp(&kickoff(b)).then_with(|| a.cmp(b))
    }

    /// Matches in order of kickoff, then of ID.
    pub fn in_kickoff_order(self, ids: &[String]) -> Vec<String> {
        let mut out = ids.to_vec();
        out.sort_by(|a, b| self.before(a, b));
        out
    }

    pub fn requirements_in_kickoff_order(self, requirements: &[Requirement]) -> Path {
        let first = |r: &Requirement| {
            if r.is_points() && self.before(&r.second, &r.game) == Ordering::Less {
                r.second.clone()
            } else {
                r.game.clone()
            }
        };
        let mut out = requirements.to_vec();
        out.sort_by(|a, b| self.before(&first(a), &first(b)));
        out
    }

    fn points(self, outcome: usize, team: &str, game: &str) -> u32 {
        let game = self.game(game);
        match outcome {
            1 => 1,
            0 if game.home == team => 3,
            2 if game.away == team => 3,
            _ => 0,
        }
    }

    /// A team's points from a single result, or none.
    pub fn own_points(self, r: &Requirement, team: &str) -> Option<u32> {
        (0..3)
            .find(|&i| r.mask == 1 << i)
            .map(|i| self.points(i, team, &r.game))
    }

    fn matches(self, r: &Requirement, assignment: &BTreeMap<&str, usize>) -> bool {
        let outcome = |id: &str| assignment.get(id).copied().unwrap_or(0);
        if !r.is_points() {
            return r.mask & (1 << outcome(&r.game)) != 0;
        }
        self.points(outcome(&r.game), &r.team, &r.game)
            + self.points(outcome(&r.second), &r.team, &r.second)
            >= r.points
    }

    /// Whether every way `source` holds, `target` holds too.
    fn implies(self, source: &[Requirement], target: &[Requirement]) -> bool {
        for want in target {
            for x in 0..3 {
                for y in 0..3 {
                    let mut assignment = BTreeMap::from([(want.game.as_str(), x)]);
                    if want.is_points() {
                        assignment.insert(want.second.as_str(), y);
                    }
                    let possible = source.iter().all(|have| {
                        let first = assignment.contains_key(have.game.as_str());
                        let second = assignment.contains_key(have.second.as_str());
                        !(first && (!have.is_points() || second)) || self.matches(have, &assignment)
                    });
                    if possible && !self.matches(want, &assignment) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Drops a scenario that a weaker one already covers.
    fn remove_covered(self, paths: Vec<Path>) -> Vec<Path> {
        if paths.iter().any(Vec::is_empty) {
            return vec![vec![]];
        }
        if paths.len() > MAX_PATHS {
            return paths;
        }
        let mut kept = vec![];
        for (i, source) in paths.iter().enumerate() {
            let covered = paths.iter().enumerate().any(|(j, target)| {
                i != j && self.implies(source, target) && (j < i || !self.implies(target, source))
            });
            if !covered {
                kept.push(source.clone());
            }
        }
        kept
    }

    /// Joins scenarios that differ only in two matches of one team, where together
    /// they are exactly a least number of points from them.
    fn compact_points(self, mut paths: Vec<Path>) -> Vec<Path> {
        let mut ids: Vec<String> = vec![];
        for path in &paths {
            for r in path {
                if !ids.contains(&r.game) {
                    ids.push(r.game.clone());
                }
            }
        }
        ids.sort();
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                let (ga, gb) = (self.game(a), self.game(b));
                for team in [ga.home, ga.away] {
                    if team.is_empty() || (team != gb.home && team != gb.away) {
                        continue;
                    }
                    paths = self.compact_points_pair(&paths, a, b, team);
                }
            }
        }
        unique(paths)
    }

    fn compact_points_pair(self, paths: &[Path], a: &str, b: &str, team: &str) -> Vec<Path> {
        struct Candidate {
            rest: Path,
            indices: Vec<usize>,
            coverage: [bool; 9],
        }
        let mut candidates: Vec<Candidate> = vec![];
        let mut by_key: BTreeMap<String, usize> = BTreeMap::new();
        for (index, path) in paths.iter().enumerate() {
            let mut rest = vec![];
            let (mut ma, mut mb) = (ANY, ANY);
            for r in path {
                if !r.is_points() && r.game == a {
                    ma = r.mask;
                } else if !r.is_points() && r.game == b {
                    mb = r.mask;
                } else {
                    rest.push(r.clone());
                }
            }
            let n = *by_key.entry(conjunction_key(&rest)).or_insert_with(|| {
                candidates.push(Candidate {
                    rest,
                    indices: vec![],
                    coverage: [false; 9],
                });
                candidates.len() - 1
            });
            let candidate = &mut candidates[n];
            candidate.indices.push(index);
            for x in 0..3 {
                for y in 0..3 {
                    if ma & (1 << x) != 0 && mb & (1 << y) != 0 {
                        candidate.coverage[x * 3 + y] = true;
                    }
                }
            }
        }
        let mut replacements: BTreeMap<usize, Path> = BTreeMap::new();
        let mut removed = BTreeSet::new();
        for candidate in candidates.iter().filter(|c| c.indices.len() >= 2) {
            for threshold in 1..=6 {
                let equal = (0..3).all(|x| {
                    (0..3).all(|y| {
                        let points = self.points(x, team, a) + self.points(y, team, b);
                        candidate.coverage[x * 3 + y] == (points >= threshold)
                    })
                });
                if !equal {
                    continue;
                }
                let mut replacement = candidate.rest.clone();
                replacement.push(Requirement {
                    game: a.into(),
                    second: b.into(),
                    team: team.into(),
                    points: threshold,
                    ..Requirement::default()
                });
                replacements.insert(candidate.indices[0], replacement);
                removed.extend(candidate.indices[1..].iter().copied());
                break;
            }
        }
        let mut out = vec![];
        for (i, path) in paths.iter().enumerate() {
            if let Some(replacement) = replacements.remove(&i) {
                out.push(replacement);
            } else if !removed.contains(&i) {
                out.push(path.clone());
            }
        }
        out
    }

    /// Takes a result from a broad condition where an earlier scenario already
    /// covers it.
    fn narrow_covered(self, paths: &[Path]) -> Vec<Path> {
        let mut ordered = paths.to_vec();
        ordered.sort_by_key(|path| (path.len(), conjunction_key(path)));
        let mut narrowed: Vec<Path> = vec![];
        for path in ordered {
            let mut current = path;
            let mut drop = false;
            for i in 0..current.len() {
                let r = &current[i];
                if r.is_points() || r.mask.count_ones() < 2 {
                    continue;
                }
                let mut mask = r.mask;
                for bit in [1, 2, 4] {
                    if mask & bit == 0 {
                        continue;
                    }
                    current[i].mask = bit;
                    if narrowed
                        .iter()
                        .any(|earlier| self.implies(&current, earlier))
                    {
                        mask &= !bit;
                    }
                }
                if mask == 0 {
                    drop = true;
                    break;
                }
                current[i].mask = mask;
            }
            if !drop {
                narrowed.push(current);
            }
        }
        narrowed
    }

    /// Groups a team's scenarios by its own results. `text` is how a requirement
    /// reads, which orders scenarios of the same size.
    pub fn groups(
        self,
        clauses: &[Vec<(String, u8)>],
        team: &str,
        text: &dyn Fn(&Requirement) -> String,
    ) -> Vec<Group> {
        let mut own_ids: Vec<String> = vec![];
        let mut raw: Vec<Path> = vec![];
        for clause in clauses {
            let mut path = vec![];
            for (game, mask) in clause {
                if *mask == ANY {
                    continue;
                }
                path.push(Requirement::result(game, *mask));
                let g = self.game(game);
                if (g.home == team || g.away == team) && !own_ids.contains(game) {
                    own_ids.push(game.clone());
                }
            }
            raw.push(path);
        }
        let own_ids = self.in_kickoff_order(&own_ids);
        let raw = unique(raw);
        let mut groups: Vec<(Path, Vec<Path>)> = vec![];
        if own_ids.len() <= 4 {
            self.visit(&own_ids, team, 0, vec![], raw, &mut groups);
        } else {
            let mut indices: BTreeMap<String, usize> = BTreeMap::new();
            for path in raw {
                let (own, help): (Path, Path) =
                    path.into_iter().partition(|r| own_ids.contains(&r.game));
                let key = conjunction_key(&own);
                let index = *indices.entry(key).or_insert_with(|| {
                    groups.push((own, vec![]));
                    groups.len() - 1
                });
                groups[index].1.push(help);
            }
        }
        let mut views = vec![];
        for (own, help) in groups {
            let mut summary_paths = self.remove_covered(compact_masks(unique(help.clone())));
            summary_paths = self.remove_covered(self.compact_points(summary_paths));
            let mut help = self.remove_covered(compact_masks(unique(help)));
            help = disjoint(help);
            help = self.remove_covered(self.compact_points(help));
            if summary_paths.len() <= MAX_SUMMARY_PATHS {
                summary_paths = self.narrow_covered(&summary_paths);
            }
            if help.len() <= MAX_SUMMARY_PATHS && cost(&help) < cost(&summary_paths) {
                summary_paths.clone_from(&help);
            }
            summary_paths.sort_by_key(|path| conjunction_key(path));
            let summary_overflow = summary_paths.len() > MAX_SUMMARY_PATHS;
            let mut summary = Expression::default();
            if !summary_overflow {
                with_texts(&mut summary_paths, text);
                // One level of shared conditions keeps the summary short.
                summary = factor(summary_paths.clone(), 2).ordered();
            }
            with_texts(&mut help, text);
            views.push(Group {
                own,
                summary,
                summary_overflow,
                help: factor(help, 0).ordered(),
                paths: summary_paths,
                ..Group::default()
            });
        }
        let views = self.combine_own_pairs(views, team);
        let views = self.combine_own_point_totals(&views, team);
        combine_own_single_results(views)
    }

    /// Splits scenarios by each result of the team's own matches in turn, keeping
    /// what each result still needs from the others.
    fn visit(
        self,
        own_ids: &[String],
        team: &str,
        index: usize,
        own: Path,
        active: Vec<Path>,
        groups: &mut Vec<(Path, Vec<Path>)>,
    ) {
        if active.is_empty() {
            return;
        }
        if index == own_ids.len() {
            groups.push((own, active));
            return;
        }
        let id = &own_ids[index];
        let masks = if self.game(id).away == team {
            [AWAY_WIN, DRAW, HOME_WIN]
        } else {
            [HOME_WIN, DRAW, AWAY_WIN]
        };
        for mask in masks {
            let mut next = vec![];
            for path in &active {
                let mut rest = vec![];
                let mut allowed = true;
                for r in path {
                    if r.game == *id {
                        allowed = allowed && r.mask & mask != 0;
                    } else {
                        rest.push(r.clone());
                    }
                }
                if allowed {
                    next.push(rest);
                }
            }
            let mut own = own.clone();
            own.push(Requirement::result(id, mask));
            self.visit(own_ids, team, index + 1, own, next, groups);
        }
    }

    /// Names two own results once when either order of them needs the same, as in
    /// "one win and one loss".
    fn combine_own_pairs(self, groups: Vec<Group>, team: &str) -> Vec<Group> {
        let mut out: Vec<Group> = vec![];
        for group in groups {
            if group.own.len() != 2 || !single(group.own[0].mask) || !single(group.own[1].mask) {
                out.push(group);
                continue;
            }
            let results = [
                self.own_points(&group.own[0], team),
                self.own_points(&group.own[1], team),
            ];
            if results[0] != results[1] {
                let prior = out.iter_mut().find(|prior| {
                    prior.own.len() == 2
                        && prior.alternative_own.is_empty()
                        && prior.own[0].game == group.own[0].game
                        && prior.own[1].game == group.own[1].game
                        && self.own_points(&prior.own[0], team) == results[1]
                        && self.own_points(&prior.own[1], team) == results[0]
                        && prior.help_key() == group.help_key()
                });
                if let Some(prior) = prior {
                    prior.alternative_own = group.own;
                    continue;
                }
            }
            out.push(group);
        }
        out
    }

    /// Joins groups of two own results that need the same, where together they are
    /// exactly a least number of points from the two matches.
    fn combine_own_point_totals(self, groups: &[Group], team: &str) -> Vec<Group> {
        let pair = |group: &Group| {
            (group.own.len() == 2 && single(group.own[0].mask) && single(group.own[1].mask))
                .then(|| (group.own[0].game.clone(), group.own[1].game.clone()))
        };
        let mut out = vec![];
        let mut used = vec![false; groups.len()];
        for (i, group) in groups.iter().enumerate() {
            if used[i] {
                continue;
            }
            let Some((first, second)) = pair(group) else {
                out.push(group.clone());
                continue;
            };
            let mut members = vec![i];
            for (j, other) in groups.iter().enumerate().skip(i + 1) {
                if !used[j]
                    && pair(other) == Some((first.clone(), second.clone()))
                    && other.help_key() == group.help_key()
                {
                    members.push(j);
                }
            }
            let mut covered = BTreeSet::new();
            for &index in &members {
                for own in [&groups[index].own, &groups[index].alternative_own] {
                    if own.len() == 2 {
                        covered.insert([
                            self.own_points(&own[0], team),
                            self.own_points(&own[1], team),
                        ]);
                    }
                }
            }
            let minimum = covered
                .iter()
                .map(|[a, b]| a.unwrap_or(0) + b.unwrap_or(0))
                .min()
                .unwrap_or(6)
                .min(6);
            let exact = members.len() > 1
                && [0, 1, 3].iter().all(|&x| {
                    [0, 1, 3]
                        .iter()
                        .all(|&y| (x + y >= minimum) == covered.contains(&[Some(x), Some(y)]))
                });
            if !exact {
                out.push(group.clone());
                continue;
            }
            for &index in &members {
                used[index] = true;
            }
            let mut group = group.clone();
            group.alternative_own = vec![];
            if minimum == 0 {
                group.unrestricted_own = vec![first, second];
                group.own = vec![];
            } else {
                group.own = vec![Requirement {
                    game: first,
                    second,
                    team: team.into(),
                    points: minimum,
                    ..Requirement::default()
                }];
            }
            out.push(group);
        }
        out
    }

    /// Whether a group already says that winning a match clinches, whatever else
    /// happens.
    pub fn repeats_unconditional_win(self, groups: &[Group], team: &str, game: &str) -> bool {
        let g = self.game(game);
        let win = if g.away == team {
            AWAY_WIN
        } else if g.home == team {
            HOME_WIN
        } else {
            return false;
        };
        groups.iter().any(|group| {
            group.own.len() == 1
                && group.alternative_own.is_empty()
                && group.own[0].game == game
                && !group.own[0].is_points()
                && group.own[0].mask == win
                && group.summary.is_empty()
                && group.help.is_empty()
                && !group.summary_overflow
        })
    }

    /// Paths one match at a time, with a least number of points over two matches
    /// split into the results that reach it.
    fn match_paths(self, paths: &[Path]) -> Vec<MatchPath> {
        let mut out = vec![];
        for path in paths {
            let mut split: Vec<MatchPath> = vec![MatchPath::new()];
            let add = |split: &mut Vec<MatchPath>, options: Vec<MatchPath>| {
                let mut next = vec![];
                for base in split.iter() {
                    for option in &options {
                        let mut merged = base.clone();
                        let mut possible = true;
                        for (id, mask) in option {
                            let mut mask = *mask;
                            if let Some(prior) = merged.get(id) {
                                mask &= prior;
                            }
                            merged.insert(id.clone(), mask);
                            possible = possible && mask != 0;
                        }
                        if possible {
                            next.push(merged);
                        }
                    }
                }
                *split = next;
            };
            for r in path {
                if !r.is_points() {
                    add(
                        &mut split,
                        vec![MatchPath::from([(r.game.clone(), r.mask)])],
                    );
                    continue;
                }
                let mut options = vec![];
                for first in 0..3 {
                    let mut second = 0;
                    for outcome in 0..3 {
                        let assignment = BTreeMap::from([
                            (r.game.as_str(), first),
                            (r.second.as_str(), outcome),
                        ]);
                        if self.matches(r, &assignment) {
                            second |= 1 << outcome;
                        }
                    }
                    if second != 0 {
                        options.push(MatchPath::from([
                            (r.game.clone(), 1 << first),
                            (r.second.clone(), second),
                        ]));
                    }
                }
                add(&mut split, options);
            }
            out.extend(split);
        }
        out
    }

    /// The matches that paths depend on.
    pub fn path_matches(self, paths: &[Path]) -> Vec<String> {
        self.in_order(&self.match_paths(paths))
    }

    fn in_order(self, paths: &[MatchPath]) -> Vec<String> {
        let ids: BTreeSet<_> = paths.iter().flat_map(|p| p.keys().cloned()).collect();
        self.in_kickoff_order(&ids.into_iter().collect::<Vec<_>>())
    }

    /// Requirements as "at least `need` of `list`", or none when no one list is
    /// exact. An empty list needs nothing.
    pub fn flat_requirements(self, requirements: &[Path]) -> Option<(usize, Path)> {
        if requirements.iter().any(Vec::is_empty) {
            return Some((0, vec![]));
        }
        if let [only] = requirements {
            let list = self.requirements_in_kickoff_order(only);
            return Some((list.len(), list));
        }
        let paths = self.match_paths(requirements);
        let ids = self.in_order(&paths);
        if ids.len() <= MAX_FLAT_MATCHES
            && let Some(counted) = counted(&paths, &ids)
        {
            return Some(counted);
        }
        let mut list = vec![];
        for path in requirements {
            let [only] = path.as_slice() else {
                return None;
            };
            list.push(only.clone());
        }
        Some((1, self.requirements_in_kickoff_order(&list)))
    }
}

/// The results one path allows in each match it depends on.
type MatchPath = BTreeMap<String, u8>;

/// The one condition for each match that a counted list could use, from which of
/// its results help, checked against every combination. It finds "B or C" behind
/// "B, or not B and C".
fn counted(paths: &[MatchPath], ids: &[String]) -> Option<(usize, Path)> {
    let mut size = 1;
    let mut step = vec![0; ids.len()];
    for s in &mut step {
        *s = size;
        size *= 3;
    }
    let outcome = |combination: usize, at: usize| combination / step[at] % 3;
    let allowed: Vec<bool> = (0..size)
        .map(|combination| {
            paths.iter().any(|path| {
                ids.iter().enumerate().all(|(i, id)| {
                    path.get(id)
                        .is_none_or(|mask| mask & (1 << outcome(combination, i)) != 0)
                })
            })
        })
        .collect();
    // Whether result a of a match works wherever b does.
    let covers = |at: usize, a: usize, b: usize| {
        allowed.iter().enumerate().all(|(combination, &ok)| {
            !ok || outcome(combination, at) != b
                || allowed[combination + a * step[at] - b * step[at]]
        })
    };
    let mut list = vec![];
    let mut matches = vec![];
    for (i, id) in ids.iter().enumerate() {
        let mut best = 0;
        for result in 0..3 {
            if covers(i, result, best) {
                best = result;
            }
        }
        let mut mask = 0;
        for result in 0..3 {
            if covers(i, result, best) {
                mask |= 1 << result;
            }
        }
        if mask != ANY {
            list.push(Requirement::result(id, mask));
            matches.push(i);
        }
    }
    for need in 1..=list.len() {
        let exact = allowed.iter().enumerate().all(|(combination, &ok)| {
            let held = matches
                .iter()
                .zip(&list)
                .filter(|(at, r)| r.mask & (1 << outcome(combination, **at)) != 0)
                .count();
            ok == (held >= need)
        });
        if exact {
            return Some((need, list));
        }
    }
    None
}

fn with_texts(paths: &mut [Path], text: &dyn Fn(&Requirement) -> String) {
    for r in paths.iter_mut().flatten() {
        r.text = text(r);
    }
}

fn conjunction_key(path: &[Requirement]) -> String {
    let mut keys: Vec<_> = path.iter().map(Requirement::key).collect();
    keys.sort();
    keys.join("|")
}

fn unique(paths: Vec<Path>) -> Vec<Path> {
    let mut seen = BTreeSet::new();
    paths
        .into_iter()
        .filter(|path| seen.insert(conjunction_key(path)))
        .collect()
}

fn single(mask: u8) -> bool {
    matches!(mask, HOME_WIN | DRAW | AWAY_WIN)
}

fn cost(paths: &[Path]) -> u32 {
    let each = paths.iter().flatten().map(|r| {
        8 + if r.is_points() {
            2
        } else {
            r.mask.count_ones().saturating_sub(1)
        }
    });
    each.sum()
}

/// Joins the results of one match where every other requirement is the same:
/// (A and win) or (A and draw) is A and (win or draw).
fn compact_masks(mut paths: Vec<Path>) -> Vec<Path> {
    if paths.len() > MAX_PATHS {
        return paths;
    }
    let ids: BTreeSet<String> = paths
        .iter()
        .flatten()
        .filter(|r| !r.is_points())
        .map(|r| r.game.clone())
        .collect();
    loop {
        let before = paths.len();
        for id in &ids {
            let mut merged: Vec<Path> = vec![];
            let mut indices: BTreeMap<String, usize> = BTreeMap::new();
            for path in paths {
                let mut rest = vec![];
                let mut mask = ANY;
                for r in &path {
                    if !r.is_points() && r.game == *id {
                        mask &= r.mask;
                    } else {
                        rest.push(r.clone());
                    }
                }
                let key = conjunction_key(&rest);
                if let Some(&index) = indices.get(&key) {
                    let j = merged[index]
                        .iter()
                        .position(|r| !r.is_points() && r.game == *id);
                    if let Some(j) = j {
                        let combined = &mut merged[index];
                        combined[j].mask |= mask;
                        if combined[j].mask == ANY {
                            combined.remove(j);
                        }
                    }
                } else {
                    indices.insert(key, merged.len());
                    merged.push(path);
                }
            }
            paths = merged;
        }
        if paths.len() == before {
            return paths;
        }
    }
}

/// Gives each shared result to the simplest scenario first; each later one keeps
/// only results not already shown. On too much work, it keeps the scenarios.
fn disjoint(paths: Vec<Path>) -> Vec<Path> {
    if paths.len() > MAX_PATHS {
        return paths;
    }
    let mut ordered = paths.clone();
    ordered.sort_by_key(|path| (path.len(), conjunction_key(path)));
    let mut kept: Vec<Path> = vec![];
    let mut work = 0;
    for path in ordered {
        let mut remaining = vec![path];
        for prior in &kept {
            let mut next = vec![];
            for part in &remaining {
                work += 1;
                if work > MAX_SUBTRACTIONS {
                    return paths;
                }
                next.extend(subtract(part, prior));
                if kept.len() + next.len() > MAX_PATHS {
                    return paths;
                }
            }
            remaining = next;
            if remaining.is_empty() {
                break;
            }
        }
        kept.extend(remaining);
    }
    kept
}

/// `source` and not `covered`, as scenarios that don't overlap.
fn subtract(source: &Path, covered: &Path) -> Vec<Path> {
    if covered
        .iter()
        .any(|want| mask_of(source, &want.game) & want.mask == 0)
    {
        return vec![source.clone()];
    }
    let mut remaining = source.clone();
    let mut parts = vec![];
    for want in covered {
        let mask = mask_of(&remaining, &want.game);
        let outside = mask & !want.mask;
        if outside != 0 {
            parts.push(with_mask(&remaining, &want.game, outside));
        }
        remaining = with_mask(&remaining, &want.game, mask & want.mask);
    }
    parts
}

fn mask_of(path: &[Requirement], game: &str) -> u8 {
    path.iter().find(|r| r.game == game).map_or(ANY, |r| r.mask)
}

fn with_mask(path: &[Requirement], game: &str, mask: u8) -> Path {
    let mut out = path.to_vec();
    if let Some(r) = out.iter_mut().find(|r| r.game == game) {
        r.mask = mask;
    } else {
        out.push(Requirement::result(game, mask));
    }
    out
}

/// Pulls out requirements that scenarios share: A&B or A&C is A and (B or C). It
/// nests only so deep, past which a flat "or" keeps every alternative.
fn factor(paths: Vec<Path>, depth: usize) -> Expression {
    let paths = unique(paths);
    if paths.iter().any(Vec::is_empty) {
        return Expression::default();
    }
    if let [only] = paths.as_slice() {
        return Expression {
            conditions: only.clone(),
            alternatives: vec![],
        };
    }
    let mut masks: BTreeMap<&str, BTreeSet<u8>> = BTreeMap::new();
    for r in paths.iter().flatten().filter(|r| !r.is_points()) {
        masks.entry(&r.game).or_default().insert(r.mask);
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut best = Requirement::default();
    let (mut best_count, mut best_priority) = (1, -1);
    for r in paths.iter().flatten() {
        let count = counts.entry(r.key()).or_default();
        *count += 1;
        let count = *count;
        if count < 2 {
            continue;
        }
        let priority = if count == paths.len() {
            2
        } else {
            i32::from(!r.is_points() && masks[r.game.as_str()].len() > 1)
        };
        if priority > best_priority || (priority == best_priority && count > best_count) {
            best = r.clone();
            (best_count, best_priority) = (count, priority);
        }
    }
    // Shared requirements stay on one level. Pull them all out even at the limit,
    // rather than repeat them in every scenario.
    if best_count == 1 || (depth >= 3 && best_priority != 2) {
        let alternatives = paths.into_iter().map(|conditions| Expression {
            conditions,
            alternatives: vec![],
        });
        return Expression {
            conditions: vec![],
            alternatives: alternatives.collect(),
        };
    }
    let key = best.key();
    let (mut with, mut without) = (vec![], vec![]);
    for path in paths {
        if path.iter().any(|r| r.key() == key) {
            with.push(path.into_iter().filter(|r| r.key() != key).collect());
        } else {
            without.push(path);
        }
    }
    let mut branch = factor(with, depth + 1);
    branch.conditions.insert(0, best);
    if without.is_empty() {
        return branch;
    }
    // Siblings add no level, so each can group one shared result.
    let other = factor(without, depth);
    let mut alternatives = vec![branch];
    if other.conditions.is_empty() && !other.alternatives.is_empty() {
        alternatives.extend(other.alternatives);
    } else {
        alternatives.push(other);
    }
    Expression {
        conditions: vec![],
        alternatives,
    }
}

/// Merges one-match own results only where what they need is the same, as draw
/// and loss become "Draw or lose".
fn combine_own_single_results(groups: Vec<Group>) -> Vec<Group> {
    let mut out: Vec<Group> = vec![];
    for group in groups {
        if group.own.len() != 1 || !group.alternative_own.is_empty() {
            out.push(group);
            continue;
        }
        let prior = out.iter_mut().find(|prior| {
            prior.own.len() == 1
                && prior.alternative_own.is_empty()
                && prior.own[0].game == group.own[0].game
                && prior.help_key() == group.help_key()
        });
        match prior {
            Some(prior) => prior.own[0].mask |= group.own[0].mask,
            None => out.push(group),
        }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Matches named by their IDs, at successive kickoffs, and team codes that are
    /// the teams' IDs.
    pub struct Fixture {
        pub ids: Vec<String>,
        teams: Vec<[String; 2]>,
        kickoffs: Vec<Timestamp>,
    }

    impl Fixture {
        pub fn new(games: &[(&str, &str, &str)]) -> Self {
            let kickoff = |at: usize| format!("2026-10-1{at}T00:00:00Z").parse().unwrap();
            Self {
                ids: games.iter().map(|(id, ..)| (*id).into()).collect(),
                teams: games
                    .iter()
                    .map(|(_, home, away)| [(*home).into(), (*away).into()])
                    .collect(),
                kickoffs: (0..games.len()).map(kickoff).collect(),
            }
        }

        pub fn codes(&self) -> BTreeMap<&String, &String> {
            self.teams
                .iter()
                .flatten()
                .map(|team| (team, team))
                .collect()
        }

        pub fn games(&self) -> BTreeMap<&String, Game<'_>> {
            let each = self.ids.iter().zip(&self.teams).zip(&self.kickoffs);
            each.map(|((id, [home, away]), kickoff)| {
                let game = Game {
                    home,
                    away,
                    kickoff: *kickoff,
                };
                (id, game)
            })
            .collect()
        }
    }

    pub fn result(game: &str, mask: u8) -> Requirement {
        Requirement::result(game, mask)
    }

    /// Numbers that repeat from run to run.
    struct Random(u64);

    impl Random {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    pub fn factor(paths: Vec<Path>, depth: usize) -> Expression {
        super::factor(paths, depth)
    }

    /// Whether the groups allow exactly the results that the clauses do.
    pub fn assert_equivalent(
        fixtures: Fixtures,
        clauses: &[Vec<(String, u8)>],
        groups: &[Group],
        team: &str,
    ) {
        let ids: Vec<&str> = fixtures.games.keys().map(|id| id.as_str()).collect();
        let all = |path: &[Requirement], assignment: &BTreeMap<&str, usize>| {
            path.iter().all(|r| fixtures.matches(r, assignment))
        };
        for combination in 0..3_usize.pow(u32::try_from(ids.len()).unwrap()) {
            let assignment: BTreeMap<&str, usize> = ids
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    (
                        *id,
                        combination / 3_usize.pow(u32::try_from(i).unwrap()) % 3,
                    )
                })
                .collect();
            let clinches = clauses.iter().any(|clause| {
                clause
                    .iter()
                    .all(|(game, mask)| mask & (1 << assignment[game.as_str()]) != 0)
            });
            let shown = groups.iter().any(|g| {
                let own = all(&g.own, &assignment)
                    || (!g.alternative_own.is_empty() && all(&g.alternative_own, &assignment));
                let paths = if g.summary_overflow {
                    g.paths.clone()
                } else {
                    g.summary.combinations()
                };
                own && paths.iter().any(|path| all(path, &assignment))
            });
            assert_eq!(clinches, shown, "{assignment:?} for {team}: {clauses:?}");
        }
    }

    #[test]
    fn groups_keep_every_result_that_clinches() {
        let fixture = Fixture::new(&[
            ("own1", "a", "b"),
            ("own2", "c", "a"),
            ("s1", "s", "b"),
            ("s2", "c", "s"),
            ("r1", "b", "c"),
        ]);
        let games = fixture.games();
        let fixtures = Fixtures { games: &games };
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        for _ in 0..150 {
            let mut clauses = vec![];
            for _ in 0..=random.below(14) {
                let mut clause = vec![];
                for id in &fixture.ids {
                    if random.below(3) != 0 {
                        let mask = u8::try_from(1 + random.below(7)).unwrap();
                        clause.push((id.clone(), mask));
                    }
                }
                clauses.push(clause);
            }
            let groups = fixtures.groups(&clauses, "a", &|_| String::new());
            assert_equivalent(fixtures, &clauses, &groups, "a");
        }
    }

    #[test]
    fn a_flat_list_holds_exactly_where_the_scenarios_do() {
        let games: Vec<_> = (0..5).map(|i| format!("game-{i}")).collect();
        let named: Vec<(&str, &str, &str)> = games
            .iter()
            .map(|id| (id.as_str(), "busy", id.as_str()))
            .collect();
        let fixture = Fixture::new(&named);
        let games = fixture.games();
        let fixtures = Fixtures { games: &games };
        let ids = &fixture.ids;
        let mut random = Random(0x2545_f491_4f6c_dd1d);
        let mut flat = 0;
        for _ in 0..4000 {
            let mut paths = vec![vec![]; 1 + usize::try_from(random.below(4)).unwrap()];
            for path in &mut paths {
                for id in &ids[..=usize::try_from(random.below(5)).unwrap()] {
                    if random.below(2) == 0 {
                        let mask = u8::try_from(1 + random.below(6)).unwrap();
                        path.push(result(id, mask));
                    }
                }
                if random.below(5) == 0 {
                    path.push(Requirement {
                        game: ids[0].clone(),
                        second: ids[1].clone(),
                        team: "busy".into(),
                        points: u32::try_from(1 + random.below(4)).unwrap(),
                        ..Requirement::default()
                    });
                }
            }
            let Some((need, list)) = fixtures.flat_requirements(&paths) else {
                continue;
            };
            flat += 1;
            for combination in 0..243 {
                let assignment: BTreeMap<&str, usize> = ids
                    .iter()
                    .enumerate()
                    .map(|(i, id)| {
                        (
                            id.as_str(),
                            combination / 3_usize.pow(u32::try_from(i).unwrap()) % 3,
                        )
                    })
                    .collect();
                let allowed = paths
                    .iter()
                    .any(|path| path.iter().all(|r| fixtures.matches(r, &assignment)));
                let held = list
                    .iter()
                    .filter(|r| fixtures.matches(r, &assignment))
                    .count();
                assert_eq!(
                    allowed,
                    held >= need,
                    "{paths:?}: at least {need} of {list:?}"
                );
            }
        }
        assert!(flat >= 1000, "only {flat} had one list");
    }
}
