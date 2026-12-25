//! A contender's clinching page before the matches left are few enough to answer
//! for the rest of the season, such as
//! `/seasons/2026/regular-season/clinching/gotham-fc`: one line per outcome, with
//! the default model's chance and whether it's settled, or how many wins clinch it
//! without help.
//!
//! The chances are the forecast's: the rest of the season and the Playoffs,
//! played with no result assumed. Every page shares one run of it.

use std::collections::BTreeMap;

use askama::Template;
use nwsl_engine::clinching_team::chance_text;
use serde::Serialize;

use super::baseline::Baseline;
use super::clinching::{NoHelpState, Settled, Standing};
use super::clinching_team_page::{Contender, TeamOption, frame};
use super::clinching_words::Words;
use super::forecasts;
use super::layout::Layout;
use super::menu::{Menu, Section};
use super::stage::{CLINCHING, Phase};
use super::{Input, Page as Planned};
use crate::catalog::{self, League, Stage};
use crate::records::{self, Team};

#[derive(Template)]
#[template(path = "clinching_outlook.html")]
struct Page<'a> {
    layout: Layout,
    name: &'a str,
    address: &'a str,
    matchday: &'a str,
    options: Vec<TeamOption>,
    lines: Vec<LineText<'a>>,
    model: Option<&'static str>,
}

struct LineText<'a> {
    title: &'static str,
    chance: String,
    settled: &'a str,
    wins: Option<&'a Wins>,
}

/// What a team's page is drawn from.
#[derive(Serialize)]
struct Facts {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    menu: Menu,
    team: String,
    contenders: Vec<Contender>,
    /// The team's number in the simulation.
    number: usize,
    lines: Vec<Line>,
    baseline: Baseline,
}

/// One outcome.
#[derive(Serialize)]
struct Line {
    title: &'static str,
    places: usize,
    /// Whether it's still open, so that it has a chance.
    open: bool,
    settled: String,
    wins: Option<Wins>,
}

/// The matches that clinch an outcome without help.
#[derive(Serialize)]
struct Wins {
    count: usize,
    /// The opponents, as HTML.
    parts: String,
}

/// Plans each contender's page. `statuses` are what each team has clinched and
/// what its own wins can do, and `words` name the matches that those wins are.
#[allow(clippy::too_many_arguments)]
pub fn pages<'a>(
    stage: &'static Stage,
    league: &League,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
    teams: &BTreeMap<&'a String, &'a Team>,
    statuses: &[Standing],
    words: &Words,
    contenders: &[Contender],
) -> Result<Vec<(String, Planned<'a>)>, String> {
    // Every page shares one run of it.
    let baseline = Baseline::new(stage, league, record, input)?;
    let mut pages = vec![];
    for contender in contenders {
        let number = teams.keys().position(|id| **id == contender.id);
        let number = number.ok_or("a contender doesn't play in the season")?;
        let facts = Facts {
            stage,
            phase,
            menu: Menu::new(input, stage.season, Section::Clinching).below(),
            team: contender.id.clone(),
            contenders: contenders.to_vec(),
            number,
            lines: lines(league, statuses, words, contender),
            baseline: baseline.clone(),
        };
        pages.push((contender.address.clone(), Planned::new(facts, draw)));
    }
    Ok(pages)
}

/// Each outcome, and how it stands.
fn lines(
    league: &League,
    statuses: &[Standing],
    words: &Words,
    contender: &Contender,
) -> Vec<Line> {
    let name = &contender.name;
    let mut lines = vec![];
    for outcome in league.outcomes {
        let of = |s: &&Standing| s.places == outcome.places;
        let status = statuses.iter().filter(of).find(|s| *s.team == contender.id);
        let clinched = |s: &&Standing| s.status == Settled::Clinched;
        let taken = statuses.iter().filter(of).filter(clinched).count();
        let mut line = Line {
            title: outcome.label,
            places: outcome.places,
            open: false,
            settled: String::new(),
            wins: None,
        };
        if status.is_some_and(|s| s.status == Settled::Clinched) {
            line.settled = format!("{name} has clinched {}.", outcome.phrase);
        } else if taken >= outcome.places {
            line.settled = impossible(name, outcome);
        } else {
            line.open = true;
            let state = status.map(|s| s.without_help.state);
            let matches = status.map_or(&[][..], |s| &s.without_help.matches);
            match state {
                Some(NoHelpState::Guaranteed) if !matches.is_empty() => {
                    let ids: Vec<String> = matches.iter().map(|id| (*id).clone()).collect();
                    line.wins = Some(Wins {
                        count: ids.len(),
                        parts: words.html(&words.rival_matches(&ids, &contender.id)),
                    });
                }
                Some(NoHelpState::Impossible) => {
                    line.settled = "Can’t clinch by winning alone.".into();
                }
                _ => line.settled = "The wins needed aren’t available right now.".into(),
            }
        }
        lines.push(line);
    }
    lines
}

/// Says that a team can't get an outcome.
fn impossible(name: &str, outcome: &catalog::Outcome) -> String {
    let (verb, what) = match outcome.label {
        "Playoffs" => ("make", "the playoffs"),
        "Shield" => ("win", outcome.phrase),
        _ => ("get", outcome.phrase),
    };
    format!("{name} can’t {verb} {what}.")
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let contender = facts.contenders.iter().find(|c| c.id == facts.team);
    let contender = contender.ok_or("the team isn't a contender")?;
    let answer = facts.baseline.answer();
    let positions = answer.and_then(|a| a.teams.get(facts.number));
    let positions = positions.map_or(&[][..], |team| &team.positions);
    let lines = facts
        .lines
        .iter()
        .map(|line| {
            let chance = if line.open && positions.len() >= line.places {
                let mut chance = 0.0;
                for share in &positions[..line.places] {
                    chance += share;
                }
                chance_text(Some(chance))
            } else {
                String::new()
            };
            LineText {
                title: line.title,
                chance,
                settled: &line.settled,
                wins: line.wins.as_ref(),
            }
        })
        .collect();
    let (layout, options) = frame(
        stage,
        facts.phase,
        facts.menu.clone(),
        contender,
        &facts.contenders,
    );
    let matchday = format!("{}{CLINCHING}", stage.path());
    let page = Page {
        layout,
        name: &contender.name,
        address: &contender.address,
        matchday: &matchday,
        options,
        lines,
        model: answer.map(|_| forecasts::DEFAULT_NAME),
    };
    page.render().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(label: &'static str, phrase: &'static str) -> catalog::Outcome {
        catalog::Outcome {
            label,
            phrase,
            places: 1,
        }
    }

    /// No copy of the season has an outcome that other teams took.
    #[test]
    fn an_outcome_others_took_is_out_of_reach() {
        let cases = [
            ("Shield", "the Shield", "Bay FC can’t win the Shield."),
            (
                "Playoff bye",
                "a playoff bye",
                "Bay FC can’t get a playoff bye.",
            ),
            (
                "Home playoff game",
                "a home playoff game",
                "Bay FC can’t get a home playoff game.",
            ),
            (
                "Playoffs",
                "a playoff spot",
                "Bay FC can’t make the playoffs.",
            ),
        ];
        for (label, phrase, sentence) in cases {
            assert_eq!(impossible("Bay FC", &outcome(label, phrase)), sentence);
        }
    }
}
