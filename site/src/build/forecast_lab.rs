//! A regular season's Forecast Lab, until the season is over: a page for each
//! forecast model, such as `/seasons/2026/regular-season/forecast` for the default
//! and `…/forecast/current-pace-v1` for another, and the data file that they and
//! the browser share, `forecast/data/lab.json`.
//!
//! The season engine draws each page's contents from that file
//! ([`forecast_lab`]), as Go's `forecast` handler does, and the browser draws them
//! again from the same file when a visitor assumes results or compares models.

use std::collections::BTreeMap;
use std::rc::Rc;

use askama::Template;
use nwsl_engine::forecast_lab::{self, Answer, Request};
use nwsl_engine::forecast_models::Model;
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use super::clinching::Clinching;
use super::clinching_data::{Data, DataMatch, DataTeam, Fixture, ITERATIONS};
use super::evaluation::go_json;
use super::forecasts::Season;
use super::layout::Layout;
use super::stage::{self, FORECAST, Phase, Pickers};
use super::{Input, Page as Planned};
use crate::catalog::{self, Entrant, Kind, League, Round, Stage};
use crate::records::{self, Status, Team};

/// Below a stage's address.
const DATA: &str = "/forecast/data/lab.json";

/// Go's `forecastVenueNote`, which the engine adds for a model whose
/// `venue_pending` is set.
pub(super) const VENUE_NOTE: &str =
    "Two-season home/away history is still syncing; venue rates temporarily use this season only.";

#[derive(Template)]
#[template(path = "forecast_lab.html")]
struct Page<'a> {
    layout: Layout,
    pickers: &'a Pickers,
    address: &'a str,
    data: &'a str,
    model: &'static str,
    /// What the browser draws scenarios of. Empty for a regular season.
    kind: &'static str,
    contents: String,
}

/// The data file, with Go's names and order (`engine.ForecastLab`), so that its
/// JSON is the same.
#[derive(Serialize)]
struct Lab<'a> {
    season: &'static str,
    results_through: String,
    schedule_note: String,
    venue_note: &'static str,
    iterations: usize,
    playoff_places: usize,
    teams: Vec<DataTeam<'a>>,
    matches: Vec<DataMatch<'a>>,
    fixtures: Vec<Fixture>,
    clinched: Vec<Vec<usize>>,
    eliminated: Vec<Vec<usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bracket: Option<Bracket>,
    models: Vec<LabModel>,
}

#[derive(Serialize)]
struct LabModel {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    inputs: &'static str,
    assumptions: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    default: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    venue_pending: bool,
    seed: u64,
    expected: Vec<[f64; 2]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    advance: Vec<Vec<f64>>,
}

/// The Playoffs that a forecast plays after the regular season, as the engine reads
/// them. Forecast Lab's file leaves out the chances to advance, which each model
/// has.
#[derive(Serialize)]
pub struct Bracket {
    pub rounds: usize,
    pub slots: Vec<Slot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub advance: Vec<Vec<f64>>,
}

#[derive(Serialize)]
pub struct Slot {
    round: usize,
    sides: Sides,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Sides {
    Seeds([usize; 2]),
    Winners([usize; 2]),
}

/// What a model's page is drawn from. Its forecast uses only its own model's
/// numbers, and the page names the others, so those are all it has of them.
#[derive(Serialize)]
struct Facts<'a> {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    pickers: Pickers,
    lab: ForModel<'a>,
}

/// The data file, as `lab.json` has it.
struct Whole<'a>(Rc<Lab<'a>>);

impl Serialize for Whole<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// The data file, as one model's page uses it. The engine reads every model's
/// numbers, but it draws a page from its own model's alone.
struct ForModel<'a>(Rc<Lab<'a>>, Model);

impl Serialize for ForModel<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(lab, model) = self;
        let mut value = serde_json::to_value(&**lab).map_err(serde::ser::Error::custom)?;
        for other in value["models"].as_array_mut().into_iter().flatten() {
            if other["id"] != model.id()
                && let Some(other) = other.as_object_mut()
            {
                for numbers in ["seed", "expected", "advance"] {
                    other.remove(numbers);
                }
            }
        }
        value.serialize(serializer)
    }
}

/// Plans each model's page, and `lab.json`.
pub fn pages<'a>(
    stage: &'static Stage,
    league: &League,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let lab = Rc::new(lab(stage, league, phase, record, input)?);
    let pickers = || {
        // Only this season has a Forecast Lab to lead to.
        let mut pickers = Pickers::new(input, stage, "");
        for season in pickers.seasons.iter_mut().filter(|s| s.current) {
            season.path = format!("{}{FORECAST}", stage.path());
        }
        pickers
    };
    let mut pages = vec![(
        format!("{}{DATA}", stage.path()),
        Planned::data(Whole(Rc::clone(&lab)), |lab| Ok(go_json(&*lab.0))),
    )];
    for model in Model::ALL {
        let facts = Facts {
            stage,
            phase,
            pickers: pickers(),
            lab: ForModel(Rc::clone(&lab), model),
        };
        pages.push((address(stage, model), Planned::new(facts, draw)));
    }
    Ok(pages)
}

/// A model's page. The default model's is Forecast Lab's own address.
pub fn address(stage: &Stage, model: Model) -> String {
    if model == Model::DEFAULT {
        format!("{}{FORECAST}", stage.path())
    } else {
        format!("{}{FORECAST}/{}", stage.path(), model.id())
    }
}

/// Go's `forecastLabData`.
fn lab<'a>(
    stage: &'static Stage,
    league: &League,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Lab<'a>, String> {
    let teams = super::teams_in(record, &input.teams)?;
    let data = Data::new(stage, league, record, &teams, input)?;
    let (team_list, matches, fixtures) = data.schedule();
    let season = Season::new(stage, record, input)?;
    let places = league.playoff_places();
    let bracket = bracket(stage.season, places);
    let has_history = input.regular_seasons_before(stage).count() >= 2;
    let models = Model::ALL.map(|model| {
        let forecast = season.forecast(model);
        let (name, description, inputs, assumptions) = info(model);
        LabModel {
            id: model.id(),
            name,
            description,
            inputs,
            assumptions,
            default: model == Model::DEFAULT,
            venue_pending: !has_history && model != Model::CurrentPace,
            seed: forecast.seed,
            expected: forecast.expected,
            advance: if bracket.is_some() {
                forecast.advance
            } else {
                vec![]
            },
        }
    });
    let (clinched, eliminated) = certain(stage, league, phase, record, &teams)?;
    let results = record
        .matches
        .iter()
        .filter(|m| m.status == Status::FullTime);
    let through = results.map(|m| m.kickoff).max().map(|kickoff| {
        let kickoff = kickoff.to_zoned_datetime(jiff::tz::TimeZone::UTC);
        kickoff.strftime("%b\u{a0}%-d").to_string()
    });
    Ok(Lab {
        season: stage.season,
        results_through: through.unwrap_or_default(),
        schedule_note: schedule_note(stage, record),
        venue_note: VENUE_NOTE,
        iterations: ITERATIONS,
        playoff_places: places,
        teams: team_list,
        matches,
        fixtures,
        clinched,
        eliminated,
        bracket: bracket.map(|(rounds, slots)| Bracket {
            rounds,
            slots,
            advance: vec![],
        }),
        models: models.into(),
    })
}

/// What Go's `forecastCatalog` says of each model.
pub(super) fn info(model: Model) -> (&'static str, &'static str, &'static str, &'static str) {
    match model {
        Model::CurrentPace => (
            "Current pace",
            "Simulates remaining matches from each team's points pace so far, adjusted for home-field advantage.",
            "Completed match scores, points earned, and the remaining schedule.",
            "Home-field advantage reflects the league's average scoring difference between home and away teams this season. It carries current points pace forward without separately adjusting for the strength of past opponents.",
        ),
        Model::Results => (
            "Results Poisson",
            "Simulates remaining matches from current-season team scoring and defense, with the league home-field estimate pooled across the two most recent completed regular seasons.",
            "Completed match scores from the two most recent completed regular seasons, current-season completed match scores, and the remaining schedule.",
            "Home-field scoring rates are more stable across seasons than team attack and defense. Historical games are limited to those available before the forecast date.",
        ),
        Model::Xg => (
            "xG Poisson",
            "Simulates remaining matches from current-season team xG, with league home and away xG rates pooled across the two most recent completed regular seasons.",
            "Available ASA xG from the two most recent completed regular seasons, current-season xG, and the remaining schedule.",
            "League home-field xG is stable enough to pool across prior seasons; team attack and defense are not pooled.",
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
        Model::NonPenalty => (
            "xG Poisson (npxG strength, schedule load)",
            "The schedule-load xG Poisson model with team strengths rated on non-penalty xG and league scoring rates kept on all-shots xG.",
            "Available ASA team-model xG and penalty splits, current-season fixture kickoffs, and the two previous regular seasons for league home and away xG and npxG rates.",
            "Penalty awards say little about a team's strength, but the league's usual penalty goals still occur. Matches without an observed penalty split are left out of team strengths.",
        ),
    }
}

/// Go's `forecastScheduleNote`: what is wrong with the matches we have.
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
            "Cache has {listed} of {expected} expected regular-season matches."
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
type Places = Vec<Vec<usize>>;

/// The places each team is certain to reach, and certain to miss, in order of ID,
/// as Go's `forecastCertainties`: what the standings mark, and the places a team
/// can't reach even by winning every match left. Nothing before the first result.
fn certain(
    stage: &Stage,
    league: &League,
    phase: Phase,
    record: &records::Stage,
    teams: &BTreeMap<&String, &Team>,
) -> Result<(Places, Places), String> {
    let none = vec![vec![]; teams.len()];
    if phase != Phase::Underway {
        return Ok((none.clone(), none));
    }
    let clinching = Clinching::new(stage, record)?;
    let opportunities = clinching.matchday.iter().flat_map(|m| &m.opportunities);
    let out: Vec<&String> = opportunities
        .filter(|o| o.places == league.playoff_places() && o.already_eliminated)
        .map(|o| o.team)
        .collect();
    let mut points: BTreeMap<&String, u32> = BTreeMap::new();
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
    Ok((clinched, eliminated))
}

/// The season's Playoffs, if every first-round match pairs two seeds and every
/// later one two winners, for all the places (Go's `forecastPlayoffBracket`).
pub fn bracket(season: &str, places: usize) -> Option<(usize, Vec<Slot>)> {
    let mut stages = catalog::season(season);
    let playoffs = stages.find(|stage| stage.kind == Kind::Playoffs)?;
    sides(playoffs.bracket()?, places)
}

/// A bracket's slots, as [`bracket`] has them, if they fit.
pub fn sides(bracket: &[catalog::Slot], places: usize) -> Option<(usize, Vec<Slot>)> {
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
        slots.push(Slot {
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
    let lab: Value = serde_json::to_value(&**lab).map_err(|e| e.to_string())?;
    let request: Request = serde_json::from_value(json!({"lab": lab, "model": model.id()}))
        .map_err(|e| e.to_string())?;
    let contents = match forecast_lab::draw(&request)? {
        Answer::Html(html) => html,
        Answer::Refused(refusal) => return Err(refusal),
    };
    let address = address(stage, model);
    let below = if model == Model::DEFAULT {
        FORECAST
    } else {
        "/forecast/model"
    };
    let title = format!("{} NWSL playoff forecast", stage.season);
    let description = format!(
        "Simulated odds for each team to make the {} NWSL playoffs, win the Shield, and more. Fix results to test your own scenarios.",
        stage.season
    );
    let layout = Layout::new(address.clone(), title, description).with_stage(
        stage.key(),
        facts.phase,
        stage::navigation(stage, below, facts.phase),
    );
    let data = format!("{}{DATA}", stage.path());
    let page = Page {
        layout,
        pickers: &facts.pickers,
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
    use super::*;

    #[test]
    fn the_bracket_is_go_s_for_forecast_lab() {
        let (rounds, slots) = bracket("2026", 8).unwrap();
        assert_eq!(rounds, 3);
        let json = serde_json::to_value(&slots).unwrap();
        assert_eq!(json[0], json!({"round": 0, "sides": {"seeds": [1, 8]}}));
        assert_eq!(json[4], json!({"round": 1, "sides": {"winners": [0, 1]}}));
        assert_eq!(json[6], json!({"round": 2, "sides": {"winners": [4, 5]}}));
        // Not every place has a seed in it.
        assert!(bracket("2026", 10).is_none());
        // Seeds 1 and 2 skip the quarterfinals.
        assert!(bracket("2022", 6).is_none());
    }
}
