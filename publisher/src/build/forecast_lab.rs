//! The forecast, until the current regular season is over: a page for each forecast
//! model, `/forecast` for the default and `/forecast/results-poisson-home-two-seasons-v1`
//! for another, and the data file that they and the browser share.
//!
//! The season engine draws each page's contents from that file ([`forecast_lab`]), and
//! the browser draws them again from the same file when a visitor assumes results or
//! compares models.

use std::collections::BTreeMap;
use std::rc::Rc;

use askama::Template;
use nwsl_engine::forecast_lab::{self, Answer, Lab, Request};
use nwsl_engine::forecast_models::Model;
use serde::{Serialize, Serializer};

use super::clinching::Clinching;
use super::clinching_data;
use super::forecasts::{ITERATIONS, Season};
use super::layout::Layout;
use super::menu::{Menu, Section};
use super::playoff_places::{bracket_request, certain};
use super::race::History;
use super::stage::{FORECAST, Phase, RACE};
use super::timing::Timing;
use super::{Input, Page as Planned};
use crate::catalog::{self, League, Stage};
use crate::records::{self, Status};

/// The address of the data file. Each stage has its own, so that a page left open when the
/// Playoffs begin doesn't read theirs.
pub fn data_address(stage: &Stage) -> String {
    format!("{FORECAST}/data/{}-{}.json", stage.season, stage.slug())
}

#[derive(Template)]
#[template(path = "forecast_lab.html")]
struct Page<'a> {
    layout: Layout,
    heading: String,
    timing: String,
    /// The season before, while the odds have nothing else to go on. Only the default
    /// model counts what teams did in it.
    only_from: Option<u32>,
    /// The address of the race, which has how the odds moved.
    race: Option<String>,
    address: &'a str,
    data: &'a str,
    model: &'static str,
    /// What the browser draws scenarios of. Empty for a regular season.
    kind: &'static str,
    contents: String,
}

/// What a model's page is drawn from. Its forecast uses only its own model's
/// numbers, and the page names the others, so those are all it has of them.
#[derive(Serialize)]
struct Facts {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    menu: Menu,
    timing: Timing,
    lab: ForModel,
}

/// The data file, as its file has it.
struct Whole(Rc<Lab>);

impl Serialize for Whole {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// The data file, as one model's page uses it. The engine reads every model's
/// numbers, but it draws a page from its own model's alone.
struct ForModel(Rc<Lab>, Model);

impl Serialize for ForModel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(lab, model) = self;
        let mut lab = Lab::clone(lab);
        for other in lab.models.iter_mut().filter(|m| m.id != model.id()) {
            other.seed = 0;
            other.expected.clear();
            other.advance.clear();
            other.strengths = None;
            other.spread.clear();
        }
        lab.serialize(serializer)
    }
}

/// Plans each model's page, and the data file.
pub fn pages<'a>(
    stage: &'static Stage,
    league: &League,
    phase: Phase,
    record: &'a records::Stage,
    history: &History,
    clinching: Option<&Clinching<'a>>,
    input: &'a Input,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let lab = Rc::new(lab(stage, league, phase, record, clinching, input)?);
    let timing = Timing::new(phase, record, history.latest(), input);
    let mut pages = vec![(
        data_address(stage),
        Planned::data(Whole(Rc::clone(&lab)), |lab| super::json(&*lab.0)),
    )];
    for model in Model::ALL {
        let facts = Facts {
            stage,
            phase,
            menu: menu(input, model),
            timing: timing.clone(),
            lab: ForModel(Rc::clone(&lab), model),
        };
        pages.push((address(model), Planned::new(facts, draw)));
    }
    Ok(pages)
}

/// The menu on a model's page. The default model's is the forecast itself.
pub fn menu(input: &Input, model: Model) -> Menu {
    let menu = Menu::of_site(input, Section::Forecast);
    if model == Model::DEFAULT {
        menu
    } else {
        menu.below()
    }
}

/// A model's page. The default model's is the forecast's own address.
pub fn address(model: Model) -> String {
    if model == Model::DEFAULT {
        FORECAST.into()
    } else {
        format!("{FORECAST}/{}", model.id())
    }
}

/// What the data file has for a season.
fn lab<'a>(
    stage: &'static Stage,
    league: &League,
    phase: Phase,
    record: &'a records::Stage,
    clinching: Option<&Clinching<'a>>,
    input: &'a Input,
) -> Result<Lab, String> {
    let teams = super::teams_in(record, &input.teams)?;
    let data = clinching_data::new(stage, league, record, &teams, input)?;
    let season = Season::new(stage, record, input)?;
    let places = league.playoff_places();
    let bracket = bracket_request(input.catalog, stage.season, places);
    let models = Model::ALL.map(|model| {
        let forecast = season.forecast(model);
        let (name, description, inputs, assumptions) = info(model);
        forecast_lab::Model {
            id: model.id().into(),
            name: name.into(),
            description: description.into(),
            inputs: inputs.into(),
            assumptions: assumptions.into(),
            default: model == Model::DEFAULT,
            seed: forecast.seed,
            expected: forecast.expected,
            advance: if bracket.is_some() {
                forecast.advance
            } else {
                vec![]
            },
            strengths: forecast.strengths.filter(|_| bracket.is_some()),
            spread: forecast.spread,
        }
    });
    let (clinched, eliminated) = if phase == Phase::Underway {
        let clinching = clinching.expect("underway season has clinching");
        certain(clinching, league, record, &teams)
    } else {
        // Nothing is before the first result.
        (vec![vec![]; teams.len()], vec![vec![]; teams.len()])
    };
    let results = record
        .matches
        .iter()
        .filter(|m| m.status == Status::FullTime);
    let through = results.max_by_key(|m| m.kickoff).map(|m| {
        let day = input.zones.day(m);
        day.strftime("%b\u{a0}%-d").to_string()
    });
    Ok(Lab {
        season: data.season,
        results_through: through.unwrap_or_default(),
        schedule_note: schedule_note(stage, record),
        iterations: ITERATIONS,
        playoff_places: places,
        teams: data.teams,
        matches: data.matches,
        fixtures: data.fixtures,
        clinched,
        eliminated,
        bracket,
        deductions: data.deductions,
        models: models.into(),
    })
}

/// Each model's name, description, inputs, and assumptions.
pub(crate) fn info(model: Model) -> (&'static str, &'static str, &'static str, &'static str) {
    match model {
        Model::Results => (
            "Results Poisson",
            "Simulates remaining matches from current-season team scoring and defense, with the league home-field estimate pooled across the two most recent completed regular seasons.",
            "Completed match scores from the two most recent completed regular seasons, current-season completed match scores, and the remaining schedule.",
            "Home-field scoring rates are more stable across seasons than team attack and defense. Historical games are limited to those available before the forecast date.",
        ),
        Model::RecentForm => (
            "xG Poisson (recent form)",
            "An experimental xG Poisson model that gives more weight to each team's recent matches.",
            "Available ASA team-model xG from the current season, weighted by match date; two previous regular seasons plus the current season set league home and away xG rates.",
            "A current-season match loses half its influence every 60 days. The stable league home-field baseline remains pooled across two earlier seasons, and the usual eight-match prior limits sparse recent data.",
        ),
        Model::ScheduleLoad => (
            "xG Poisson (schedule load)",
            "An experimental xG Poisson model that adjusts each team's scoring and defending rates for short recovery and a third match within nine days.",
            "Available ASA team-model xG, current-season fixture kickoffs, and the two previous regular seasons for league home and away xG rates.",
            "Recovery pressure increases between six and five elapsed days and then saturates; a third match within nine elapsed days adds a separate accumulated-load effect. Development-only estimates are strongly shrunk and adjust the teams' relative strength without changing their geometric-mean scoring rate.",
        ),
        Model::CarryOver => (
            "xG Poisson (schedule load + last season)",
            "The schedule-load xG Poisson model, with each team starting the season from its xG in the last one, and allowing for how little is known of each team.",
            "Available ASA team-model xG from this season and last, current-season fixture kickoffs, and the two previous regular seasons for league home and away xG rates.",
            "Teams keep about half of their edge from one season to the next. That start counts for six matches, so this season soon matters more. A team that didn't play last season starts as average. Each simulated season draws every team's attack and defense from around these estimates, closer to them the more matches the team has played, and keeps them through the playoffs. Short recovery and a third match within nine days count as in the schedule-load model.",
        ),
    }
}

/// What is wrong with the matches we have.
pub(super) fn schedule_note(stage: &Stage, record: &records::Stage) -> String {
    let mut notes = vec![];
    let catalog::Size::Even {
        teams,
        matches_each,
        awarded,
    } = stage.size
    else {
        return String::new();
    };
    let expected = teams * matches_each / 2 - awarded.len();
    let listed = record.matches.len();
    if listed != expected {
        notes.push(format!(
            "{listed} of {expected} regular-season matches are listed."
        ));
    }
    let unsupported = record.matches.iter();
    let unsupported =
        unsupported.filter(|m| !matches!(m.status, Status::FullTime | Status::PreMatch));
    let unsupported = unsupported.count();
    if unsupported > 0 {
        notes.push(format!(
            "{unsupported} match(es) have a status that cannot be simulated and are excluded."
        ));
    }
    let mut appearances: BTreeMap<&String, usize> = BTreeMap::new();
    for m in &record.matches {
        *appearances.entry(&m.home).or_default() += 1;
        *appearances.entry(&m.away).or_default() += 1;
    }
    let short = appearances.values().filter(|&&n| n != matches_each).count();
    if short > 0 {
        notes.push(format!(
            "{short} team(s) do not have the expected {matches_each} matches."
        ));
    }
    notes.join(" ")
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let ForModel(lab, model) = &facts.lab;
    let model = *model;
    let request = Request {
        lab: Lab::clone(lab),
        model: model.id().into(),
        comparison: String::new(),
        assumed: vec![],
    };
    let contents = match forecast_lab::draw(&request)? {
        Answer::Html(html) => html,
        Answer::Refused(refusal) => return Err(refusal),
    };
    let address = address(model);
    let title = format!("{} NWSL playoff forecast", stage.season);
    let description = format!(
        "Simulated odds for each team to make the {} NWSL playoffs, win the Shield, and more. Fix results to test your own scenarios.",
        stage.season
    );
    let layout = Layout::new(&address, title, description, facts.menu.clone())
        .with_stage(stage.key(), facts.phase);
    let data = data_address(stage);
    let is_upcoming = facts.phase == Phase::Upcoming;
    let page = Page {
        layout,
        heading: if is_upcoming {
            format!("{} preseason odds", stage.season)
        } else {
            format!("{} playoff and Shield odds", stage.season)
        },
        timing: facts.timing.text(),
        only_from: stage
            .season
            .parse()
            .ok()
            .filter(|_| is_upcoming && model == Model::DEFAULT)
            .map(|year: u32| year - 1),
        race: (!is_upcoming).then(|| format!("{}{RACE}", stage.path())),
        address: &address,
        data: &data,
        model: model.id(),
        kind: "",
        contents,
    };
    page.render().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use nwsl_engine::forecast::Strengths;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_page_has_only_its_own_models_numbers() {
        let model = |model: Model| forecast_lab::Model {
            id: model.id().into(),
            name: String::new(),
            description: String::new(),
            inputs: String::new(),
            assumptions: String::new(),
            default: false,
            seed: 7,
            expected: vec![[1.5, 1.2]],
            advance: vec![vec![0.5]],
            strengths: Some(Strengths {
                venue: [1.5, 1.2],
                attack: vec![1.0],
                defense: vec![1.0],
            }),
            spread: vec![0.2],
        };
        let lab = Lab {
            season: String::new(),
            results_through: String::new(),
            schedule_note: String::new(),
            iterations: 1,
            playoff_places: 1,
            teams: vec![],
            matches: vec![],
            fixtures: vec![],
            clinched: vec![],
            eliminated: vec![],
            bracket: None,
            deductions: vec![],
            models: vec![model(Model::ScheduleLoad), model(Model::CarryOver)],
        };
        let lab = ForModel(Rc::new(lab), Model::CarryOver);
        let found = serde_json::to_value(&lab).unwrap();
        let [other, own] = [0, 1].map(|at| &found["models"][at]);
        assert_eq!(own["spread"], json!([0.2]));
        assert_eq!(other["seed"], 0);
        assert_eq!(other["expected"], json!([]));
        for left_out in ["advance", "strengths", "spread"] {
            assert!(own.get(left_out).is_some() && other.get(left_out).is_none());
        }
    }
}
