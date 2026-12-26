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
use nwsl_engine::forecast::{BracketRequest, Sides, SlotRequest};
use nwsl_engine::forecast_lab::{self, Answer, Lab, Request};
use nwsl_engine::forecast_models::Model;
use serde::{Serialize, Serializer};

use super::clinching::Clinching;
use super::clinching_data::{self, ITERATIONS};
use super::forecasts::Season;
use super::layout::Layout;
use super::menu::{Menu, Section};
use super::race::History;
use super::stage::{FORECAST, Phase, RACE, Timing};
use super::{Input, Page as Planned};
use crate::catalog::{self, Catalog, Entrant, Kind, League, Round, Stage};
use crate::records::{self, Status, Team};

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
    let timing = Timing::new(phase, record, history, input);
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

/// For each team, in order of ID, the numbers of places: 1 for first, and so on.
pub(super) type Places = Vec<Vec<usize>>;

/// The places each team is certain to reach, and certain to miss, in order of ID: what
/// the standings mark, and the places a team can't reach even by winning every match
/// left.
pub(super) fn certain(
    clinching: &Clinching,
    league: &League,
    record: &records::Stage,
    teams: &BTreeMap<&String, &Team>,
) -> (Places, Places) {
    let opportunities = clinching.matchday.iter().flat_map(|m| &m.opportunities);
    let out: Vec<&String> = opportunities
        .filter(|o| o.places == league.playoff_places() && o.already_eliminated)
        .map(|o| o.team)
        .collect();
    let taken = league.deducted(teams.keys().copied());
    let taken = teams.keys().zip(taken);
    let mut points: BTreeMap<&String, i32> = taken
        .map(|(id, taken)| (*id, -taken.cast_signed()))
        .collect();
    let mut most = BTreeMap::new();
    for m in &record.matches {
        let score = m.score.filter(|_| m.status == Status::FullTime);
        let Some([home, away]) = score else {
            *most.entry(&m.home).or_default() += 3;
            *most.entry(&m.away).or_default() += 3;
            continue;
        };
        let [home_points, away_points] = match home.cmp(&away) {
            std::cmp::Ordering::Greater => [3, 0],
            std::cmp::Ordering::Equal => [1, 1],
            std::cmp::Ordering::Less => [0, 3],
        };
        *points.entry(&m.home).or_default() += home_points;
        *points.entry(&m.away).or_default() += away_points;
    }
    let mut clinched = vec![];
    let mut eliminated = vec![];
    for id in teams.keys() {
        let reach = points.get(id).copied().unwrap_or(0) + most.get(id).copied().unwrap_or(0);
        let ahead = teams.keys().filter(|other| other != &id);
        let ahead = ahead
            .filter(|other| points.get(*other).copied().unwrap_or(0) > reach)
            .count();
        let mut places: Vec<usize> = league.outcomes.iter().map(|o| o.places).collect();
        places.sort_unstable();
        places.dedup();
        let has = |places: &usize| clinching.has_clinched(id, *places);
        clinched.push(places.iter().copied().filter(has).collect());
        let mut out_of: Vec<usize> = places.iter().copied().filter(|&p| ahead >= p).collect();
        if out.contains(id) && !out_of.contains(&league.playoff_places()) {
            out_of.push(league.playoff_places());
            out_of.sort_unstable();
        }
        eliminated.push(out_of);
    }
    (clinched, eliminated)
}

/// The season's Playoffs, if every first-round match pairs two seeds and every
/// later one two winners, for all the places.
pub fn bracket(catalog: Catalog, season: &str, places: usize) -> Option<(usize, Vec<SlotRequest>)> {
    let mut stages = catalog.season(season);
    let playoffs = stages.find(|stage| stage.kind == Kind::Playoffs)?;
    sides(playoffs.bracket()?, places)
}

/// The same, for a forecast to fill in with the chances to advance.
pub fn bracket_request(catalog: Catalog, season: &str, places: usize) -> Option<BracketRequest> {
    let (rounds, slots) = bracket(catalog, season, places)?;
    Some(BracketRequest {
        strengths: None,
        rounds,
        slots,
        advance: vec![],
        progress: None,
    })
}

/// A bracket's slots, as [`bracket`] has them, if they fit.
pub fn sides(bracket: &[catalog::Slot], places: usize) -> Option<(usize, Vec<SlotRequest>)> {
    let mut rounds: Vec<Round> = vec![];
    let mut slots = vec![];
    let mut seeds = 0;
    for slot in bracket {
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
        slots.push(SlotRequest {
            round: rounds.len() - 1,
            sides,
        });
    }
    (seeds == places).then_some((rounds.len(), slots))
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
        forecasts: vec![],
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
    use jiff::Timestamp;
    use jiff::civil::date;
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

    #[test]
    fn a_rival_that_lost_points_may_not_be_ahead() {
        static DOCKED: [catalog::Deduction; 1] = [catalog::Deduction {
            team: "ash",
            from: date(1970, 1, 1),
            points: 3,
        }];
        let teams = ["ash", "birch"].map(|id| {
            let name = id.to_owned();
            let team = Team {
                name: name.clone(),
                short_name: name.clone(),
                code: name.clone(),
            };
            (name, team)
        });
        let teams: BTreeMap<_, _> = teams.iter().map(|(id, team)| (id, team)).collect();
        let result = records::Match {
            id: "match".into(),
            kickoff: Timestamp::UNIX_EPOCH,
            matchday: None,
            home: "ash".into(),
            away: "birch".into(),
            stadium: None,
            status: Status::FullTime,
            score: Some([1, 0]),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        };
        let record = records::Stage {
            changed: Timestamp::UNIX_EPOCH,
            matches: vec![result],
        };
        let mut stages = Catalog::new(catalog::STAGES).season("2026");
        let stage = stages.find(|stage| stage.league.is_some()).unwrap();
        // Birch can't come first unless the league takes ash's points.
        let out_of_first = |deductions| {
            let league = League {
                deductions,
                ..stage.league.unwrap()
            };
            let clinching = Clinching::new(stage, &record).unwrap();
            let (_, eliminated) = certain(&clinching, &league, &record, &teams);
            eliminated[1].contains(&1)
        };
        assert!(out_of_first(&[]));
        assert!(!out_of_first(&DOCKED));
    }

    #[test]
    fn only_a_bracket_that_starts_with_every_seed_is_used() {
        let catalog = Catalog::new(catalog::STAGES);
        let (rounds, slots) = bracket(catalog, "2026", 8).unwrap();
        assert_eq!(rounds, 3);
        let json = serde_json::to_value(&slots).unwrap();
        assert_eq!(json[0], json!({"round": 0, "sides": {"seeds": [1, 8]}}));
        assert_eq!(json[4], json!({"round": 1, "sides": {"winners": [0, 1]}}));
        assert_eq!(json[6], json!({"round": 2, "sides": {"winners": [4, 5]}}));
        // Not every place has a seed in it.
        assert!(bracket(catalog, "2026", 10).is_none());
        // Seeds 1 and 2 skip the quarterfinals.
        assert!(bracket(catalog, "2022", 6).is_none());
    }
}
