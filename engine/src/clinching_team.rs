//! Clinching team pages and Decision Day rows, drawn as HTML.
//!
//! The publisher and browsers draw clinching team pages from the same season data
//! file ([`Data`]), using [`crate::clinching_answers`] for the exact answers
//! and [`crate::forecast`] for the chances. Decision Day (`/clinching`) uses
//! [`decisions`] to render each contender's rows through the same wording.

mod parts;
mod tiebreaks;
mod view;
mod words;

#[cfg(test)]
mod tests;

use askama::Template;
use serde::{Deserialize, Serialize};

use crate::clinching_answers::{self, AnswerRow, Answers, FinishShare, ScoreRecord};
use crate::forecast::{self, Forecast, Seeding, forecast};
pub use crate::web::Answer;
use crate::web::{
    Assumed, Fixture, Match, Team, check_fixtures, is_default, parse_assumed, play_matches,
};
pub use parts::chance_text;
use words::merged_match_rows;

/// One season's clinching team-page data file, shared across all teams.
///
/// Teams are numbered from 0 in team-ID order. Matches are numbered from 0 in
/// match-ID order (matching [`crate::forecast`]). Fixtures list every pending
/// match in kickoff order, ties broken by match ID, pointing into `matches`.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Data {
    pub season: String,
    pub playoff_places: usize,
    pub achievements: Vec<Achievement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seed_pairs: Vec<[usize; 2]>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub record: ScoreRecord,
    /// Points that the league took from each team. Empty for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deductions: Vec<u32>,
    /// True when no team has more than one match left on the real schedule
    /// (ignoring visitor assumptions).
    #[serde(default, skip_serializing_if = "is_default")]
    pub complete: bool,
    pub teams: Vec<Team>,
    pub matches: Vec<Match>,
    pub fixtures: Vec<Fixture>,
    /// Missing when the season has no bracket/seed pairs or forecast fit failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forecast: Option<ForecastData>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Achievement {
    pub id: String,
    pub top_k: usize,
}

/// Inputs to run the default forecast model in the publisher or a browser.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ForecastData {
    pub model_name: String,
    pub iterations: usize,
    pub seed: u64,
    /// Expected goals for each pending match, in `Data::matches` order.
    pub expected: Vec<[f64; 2]>,
    /// See [`forecast::Request::spread`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spread: Vec<f64>,
}

/// Request to draw one team's clinching page scenario root as HTML.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub data: Data,
    /// The target team's ID.
    pub team: String,
    /// Assumed results as `game-id:{h|d|a}`.
    #[serde(default)]
    pub assumed: Vec<String>,
}

/// Request to render Decision Day clinching and elimination rows for contenders.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct DecisionsRequest {
    pub data: Data,
    /// Contender team IDs, in table order.
    pub teams: Vec<String>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct DecisionLine {
    pub phrase: String,
    pub rows_html: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct TeamDecision {
    pub team: String,
    pub lines: Vec<DecisionLine>,
    pub eliminated_html: String,
}

impl Data {
    pub fn check(&self) -> Result<(), String> {
        let teams = self.teams.len();
        if teams == 0 {
            return Err("no teams in clinching data".into());
        }
        if self
            .matches
            .iter()
            .any(|m| m.home >= teams || m.away >= teams || m.home == m.away)
        {
            return Err("a match has an unknown team".into());
        }
        let pending_count = self.matches.iter().filter(|m| m.score.is_none()).count();
        if self.fixtures.len() != pending_count {
            return Err(format!(
                "fixtures list {} pending matches; expected {pending_count}",
                self.fixtures.len()
            ));
        }
        check_fixtures(&self.matches, &self.fixtures)?;
        if let Some(fc) = &self.forecast
            && fc.expected.len() != pending_count
        {
            return Err("forecast expected goals don't cover every pending match".into());
        }
        Ok(())
    }

    /// The chances with no results assumed, from [`Data::forecast`], if it has
    /// one. Every team's page shares them, so a caller that draws several can
    /// run them once and pass them to [`draw_baseline`].
    pub fn baseline_forecast(&self) -> Result<Option<Forecast>, String> {
        self.check()?;
        let Some(fc) = &self.forecast else {
            return Ok(None);
        };
        forecast(&self.forecast_question(fc, &Assumed::new())).map(Some)
    }

    fn team_index(&self, id: &str) -> Result<usize, String> {
        self.teams
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| format!("unknown team {id:?}"))
    }

    fn forecast_question(&self, fc: &ForecastData, assumed: &Assumed) -> forecast::Request {
        let matches = play_matches(&self.matches, &fc.expected, assumed);
        forecast::Request {
            teams: self.teams.len(),
            matches,
            playoff_places: self.playoff_places,
            iterations: fc.iterations,
            seed: fc.seed,
            bracket: None,
            seed_pairs: self.seed_pairs.clone(),
            deductions: self.deductions.clone(),
            spread: fc.spread.clone(),
        }
    }
}

/// Draws a team's clinching page root body as HTML, or refuses an invalid/stale
/// scenario.
pub fn draw(request: &Request) -> Result<Answer, String> {
    let data = &request.data;
    data.check()?;
    let team_idx = data.team_index(&request.team)?;
    let assumed = match parse_assumed(&data.matches, &request.assumed) {
        Ok(assumed) => assumed,
        Err(refusal) => return Ok(Answer::Refused(refusal)),
    };

    let seedings = data
        .forecast
        .as_ref()
        .map(|fc| forecast::seedings(&data.forecast_question(fc, &assumed), team_idx))
        .transpose()?;
    render(data, team_idx, &assumed, seedings.as_deref()).map(Answer::Html)
}

/// Draws a team's page as [`draw`] does with no results assumed, from
/// [`Data::baseline_forecast`].
pub fn draw_baseline(
    data: &Data,
    team: &str,
    forecast: Option<&Forecast>,
) -> Result<String, String> {
    data.check()?;
    let teams = data.forecast.as_ref().map(|_| data.teams.len());
    if forecast.map(|forecast| forecast.teams.len()) != teams {
        return Err("the forecast isn't of this season".into());
    }
    let seedings = forecast.map(|forecast| forecast.seedings.as_slice());
    render(data, data.team_index(team)?, &Assumed::new(), seedings)
}

fn render(
    data: &Data,
    team_idx: usize,
    assumed: &Assumed,
    seedings: Option<&[Seeding]>,
) -> Result<String, String> {
    let model_name = data.forecast.as_ref().filter(|_| seedings.is_some());
    let model_name = model_name.map(|forecast| forecast.model_name.as_str());
    let answers = solve_answers(data, team_idx, assumed, seedings)?;
    let merged_line_rows: Vec<Vec<AnswerRow>> = answers
        .lines
        .iter()
        .map(|line| merged_match_rows(&answers.games, &line.rows))
        .collect();
    let page = view::TeamPage::new(
        data,
        team_idx,
        assumed,
        &answers,
        &merged_line_rows,
        model_name,
    );
    page.render()
        .map(|html| html.trim().to_string())
        .map_err(|e| e.to_string())
}

/// Renders Decision Day clinching and elimination rows for each contender team.
pub fn decisions(request: &DecisionsRequest) -> Result<Vec<TeamDecision>, String> {
    let data = &request.data;
    data.check()?;
    let empty = Assumed::new();
    let mut out = Vec::with_capacity(request.teams.len());
    for team_id in &request.teams {
        let team_idx = data.team_index(team_id)?;
        let answers = solve_answers(data, team_idx, &empty, None)?;
        out.push(view::render_decision(data, team_idx, &answers)?);
    }
    Ok(out)
}

/// Builds a `clinching_answers::Request` converting between `Data::matches`
/// (ID order, used by `forecast`) and `Data::fixtures` (kickoff order, used by
/// `clinching_answers`), runs the solver, and remaps the returned match indices
/// back into `Data::matches`.
fn solve_answers(
    data: &Data,
    team_idx: usize,
    assumed: &Assumed,
    seedings: Option<&[Seeding]>,
) -> Result<Answers, String> {
    let mut ca_matches = Vec::with_capacity(data.matches.len());
    let mut ca_to_data = Vec::with_capacity(data.matches.len());

    // 1. Completed matches first.
    for (at, m) in data.matches.iter().enumerate() {
        if m.score.is_some() {
            ca_matches.push(clinching_answers::Match {
                home: m.home,
                away: m.away,
                score: m.score,
                assumed: None,
            });
            ca_to_data.push(at);
        }
    }
    // 2. Pending matches in kickoff order (ties broken by ID), per `fixtures`.
    for f in &data.fixtures {
        let m = &data.matches[f.at];
        ca_matches.push(clinching_answers::Match {
            home: m.home,
            away: m.away,
            score: None,
            assumed: assumed.get(&f.at).copied(),
        });
        ca_to_data.push(f.at);
    }

    // 3. Convert the seedings from forecast match order (ID order,
    //    including assumed matches) to clinching_answers order (kickoff order,
    //    excluding assumed matches).
    let finishes = match seedings {
        Some(seedings) => Some(convert_seedings(data, team_idx, assumed, seedings)?),
        None => None,
    };

    let req = clinching_answers::Request {
        teams: data.teams.len(),
        matches: ca_matches,
        team: team_idx,
        achievements: data.achievements.iter().map(|a| a.top_k).collect(),
        places: data.playoff_places,
        record: data.record,
        deductions: data.deductions.clone(),
        complete: data.complete,
        finishes,
    };

    let mut ans = clinching_answers::answer(&req)?;
    remap_answers(&mut ans, &ca_to_data);
    Ok(ans)
}

fn convert_seedings(
    data: &Data,
    team_idx: usize,
    assumed: &Assumed,
    seedings: &[Seeding],
) -> Result<Vec<FinishShare>, String> {
    // Position of each pending match of `team_idx` inside `seeding.own` (which
    // follows `data.matches` order and includes assumed matches).
    let mut forecast_own_pos = vec![None; data.matches.len()];
    let mut total_own = 0usize;
    for (at, m) in data.matches.iter().enumerate() {
        if m.score.is_none() && (m.home == team_idx || m.away == team_idx) {
            forecast_own_pos[at] = Some(total_own);
            total_own += 1;
        }
    }
    // Positions in `seeding.own` for the team's un-assumed remaining matches,
    // in `data.fixtures` (kickoff) order.
    let mut kickoff_unassumed = Vec::new();
    for f in &data.fixtures {
        if !assumed.contains_key(&f.at)
            && let Some(pos) = forecast_own_pos[f.at]
        {
            kickoff_unassumed.push(pos);
        }
    }

    let mut out = Vec::new();
    for seeding in seedings {
        if seeding.team != team_idx {
            continue;
        }
        if seeding.own.len() != total_own {
            return Err(format!(
                "seeding has {} own results; expected {total_own}",
                seeding.own.len()
            ));
        }
        let own = kickoff_unassumed
            .iter()
            .map(|&pos| seeding.own[pos])
            .collect();
        out.push(FinishShare {
            place: seeding.seed,
            opponent: seeding.opponent,
            own,
            share: seeding.chance,
        });
    }
    Ok(out)
}

fn remap_answers(ans: &mut Answers, map: &[usize]) {
    for g in &mut ans.games {
        *g = map[*g];
    }
    for line in &mut ans.lines {
        remap_rows(&mut line.rows, map);
        if let Some(misses) = &mut line.misses {
            remap_rows(misses, map);
        }
    }
    for finish in &mut ans.finishes {
        remap_rows(&mut finish.rows, map);
        remap_rows(&mut finish.rare, map);
    }
}

fn remap_rows(rows: &mut [AnswerRow], map: &[usize]) {
    for row in rows {
        for rival in &mut row.answer.rivals {
            for g in &mut rival.games {
                *g = map[*g];
            }
        }
        for assumed in &mut row.answer.assumed {
            for g in &mut assumed.games {
                *g = map[*g];
            }
        }
    }
}
