//! The forecast from the moment the regular season's table is final until the Playoffs are
//! over: a page for each forecast model, at the addresses that the regular season's had
//! ([`forecast_lab`]), and the data file that they and the browser share.
//!
//! The season engine draws each page's contents from that file ([`playoffs_forecast`]),
//! and the browser draws them again from the same file when a visitor assumes a winner
//! or compares models.

use std::collections::BTreeMap;
use std::rc::Rc;

use askama::Template;
use nwsl_engine::forecast::{self, PlayoffMatch, TeamForecast};
use nwsl_engine::forecast_lab::Answer;
use nwsl_engine::forecast_models::Model;
use nwsl_engine::playoffs_forecast::{self, Eliminated, Lab, Qualifier, Request};
use serde::{Serialize, Serializer};

use super::bracket::{self, Slotted};
use super::clinching_data::{self, ITERATIONS};
use super::forecast_lab;
use super::forecasts::Season;
use super::home::word;
use super::layout::Layout;
use super::menu::Menu;
use super::stage::{self, Phase};
use super::{Input, Page as Planned, standings, teams_in};
use crate::catalog::{self, Kind, Slot, Stage};
use crate::records::{self, Status};

/// Why [`postseason`] withholds the championship odds.
const UNRESOLVED_SEEDS: &str = "Championship odds are withheld because final playoff seeds are unresolved by the available official tiebreak data.";
const OUT_OF_DATE: &str = "Championship odds are withheld because playoff details may be out of date. View the playoff bracket for the recorded results.";
const UNIDENTIFIED: &str =
    "Championship odds are withheld because a playoff result has unidentified participants.";
const UNRESOLVED_RESULT: &str = "Championship odds are withheld until the unresolved playoff result has a confirmed advancing team.";
const DISAGREEMENT: &str = "Championship odds are withheld because published playoff matches or advancement are unresolved or disagree with the verified bracket.";

#[derive(Template)]
#[template(path = "forecast_lab.html")]
struct Page<'a> {
    layout: Layout,
    heading: String,
    timing: String,
    only_from: Option<u32>,
    race: Option<String>,
    address: &'a str,
    data: &'a str,
    model: &'static str,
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
    lab: ForModel,
}

/// The data file, as its file has it.
struct Whole(Rc<Lab>);

impl Serialize for Whole {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// The data file, as one model's page uses it.
struct ForModel(Rc<Lab>, Model);

impl Serialize for ForModel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(lab, model) = self;
        let mut lab = Lab::clone(lab);
        for other in lab.models.iter_mut().filter(|m| m.id != model.id()) {
            other.seed = 0;
            other.advance.clear();
            other.strengths = None;
            other.spread.clear();
        }
        lab.serialize(serializer)
    }
}

/// Whether the current Playoffs have a forecast: once the regular season's table is
/// final, if every place has a seed in the bracket. It leads there from the regular
/// season's until the Playoffs are over.
pub fn is_available(stage: &Stage, input: &Input) -> bool {
    let regular = input.regular_season(stage.season);
    let Some((regular, record)) = regular else {
        return false;
    };
    let (Some(league), Some(slots)) = (&regular.league, stage.bracket()) else {
        return false;
    };
    stage.kind == Kind::Playoffs
        && input.catalog.is_current(stage)
        && record.has_final_table()
        && forecast_lab::sides(slots, league.playoff_places()).is_some()
}

/// Plans each model's page, and the data file.
pub fn pages<'a>(
    stage: &'static Stage,
    slots: &'static [Slot],
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let lab = Rc::new(lab(stage, slots, record, input)?);
    let mut pages = vec![(
        forecast_lab::data_address(stage),
        Planned::data(Whole(Rc::clone(&lab)), |lab| super::json(&*lab.0)),
    )];
    for model in Model::ALL {
        let facts = Facts {
            stage,
            phase,
            menu: forecast_lab::menu(input, model),
            lab: ForModel(Rc::clone(&lab), model),
        };
        pages.push((forecast_lab::address(model), Planned::new(facts, draw)));
    }
    Ok(pages)
}

/// The default model's chances to win the title, for the home page.
#[derive(Serialize)]
pub struct Championship(ForModel);

/// A team that can still win the title.
pub struct Contender {
    pub id: String,
    pub chance: f64,
}

impl Championship {
    /// None unless the current Playoffs have a forecast.
    pub fn new(
        stage: &'static Stage,
        record: &records::Stage,
        input: &Input,
    ) -> Result<Option<Self>, String> {
        let slots = stage.bracket().filter(|_| is_available(stage, input));
        let lab = slots.map(|slots| lab(stage, slots, record, input));
        let lab = lab.transpose()?;
        Ok(lab.map(|lab| Self(ForModel(Rc::new(lab), Model::DEFAULT))))
    }

    /// The teams still in, the likeliest champion first, as the forecast has them. None
    /// if it withholds the odds, or can't work them out.
    pub fn contenders(&self) -> Option<Vec<Contender>> {
        let ForModel(lab, model) = &self.0;
        let model = lab.model(model.id()).filter(|_| lab.warning.is_empty())?;
        let forecast = forecast::forecast(&lab.question(model, &BTreeMap::new())).ok()?;
        let is_in = |team: &TeamForecast| {
            let settled = team.settled.as_ref();
            settled.is_none_or(|run| run.contending || run.champion)
        };
        let teams = lab.teams.iter().zip(&forecast.teams).enumerate();
        let mut contenders: Vec<_> = teams
            .filter(|(at, (_, team))| lab.seeds.contains(at) && is_in(team))
            .map(|(_, (team, chances))| Contender {
                id: team.id.clone(),
                chance: chances.champion,
            })
            .collect();
        contenders.sort_by(|a, b| b.chance.total_cmp(&a.chance));
        Some(contenders)
    }
}

/// What the data file has for the Playoffs.
fn lab<'a>(
    stage: &'static Stage,
    slots: &'static [Slot],
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Lab, String> {
    let (regular, regular_record) = input
        .regular_season(stage.season)
        .ok_or("the regular season isn't loaded")?;
    let league = regular
        .league
        .as_ref()
        .ok_or("the regular season has no table")?;
    let places = league.playoff_places();
    let (_, sides) =
        forecast_lab::sides(slots, places).ok_or("the bracket doesn't fit the seeds")?;
    let teams = teams_in(regular_record, &input.teams)?;
    let number = |id: &String| teams.keys().position(|team| *team == id);
    let postseason = postseason(stage, slots, record, regular_record, input, places);
    let qualifiers = qualifiers(regular, league, regular_record, slots.len() + 1);
    let qualifiers = qualifiers.into_iter().filter_map(|(id, seed)| {
        Some(Qualifier {
            team: number(id)?,
            seed,
        })
    });

    let mut round_list: Vec<catalog::Round> = slots.iter().map(|slot| slot.round).collect();
    round_list.dedup();
    let round_of = |round| round_list.iter().position(|r| *r == round);
    let slot_list = sides
        .into_iter()
        .enumerate()
        .map(|(at, sides)| playoffs_forecast::Slot {
            id: bracket::card_id(slots, at),
            label: bracket::card_label(slots, at),
            round: sides.round,
            sides: sides.sides,
        });
    let matches = postseason.slots.iter().enumerate().filter_map(|(at, m)| {
        let m = m.as_ref()?;
        Some(PlayoffMatch {
            slot: at,
            home: number(m.home)?,
            away: number(m.away)?,
            winner: m.winner.and_then(number),
            hosted: m.hosted,
        })
    });
    let eliminated = postseason.eliminated.iter().filter_map(|(id, round)| {
        Some(Eliminated {
            team: number(id)?,
            round: round.and_then(round_of),
        })
    });
    let season = Season::new(regular, regular_record, input)?;
    let models = Model::ALL.map(|model| {
        let (name, description, _, _) = forecast_lab::info(model);
        let forecast = postseason
            .unavailable
            .is_empty()
            .then(|| season.forecast_during(model, &(&postseason.seeds, &postseason.slots)));
        playoffs_forecast::Model {
            id: model.id().into(),
            name: name.into(),
            description: description.into(),
            default: model == Model::DEFAULT,
            seed: forecast.as_ref().map_or(0, |f| f.seed),
            strengths: forecast.as_ref().and_then(|f| f.strengths.clone()),
            spread: forecast.as_ref().map_or_default(|f| f.spread.clone()),
            advance: forecast.map_or_default(|f| f.advance),
        }
    });
    Ok(Lab {
        season: stage.season.into(),
        warning: postseason.unavailable.into(),
        iterations: ITERATIONS,
        playoff_places: places,
        teams: clinching_data::team_list(&teams),
        qualifiers: qualifiers.collect(),
        rounds: round_list.iter().map(|round| round_names(*round)).collect(),
        slots: slot_list.collect(),
        seeds: postseason
            .seeds
            .iter()
            .filter_map(|id| number(id))
            .collect(),
        matches: matches.collect(),
        eliminated: eliminated.collect(),
        models: models.into(),
    })
}

/// The teams in the places that the bracket has, and their places. A team that the
/// rules can't separate from one below the cut has no place yet.
fn qualifiers<'a>(
    regular: &Stage,
    league: &catalog::League,
    record: &'a records::Stage,
    qualifying: usize,
) -> Vec<(&'a String, usize)> {
    let (ids, table) = standings::table(regular, league, record);
    let Some(last) = table.len().checked_sub(1) else {
        return vec![];
    };
    let below = table[qualifying.min(last)];
    let places = table.iter().enumerate().take(qualifying);
    let places = places.filter(|(_, place)| !place.level || place.first != below.first);
    places
        .map(|(at, place)| (ids[place.team], at + 1))
        .collect()
}

fn round_names(round: catalog::Round) -> playoffs_forecast::Round {
    let label = bracket::round_label(round);
    let singular = match label {
        "Quarterfinals" => "Quarterfinal",
        "Semifinals" => "Semifinal",
        other => other,
    };
    playoffs_forecast::Round {
        id: label.to_lowercase(),
        label: label.into(),
        singular: singular.into(),
    }
}

/// How far the Playoffs are.
#[derive(Default)]
struct Postseason<'a> {
    /// Why the championship odds are withheld, if they are.
    unavailable: &'static str,
    /// The team with each seed, best first, as far as they are settled.
    seeds: Vec<&'a String>,
    /// The match in each slot, if ASA lists it.
    slots: Vec<Option<SlotMatch<'a>>>,
    /// The teams that lost a match, by ID, and the round they lost in. Only when
    /// the odds are withheld for a reason other than the seeds.
    eliminated: Vec<(&'a String, Option<catalog::Round>)>,
}

#[derive(Serialize)]
struct SlotMatch<'a> {
    home: &'a String,
    away: &'a String,
    winner: Option<&'a String>,
    /// The home team plays the final at its own stadium.
    hosted: bool,
}

fn postseason<'a>(
    stage: &Stage,
    slots: &[Slot],
    record: &'a records::Stage,
    regular: &'a records::Stage,
    input: &'a Input,
    places: usize,
) -> Postseason<'a> {
    let mut progress = Postseason::default();
    let mut by_seed = BTreeMap::new();
    for (id, seed) in input.final_seeds(stage) {
        by_seed.insert(seed, id);
    }
    for seed in 1..=places {
        let Some(id) = by_seed.get(&seed) else {
            progress.unavailable = UNRESOLVED_SEEDS;
            return progress;
        };
        progress.seeds.push(id);
    }
    let seeds: BTreeMap<usize, &String> = (1..).zip(progress.seeds.iter().copied()).collect();
    let withhold = |mut progress: Postseason<'a>, why| {
        progress.unavailable = why;
        progress.eliminated = eliminated(slots, record, &seeds);
        progress
    };
    if input.is_out_of_date(stage) {
        return withhold(progress, OUT_OF_DATE);
    }
    for m in &record.matches {
        if m.home.is_empty() || m.away.is_empty() {
            if has_started(m) {
                return withhold(progress, UNIDENTIFIED);
            }
        } else if !is_valid(m) {
            return withhold(progress, UNRESOLVED_RESULT);
        }
    }
    let identified = record.matches.iter();
    let identified = identified.filter(|m| !m.home.is_empty() && !m.away.is_empty());
    let Some(slotted) = bracket::slotted(slots, identified, &seeds) else {
        return withhold(progress, DISAGREEMENT);
    };
    let last = slots.last().map(|slot| slot.round);
    let mut found = Vec::with_capacity(slots.len());
    for (slot, placed) in slots.iter().zip(slotted) {
        let Some(Slotted {
            id,
            teams: [mut home, mut away],
            winner,
            stadium,
        }) = placed
        else {
            found.push(None);
            continue;
        };
        let started = record.matches.iter().any(|m| &m.id == id && has_started(m));
        if winner.is_none() && started {
            return withhold(progress, UNRESOLVED_RESULT);
        }
        let mut hosted = false;
        if Some(slot.round) == last
            && let Some(host) = bracket::host(&regular.matches, stadium, [home, away])
        {
            hosted = true;
            if host != home {
                (home, away) = (away, home);
            }
        }
        found.push(Some(SlotMatch {
            home,
            away,
            winner,
            hosted,
        }));
    }
    progress.slots = found;
    progress
}

/// Whether a match has begun, or has any sign that it was played.
fn has_started(m: &records::Match) -> bool {
    m.status != Status::PreMatch
        || m.score.is_some()
        || m.shootout.is_some()
        || m.penalties == Some(true)
        || m.extra_time == Some(true)
}

/// Whether we can use a match: one left to play, or one with a winner, by its
/// score or by a shootout after a level one.
fn is_valid(m: &records::Match) -> bool {
    match m.status {
        Status::PreMatch => !has_started(m),
        Status::FullTime => match (m.score, m.penalties == Some(true), m.shootout) {
            (Some([home, away]), true, Some([home_kicks, away_kicks])) => {
                home == away && home_kicks != away_kicks
            }
            (Some(_), false, None) => true,
            _ => false,
        },
        Status::Abandoned => false,
    }
}

/// The teams that lost a finished match, and the round, when the finished matches fit
/// the bracket.
fn eliminated<'a>(
    slots: &[Slot],
    record: &'a records::Stage,
    seeds: &BTreeMap<usize, &'a String>,
) -> Vec<(&'a String, Option<catalog::Round>)> {
    let finished = record.matches.iter().filter(|m| {
        let has_winner = m
            .score
            .is_some_and(|s| stage::winner(s, m.shootout).is_some());
        !m.home.is_empty()
            && !m.away.is_empty()
            && m.status == Status::FullTime
            && is_valid(m)
            && has_winner
    });
    let Some(slotted) = bracket::slotted(slots, finished, seeds) else {
        return vec![];
    };
    let mut lost: Vec<_> = slots
        .iter()
        .zip(slotted)
        .filter_map(|(slot, placed)| {
            let placed = placed?;
            let winner = placed.winner?;
            let [home, away] = placed.teams;
            Some((if home == winner { away } else { home }, Some(slot.round)))
        })
        .collect();
    lost.sort_by_key(|(id, _)| *id);
    lost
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
    let contents = match playoffs_forecast::draw(&request)? {
        Answer::Html(html) => html,
        Answer::Refused(refusal) => return Err(refusal),
    };
    let address = forecast_lab::address(model);
    let title = format!("{} NWSL championship forecast", stage.season);
    let description = format!(
        "Simulated odds for each {} NWSL playoff team to reach each round and win the championship, and what each remaining match would change.",
        stage.season
    );
    let layout = Layout::new(&address, title, description, facts.menu.clone())
        .with_stage(stage.key(), facts.phase);
    let data = forecast_lab::data_address(stage);
    let page = Page {
        layout,
        heading: format!("{} championship odds", stage.season),
        timing: progress(lab),
        only_from: None,
        race: None,
        address: &address,
        data: &data,
        model: model.id(),
        kind: "playoffs",
        contents,
    };
    page.render().map_err(|error| error.to_string())
}

/// How many teams are left, and what is next. Empty if the bracket doesn't tell.
fn progress(lab: &Lab) -> String {
    if !lab.warning.is_empty() {
        return String::new();
    }
    let is_won = |slot: usize| {
        let mut matches = lab.matches.iter();
        matches.any(|m| m.slot == slot && m.winner.is_some())
    };
    let won = (0..lab.slots.len()).filter(|slot| is_won(*slot)).count();
    let Some(next) = (0..lab.slots.len()).find(|slot| !is_won(*slot)) else {
        return String::new();
    };
    let round = lab.slots[next].round;
    let begun = (0..lab.slots.len()).any(|slot| lab.slots[slot].round == round && is_won(slot));
    let name = lab.rounds[round].label.to_lowercase();
    let is_one = lab.slots.iter().filter(|slot| slot.round == round).count() == 1;
    let when = match (is_one, begun) {
        (true, _) => "is next",
        (false, true) => "are underway",
        (false, false) => "are next",
    };
    let left = word(lab.playoff_places.saturating_sub(won));
    let mut text = format!("{left} teams left. The {name} {when}.");
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(
        score: Option<[u32; 2]>,
        penalties: Option<bool>,
        shootout: Option<[u32; 2]>,
    ) -> records::Match {
        records::Match {
            id: "match".into(),
            kickoff: jiff::Timestamp::UNIX_EPOCH,
            matchday: None,
            home: "home".into(),
            away: "away".into(),
            stadium: None,
            status: if score.is_some() {
                Status::FullTime
            } else {
                Status::PreMatch
            },
            score,
            minutes: None,
            knockout: Some(true),
            extra_time: None,
            penalties,
            shootout,
            asa_updated: None,
            xg: None,
        }
    }

    #[test]
    fn a_result_needs_a_winner_to_be_valid() {
        assert!(is_valid(&played(None, None, None)));
        assert!(is_valid(&played(Some([2, 1]), None, None)));
        assert!(is_valid(&played(Some([1, 1]), Some(true), Some([4, 3]))));
        assert!(!is_valid(&played(Some([1, 1]), Some(true), Some([3, 3]))));
        assert!(!is_valid(&played(Some([2, 1]), Some(true), Some([4, 3]))));
        assert!(!is_valid(&played(Some([1, 1]), Some(false), Some([4, 3]))));
        // A level score with no shootout is a result we can't use, but valid as a
        // row. The bracket finds it has no winner.
        assert!(is_valid(&played(Some([1, 1]), None, None)));
    }

    /// Two pairs of level teams, one on each side of the cut, are two ties, so both of
    /// the teams above it have a place.
    #[test]
    fn a_tie_that_ends_at_the_cut_is_safe() {
        let scores = [
            ("a", "b", [0, 0]),
            ("a", "c", [1, 0]),
            ("a", "d", [1, 0]),
            ("b", "c", [1, 0]),
            ("b", "d", [1, 0]),
            ("c", "d", [0, 0]),
        ];
        let matches = scores.map(|(home, away, score)| records::Match {
            id: format!("{home}{away}"),
            home: home.into(),
            away: away.into(),
            ..played(Some(score), None, None)
        });
        let record = records::Stage {
            changed: jiff::Timestamp::UNIX_EPOCH,
            matches: matches.into(),
        };
        let stage = catalog::STAGES
            .iter()
            .find(|stage| stage.season == "2026" && stage.league.is_some())
            .unwrap();
        let league = stage.league.as_ref().unwrap();
        let qualifiers = |cut| {
            let found = qualifiers(stage, league, &record, cut).into_iter();
            found.map(|(id, _)| id.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(qualifiers(2), ["a", "b"]);
        // The cut is inside the second tie.
        assert_eq!(qualifiers(3), ["a", "b"]);
    }
}
