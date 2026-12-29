//! The page of a knockout stage's bracket, such as `/seasons/2016/playoffs`, or of a
//! Challenge Cup beside a regular season, such as `/seasons/2022/challenge-cup`.

use std::collections::BTreeMap;

use askama::Template;
use serde::Serialize;

use super::bracket::{Bracket, Round, State};
use super::forecasts;
use super::layout::Layout;
use super::match_list::{self, Group, Listed};
use super::menu::{self, Menu, Section, Tab};
use super::stage::{self, Phase};
use super::{Input, Page as Planned};
use crate::catalog::{Kind, Slot, Stage};
use crate::records;

#[derive(Template)]
#[template(path = "bracket.html")]
struct Page<'a> {
    layout: Layout,
    heading: String,
    tabs: &'a [Tab],
    match_list: String,
    state: State,
    /// Why the bracket isn't whole yet, while the seeds fill it.
    waiting: Option<&'static str>,
    /// The regular season's final table, for that note.
    standings: String,
    rounds: Vec<Round>,
    problems: Vec<String>,
    /// ASA's last answer about the current Playoffs' matches couldn't be used.
    out_of_date: bool,
    /// The groups of the match list, results then upcoming, if the matches don't
    /// fit the bracket that the seeds expect.
    published: Option<(Vec<Group>, Vec<Group>)>,
    /// The Challenge Cup matches that led to these.
    group_stage: Option<(Vec<Group>, Vec<Group>)>,
    model: &'static str,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    phase: Phase,
    menu: Menu,
    tabs: Vec<Tab>,
    /// The address of the season's standings, or nothing if it has none.
    standings: String,
    bracket: Bracket<'a>,
    out_of_date: bool,
    /// The matches, as the match list has them, if they don't fit the bracket
    /// that the seeds expect, or one has no winner. The page lists them below it then.
    published: Option<Listed<'a>>,
    group_stage: Option<Listed<'a>>,
}

/// Whether a stage is a Challenge Cup that was played beside a regular season. It's a tab
/// of the season's matches then.
fn is_beside_season(stage: &Stage, input: &Input) -> bool {
    let mut season = input.catalog.season(stage.season);
    matches!(stage.kind, Kind::CupKnockout | Kind::CupFinal)
        && season.any(|other| other.league.is_some())
}

/// The address of a knockout stage's page.
pub fn address(stage: &Stage, input: &Input) -> String {
    if is_beside_season(stage, input) {
        stage::challenge_cup(stage.season)
    } else {
        stage.path()
    }
}

/// Plans the page from a knockout stage's record.
pub fn page<'a>(
    stage: &'static Stage,
    slots: &'static [Slot],
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let bracket = Bracket::new(stage, slots, record, input)?;
    let is_seeded = bracket.expected.is_some();
    let published = (is_seeded && bracket.is_broken())
        .then(|| match_list::listed(stage, record, input, &BTreeMap::new(), &BTreeMap::new()));
    let mut season = input.catalog.season(stage.season);
    let regular = season.find(|other| other.league.is_some());
    let is_tab = is_beside_season(stage, input);
    let section = if is_tab {
        Section::ChallengeCup
    } else {
        Section::Playoffs
    };
    let mut groups = input.stages.iter();
    let groups = groups
        .find(|(other, _)| is_tab && other.season == stage.season && other.kind == Kind::CupGroups);
    let groups = groups.map(|(groups, record)| {
        match_list::listed(groups, record, input, &BTreeMap::new(), &BTreeMap::new())
    });
    let facts = Facts {
        phase,
        menu: Menu::new(input, stage.season, section),
        tabs: if is_tab {
            menu::match_tabs(input, stage.season, section)
        } else {
            Vec::new()
        },
        group_stage: groups.transpose()?,
        standings: regular.map_or_else(String::new, Stage::path),
        out_of_date: is_seeded && input.is_out_of_date(stage),
        published: published.transpose()?,
        bracket,
    };
    Ok(Planned::new(facts, draw))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let bracket = &facts.bracket;
    let stage = bracket.stage;
    let placed = bracket.placed();
    let waiting = match (&bracket.expected, placed.state) {
        (None, _) | (_, State::Ready) => None,
        _ if bracket.matches.is_empty() => {
            Some("ASA hasn't published the playoff schedule yet, or this site hasn't picked it up.")
        }
        _ => Some(
            "ASA hasn't published the rest of the playoff schedule yet, or this site hasn't picked it up.",
        ),
    };
    let is_tab = !facts.tabs.is_empty();
    let season = stage.season;
    let (address, heading) = match (stage.kind, is_tab) {
        (Kind::Playoffs, _) => (stage.path(), format!("{season} playoffs")),
        (_, true) => (stage::challenge_cup(season), format!("{season} matches")),
        (_, false) => (stage.path(), format!("{season} Challenge Cup playoffs")),
    };
    let (title, description) = if stage.kind == Kind::CupFinal {
        (
            format!("{season} NWSL Challenge Cup final"),
            format!("The {season} NWSL Challenge Cup final, with the matchup and result."),
        )
    } else {
        let name = match stage.kind {
            Kind::Playoffs => stage::adjective(stage),
            _ => format!("{season} NWSL Challenge Cup"),
        };
        (
            format!("{name} bracket"),
            format!("Every round of the {name} bracket, with matchups and results."),
        )
    };
    let mut layout = Layout::new(&address, title, description, facts.menu.clone())
        .with_stage(stage.key(), facts.phase);
    if bracket.matches.is_empty() {
        // A stage without matches shows no fetch time.
        layout.last_fetched = None;
    }
    let page = Page {
        layout,
        heading,
        tabs: &facts.tabs,
        match_list: stage::matches(season),
        state: placed.state,
        waiting,
        standings: facts.standings.clone(),
        rounds: bracket.rounds_of(&placed),
        problems: placed.problems,
        out_of_date: facts.out_of_date,
        published: facts.published.as_ref().map(match_list::groups),
        group_stage: facts.group_stage.as_ref().map(match_list::groups),
        model: forecasts::DEFAULT_NAME,
    };
    page.render().map_err(|error| error.to_string())
}
