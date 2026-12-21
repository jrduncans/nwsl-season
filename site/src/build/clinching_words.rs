//! How the clinching page words what a matchday can settle for a team: each of
//! its own results, then what that result needs from the other matches. It is
//! Go's `clinching_groups.go`, `clinching_matchday.go`, and their helpers, step for
//! step, so that the pages are the same.
//!
//! A scenario is a list of requirements that together settle an outcome. Each
//! allows some results of one match, as a mask of [`HOME_WIN`], [`DRAW`], and
//! [`AWAY_WIN`], or asks for a team's points over two matches.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use askama::filters::Escaper;
use jiff::Timestamp;
use serde::Serialize;

use super::html::GoHtml;
use super::stage::logo;

pub const HOME_WIN: u8 = 1;
pub const DRAW: u8 = 2;
pub const AWAY_WIN: u8 = 4;
const NOT_DRAW: u8 = HOME_WIN | AWAY_WIN;
const ANY: u8 = NOT_DRAW | DRAW;

/// A group's summary lists at most this many scenarios. Past it, it says what
/// they need another way.
const MAX_SUMMARY_PATHS: usize = 12;
/// Steps that compare every pair of scenarios give up past this many.
const MAX_PATHS: usize = 256;
const MAX_SUBTRACTIONS: usize = 65_536;
/// The most matches checked together for one list, at 3^8 combinations.
const MAX_FLAT_MATCHES: usize = 8;

/// A match the words name.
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
    /// How the summary reads it, which orders scenarios of the same size.
    pub text: String,
}

impl Requirement {
    fn result(game: &str, mask: u8) -> Self {
        Self {
            game: game.into(),
            mask,
            ..Self::default()
        }
    }

    fn is_points(&self) -> bool {
        !self.second.is_empty()
    }

    /// Go's key, which identifies a requirement by IDs alone.
    fn key(&self) -> String {
        format!(
            "\"{}\":{}:\"{}\":\"{}\":{}",
            self.game, self.mask, self.team, self.second, self.points
        )
    }
}

type Path = Vec<Requirement>;

/// Scenarios with shared requirements pulled out: the conditions, and then any one
/// of the alternatives.
#[derive(Clone, Debug, Default)]
pub struct Expression {
    conditions: Path,
    alternatives: Vec<Expression>,
}

impl Expression {
    /// Every scenario, in full.
    fn combinations(&self) -> Vec<Path> {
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

/// A piece of worded text: a team's crest and code, or words.
#[derive(Clone, Debug)]
pub struct Part {
    team: Option<String>,
    text: String,
    /// Punctuation that follows the piece before without a space.
    no_space_before: bool,
}

impl Part {
    fn text(text: impl Into<String>) -> Self {
        Self {
            team: None,
            text: text.into(),
            no_space_before: false,
        }
    }

    fn team(id: &str) -> Self {
        Self {
            team: Some(id.into()),
            ..Self::text("")
        }
    }

    fn attached(text: impl Into<String>) -> Self {
        Self {
            no_space_before: true,
            ..Self::text(text)
        }
    }
}

/// The results of one team in the matchday that need the same from the others.
#[derive(Clone, Debug, Default)]
pub struct Group {
    pub heading: Vec<Part>,
    /// Two own matches whose results don't matter.
    unrestricted_own: Vec<String>,
    own: Path,
    /// The same two results the other way round.
    alternative_own: Path,
    summary: Expression,
    summary_overflow: bool,
    help: Expression,
    /// The summary's scenarios, kept when there are too many for it.
    paths: Vec<Path>,
}

impl Group {
    fn help_key(&self) -> String {
        self.help.key()
    }
}

/// One of a team's own results, and what it settles: enough alone ("yes"), or
/// what it needs ("open").
#[derive(Clone)]
pub struct Row {
    pub own: String,
    pub result: String,
    /// One list under the result's "all of", "any of", or "at least".
    pub needs: Vec<String>,
    pub tone: &'static str,
}

/// A condition, or several joined by "and", with a shorter list that must hold as
/// well: "SEA wins vs BOS, and at least 2 of" some others.
struct Condition {
    parts: Vec<Part>,
    label: String,
    of: Vec<Condition>,
}

/// The matches and team codes that the words name.
pub struct Words<'a> {
    pub codes: &'a BTreeMap<&'a String, &'a String>,
    pub games: &'a BTreeMap<&'a String, Game<'a>>,
}

impl Words<'_> {
    fn game(&self, id: &str) -> &Game<'_> {
        self.games
            .get(&id.to_owned())
            .expect("the words have every match they name")
    }

    fn code(&self, team: &str) -> String {
        let code = self.codes.get(&team.to_owned());
        code.map_or_else(String::new, |c| (*c).clone())
    }

    /// A team's code and crest, or words, as HTML.
    pub fn html(&self, parts: &[Part]) -> String {
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 && !part.no_space_before {
                out.push(' ');
            }
            match &part.team {
                Some(id) => {
                    let _ = write!(
                        out,
                        r#"<span class="clinching-team-token"><img class="clinching-path-logo" src="{}" alt="" aria-hidden="true"><span>{}</span></span>"#,
                        escape(&logo(id)),
                        escape(&self.code(id))
                    );
                }
                None => {
                    let _ = write!(out, "<span>{}</span>", escape(&part.text));
                }
            }
        }
        out
    }

    fn plain(&self, parts: &[Part]) -> String {
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 && !part.no_space_before {
                out.push(' ');
            }
            match &part.team {
                Some(id) => out.push_str(&self.code(id)),
                None => out.push_str(&part.text),
            }
        }
        out
    }

    fn before(&self, a: &str, b: &str) -> Ordering {
        let kickoff = |id: &str| self.games.get(&id.to_owned()).map(|g| g.kickoff);
        kickoff(a).cmp(&kickoff(b)).then_with(|| a.cmp(b))
    }

    /// Matches in order of kickoff, then of ID.
    pub fn in_kickoff_order(&self, ids: &[String]) -> Vec<String> {
        let mut out = ids.to_vec();
        out.sort_by(|a, b| self.before(a, b));
        out
    }

    fn requirements_in_kickoff_order(&self, requirements: &[Requirement]) -> Path {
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

    /// A team's opponents in some matches, as in "(vs POR, at DEN)".
    pub fn rival_matches(&self, ids: &[String], rival: &str) -> Vec<Part> {
        let mut parts = vec![];
        for id in self.in_kickoff_order(ids) {
            let Some(game) = self.games.get(&id) else {
                continue;
            };
            let (opponent, venue) = if rival == game.home.as_str() {
                (game.away, "vs")
            } else if rival == game.away.as_str() {
                (game.home, "at")
            } else {
                continue;
            };
            parts.push(Part::text(venue));
            parts.push(Part::team(opponent));
        }
        let count = parts.len() / 2;
        for i in 0..count {
            if i == 0 && ids.len() > 1 {
                parts[0].text = format!("({}", parts[0].text);
            } else if i > 0 {
                parts[i * 2].text = format!(", {}", parts[i * 2].text);
                parts[i * 2].no_space_before = true;
            }
        }
        if count > 0 && ids.len() > 1 {
            parts.push(Part::attached(")"));
        }
        parts
    }

    /// A requirement as a sentence, from a team's side if one is given.
    fn requirement_parts(&self, r: &Requirement, side: Option<&str>) -> Vec<Part> {
        if r.is_points() {
            let mut parts = vec![
                Part::team(&r.team),
                Part::text(format!("earns {}+ points", r.points)),
            ];
            let ids = self.in_kickoff_order(&[r.game.clone(), r.second.clone()]);
            parts.extend(self.rival_matches(&ids, &r.team));
            return parts;
        }
        let g = self.game(&r.game);
        if let Some(side) = side {
            let (opponent, win, venue) = if g.away == side {
                (g.home, AWAY_WIN, "at")
            } else {
                (g.away, HOME_WIN, "vs")
            };
            let verb = match r.mask {
                m if m == win => "wins",
                DRAW => "draws",
                m if m == win | DRAW => "wins or draws",
                ANY => "has any result",
                NOT_DRAW => "does not draw",
                m if m == DRAW | (NOT_DRAW ^ win) => "draws or loses",
                _ => "loses",
            };
            return vec![
                Part::team(side),
                Part::text(verb),
                Part::text(venue),
                Part::team(opponent),
            ];
        }
        let (home, away) = (g.home.as_str(), g.away.as_str());
        let (first, words, second) = match r.mask {
            m if m == HOME_WIN | DRAW => (home, "wins or draws vs", away),
            m if m == DRAW | AWAY_WIN => (away, "wins or draws at", home),
            NOT_DRAW => (home, "does not draw vs", away),
            m if m & HOME_WIN != 0 => (home, "wins vs", away),
            m if m & AWAY_WIN != 0 => (away, "wins at", home),
            _ => (home, "draws vs", away),
        };
        vec![Part::team(first), Part::text(words), Part::team(second)]
    }

    /// The summary's words for a requirement, which order its scenarios.
    fn requirement_text(&self, r: &Requirement) -> String {
        if r.is_points() {
            return self.plain(&self.requirement_parts(r, None));
        }
        let g = self.game(&r.game);
        let (home, away) = (self.code(g.home), self.code(g.away));
        match r.mask {
            m if m == HOME_WIN | DRAW => format!("{home} wins or draws vs {away}"),
            m if m == DRAW | AWAY_WIN => format!("{away} wins or draws at {home}"),
            NOT_DRAW => format!("{home} does not draw vs {away}"),
            m if m & HOME_WIN != 0 => format!("{home} wins vs {away}"),
            m if m & AWAY_WIN != 0 => format!("{away} wins at {home}"),
            _ => format!("{home} draws vs {away}"),
        }
    }

    fn with_texts(&self, paths: &mut [Path]) {
        for path in paths {
            for r in path {
                r.text = self.requirement_text(r);
            }
        }
    }

    fn points(&self, outcome: usize, team: &str, game: &str) -> u32 {
        let game = self.game(game);
        match outcome {
            1 => 1,
            0 if game.home == team => 3,
            2 if game.away == team => 3,
            _ => 0,
        }
    }

    /// A team's points from a single result, or none.
    fn own_points(&self, r: &Requirement, team: &str) -> Option<u32> {
        (0..3)
            .find(|&i| r.mask == 1 << i)
            .map(|i| self.points(i, team, &r.game))
    }

    fn matches(&self, r: &Requirement, assignment: &BTreeMap<&str, usize>) -> bool {
        let outcome = |id: &str| assignment.get(id).copied().unwrap_or(0);
        if !r.is_points() {
            return r.mask & (1 << outcome(&r.game)) != 0;
        }
        self.points(outcome(&r.game), &r.team, &r.game)
            + self.points(outcome(&r.second), &r.team, &r.second)
            >= r.points
    }

    /// Whether every way `source` holds, `target` holds too.
    fn implies(&self, source: &[Requirement], target: &[Requirement]) -> bool {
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
    fn remove_covered(&self, paths: Vec<Path>) -> Vec<Path> {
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
    fn compact_points(&self, mut paths: Vec<Path>) -> Vec<Path> {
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

    fn compact_points_pair(&self, paths: &[Path], a: &str, b: &str, team: &str) -> Vec<Path> {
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
    fn narrow_covered(&self, paths: &[Path]) -> Vec<Path> {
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

    /// Groups a team's scenarios by its own results.
    pub fn groups(&self, clauses: &[Vec<(String, u8)>], team: &str) -> Vec<Group> {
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
                self.with_texts(&mut summary_paths);
                // One level of shared conditions keeps the summary short.
                summary = factor(summary_paths.clone(), 2).ordered();
            }
            self.with_texts(&mut help);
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
        let mut views = combine_own_single_results(views);
        for view in &mut views {
            view.heading = self.own_heading(view, team);
        }
        views
    }

    /// Splits scenarios by each result of the team's own matches in turn, keeping
    /// what each result still needs from the others.
    fn visit(
        &self,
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
    fn combine_own_pairs(&self, groups: Vec<Group>, team: &str) -> Vec<Group> {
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
    fn combine_own_point_totals(&self, groups: &[Group], team: &str) -> Vec<Group> {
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

    /// A group's own results, without the team, as in "Win or draw at KC".
    fn own_heading(&self, g: &Group, team: &str) -> Vec<Part> {
        if g.own.is_empty() {
            let mut parts = vec![Part::text("With any results")];
            parts.extend(self.rival_matches(&g.unrestricted_own, team));
            return parts;
        }
        if g.own.len() == 2
            && (g.alternative_own.len() == 2
                || self.own_points(&g.own[0], team) == self.own_points(&g.own[1], team))
        {
            let a = self.own_points(&g.own[0], team);
            let b = self.own_points(&g.own[1], team);
            let verb = |points| match points {
                Some(0) => "lose",
                Some(1) => "draw",
                Some(3) => "win",
                _ => "",
            };
            let noun = |points| match points {
                Some(0) => "loss",
                Some(1) => "draw",
                Some(3) => "win",
                _ => "",
            };
            let text = if a == b {
                format!("{} both matches", verb(a))
            } else {
                format!("one {} and one {}", noun(a.max(b)), noun(a.min(b)))
            };
            let mut parts = vec![Part::text(capitalize(&text))];
            parts.extend(self.rival_matches(&[g.own[0].game.clone(), g.own[1].game.clone()], team));
            return parts;
        }
        let mut parts = vec![];
        for (i, r) in self
            .requirements_in_kickoff_order(&g.own)
            .iter()
            .enumerate()
        {
            if i > 0 {
                parts.push(Part::text("and"));
            }
            if r.is_points() {
                parts.push(Part::text(format!("Earn {}+ points", r.points)));
                parts.extend(self.rival_matches(&[r.game.clone(), r.second.clone()], team));
                continue;
            }
            let mut p = self.requirement_parts(r, Some(team));
            p.remove(0);
            let win = if self.game(&r.game).away == team {
                AWAY_WIN
            } else {
                HOME_WIN
            };
            let loss = NOT_DRAW ^ win;
            let words = match r.mask {
                m if m == win => Some("Win"),
                DRAW => Some("Draw"),
                m if m == loss => Some("Lose"),
                m if m == win | DRAW => Some("Win or draw"),
                m if m == loss | DRAW => Some("Draw or lose"),
                NOT_DRAW => Some("Win or lose"),
                ANY => Some("Any result"),
                _ => None,
            };
            if let Some(words) = words {
                p[0].text = words.into();
            }
            if i > 0 {
                p[0].text = p[0].text.to_lowercase();
            }
            parts.extend(p);
        }
        parts
    }

    /// Whether a group already says that winning a match clinches, whatever else
    /// happens.
    pub fn repeats_unconditional_win(&self, groups: &[Group], team: &str, game: &str) -> bool {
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

    /// What each own result settles: enough alone, or everything it needs from the
    /// other matches.
    pub fn rows(&self, groups: &[Group], elimination: bool) -> Vec<Row> {
        let settled = if elimination {
            "Eliminated"
        } else {
            "Clinches"
        };
        let mut rows = vec![];
        for group in groups {
            let mut result = settled.to_owned();
            let (label, needs) = if group.summary_overflow {
                if let Some(flat) = self.flat(&group.paths) {
                    flat
                } else {
                    // Hundreds of combinations say less than the matches in them.
                    let ids = self.path_matches(&self.match_paths(&group.paths));
                    rows.push(Row {
                        own: self.html(&group.heading),
                        result: format!("Depends on {} other matches", ids.len()),
                        needs: vec![self.html(&self.list_matches(&ids))],
                        tone: "open",
                    });
                    continue;
                }
            } else {
                self.list(&group.summary)
            };
            let tone = if needs.is_empty() {
                "yes"
            } else {
                if label.is_empty() {
                    result.push_str(" if");
                } else {
                    let _ = write!(result, " if {label}");
                }
                "open"
            };
            rows.push(Row {
                own: self.html(&group.heading),
                result,
                needs: needs.iter().map(|c| self.condition_html(c)).collect(),
                tone,
            });
        }
        rows
    }

    fn condition_html(&self, condition: &Condition) -> String {
        let mut out = self.html(&condition.parts);
        if !condition.of.is_empty() {
            if !condition.parts.is_empty() {
                out.push_str(", and ");
            }
            let _ = write!(
                out,
                r#"<span class="clinching-condition-label">{}:</span><ul class="clinching-rivals">"#,
                escape(&condition.label)
            );
            for c in &condition.of {
                let _ = write!(out, "<li>{}</li>", self.condition_html(c));
            }
            out.push_str("</ul>");
        }
        out
    }

    /// Paths as one list under "all of", "any of", or "at least N of", with no
    /// label for a single condition, or none when no one list is exact.
    fn flat(&self, paths: &[Path]) -> Option<(String, Vec<Condition>)> {
        let (need, list) = self.flat_requirements(paths, &self.match_paths(paths))?;
        let out: Vec<_> = list
            .iter()
            .map(|r| Condition {
                parts: self.joined(std::slice::from_ref(r)),
                label: String::new(),
                of: vec![],
            })
            .collect();
        let label = match need {
            _ if list.len() <= 1 => String::new(),
            n if n == list.len() => "all of".into(),
            1 => "any of".into(),
            n => format!("at least {n} of"),
        };
        Some((label, out))
    }

    /// An expression as one list, with shorter lists inside it where one isn't
    /// enough. It never drops a condition.
    fn list(&self, e: &Expression) -> (String, Vec<Condition>) {
        if let Some(flat) = self.flat(&e.combinations()) {
            return flat;
        }
        let mut out = vec![];
        if !e.conditions.is_empty() {
            for r in &e.conditions {
                out.push(Condition {
                    parts: self.joined(std::slice::from_ref(r)),
                    label: String::new(),
                    of: vec![],
                });
            }
            let (label, of) = self.list(&Expression {
                conditions: vec![],
                alternatives: e.alternatives.clone(),
            });
            out.push(Condition {
                parts: vec![],
                label: capitalize(&label),
                of,
            });
            return ("all of".into(), out);
        }
        for alternative in &e.alternatives {
            let mut condition = Condition {
                parts: self.joined(&alternative.conditions),
                label: String::new(),
                of: vec![],
            };
            if !alternative.alternatives.is_empty() {
                (condition.label, condition.of) = self.list(&Expression {
                    conditions: vec![],
                    alternatives: alternative.alternatives.clone(),
                });
            }
            out.push(condition);
        }
        ("any of".into(), out)
    }

    /// Requirements as one sentence: "DEN wins at KC and NC wins at UTA".
    fn joined(&self, requirements: &[Requirement]) -> Vec<Part> {
        let mut out = vec![];
        let last = requirements.len().saturating_sub(1);
        for (i, r) in self
            .requirements_in_kickoff_order(requirements)
            .iter()
            .enumerate()
        {
            if i > 0 {
                if requirements.len() > 2 {
                    out.push(Part::attached(","));
                }
                if i == last {
                    out.push(Part::text("and"));
                }
            }
            out.extend(self.requirement_parts(r, None));
        }
        out
    }

    /// Matches, home team first: "SEA vs BOS, KC vs DEN".
    fn list_matches(&self, ids: &[String]) -> Vec<Part> {
        let mut out = vec![];
        for (i, id) in ids.iter().enumerate() {
            if i > 0 {
                out.push(Part::attached(","));
            }
            let game = self.game(id);
            out.extend([
                Part::team(game.home),
                Part::text("vs"),
                Part::team(game.away),
            ]);
        }
        out
    }

    /// Paths one match at a time, with a least number of points over two matches
    /// split into the results that reach it.
    fn match_paths(&self, paths: &[Path]) -> Vec<MatchPath> {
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

    fn path_matches(&self, paths: &[MatchPath]) -> Vec<String> {
        let ids: BTreeSet<_> = paths.iter().flat_map(|p| p.keys().cloned()).collect();
        self.in_kickoff_order(&ids.into_iter().collect::<Vec<_>>())
    }

    /// Requirements as "at least `need` of `list`", or none when no one list is
    /// exact. An empty list needs nothing.
    fn flat_requirements(
        &self,
        requirements: &[Path],
        paths: &[MatchPath],
    ) -> Option<(usize, Path)> {
        if requirements.iter().any(Vec::is_empty) {
            return Some((0, vec![]));
        }
        if let [only] = requirements {
            let list = self.requirements_in_kickoff_order(only);
            return Some((list.len(), list));
        }
        let ids = self.path_matches(paths);
        if ids.len() <= MAX_FLAT_MATCHES
            && let Some(counted) = counted(paths, &ids)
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

pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Text in HTML, escaped as Go's templates do.
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    let _ = GoHtml.write_escaped_str(&mut out, text);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Matches named by their IDs, at successive kickoffs, and team codes that are
    /// the teams' IDs.
    struct Fixture {
        ids: Vec<String>,
        teams: Vec<[String; 2]>,
        kickoffs: Vec<Timestamp>,
    }

    impl Fixture {
        fn new(games: &[(&str, &str, &str)]) -> Self {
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

        fn codes(&self) -> BTreeMap<&String, &String> {
            self.teams
                .iter()
                .flatten()
                .map(|team| (team, team))
                .collect()
        }

        fn games(&self) -> BTreeMap<&String, Game<'_>> {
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

    fn result(game: &str, mask: u8) -> Requirement {
        Requirement::result(game, mask)
    }

    /// A list as text, with its nested lists after a "+".
    fn show(words: &Words, label: &str, list: &[Condition]) -> String {
        let out: Vec<_> = list
            .iter()
            .map(|c| {
                let mut text = words.plain(&c.parts);
                if !c.of.is_empty() {
                    let _ = write!(text, " + {}", show(words, &c.label, &c.of));
                }
                text
            })
            .collect();
        format!("{label}[{}]", out.join("; "))
    }

    fn lettered() -> Fixture {
        let games = ["a", "b", "c", "d", "e"].map(|id| {
            let home: &'static str = Box::leak(id.to_uppercase().into_boxed_str());
            let away: &'static str = Box::leak(format!("{home}x").into_boxed_str());
            (id, home, away)
        });
        Fixture::new(&games)
    }

    #[test]
    fn a_list_keeps_every_condition() {
        let fixture = lettered();
        let (codes, games) = (fixture.codes(), fixture.games());
        let words = Words {
            codes: &codes,
            games: &games,
        };
        let r = result;
        let cases = [
            (
                vec![
                    vec![r("a", HOME_WIN)],
                    vec![r("a", DRAW | AWAY_WIN), r("b", HOME_WIN)],
                ],
                "any of[A wins vs Ax; B wins vs Bx]",
            ),
            (
                vec![
                    vec![r("a", 1), r("b", 1)],
                    vec![r("a", 1), r("c", 1)],
                    vec![r("b", 1), r("c", 1)],
                ],
                "at least 2 of[A wins vs Ax; B wins vs Bx; C wins vs Cx]",
            ),
            (
                vec![
                    vec![r("a", 1), r("b", 1)],
                    vec![r("a", 1), r("c", 1), r("d", 1)],
                ],
                "all of[A wins vs Ax;  + Any of[B wins vs Bx; C wins vs Cx and D wins vs Dx]]",
            ),
            (
                vec![
                    vec![r("e", 1), r("a", 1), r("b", 1)],
                    vec![r("e", 1), r("a", 1), r("c", 1)],
                    vec![r("e", 1), r("b", 1), r("c", 1)],
                    vec![r("d", 1)],
                ],
                "any of[E wins vs Ex + at least 2 of[A wins vs Ax; B wins vs Bx; C wins vs Cx]; D wins vs Dx]",
            ),
        ];
        for (paths, want) in cases {
            let (label, list) = words.list(&factor(paths, 2));
            assert_eq!(show(&words, &label, &list), want);
        }
    }

    #[test]
    fn a_row_with_too_many_combinations_names_its_matches() {
        let fixture = Fixture::new(&[("c", "C", "Cx"), ("a", "A", "Ax"), ("b", "B", "Bx")]);
        let (codes, games) = (fixture.codes(), fixture.games());
        let words = Words {
            codes: &codes,
            games: &games,
        };
        // "A and B, or B and C" is neither a count nor a list of single results.
        let paths = vec![
            vec![result("a", 1), result("b", 1)],
            vec![result("b", 1), result("c", 1)],
        ];
        let group = Group {
            summary_overflow: true,
            paths,
            ..Group::default()
        };
        let rows = words.rows(&[group], false);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].result, "Depends on 3 other matches");
        // The words, without the tags around them.
        let mut text = String::new();
        let mut in_tag = false;
        for c in rows[0].needs[0].chars() {
            match c {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => text.push(c),
                _ => {}
            }
        }
        assert_eq!(text, "C vs Cx, A vs Ax, B vs Bx");
    }

    #[test]
    fn a_draw_keeps_only_the_help_that_a_draw_gets() {
        let fixture = Fixture::new(&[
            ("own", "b", "a"),
            ("s1", "c", "s"),
            ("s2", "s", "d"),
            ("kc", "k", "w"),
        ]);
        let (codes, games) = (fixture.codes(), fixture.games());
        let words = Words {
            codes: &codes,
            games: &games,
        };
        let clause = |conditions: &[(&str, u8)]| {
            conditions
                .iter()
                .map(|(game, mask)| ((*game).to_owned(), *mask))
                .collect()
        };
        let clauses = vec![
            clause(&[("own", 4), ("kc", 3), ("s1", 4)]),
            clause(&[("own", 4), ("kc", 3), ("s2", 1)]),
            clause(&[("own", 4), ("kc", 3), ("s1", 6), ("s2", 3)]),
            clause(&[("own", 6), ("kc", 1), ("s1", 4), ("s2", 1)]),
        ];
        let groups = words.groups(&clauses, "a");
        let headings: Vec<_> = groups.iter().map(|g| words.plain(&g.heading)).collect();
        assert_eq!(headings, ["Win at b", "Draw at b"]);
        assert_eq!(groups[1].help.conditions.len(), 3);
        assert!(groups[1].help.alternatives.is_empty());
        let help = format!("{:?}", groups[0].help);
        assert!(help.contains("s earns 2+ points (at c, vs d)"), "{help}");
        assert_equivalent(&words, &clauses, &groups, "a");
    }

    #[test]
    fn either_order_of_two_results_is_named_once() {
        let fixture = Fixture::new(&[("one", "b", "a"), ("two", "a", "c"), ("help", "b", "c")]);
        let (codes, games) = (fixture.codes(), fixture.games());
        let words = Words {
            codes: &codes,
            games: &games,
        };
        let clause = |conditions: &[(&str, u8)]| {
            conditions
                .iter()
                .map(|(game, mask)| ((*game).to_owned(), *mask))
                .collect()
        };
        let mut clauses: Vec<Vec<(String, u8)>> = vec![
            clause(&[("one", 4), ("two", 4), ("help", 1)]),
            clause(&[("one", 1), ("two", 1), ("help", 1)]),
            clause(&[("one", 1), ("two", 4)]),
        ];
        let groups = words.groups(&clauses, "a");
        let headings: Vec<_> = groups.iter().map(|g| words.plain(&g.heading)).collect();
        assert_eq!(
            headings,
            [
                "One win and one loss (at b, vs c)",
                "Lose both matches (at b, vs c)"
            ]
        );
        assert_equivalent(&words, &clauses, &groups, "a");
        // Different help keeps the two orders apart.
        clauses[1][2].1 = 2;
        let groups = words.groups(&clauses, "a");
        assert_eq!(groups.len(), 3);
        assert_equivalent(&words, &clauses, &groups, "a");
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

    /// Whether the groups allow exactly the results that the clauses do.
    fn assert_equivalent(
        words: &Words,
        clauses: &[Vec<(String, u8)>],
        groups: &[Group],
        team: &str,
    ) {
        let ids: Vec<&str> = words.games.keys().map(|id| id.as_str()).collect();
        let all = |path: &[Requirement], assignment: &BTreeMap<&str, usize>| {
            path.iter().all(|r| words.matches(r, assignment))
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
        let (codes, games) = (fixture.codes(), fixture.games());
        let words = Words {
            codes: &codes,
            games: &games,
        };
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
            let groups = words.groups(&clauses, "a");
            assert_equivalent(&words, &clauses, &groups, "a");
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
        let (codes, games) = (fixture.codes(), fixture.games());
        let words = Words {
            codes: &codes,
            games: &games,
        };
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
            let Some((need, list)) = words.flat_requirements(&paths, &words.match_paths(&paths))
            else {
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
                    .any(|path| path.iter().all(|r| words.matches(r, &assignment)));
                let held = list
                    .iter()
                    .filter(|r| words.matches(r, &assignment))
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
