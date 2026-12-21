//! The current Playoffs' Forecast Lab, from the moment the regular season's table
//! is final until they are over: a page for each forecast model, such as
//! `/seasons/2026/playoffs/forecast` for the default and
//! `…/forecast/current-pace-v1` for another, and the data file that they and the
//! browser share, `forecast/data/lab.json`.
//!
//! The season engine draws each page's contents from that file
//! ([`playoffs_forecast`]), as Go's `playoffsForecast` handler does, and the browser
//! draws them again from the same file when a visitor assumes a winner or compares
//! models.

use std::collections::BTreeMap;
use std::rc::Rc;

use askama::Template;
use nwsl_engine::forecast_lab::Answer;
use nwsl_engine::forecast_models::Model;
use nwsl_engine::playoffs_forecast::{self, Request};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::bracket::{self, Slotted};
use super::clinching_data::ITERATIONS;
use super::evaluation::go_json;
use super::forecast_lab::{self, Slot as LabSides};
use super::forecasts::Season;
use super::layout::Layout;
use super::stage::{self, FORECAST, Phase, Pickers};
use super::{Input, Page as Planned, hex, standings, teams_in};
use crate::catalog::{self, Kind, Slot, Stage};
use crate::records::{self, Status};

/// Below a stage's address.
const DATA: &str = "/forecast/data/lab.json";

/// Why Go's `forecastPostseason` withholds the championship odds.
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
    pickers: &'a Pickers,
    address: &'a str,
    data: &'a str,
    model: &'static str,
    kind: &'static str,
    contents: String,
}

/// The data file, with Go's names and order (`engine.PlayoffsLab`), so that its
/// JSON is the same.
#[derive(Serialize)]
struct Lab<'a> {
    season: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    warning: &'static str,
    iterations: usize,
    playoff_places: usize,
    teams: Vec<LabTeam<'a>>,
    qualifiers: Vec<Qualifier>,
    rounds: Vec<LabRound>,
    slots: Vec<LabSlot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    seeds: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    matches: Vec<LabMatch>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    eliminated: Vec<LabEliminated>,
    models: Vec<LabModel>,
}

#[derive(Serialize)]
struct LabTeam<'a> {
    id: &'a String,
    name: &'a String,
    code: &'a String,
    logo: String,
}

#[derive(Serialize)]
struct Qualifier {
    team: usize,
    /// The team's place in the final table.
    seed: usize,
}

#[derive(Serialize)]
struct LabRound {
    id: String,
    label: &'static str,
    singular: &'static str,
}

#[derive(Serialize)]
struct LabSlot {
    id: String,
    label: String,
    #[serde(flatten)]
    sides: LabSides,
}

#[derive(Serialize)]
struct LabMatch {
    slot: usize,
    home: usize,
    away: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    winner: Option<usize>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    hosted: bool,
}

#[derive(Serialize)]
struct LabEliminated {
    team: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    round: Option<usize>,
}

#[derive(Serialize)]
struct LabModel {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    default: bool,
    #[serde(skip_serializing_if = "is_zero")]
    seed: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    advance: Vec<Vec<f64>>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's signature")]
const fn is_zero(number: &u64) -> bool {
    *number == 0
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

/// The data file, as one model's page uses it.
struct ForModel<'a>(Rc<Lab<'a>>, Model);

impl Serialize for ForModel<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(lab, model) = self;
        let mut value = serde_json::to_value(&**lab).map_err(serde::ser::Error::custom)?;
        for other in value["models"].as_array_mut().into_iter().flatten() {
            if other["id"] != model.id()
                && let Some(other) = other.as_object_mut()
            {
                for numbers in ["seed", "advance"] {
                    other.remove(numbers);
                }
            }
        }
        value.serialize(serializer)
    }
}

/// Whether the current Playoffs have a Forecast Lab, as Go's
/// `playoffsForecastAvailable` says: once the regular season's table is final, if
/// every place has a seed in the bracket. It leads there from the regular season's
/// until the Playoffs are over.
pub fn is_available(stage: &Stage, input: &Input) -> bool {
    let regular = input.regular_season(stage.season);
    let Some((regular, record)) = regular else {
        return false;
    };
    let (Some(league), Some(slots)) = (&regular.league, stage.bracket()) else {
        return false;
    };
    stage.kind == Kind::Playoffs
        && stage.is_current()
        && record.has_final_table()
        && forecast_lab::sides(slots, league.playoff_places()).is_some()
}

/// Plans each model's page, and `lab.json`.
pub fn pages<'a>(
    stage: &'static Stage,
    slots: &'static [Slot],
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let lab = Rc::new(lab(stage, slots, record, input)?);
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
        pages.push((
            forecast_lab::address(stage, model),
            Planned::new(facts, draw),
        ));
    }
    Ok(pages)
}

/// Go's `playoffsForecastLabData`.
fn lab<'a>(
    stage: &'static Stage,
    slots: &'static [Slot],
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Lab<'a>, String> {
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
    let slot_list = sides.into_iter().enumerate().map(|(at, sides)| LabSlot {
        id: bracket::card_id(slots, at),
        label: bracket::card_label(slots, at),
        sides,
    });
    let matches = postseason.slots.iter().enumerate().filter_map(|(at, m)| {
        let m = m.as_ref()?;
        Some(LabMatch {
            slot: at,
            home: number(m.home)?,
            away: number(m.away)?,
            winner: m.winner.and_then(number),
            hosted: m.hosted,
        })
    });
    let eliminated = postseason.eliminated.iter().filter_map(|(id, round)| {
        Some(LabEliminated {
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
            .then(|| season.forecast_during(model, &postseason.material));
        LabModel {
            id: model.id(),
            name,
            description,
            default: model == Model::DEFAULT,
            seed: forecast.as_ref().map_or(0, |f| f.seed),
            advance: forecast.map_or_default(|f| f.advance),
        }
    });
    Ok(Lab {
        season: stage.season,
        warning: postseason.unavailable,
        iterations: ITERATIONS,
        playoff_places: places,
        teams: teams
            .iter()
            .map(|(id, team)| LabTeam {
                id,
                name: &team.name,
                code: &team.code,
                logo: stage::logo(id),
            })
            .collect(),
        qualifiers: qualifiers.collect(),
        rounds: round_list
            .iter()
            .map(|round| LabRound::new(*round))
            .collect(),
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

/// The teams in the places that the bracket has, and their places, as Go's
/// `playoffQualifiers` has them. A team that the rules can't separate from one
/// below the cut has no place yet.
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
    let is_safe = |at: usize| !table[at..=qualifying.min(last)].iter().all(|p| p.level);
    let places = table.iter().enumerate().take(qualifying);
    let places = places.filter(|(at, place)| !place.level || is_safe(*at));
    places
        .map(|(at, place)| (ids[place.team], at + 1))
        .collect()
}

impl LabRound {
    fn new(round: catalog::Round) -> Self {
        let label = bracket::round_label(round);
        Self {
            id: label.to_lowercase(),
            label,
            // Go's `singularRoundLabel`.
            singular: match label {
                "Quarterfinals" => "Quarterfinal",
                "Semifinals" => "Semifinal",
                other => other,
            },
        }
    }
}

/// How far the Playoffs are, as Go's `forecastPostseason` reads them.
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
    /// What a forecast's seed has of this, Go's `Postseason.Material`. Only when
    /// the odds aren't withheld.
    material: Vec<u8>,
}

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
    progress.material = material(stage, slots, record, &progress);
    progress
}

/// Go's `playoffPlayStarted`: whether a match has begun, or has any sign that it
/// was played.
fn has_started(m: &records::Match) -> bool {
    m.status != Status::PreMatch
        || m.score.is_some()
        || m.shootout.is_some()
        || m.penalties == Some(true)
        || m.extra_time == Some(true)
}

/// Go's `validPlayoffRow`: a match left to play, or one with a winner, by its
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

/// Go's `recordedPlayoffEliminations`: the teams that lost a finished match, and
/// the round, when the finished matches fit the bracket.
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

/// Go's `Postseason.Material`: its JSON, without the visitor's scenarios.
fn material(
    stage: &Stage,
    slots: &[Slot],
    record: &records::Stage,
    progress: &Postseason,
) -> Vec<u8> {
    #[derive(Serialize)]
    #[serde(rename_all = "PascalCase")]
    struct Material<'a> {
        seeds: BTreeMap<String, &'a String>,
        slots: BTreeMap<String, Match<'a>>,
        scenarios: Option<()>,
        unavailable: &'static str,
        eliminated: Option<()>,
        eliminated_rounds: Option<()>,
        source_identity: String,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "PascalCase")]
    struct Match<'a> {
        home: &'a String,
        away: &'a String,
        winner: &'a str,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        hosted: bool,
    }
    let seeds = (1..).zip(&progress.seeds);
    let found = progress.slots.iter().enumerate();
    let found = found.filter_map(|(at, m)| {
        let m = m.as_ref()?;
        let slot = Match {
            home: m.home,
            away: m.away,
            winner: m.winner.map_or("", String::as_str),
            hosted: m.hosted,
        };
        Some((bracket::card_id(slots, at), slot))
    });
    let material = Material {
        // Go writes a map's keys in order as text, so 10 comes before 2.
        seeds: seeds.map(|(seed, id)| (format!("{seed}"), *id)).collect(),
        slots: found.collect(),
        scenarios: None,
        unavailable: progress.unavailable,
        eliminated: None,
        eliminated_rounds: None,
        source_identity: source_identity(stage, record),
    };
    go_json(&material).into_bytes()
}

/// A hash of every match in the Playoffs as Go's cache has it, without ASA's own
/// document and when ASA last changed it (`SourceIdentity`).
fn source_identity(stage: &Stage, record: &records::Stage) -> String {
    #[derive(Serialize)]
    #[serde(rename_all = "PascalCase")]
    struct Game<'a> {
        #[serde(rename = "ASAID")]
        id: &'a String,
        season: &'static str,
        stage: &'static str,
        #[serde(rename = "KickoffUTC")]
        kickoff: String,
        status: Status,
        #[serde(rename = "HomeTeamID")]
        home: &'a String,
        #[serde(rename = "AwayTeamID")]
        away: &'a String,
        home_score: Int,
        away_score: Int,
        matchday: Int,
        expanded_minutes: Int,
        #[serde(rename = "KnockoutGame")]
        knockout: bool,
        extra_time: Bool,
        penalties: Bool,
        home_penalties: Int,
        away_penalties: Int,
        #[serde(rename = "LastUpdatedUTC")]
        updated: &'static str,
        #[serde(rename = "RawJSON")]
        raw: &'static str,
    }
    /// Go's `sql.NullInt64`.
    #[derive(Serialize)]
    struct Int {
        #[serde(rename = "Int64")]
        value: u32,
        #[serde(rename = "Valid")]
        valid: bool,
    }
    /// Go's `sql.NullBool`.
    #[derive(Serialize)]
    struct Bool {
        #[serde(rename = "Bool")]
        value: bool,
        #[serde(rename = "Valid")]
        valid: bool,
    }
    let int = |value: Option<u32>| Int {
        value: value.unwrap_or(0),
        valid: value.is_some(),
    };
    let boolean = |value: Option<bool>| Bool {
        value: value.unwrap_or(false),
        valid: value.is_some(),
    };
    let mut matches: Vec<_> = record.matches.iter().collect();
    matches.sort_by_key(|m| &m.id);
    let games: Vec<_> = matches
        .into_iter()
        .map(|m| {
            let side = |pair: Option<[u32; 2]>, at: usize| int(pair.map(|pair| pair[at]));
            Game {
                id: &m.id,
                season: stage.season,
                stage: stage.asa_name(),
                // ASA's way of writing it, which Go keeps.
                kickoff: m
                    .kickoff
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .strftime("%Y-%m-%d %H:%M:%S UTC")
                    .to_string(),
                status: m.status,
                home: &m.home,
                away: &m.away,
                home_score: side(m.score, 0),
                away_score: side(m.score, 1),
                matchday: int(m.matchday),
                expanded_minutes: int(m.minutes),
                knockout: m.knockout == Some(true),
                extra_time: boolean(m.extra_time),
                penalties: boolean(m.penalties),
                home_penalties: side(m.shootout, 0),
                away_penalties: side(m.shootout, 1),
                updated: "",
                raw: "",
            }
        })
        .collect();
    // Go has no list at all, rather than an empty one, before ASA lists a match.
    let games = if games.is_empty() {
        "null".into()
    } else {
        go_json(&games)
    };
    hex(&Sha256::digest(games))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let ForModel(lab, model) = &facts.lab;
    let model = *model;
    let lab: Value = serde_json::to_value(&**lab).map_err(|e| e.to_string())?;
    let request: Request = serde_json::from_value(json!({"lab": lab, "model": model.id()}))
        .map_err(|e| e.to_string())?;
    let contents = match playoffs_forecast::draw(&request)? {
        Answer::Html(html) => html,
        Answer::Refused(refusal) => return Err(refusal),
    };
    let address = forecast_lab::address(stage, model);
    let below = if model == Model::DEFAULT {
        FORECAST
    } else {
        "/forecast/model"
    };
    let title = format!("{} NWSL championship forecast", stage.season);
    let description = format!(
        "Simulated odds for each {} NWSL playoff team to reach each round and win the championship, and what each remaining match would change.",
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
        kind: "playoffs",
        contents,
    };
    page.render().map_err(|error| error.to_string())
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
}
