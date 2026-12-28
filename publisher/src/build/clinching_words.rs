//! How the clinching page words what a matchday can settle for a team: each of
//! its own results, then what that result needs from the other matches.
//! [`super::clinching_scenarios`] works out the scenarios.

use std::collections::BTreeMap;
use std::fmt::Write;

use askama::filters::{Escaper, Html};

use super::clinching_scenarios::{
    ANY, AWAY_WIN, DRAW, Expression, Fixtures, Game, Group, HOME_WIN, NOT_DRAW, Path, Requirement,
};
use super::stage::logo;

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
    pub fn fixtures(&self) -> Fixtures<'_> {
        Fixtures { games: self.games }
    }

    /// Groups a team's scenarios by its own results. The words decide the order of
    /// scenarios of the same size.
    pub fn groups(&self, clauses: &[Vec<(String, u8)>], team: &str) -> Vec<Group> {
        self.fixtures()
            .groups(clauses, team, &|r| self.requirement_text(r))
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

    /// A team's opponents in some matches, as in "(vs POR, at DEN)".
    pub fn rival_matches(&self, ids: &[String], rival: &str) -> Vec<Part> {
        let mut parts = vec![];
        for id in self.fixtures().in_kickoff_order(ids) {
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
            let ids = self
                .fixtures()
                .in_kickoff_order(&[r.game.clone(), r.second.clone()]);
            parts.extend(self.rival_matches(&ids, &r.team));
            return parts;
        }
        let g = self.fixtures().game(&r.game);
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
        let g = self.fixtures().game(&r.game);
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

    /// A group's own results, without the team, as in "Win or draw at KC".
    fn own_heading(&self, g: &Group, team: &str) -> Vec<Part> {
        if g.own.is_empty() {
            let mut parts = vec![Part::text("With any results")];
            parts.extend(self.rival_matches(&g.unrestricted_own, team));
            return parts;
        }
        if g.own.len() == 2
            && (g.alternative_own.len() == 2
                || self.fixtures().own_points(&g.own[0], team)
                    == self.fixtures().own_points(&g.own[1], team))
        {
            let a = self.fixtures().own_points(&g.own[0], team);
            let b = self.fixtures().own_points(&g.own[1], team);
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
            .fixtures()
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
            let win = if self.fixtures().game(&r.game).away == team {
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

    /// What each of a team's own results settles: enough alone, or everything it
    /// needs from the other matches.
    pub fn rows(&self, groups: &[Group], team: &str, elimination: bool) -> Vec<Row> {
        let settled = if elimination {
            "Eliminated"
        } else {
            "Clinches"
        };
        let mut rows = vec![];
        for group in groups {
            let own = self.html(&self.own_heading(group, team));
            let mut result = settled.to_owned();
            let (label, needs) = if group.summary_overflow {
                if let Some(flat) = self.flat(&group.paths) {
                    flat
                } else {
                    // Hundreds of combinations say less than the matches in them.
                    let ids = self
                        .fixtures()
                        .path_matches(&self.fixtures().match_paths(&group.paths));
                    rows.push(Row {
                        own,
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
                own,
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
        let (need, list) = self
            .fixtures()
            .flat_requirements(paths, &self.fixtures().match_paths(paths))?;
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
            .fixtures()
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
            let game = self.fixtures().game(id);
            out.extend([
                Part::team(game.home),
                Part::text("vs"),
                Part::team(game.away),
            ]);
        }
        out
    }
}

pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Text in HTML, escaped as templates do.
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    let _ = Html.write_escaped_str(&mut out, text);
    out
}

#[cfg(test)]
mod tests {
    use super::super::clinching_scenarios::factor;
    use super::super::clinching_scenarios::tests::{Fixture, assert_equivalent, result};
    use super::*;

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
        let rows = words.rows(&[group], "A", false);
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
        let headings: Vec<_> = groups
            .iter()
            .map(|g| words.plain(&words.own_heading(g, "a")))
            .collect();
        assert_eq!(headings, ["Win at b", "Draw at b"]);
        assert_eq!(groups[1].help.conditions.len(), 3);
        assert!(groups[1].help.alternatives.is_empty());
        let help = format!("{:?}", groups[0].help);
        assert!(help.contains("s earns 2+ points (at c, vs d)"), "{help}");
        assert_equivalent(words.fixtures(), &clauses, &groups, "a");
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
        let headings: Vec<_> = groups
            .iter()
            .map(|g| words.plain(&words.own_heading(g, "a")))
            .collect();
        assert_eq!(
            headings,
            [
                "One win and one loss (at b, vs c)",
                "Lose both matches (at b, vs c)"
            ]
        );
        assert_equivalent(words.fixtures(), &clauses, &groups, "a");
        // Different help keeps the two orders apart.
        clauses[1][2].1 = 2;
        let groups = words.groups(&clauses, "a");
        assert_eq!(groups.len(), 3);
        assert_equivalent(words.fixtures(), &clauses, &groups, "a");
    }
}
