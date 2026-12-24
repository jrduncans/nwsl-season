//! Words clinching answer rows, rival limits, own results, and settled lines.

use std::fmt::Write;

use crate::clinching_answers::{Answer, AnswerKind, AnswerRow, RivalLimit};
use crate::league::Played;
use crate::web::{Match, Team};

use super::parts::{
    MASK_AWAY, MASK_DRAW, MASK_HOME, Part, achievement_phrase, all_matches, capitalize,
    elimination_phrase, likelihood_text, match_points, ordinal_rank, points_text,
    rival_fixture_parts, single_match_requirement_parts,
};
use super::tiebreaks::{
    TiebreakDetails, TiebreakWords, all_of, answer_tiebreak_details, record_text,
};

const RECORD_ONLY: &str = "Only with a scoreline no match in our data has had";

pub struct AnswerWords {
    pub yes: String,
    pub no: String,
}

pub fn clinch_words() -> AnswerWords {
    AnswerWords {
        yes: "Clinches".into(),
        no: "Misses out".into(),
    }
}

pub fn miss_words() -> AnswerWords {
    AnswerWords {
        yes: "Eliminated".into(),
        no: "Still in it".into(),
    }
}

pub fn finish_words(place: usize) -> AnswerWords {
    let rank = ordinal_rank(place);
    AnswerWords {
        yes: format!("Finishes {rank}"),
        no: format!("Can’t finish {rank}"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Yes,
    No,
    Open,
}

impl Tone {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
            Self::Open => "open",
        }
    }
}

impl std::fmt::Display for Tone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An answer row styled by its tone: yes, no, or open.
pub struct TonedRow<'a> {
    pub tone: Tone,
    pub own: Vec<Part<'a>>,
    pub result: String,
    pub needs: Vec<Vec<Part<'a>>>,
    pub details: Option<TiebreakDetails<'a>>,
}

/// Joins the results of a team's only remaining match that have the same
/// answer, so "Win or draw" is one row.
pub fn merged_match_rows(own_games: &[usize], rows: &[AnswerRow]) -> Vec<AnswerRow> {
    if own_games.len() != 1 {
        return rows.to_vec();
    }
    let mut merged: Vec<AnswerRow> = Vec::new();
    for row in rows {
        if let Some(last) = merged.last_mut()
            && row.answer.kind != AnswerKind::Many
            && last.answer == row.answer
        {
            last.own.extend(row.own.iter().cloned());
            last.chance = None;
            continue;
        }
        merged.push(row.clone());
    }
    merged
}

pub fn toned_answer_rows<'a>(
    team: usize,
    own_games: &[usize],
    rows: &'a [AnswerRow],
    words: &AnswerWords,
    teams: &'a [Team],
    matches: &[Match],
) -> Vec<TonedRow<'a>> {
    rows.iter()
        .map(|row| clinching_answer_row(team, own_games, row, words, teams, matches))
        .collect()
}

pub fn clinching_answer_row<'a>(
    team: usize,
    own_games: &[usize],
    row: &'a AnswerRow,
    words: &AnswerWords,
    teams: &'a [Team],
    matches: &[Match],
) -> TonedRow<'a> {
    let answer = &row.answer;
    let tone = match answer.kind {
        AnswerKind::Yes => Tone::Yes,
        AnswerKind::No if answer.assumed.is_empty() => Tone::No,
        AnswerKind::No | AnswerKind::Needs | AnswerKind::Many => Tone::Open,
    };
    let own = own_result_parts(team, own_games, &row.own, teams, matches);
    let mut needs = Vec::new();
    let result = match answer.kind {
        AnswerKind::Yes => words.yes.clone(),
        AnswerKind::No => {
            if answer.assumed.is_empty() {
                words.no.clone()
            } else {
                RECORD_ONLY.into()
            }
        }
        AnswerKind::Many => {
            if let Some(chance) = row.chance {
                // A zero share of a finite simulation is rare, not impossible.
                format!(
                    "{} chance; depends on results for {} teams",
                    likelihood_text(chance.max(1e-9), false),
                    answer.matter
                )
            } else {
                format!("Depends on results for {} teams", answer.matter)
            }
        }
        AnswerKind::Needs => {
            let mut heading = format!("{} if", words.yes);
            if let Some(shared) = shared_match_parts(answer, teams, matches) {
                needs.push(shared);
            } else {
                let n = answer.rivals.len();
                if n > 1 {
                    if answer.need == n {
                        heading.push_str(" all of");
                    } else if answer.need == 1 {
                        heading.push_str(" any of");
                    } else {
                        let _ = write!(heading, " at least {} of", answer.need);
                    }
                }
                for rival in &answer.rivals {
                    needs.push(rival_limit_parts(rival, team, teams, matches));
                }
            }
            heading
        }
    };
    let details = answer_tiebreak_details(answer, team, teams);
    TonedRow {
        tone,
        own,
        result,
        needs,
        details,
    }
}

/// Words an answer whose two rivals only have to get one result against each
/// other: "NC draws vs DEN", not a limit for each.
fn shared_match_parts<'a>(
    answer: &Answer,
    teams: &'a [Team],
    matches: &[Match],
) -> Option<Vec<Part<'a>>> {
    if answer.rivals.len() != 2 || answer.need != 2 {
        return None;
    }
    let game_idx = *answer.rivals[0].games.first()?;
    for rival in &answer.rivals {
        if rival.games.len() != 1 || rival.tiebreak.is_some() || rival.games[0] != game_idx {
            return None;
        }
    }
    let m = &matches[game_idx];
    let mut mask = MASK_HOME | MASK_DRAW | MASK_AWAY;
    for rival in &answer.rivals {
        for (outcome, bit) in [
            (Played::HomeWin, MASK_HOME),
            (Played::Draw, MASK_DRAW),
            (Played::AwayWin, MASK_AWAY),
        ] {
            let pts = match_points(m, outcome, rival.rival);
            if (rival.ahead && pts < rival.points) || (!rival.ahead && pts > rival.points) {
                mask &= !bit;
            }
        }
    }
    Some(single_match_requirement_parts(
        m,
        mask,
        Some(answer.rivals[0].rival),
        teams,
    ))
}

fn verb_for_points(points: i32) -> &'static str {
    match points {
        3 => "win",
        1 => "draw",
        _ => "lose",
    }
}

/// Names a row's own results: "Win both (vs WAS, at LOU)", "Win one, draw one
/// (…)" when the order doesn't matter, or each match's result.
pub fn own_result_parts<'a>(
    team: usize,
    own_games: &[usize],
    own: &[Vec<Played>],
    teams: &'a [Team],
    matches: &[Match],
) -> Vec<Part<'a>> {
    if own_games.is_empty() {
        return vec![Part::text("With these results")];
    }
    let result = |match_pos: usize, outcome: Played| -> i32 {
        match_points(&matches[own_games[match_pos]], outcome, team)
    };
    let first = &own[0];
    let mut count = [0usize; 4]; // indexed by points: 0, 1, 3
    for (i, &outcome) in first.iter().enumerate() {
        count[result(i, outcome) as usize] += 1;
    }
    let distinct = count.iter().filter(|&&c| c > 0).count();
    let n = first.len();
    // Three draws can share a row with a win and two losses.
    let summary = if n > 1 && distinct == 1 && own.len() == 1 {
        let pts = [3, 1, 0].into_iter().find(|&p| count[p] > 0).unwrap_or(0);
        let all = all_matches(n).replace("both matches", "both");
        format!("{} {all}", verb_for_points(pts as i32))
    } else if n == 1 {
        own.iter()
            .map(|results| verb_for_points(result(0, results[0])))
            .collect::<Vec<_>>()
            .join(" or ")
    } else if n == 2 && own.len() == 2 {
        [3, 1, 0]
            .into_iter()
            .filter(|&p| count[p] > 0)
            .map(|p| format!("{} one", verb_for_points(p as i32)))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    };
    if !summary.is_empty() {
        let mut parts = vec![Part::text(capitalize(&summary))];
        parts.extend(rival_fixture_parts(own_games, team, teams, matches));
        return parts;
    }
    let mut parts = Vec::new();
    for (alternative, results) in own.iter().enumerate() {
        for (i, &outcome) in results.iter().enumerate() {
            let verb = verb_for_points(result(i, outcome));
            if parts.is_empty() {
                parts.push(Part::text(capitalize(verb)));
            } else if i == 0 && alternative > 0 {
                parts.push(Part::attached(format!("; or {verb}")));
            } else {
                parts.push(Part::attached(format!(", {verb}")));
            }
            parts.extend(rival_fixture_parts(&own_games[i..=i], team, teams, matches));
        }
    }
    parts
}

/// Words one rival's limit: "WAS draws or loses vs CHI", or with a tiebreak
/// margin when level on points.
pub fn rival_limit_parts<'a>(
    limit: &RivalLimit,
    team: usize,
    teams: &'a [Team],
    matches: &[Match],
) -> Vec<Part<'a>> {
    let n = limit.games.len();
    let points = limit.points;
    let rival = Part::team(&teams[limit.rival]);
    let fixtures = rival_fixture_parts(&limit.games, limit.rival, teams, matches);
    let with = |text: String| {
        let mut out = vec![rival.clone(), Part::text(text)];
        out.extend(fixtures.clone());
        out
    };
    let Some(tb) = limit.tiebreak else {
        return with(limit_text(limit.ahead, points, n));
    };
    let clause = TiebreakWords {
        tb,
        team,
        rival: limit.rival,
        teams,
    }
    .holds(!limit.ahead);
    if n == 0 {
        return clause.parts(None, teams);
    }
    let after = |mut parts: Vec<Part<'a>>,
                 join: std::borrow::Cow<'static, str>,
                 clause: super::tiebreaks::TiebreakClause<'a>| {
        parts.push(Part::attached(join));
        if clause.subject == Some(limit.rival) && !clause.possessive {
            parts.extend(clause.rest);
        } else {
            parts.extend(clause.parts(Some(limit.rival), teams));
        }
        parts
    };
    let mut record = record_text(points, n);
    let max_pts = 3 * n as i32;
    if (!limit.ahead && points == max_pts) || (limit.ahead && points == 0) {
        if n == 1 {
            let mut parts = vec![Part::text("If")];
            parts.extend(with(record));
            parts.push(Part::attached(","));
            parts.extend(clause.parts(Some(limit.rival), teams));
            return parts;
        }
        let lead = if limit.ahead {
            "doesn’t lose "
        } else {
            "doesn’t win "
        };
        return after(
            with(format!("{lead}{}", all_of(n))),
            ", or does but".into(),
            clause,
        );
    }
    if points == 0 || points == max_pts {
        return after(with(record), ", and".into(), clause);
    }
    let (step, join) = if limit.ahead {
        (1, " and")
    } else {
        (-1, " but")
    };
    let mut next = points + step;
    if next == max_pts - 1 {
        next += step;
    }
    if points != 0 && n > 1 {
        record = format!("earns {points}");
    }
    after(
        with(limit_text(limit.ahead, next, n)),
        format!(", or {record}{join}").into(),
        clause,
    )
}

/// Says what a rival with a plain limit may do.
fn limit_text(ahead: bool, points: i32, n: usize) -> String {
    if n == 0 {
        return "finishes level on points".into();
    }
    let max_pts = 3 * n as i32;
    if points == 0 || points == max_pts {
        let mut text = record_text(points, n);
        if n > 1 {
            text.push_str(" matches");
        }
        return text;
    }
    if n == 1 {
        return if ahead {
            "wins or draws".into()
        } else {
            "draws or loses".into()
        };
    }
    if !ahead && points >= max_pts - 2 {
        format!("doesn’t win {}", all_matches(n))
    } else if ahead {
        format!("earns at least {}", points_text(points))
    } else {
        format!("earns at most {}", points_text(points))
    }
}

pub fn clinched_sentence(name: &str, achievement_id: &str, assumed: bool) -> String {
    let phrase = achievement_phrase(achievement_id);
    if assumed {
        format!("{name} will have clinched {phrase} with these assumptions.")
    } else {
        format!("{name} has clinched {phrase}.")
    }
}

pub fn impossible_sentence(name: &str, achievement_id: &str, assumed: bool) -> String {
    let verb = match achievement_id {
        "playoffs" => "make",
        "shield" => "win",
        _ => "get",
    };
    let given = if assumed {
        " with these assumptions"
    } else {
        ""
    };
    format!(
        "{name} can’t {verb} {}{given}.",
        elimination_phrase(achievement_id)
    )
}
