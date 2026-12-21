//! A contender's clinching page before the matches left are few enough to answer
//! for the rest of the season, such as
//! `/seasons/2026/regular-season/clinching/gotham-fc`: one line per outcome, with
//! the default model's chance and whether it's settled, or how many wins clinch it
//! without help (Go's `clinchingTeamOutlook`).
//!
//! The chances are Forecast Lab's: the rest of the season and the Playoffs,
//! played with no result assumed. Every page shares one run of it.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use askama::Template;
use nwsl_engine::clinching_team::chance_text;
use nwsl_engine::forecast::{self, Forecast};
use nwsl_engine::forecast_models::Model;
use serde::{Serialize, Serializer};

use super::clinching::{NoHelpState, Settled, Standing};
use super::clinching_data::{Data, ITERATIONS};
use super::clinching_team_page::{Contender, TeamOption, frame};
use super::clinching_words::Words;
use super::forecasts::{self, Season};
use super::layout::Layout;
use super::stage::{CLINCHING, Phase, Pickers};
use super::{Input, Page as Planned};
use crate::catalog::{self, Entrant, Kind, League, Round, Stage};
use crate::records::{self, Team};

#[derive(Template)]
#[template(path = "clinching_outlook.html")]
struct Page<'a> {
    layout: Layout,
    pickers: &'a Pickers,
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
    pickers: Pickers,
    team: String,
    contenders: Vec<Contender>,
    /// The team's number in the simulation.
    number: usize,
    lines: Vec<Line>,
    shared: Shared,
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

/// The question that every page shares, and its answer, worked out for the first
/// page that is drawn. The question decides the answer, so it's the only fact.
#[derive(Clone)]
struct Shared(Rc<SharedData>);

struct SharedData {
    question: Question,
    answer: OnceCell<Option<Forecast>>,
}

impl Serialize for Shared {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.question.serialize(serializer)
    }
}

impl Shared {
    /// None where Go's forecast fails, so the page says chances are unavailable.
    fn answer(&self) -> Option<&Forecast> {
        let answer = self.0.answer.get_or_init(|| {
            let json = serde_json::to_vec(&self.0.question).ok()?;
            let request: forecast::Request = serde_json::from_slice(&json).ok()?;
            forecast::forecast(&request).ok()
        });
        answer.as_ref()
    }
}

/// Forecast Lab's baseline as the engine reads it: Go's `forecastRequest` with
/// nothing assumed.
#[derive(Serialize)]
struct Question {
    teams: usize,
    matches: Vec<QuestionMatch>,
    playoff_places: usize,
    iterations: usize,
    seed: u64,
    bracket: Option<Bracket>,
}

#[derive(Serialize)]
struct QuestionMatch {
    home: usize,
    away: usize,
    score: Option<[i32; 2]>,
    expected: Option<[f64; 2]>,
}

#[derive(Serialize)]
struct Bracket {
    rounds: usize,
    slots: Vec<Slot>,
    advance: Vec<Vec<f64>>,
}

#[derive(Serialize)]
struct Slot {
    round: usize,
    sides: Sides,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Sides {
    Seeds([usize; 2]),
    Winners([usize; 2]),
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
    let season = Season::new(stage, record, input)?;
    let shared = Shared(Rc::new(SharedData {
        question: question(stage, league, record, input, teams, &season)?,
        answer: OnceCell::new(),
    }));
    let mut pages = vec![];
    for contender in contenders {
        let number = teams.keys().position(|id| **id == contender.id);
        let number = number.ok_or("a contender doesn't play in the season")?;
        let facts = Facts {
            stage,
            phase,
            pickers: Pickers::new(input, stage, ""),
            team: contender.id.clone(),
            contenders: contenders.to_vec(),
            number,
            lines: lines(league, statuses, words, contender),
            shared: shared.clone(),
        };
        pages.push((contender.address.clone(), Planned::new(facts, draw)));
    }
    Ok(pages)
}

/// Each outcome, as Go words it.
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

/// Go's `impossibleSentence`.
fn impossible(name: &str, outcome: &catalog::Outcome) -> String {
    let (verb, what) = match outcome.label {
        "Playoffs" => ("make", "the playoffs"),
        "Shield" => ("win", outcome.phrase),
        _ => ("get", outcome.phrase),
    };
    format!("{name} can’t {verb} {what}.")
}

fn question<'a>(
    stage: &'static Stage,
    league: &League,
    record: &'a records::Stage,
    input: &Input,
    teams: &BTreeMap<&'a String, &'a Team>,
    season: &Season,
) -> Result<Question, String> {
    let model = season.forecast(Model::DEFAULT);
    let data = Data::new(stage, league, record, teams, input)?.for_engine()?;
    let mut expected = model.expected.iter();
    let matches = data.matches.iter().map(|m| QuestionMatch {
        home: m.home,
        away: m.away,
        score: m.score,
        expected: if m.score.is_none() {
            expected.next().copied()
        } else {
            None
        },
    });
    let places = league.playoff_places();
    Ok(Question {
        teams: teams.len(),
        matches: matches.collect(),
        playoff_places: places,
        iterations: ITERATIONS,
        seed: model.seed,
        bracket: bracket(stage.season, places).map(|(rounds, slots)| Bracket {
            rounds,
            slots,
            advance: model.advance,
        }),
    })
}

/// The season's Playoffs, if every first-round match pairs two seeds and every
/// later one two winners, for all the places (Go's `forecastPlayoffBracket`).
fn bracket(season: &str, places: usize) -> Option<(usize, Vec<Slot>)> {
    let mut stages = catalog::season(season);
    let playoffs = stages.find(|stage| stage.kind == Kind::Playoffs)?;
    let mut rounds: Vec<Round> = vec![];
    let mut slots = vec![];
    let mut seeds = 0;
    for slot in playoffs.bracket()? {
        if rounds.last() != Some(&slot.round) {
            rounds.push(slot.round);
        }
        let sides = match slot.from {
            [Entrant::Seed(a), Entrant::Seed(b)] => {
                seeds += 2;
                Sides::Seeds([a, b])
            }
            [Entrant::Winner(a), Entrant::Winner(b)] => Sides::Winners([a, b]),
            _ => return None,
        };
        slots.push(Slot {
            round: rounds.len() - 1,
            sides,
        });
    }
    (seeds == places).then_some((rounds.len(), slots))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let contender = facts.contenders.iter().find(|c| c.id == facts.team);
    let contender = contender.ok_or("the team isn't a contender")?;
    let answer = facts.shared.answer();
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
    let (layout, options) = frame(stage, facts.phase, contender, &facts.contenders);
    let matchday = format!("{}{CLINCHING}", stage.path());
    let page = Page {
        layout,
        pickers: &facts.pickers,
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
    fn an_outcome_others_took_is_worded_as_go_does() {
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

    #[test]
    fn the_bracket_is_go_s_for_forecast_lab() {
        let (rounds, slots) = bracket("2026", 8).unwrap();
        assert_eq!(rounds, 3);
        let json = serde_json::to_value(&slots).unwrap();
        assert_eq!(
            json[0],
            serde_json::json!({"round": 0, "sides": {"seeds": [1, 8]}})
        );
        assert_eq!(
            json[4],
            serde_json::json!({"round": 1, "sides": {"winners": [0, 1]}})
        );
        assert_eq!(
            json[6],
            serde_json::json!({"round": 2, "sides": {"winners": [4, 5]}})
        );
        // Not every place has a seed in it.
        assert!(bracket("2026", 10).is_none());
        // Seeds 1 and 2 skip the quarterfinals.
        assert!(bracket("2022", 6).is_none());
    }
}
