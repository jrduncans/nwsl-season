//! Askama view models for clinching team pages and Decision Day rows.

use askama::Template;

use crate::clinching_answers::{Answers, LineState};
use crate::forecast_lab::{
    Assumed, Assumption, MAX_ASSUMED, Open, Team, assumed_views, link_assumed, open_fixtures,
    sorted_teams,
};

use super::Data;
use super::parts::{
    Part, achievement_phrase, achievement_title, assumption_parts, capitalize, chance_text,
    finish_matchup, likelihood_text, ordinal_rank,
};
use super::words::{
    TonedRow, clinch_words, clinched_sentence, finish_words, impossible_sentence,
    merged_match_rows, miss_words, toned_answer_rows,
};

/// Maximum number of likeliest first-round opponents listed per exact finish.
const MAX_OPPONENTS: usize = 3;

#[derive(Template)]
#[template(path = "clinching_team.html")]
pub struct TeamPage<'a> {
    team: &'a Team,
    fixed: usize,
    remaining: usize,
    teams: Vec<&'a Team>,
    open: Vec<Open<'a>>,
    assumptions: Vec<Assumption<'a>>,
    reset: String,
    clinching: bool,
    summary_assumptions: Vec<Vec<Part<'a>>>,
    eliminated: bool,
    lines: Vec<LineView<'a>>,
    finishes: Vec<FinishView<'a>>,
    model: Option<&'a str>,
}

pub struct LineView<'a> {
    pub title: String,
    pub chance: String,
    pub settled: String,
    pub rows: Vec<TonedRow<'a>>,
}

pub struct FinishView<'a> {
    pub place: String,
    pub matchup: String,
    pub chance: String,
    pub opponents: Vec<OpponentView<'a>>,
    pub rows: Vec<TonedRow<'a>>,
    pub rare: Vec<TonedRow<'a>>,
}

pub struct OpponentView<'a> {
    pub team: &'a Team,
    pub likelihood: String,
}

#[derive(Template)]
#[template(path = "clinching_rows.html")]
pub struct RowsFragment<'a> {
    pub rows: Vec<TonedRow<'a>>,
}

impl<'a> TeamPage<'a> {
    pub fn new(
        data: &'a Data,
        team_idx: usize,
        assumed: &Assumed,
        answers: &'a Answers,
        merged_line_rows: &'a [Vec<crate::clinching_answers::AnswerRow>],
        model: Option<&'a str>,
    ) -> Self {
        let team = &data.teams[team_idx];
        let has_assumed = !assumed.is_empty();
        let remaining = data.matches.iter().filter(|m| m.score.is_none()).count();
        let summary_assumptions = assumption_parts(
            assumed,
            team_idx,
            &data.teams,
            &data.matches,
            &data.fixtures,
        );
        let lines = build_lines(data, team_idx, has_assumed, answers, merged_line_rows);
        let finishes = build_finishes(data, team_idx, answers);
        let eliminated = answers.finishes.is_empty()
            && !answers
                .lines
                .iter()
                .any(|line| line.state != LineState::Impossible);

        Self {
            team,
            fixed: assumed.len(),
            remaining,
            teams: sorted_teams(&data.teams),
            open: open_fixtures(&data.teams, &data.matches, &data.fixtures, assumed),
            assumptions: assumed_views(&data.teams, &data.matches, &data.fixtures, assumed, None),
            reset: link_assumed(&data.matches, None, &Assumed::new()),
            clinching: true,
            summary_assumptions,
            eliminated,
            lines,
            finishes,
            model,
        }
    }

    fn at_limit(&self) -> bool {
        self.fixed >= MAX_ASSUMED
    }

    fn can_add(&self) -> bool {
        !self.open.is_empty() && !self.at_limit()
    }
}

fn build_lines<'a>(
    data: &'a Data,
    team_idx: usize,
    has_assumed: bool,
    answers: &'a Answers,
    merged_line_rows: &'a [Vec<crate::clinching_answers::AnswerRow>],
) -> Vec<LineView<'a>> {
    let team = &data.teams[team_idx];
    let clinch = clinch_words();
    answers
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let id = &data.achievements[i].id;
            let title = achievement_title(id);
            match line.state {
                LineState::Clinched => LineView {
                    title,
                    chance: String::new(),
                    settled: clinched_sentence(&team.name, id, has_assumed),
                    rows: Vec::new(),
                },
                LineState::Impossible => LineView {
                    title,
                    chance: String::new(),
                    settled: impossible_sentence(&team.name, id, has_assumed),
                    rows: Vec::new(),
                },
                LineState::Open => LineView {
                    title,
                    chance: chance_text(line.chance),
                    settled: String::new(),
                    rows: toned_answer_rows(
                        team_idx,
                        &answers.games,
                        &merged_line_rows[i],
                        &clinch,
                        &data.teams,
                        &data.matches,
                    ),
                },
            }
        })
        .collect()
}

fn build_finishes<'a>(
    data: &'a Data,
    team_idx: usize,
    answers: &'a Answers,
) -> Vec<FinishView<'a>> {
    answers
        .finishes
        .iter()
        .map(|finish| {
            let mut matchup = String::new();
            for &[a, b] in &data.seed_pairs {
                if a == finish.place {
                    matchup = capitalize(&finish_matchup(a, b));
                } else if b == finish.place {
                    matchup = capitalize(&finish_matchup(b, a));
                }
            }
            let words = finish_words(finish.place);
            let rows = toned_answer_rows(
                team_idx,
                &answers.games,
                &finish.rows,
                &words,
                &data.teams,
                &data.matches,
            );
            let rare = toned_answer_rows(
                team_idx,
                &answers.games,
                &finish.rare,
                &words,
                &data.teams,
                &data.matches,
            );
            let mut sorted_opponents = finish.opponents.clone();
            sorted_opponents.sort_by(|a, b| b.share.total_cmp(&a.share));
            let opponents = sorted_opponents
                .into_iter()
                .take(MAX_OPPONENTS)
                .map(|opp| OpponentView {
                    team: &data.teams[opp.team],
                    likelihood: likelihood_text(opp.share, opp.share >= 1.0 - 1e-12),
                })
                .collect();
            FinishView {
                place: ordinal_rank(finish.place),
                matchup,
                chance: chance_text(finish.chance),
                opponents,
                rows,
                rare,
            }
        })
        .collect()
}

/// Renders one contender's Decision Day open clinching lines and playoff
/// elimination rows as finished `clinchingAnswerRow` HTML.
pub fn render_decision(
    data: &Data,
    team_idx: usize,
    answers: &Answers,
) -> Result<super::TeamDecision, String> {
    let clinch = clinch_words();
    let miss = miss_words();
    let mut lines = Vec::new();
    let mut eliminated_html = String::new();

    for (i, line) in answers.lines.iter().enumerate() {
        if line.state != LineState::Open {
            continue;
        }
        let id = &data.achievements[i].id;
        let merged = merged_match_rows(&answers.games, &line.rows);
        let rows: Vec<_> = toned_answer_rows(
            team_idx,
            &answers.games,
            &merged,
            &clinch,
            &data.teams,
            &data.matches,
        )
        .into_iter()
        .filter(|row| row.tone != "no")
        .collect();
        if !rows.is_empty() {
            let html = RowsFragment { rows }.render().map_err(|e| e.to_string())?;
            lines.push(super::DecisionLine {
                phrase: achievement_phrase(id),
                rows_html: html.trim().to_string(),
            });
        }

        if id == "playoffs"
            && let Some(misses) = &line.misses
        {
            let merged_misses = merged_match_rows(&answers.games, misses);
            let elim_rows: Vec<_> = toned_answer_rows(
                team_idx,
                &answers.games,
                &merged_misses,
                &miss,
                &data.teams,
                &data.matches,
            )
            .into_iter()
            .filter(|row| row.tone != "no")
            .collect();
            if !elim_rows.is_empty() {
                let html = RowsFragment { rows: elim_rows }
                    .render()
                    .map_err(|e| e.to_string())?;
                eliminated_html = html.trim().to_string();
            }
        }
    }

    Ok(super::TeamDecision {
        team: data.teams[team_idx].id.clone(),
        lines,
        eliminated_html,
    })
}
