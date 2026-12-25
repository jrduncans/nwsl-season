//! The table of a season that had only the Challenge Cup, `/seasons/2020`'s standings. Its
//! group stage was one table of every team.

use std::collections::BTreeMap;

use askama::Template;
use nwsl_engine::standings::{Game, Record, records};
use serde::Serialize;

use super::layout::Layout;
use super::menu::{Menu, Section};
use super::simple_table::Row;
use super::stage::{Phase, TeamText};
use super::{Input, Page as Planned, teams_in};
use crate::catalog::Stage;
use crate::records::{self, Team};

#[derive(Template)]
#[template(path = "cup_standings.html")]
struct Page {
    layout: Layout,
    season: &'static str,
    rows: Vec<Row>,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    menu: Menu,
    teams: BTreeMap<&'a String, &'a Team>,
    results: Vec<(&'a String, &'a String, [u32; 2])>,
}

/// Plans the page from the record of the group stage.
pub fn page<'a>(
    stage: &'static Stage,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let results = record.matches.iter();
    let results = results.filter_map(|m| Some((&m.home, &m.away, m.score?)));
    let facts = Facts {
        stage,
        phase,
        menu: Menu::new(input, stage.season, Section::Standings),
        teams: teams_in(record, &input.teams)?,
        results: results.collect(),
    };
    Ok(Planned::new(facts, draw))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let season = facts.stage.season;
    let layout = Layout::new(
        &facts.stage.path(),
        format!("{season} NWSL Challenge Cup standings"),
        format!(
            "How the teams finished in the opening matches of the {season} NWSL Challenge Cup, with points and goal difference."
        ),
        facts.menu.clone(),
    )
    .with_stage(facts.stage.key(), facts.phase);
    let order = order(facts);
    let rows = (1..).zip(order).map(|(place, (id, record))| {
        let team = TeamText::new(id, facts.teams[id]);
        Row::new(Some(place), team, None, record)
    });
    let page = Page {
        layout,
        season,
        rows: rows.collect(),
    };
    page.render().map_err(|error| error.to_string())
}

/// The teams by points, goal difference, and goals scored. What the league went by after
/// that isn't in the matches, so the catalog has it.
fn order<'a>(facts: &Facts<'a>) -> Vec<(&'a String, Record)> {
    let ids: Vec<&String> = facts.teams.keys().copied().collect();
    let number = |id: &String| ids.iter().position(|other| *other == id);
    let games = facts.results.iter().filter_map(|(home, away, score)| {
        Some(Game {
            home: number(home)?,
            away: number(away)?,
            goals: score.map(u32::cast_signed),
        })
    });
    let games: Vec<_> = games.collect();
    let records = records(ids.len(), &games);
    let ahead = facts.stage.ahead_when_level();
    let mut teams: Vec<_> = ids.into_iter().zip(records).collect();
    teams.sort_by_key(|(id, record)| {
        (
            -record.points(),
            -record.goal_difference(),
            -record.goals_for,
            !ahead.contains(&id.as_str()),
            *id,
        )
    });
    teams
}
