//! The forecast between seasons: an early look at the next one, at `/forecast` from the
//! last result of a season until ASA has the next one's schedule.
//!
//! The default model starts each team from how it did last season, so it can play out a
//! season that has no schedule yet. In its place, each of last season's teams hosts every
//! other once, with no match close enough to another to tire a team.

use std::collections::BTreeMap;

use askama::Template;
use jiff::{Timestamp, ToSpan};
use nwsl_engine::forecast::{self, Request};
use nwsl_engine::forecast_lab::{self, Lab};
use nwsl_engine::forecast_models::Model;
use serde::Serialize;

use super::clinching_data::{ITERATIONS, team_list};
use super::forecast_lab::bracket_request;
use super::forecasts::{Season, before};
use super::layout::Layout;
use super::menu::{Menu, Section};
use super::numbers::{ordinal, signed};
use super::stage::{FORECAST, Phase, RACE};
use super::{Input, Page as Planned, standings, teams_in};
use crate::catalog::{League, Stage};
use crate::records::{self, Match, Status, Team};

#[derive(Template)]
#[template(path = "early_forecast.html")]
struct Page {
    layout: Layout,
    /// The season that is over.
    season: &'static str,
    next: String,
    race: String,
    simulations: String,
    championship: bool,
    /// Empty if the engine can't play the season out.
    outlook: String,
}

#[derive(Serialize)]
struct Facts<'a> {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    menu: Menu,
    next: String,
    teams: BTreeMap<&'a String, &'a Team>,
    /// What each team did last season, in order of ID.
    notes: Vec<String>,
    question: Request,
}

/// Plans the page, given the regular season that is over.
pub fn page<'a>(
    stage: &'static Stage,
    league: &League,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let year: u32 = stage
        .season
        .parse()
        .map_err(|_| format!("season {:?} isn't a year", stage.season))?;
    let next = (year + 1).to_string();
    let teams = teams_in(record, &input.teams)?;
    let matches = stand_in(&teams)?;
    // Only its season matters, which tells which seasons came before it.
    let following = Stage {
        season: next.clone().leak(),
        ..*stage
    };
    let before = before(&following, &teams, input);
    let places = league.playoff_places();
    let bracket = bracket_request(input.catalog, stage.season, places);
    let season = Season::with_before(teams.clone(), &matches, before);
    let facts = Facts {
        stage,
        phase,
        menu: Menu::of_site(input, Section::Forecast),
        notes: notes(stage, league, record, &teams),
        question: season.question(Model::DEFAULT, places, bracket),
        next,
        teams,
    };
    Ok(Planned::new(facts, draw))
}

/// A season where each team hosts every other once. No two matches are in the same week,
/// so none adds to a team's schedule load, and their order changes nothing.
fn stand_in(teams: &BTreeMap<&String, &Team>) -> Result<Vec<Match>, String> {
    let homes = teams.keys();
    let pairs = homes.flat_map(|home| teams.keys().map(move |away| (*home, *away)));
    let pairs = pairs.filter(|(home, away)| home != away);
    let week = |at: i64| {
        let kickoff = Timestamp::UNIX_EPOCH.checked_add((at * 7 * 24).hours());
        kickoff.map_err(|error| error.to_string())
    };
    let matches = (0..).zip(pairs).map(|(at, (home, away))| {
        Ok(Match {
            id: format!("{home}-{away}"),
            kickoff: week(at)?,
            matchday: None,
            home: home.clone(),
            away: away.clone(),
            stadium: None,
            status: Status::PreMatch,
            score: None,
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        })
    });
    matches.collect()
}

/// Where each team finished and its xG difference, as in "2026: 9th, +13.1 xGD". Either is
/// left out if it isn't known.
fn notes(
    stage: &Stage,
    league: &League,
    record: &records::Stage,
    teams: &BTreeMap<&String, &Team>,
) -> Vec<String> {
    let table = standings::places(stage, league, record);
    let played = record.matches.iter();
    let played: Vec<_> = played.filter(|m| m.status == Status::FullTime).collect();
    let xg_difference = |id: &String| {
        let theirs = played.iter().filter(|m| m.home == *id || m.away == *id);
        let differences = theirs.map(|m| {
            let [home, away] = m.xg.as_ref()?.all;
            Some(if m.home == *id {
                home - away
            } else {
                away - home
            })
        });
        differences.sum::<Option<f64>>()
    };
    let notes = teams.keys().map(|id| {
        let place = table.get(*id).map(|place| ordinal(*place));
        let xg = xg_difference(id).map(|xg| format!("{} xGD", signed(&format!("{xg:.1}"))));
        let known: Vec<_> = [place, xg].into_iter().flatten().collect();
        if known.is_empty() {
            String::new()
        } else {
            format!("{}: {}", stage.season, known.join(", "))
        }
    });
    notes.collect()
}

fn draw(facts: &Facts) -> Result<String, String> {
    let (stage, next) = (facts.stage, &facts.next);
    // As in Explore, a season that the engine refuses has no forecast.
    let outlook = match forecast::forecast(&facts.question) {
        Ok(forecast) => {
            let none = || vec![vec![]; facts.teams.len()];
            let lab = Lab {
                season: next.clone(),
                results_through: String::new(),
                schedule_note: String::new(),
                iterations: ITERATIONS,
                playoff_places: facts.question.playoff_places,
                teams: team_list(&facts.teams),
                matches: vec![],
                fixtures: vec![],
                clinched: none(),
                eliminated: none(),
                bracket: facts.question.bracket.clone(),
                models: vec![],
            };
            let caption = format!("Early {next} forecast");
            forecast_lab::outlook(&lab, &caption, &facts.notes, &forecast)?
        }
        Err(_) => String::new(),
    };
    let page = Page {
        layout: Layout::new(
            FORECAST,
            format!("Early {next} NWSL playoff forecast"),
            format!(
                "An early look at each team's odds to make the {next} NWSL playoffs, win the Shield, and more, from how it played in {}.",
                stage.season
            ),
            facts.menu.clone(),
        )
        .with_stage(stage.key(), facts.phase),
        season: stage.season,
        next: next.clone(),
        race: format!("{}{RACE}", stage.path()),
        simulations: nwsl_engine::thousands(ITERATIONS),
        championship: facts.question.bracket.is_some(),
        outlook,
    };
    page.render().map_err(|error| error.to_string())
}
