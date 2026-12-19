//! Words tiebreak conditions, exceptions, and math details for clinching rows.

use crate::clinching_answers::{Answer, AssumedTiebreak, LevelRule, Tiebreak};
use crate::web::Team;

use super::parts::{Part, parts_text, points_text};

/// Names every exception to a row and shows the math behind its margins.
#[derive(Clone, Debug)]
pub struct TiebreakDetails<'a> {
    pub summary: Vec<Part<'a>>,
    pub lines: Vec<Vec<Part<'a>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    AtMost,
    AtLeast,
    Exactly,
}

impl Bound {
    fn flip(self) -> Self {
        match self {
            Self::AtMost => Self::AtLeast,
            Self::AtLeast => Self::AtMost,
            Self::Exactly => Self::Exactly,
        }
    }

    fn text(self, k: i32) -> String {
        match self {
            Self::Exactly => format!("exactly {k}"),
            Self::AtMost if k == 1 => "1".into(),
            Self::AtMost => format!("{k} or less"),
            Self::AtLeast => format!("{k} or more"),
        }
    }
}

/// A subject team and what it does. Without a subject, `rest` is the whole
/// clause.
pub struct TiebreakClause<'a> {
    pub subject: Option<usize>,
    pub rest: Vec<Part<'a>>,
    /// `rest` follows "UTA’s", not "UTA".
    pub possessive: bool,
    /// The clause already states the subject's result.
    pub says_result: bool,
}

impl<'a> TiebreakClause<'a> {
    /// Words the clause, calling the team `it` "it" / "its".
    pub fn parts(self, it: Option<usize>, teams: &'a [Team]) -> Vec<Part<'a>> {
        let Some(subject) = self.subject else {
            return self.rest;
        };
        let mut out = if Some(subject) == it {
            vec![Part::text(if self.possessive { "its" } else { "it" })]
        } else if self.possessive {
            vec![Part::team(&teams[subject]), Part::attached("’s")]
        } else {
            vec![Part::team(&teams[subject])]
        };
        out.extend(self.rest);
        out
    }
}

/// Words one tiebreak between a page's team and a rival.
#[derive(Clone, Copy)]
pub struct TiebreakWords<'a> {
    pub tb: Tiebreak,
    pub team: usize,
    pub rival: usize,
    pub teams: &'a [Team],
}

impl<'a> TiebreakWords<'a> {
    /// What puts the team ahead of the rival, or the rival ahead of it.
    pub fn holds(self, team_ahead: bool) -> TiebreakClause<'a> {
        if self.tb.goals_only {
            let margin = self.tb.goals_margin();
            if team_ahead {
                self.outscores(self.rival, self.team, Bound::AtMost, margin)
            } else {
                self.outscores(self.rival, self.team, Bound::AtLeast, margin + 1)
            }
        } else if team_ahead {
            self.gain(Bound::AtMost, self.tb.gain)
        } else {
            self.gain(Bound::AtLeast, self.tb.gain + 1)
        }
    }

    /// Words a bound on what the rival gains on the team in goal difference.
    /// With one match each, the margins of those matches say it.
    fn gain(self, mut b: Bound, mut k: i32) -> TiebreakClause<'a> {
        let by = |team: usize, verb: &str, b: Bound, k: i32| TiebreakClause {
            subject: Some(team),
            rest: vec![Part::text(format!("{verb} by {}", b.text(k)))],
            possessive: false,
            says_result: team == self.rival,
        };
        let Some(single) = self.tb.single else {
            return self.gains(self.rival, self.team, b, k);
        };
        if single.own == 0 && single.rival == 0 {
            return self.gains(self.rival, self.team, b, k);
        }
        if single.shared {
            // A match between the two moves their gap by twice its margin.
            let verb = if single.own > 0 {
                b = b.flip();
                k = -k;
                "wins"
            } else {
                "loses"
            };
            if b == Bound::AtLeast {
                k += 1;
            }
            return by(self.team, verb, b, k / 2);
        }
        if single.own == 0 {
            return if single.rival > 0 {
                by(self.rival, "wins", b, k)
            } else {
                by(self.rival, "loses", b.flip(), -k)
            };
        }
        if single.rival == 0 {
            return if single.own > 0 {
                by(self.team, "wins", b.flip(), -k)
            } else {
                by(self.team, "loses", b, k)
            };
        }
        if single.own > 0 && single.rival > 0 {
            return self.compare(self.rival, self.team, "wins", b, k);
        }
        if single.own < 0 && single.rival < 0 {
            return self.compare(self.team, self.rival, "loses", b, k);
        }
        if single.own > 0 {
            b = b.flip();
            k = -k;
        }
        if b == Bound::AtMost && k == 2 {
            return TiebreakClause {
                subject: None,
                rest: vec![Part::text("both matches are decided by one goal")],
                possessive: false,
                says_result: false,
            };
        }
        TiebreakClause {
            subject: Some(self.rival),
            possessive: true,
            says_result: false,
            rest: vec![
                Part::text("margin and"),
                Part::team(&self.teams[self.team]),
                Part::attached("’s"),
                Part::text(format!("add up to {}", b.text(k))),
            ],
        }
    }

    /// Words a bound on what one team gains on another, always as a gain.
    fn gains(
        self,
        mut first: usize,
        mut second: usize,
        mut b: Bound,
        mut k: i32,
    ) -> TiebreakClause<'a> {
        if k < 0 || (k == 0 && b == Bound::AtLeast) {
            std::mem::swap(&mut first, &mut second);
            b = b.flip();
            k = -k;
        }
        let amount = if k == 0 {
            "nothing".into()
        } else if k == 1 && b == Bound::AtMost {
            "1 or less".into() // unlike a margin, a gain can be nothing
        } else {
            b.text(k)
        };
        TiebreakClause {
            subject: Some(first),
            possessive: false,
            says_result: false,
            rest: vec![
                Part::text(format!("gains {amount} on")),
                Part::team(&self.teams[second]),
                Part::text("in goal difference"),
            ],
        }
    }

    /// Words a bound on how much bigger one team's margin is than another's,
    /// when both win or both lose.
    fn compare(
        self,
        mut first: usize,
        mut second: usize,
        verb: &str,
        mut b: Bound,
        mut k: i32,
    ) -> TiebreakClause<'a> {
        if k < 0 || (k == 0 && b == Bound::AtMost) {
            std::mem::swap(&mut first, &mut second);
            b = b.flip();
            k = -k;
        }
        let text = if k == 0 && b == Bound::Exactly {
            "by exactly as much as".into()
        } else if k == 0 {
            "by at least as much as".into()
        } else if b == Bound::AtLeast && k == 1 {
            "by more than".into()
        } else if b == Bound::AtLeast {
            format!("by at least {k} more goals than")
        } else if b == Bound::Exactly {
            format!("by exactly {} more than", goals_text(k))
        } else {
            format!("by at most {} more than", goals_text(k))
        };
        TiebreakClause {
            subject: Some(first),
            possessive: false,
            says_result: first == self.rival,
            rest: vec![
                Part::text(format!("{verb} {text}")),
                Part::team(&self.teams[second]),
            ],
        }
    }

    fn outscores(
        self,
        mut first: usize,
        mut second: usize,
        mut b: Bound,
        mut k: i32,
    ) -> TiebreakClause<'a> {
        if k < 0 || (k == 0 && b == Bound::AtLeast) {
            std::mem::swap(&mut first, &mut second);
            b = b.flip();
            k = -k;
        }
        let rest = if k == 0 {
            vec![
                Part::text("doesn’t outscore"),
                Part::team(&self.teams[second]),
            ]
        } else if b == Bound::AtMost {
            vec![
                Part::text("doesn’t outscore"),
                Part::team(&self.teams[second]),
                Part::text(format!("by {} or more", k + 1)),
            ]
        } else {
            vec![
                Part::text("outscores"),
                Part::team(&self.teams[second]),
                Part::text(format!("by {}", b.text(k))),
            ]
        };
        TiebreakClause {
            subject: Some(first),
            possessive: false,
            says_result: false,
            rest,
        }
    }

    /// Shows the numbers behind a margin: the gap now, and what happens if the
    /// two finish level on it.
    fn explain(self) -> Vec<Part<'a>> {
        let team = Part::team(&self.teams[self.team]);
        let rival = Part::team(&self.teams[self.rival]);
        let mut parts = lead_parts(
            team.clone(),
            rival.clone(),
            self.tb.level_gain(),
            "on goal difference",
        );
        if self.tb.goals_only {
            parts.push(Part::attached("."));
            parts.push(Part::text(
                "These results keep them level, so goals scored decides",
            ));
            parts.extend(self.goals_lead());
            parts.push(Part::attached("."));
            parts.extend(self.head_to_head());
            return parts;
        }
        parts.push(Part::attached("."));
        if self.tb.rule == LevelRule::NeverLevel {
            return parts;
        }
        parts.push(Part::text("If they finish level,"));
        let first = if self.tb.gain == self.tb.level_gain() {
            team
        } else {
            rival
        };
        if !self.tb.undecided {
            let reason = match self.tb.rule {
                LevelRule::Wins => "has more wins.",
                LevelRule::Goals => "has scored more goals.",
                LevelRule::HeadToHead => "wins on head-to-head.",
                LevelRule::NeverLevel => unreachable!("returned above"),
            };
            parts.push(first);
            parts.push(Part::text(reason));
            return parts;
        }
        if self.tb.rule == LevelRule::Wins {
            parts.push(Part::text("more wins decides, then goals scored"));
        } else {
            parts.push(Part::text("goals scored decides"));
        }
        parts.extend(self.goals_lead());
        parts.push(Part::attached("."));
        parts.extend(self.head_to_head());
        parts
    }

    /// Who leads on goals scored, in parentheses.
    fn goals_lead(self) -> Vec<Part<'a>> {
        let mut lead = lead_parts(
            Part::team(&self.teams[self.team]),
            Part::team(&self.teams[self.rival]),
            self.tb.team_goals - self.tb.rival_goals,
            "now",
        );
        lead[0].no_space_before = true;
        let mut out = Vec::with_capacity(lead.len() + 2);
        out.push(Part::text("("));
        out.extend(lead);
        out.push(Part::attached(")"));
        out
    }

    fn head_to_head(self) -> Vec<Part<'a>> {
        let lead = Part::text("If that’s level too,");
        match self.tb.head_to_head {
            1 => vec![
                lead,
                Part::team(&self.teams[self.team]),
                Part::text("wins on head-to-head."),
            ],
            -1 => vec![
                lead,
                Part::team(&self.teams[self.rival]),
                Part::text("wins on head-to-head."),
            ],
            _ => vec![
                lead,
                Part::text("head-to-head decides, then disciplinary points."),
            ],
        }
    }
}

fn goals_text(n: i32) -> String {
    if n == 1 {
        "1 goal".into()
    } else {
        format!("{n} goals")
    }
}

fn lead_parts<'a>(team: Part<'a>, rival: Part<'a>, lead: i32, measure: &str) -> Vec<Part<'a>> {
    match lead.cmp(&0) {
        std::cmp::Ordering::Greater => {
            vec![
                team,
                Part::text("leads"),
                rival,
                Part::text(format!("by {lead} {measure}")),
            ]
        }
        std::cmp::Ordering::Less => vec![
            rival,
            Part::text("leads"),
            team,
            Part::text(format!("by {} {measure}", -lead)),
        ],
        std::cmp::Ordering::Equal => {
            vec![
                team,
                Part::text("and"),
                rival,
                Part::text(format!("are level {measure}")),
            ]
        }
    }
}

/// How a team takes points from its matches.
pub fn record_text(points: i32, matches: usize) -> String {
    if matches == 1 {
        return match points {
            3 => "wins",
            1 => "draws",
            0 => "loses",
            _ => "",
        }
        .into();
    }
    if points == 3 * matches as i32 {
        format!("wins {}", all_of(matches))
    } else if points == 0 {
        format!("loses {}", all_of(matches))
    } else {
        format!("earns {}", points_text(points))
    }
}

pub fn all_of(matches: usize) -> String {
    if matches == 2 {
        "both".into()
    } else {
        format!("all {matches}")
    }
}

/// One way the usual order of two level teams fails.
struct TiebreakException<'a> {
    words: TiebreakWords<'a>,
    points: i32,
    matches: usize,
    assumed: Option<&'a AssumedTiebreak>,
}

impl<'a> TiebreakException<'a> {
    /// What breaks the usual order.
    fn clause(&self) -> TiebreakClause<'a> {
        let w = self.words;
        let usual = self
            .assumed
            .map_or(w.tb.gain == w.tb.level_gain(), |a| a.team_ahead);
        let underdog = if usual { w.rival } else { w.team };
        if w.tb.goals_only {
            return if self.assumed.is_some() {
                w.holds(!usual)
            } else {
                TiebreakClause {
                    subject: None,
                    rest: vec![Part::text("they finish level on goals scored")],
                    possessive: false,
                    says_result: false,
                }
            };
        }
        let past = self.assumed.is_some_and(|a| a.past);
        if !past {
            if w.tb.fewest_goals > 0 {
                return TiebreakClause {
                    subject: Some(underdog),
                    rest: vec![Part::text(format!(
                        "scores {}",
                        Bound::AtLeast.text(w.tb.fewest_goals)
                    ))],
                    possessive: false,
                    says_result: true,
                };
            }
            return w.gain(Bound::Exactly, w.tb.level_gain());
        }
        if usual {
            let k = if w.tb.undecided {
                w.tb.level_gain()
            } else {
                w.tb.gain + 1
            };
            w.gain(Bound::AtLeast, k)
        } else {
            let k = if w.tb.undecided {
                w.tb.level_gain()
            } else {
                w.tb.gain
            };
            w.gain(Bound::AtMost, k)
        }
    }

    /// Names the exception with the rival's result: "LA draws and UTA wins by
    /// 12 or more".
    fn label(&self) -> Vec<Part<'a>> {
        let clause = self.clause();
        if clause.says_result || self.matches == 0 {
            return clause.parts(None, self.words.teams);
        }
        let mut parts = vec![
            Part::team(&self.words.teams[self.words.rival]),
            Part::text(format!("{} and", record_text(self.points, self.matches))),
        ];
        if clause.subject == Some(self.words.rival) && !clause.possessive {
            parts.extend(clause.rest);
        } else {
            parts.extend(clause.parts(Some(self.words.rival), self.words.teams));
        }
        parts
    }
}

/// Collects an answer's exceptions and the numbers behind each of its
/// tiebreaks. Returns `None` when no tiebreak can matter.
pub fn answer_tiebreak_details<'a>(
    answer: &'a Answer,
    team: usize,
    teams: &'a [Team],
) -> Option<TiebreakDetails<'a>> {
    let mut exceptions = Vec::new();
    let mut words_list = Vec::new();
    for rival in &answer.rivals {
        let Some(tb) = rival.tiebreak else {
            continue;
        };
        let w = TiebreakWords {
            tb,
            team,
            rival: rival.rival,
            teams,
        };
        words_list.push(w);
        if tb.undecided {
            exceptions.push(TiebreakException {
                words: w,
                points: rival.points,
                matches: rival.games.len(),
                assumed: None,
            });
        }
    }
    for assumed in &answer.assumed {
        let w = TiebreakWords {
            tb: assumed.tiebreak,
            team,
            rival: assumed.rival,
            teams,
        };
        words_list.push(w);
        exceptions.push(TiebreakException {
            words: w,
            points: assumed.points,
            matches: assumed.games.len(),
            assumed: Some(assumed),
        });
    }
    if words_list.is_empty() {
        return None;
    }
    // Over several matches each exception is a sentence of its own, so two or
    // more move into the details and the summary names the teams.
    let long = exceptions.len() > 1 && exceptions.iter().any(|e| e.words.tb.single.is_none());
    let mut lines = Vec::with_capacity(words_list.len());
    for w in words_list {
        let mut line = w.explain();
        if long && let Some(exc) = exceptions.iter().find(|e| e.words.rival == w.rival) {
            let mut prefixed = vec![Part::text("Exception:")];
            prefixed.extend(exc.label());
            prefixed.push(Part::attached("."));
            prefixed.extend(line);
            line = prefixed;
        }
        lines.push(line);
    }
    let summary = if exceptions.is_empty() {
        vec![Part::text("Tiebreak details")]
    } else if exceptions.len() == 1 {
        let mut s = vec![Part::text("Exception:")];
        s.extend(exceptions[0].label());
        s
    } else if long {
        let rivals: Vec<usize> = exceptions.iter().map(|e| e.words.rival).collect();
        let mut s = vec![Part::text("Exceptions: goal-difference tiebreaks with")];
        s.extend(team_list_parts(&rivals, "or", teams));
        s
    } else {
        exception_summary(&exceptions, teams)
    };
    Some(TiebreakDetails { summary, lines })
}

/// Lists teams: "KC", "KC or LA", "KC, LA, or UTA".
fn team_list_parts<'a>(ids: &[usize], join: &'static str, teams: &'a [Team]) -> Vec<Part<'a>> {
    let mut out = Vec::new();
    for (i, &id) in ids.iter().enumerate() {
        if i > 0 && ids.len() > 2 {
            out.push(Part::attached(","));
        }
        if i > 0 && i == ids.len() - 1 {
            out.push(Part::text(join));
        }
        out.push(Part::team(&teams[id]));
    }
    out
}

/// Joins exceptions, naming several teams at once when the same thing is true
/// of each: "UTA or POR wins by 12 or more".
fn exception_summary<'a>(exceptions: &[TiebreakException<'a>], teams: &'a [Team]) -> Vec<Part<'a>> {
    struct Group<'a> {
        subjects: Vec<usize>,
        rest: Option<(String, Vec<Part<'a>>)>,
        label: Vec<Part<'a>>,
    }
    let mut groups: Vec<Group<'a>> = Vec::new();
    for exc in exceptions {
        let clause = exc.clause();
        if clause.says_result
            && let Some(subject) = clause.subject
        {
            let rest_text = parts_text(&clause.rest);
            if let Some(group) = groups
                .iter_mut()
                .find(|g| g.rest.as_ref().is_some_and(|(t, _)| t == &rest_text))
            {
                if !group.subjects.contains(&subject) {
                    group.subjects.push(subject);
                }
                continue;
            }
            groups.push(Group {
                subjects: vec![subject],
                rest: Some((rest_text, clause.rest)),
                label: Vec::new(),
            });
            continue;
        }
        groups.push(Group {
            subjects: Vec::new(),
            rest: None,
            label: exc.label(),
        });
    }
    let mut out = vec![Part::text(if groups.len() == 1 {
        "Exception:"
    } else {
        "Exceptions:"
    })];
    for (i, g) in groups.into_iter().enumerate() {
        if i > 0 {
            out.push(Part::attached("; or"));
        }
        out.extend(g.label);
        out.extend(team_list_parts(&g.subjects, "or", teams));
        if let Some((_, rest)) = g.rest {
            out.extend(rest);
        }
    }
    out
}
