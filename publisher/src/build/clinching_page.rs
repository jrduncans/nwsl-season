//! The clinching page of a regular season in progress, such as
//! `/seasons/2026/regular-season/clinching`: what each team has clinched, and what
//! the next matchday can settle. Until one can settle anything, it lists what each
//! team clinches by winning its own matches.
//!
//! On decision day, when the matchday is the rest of the season, each contender's
//! answers come from the season engine's team views instead. Once the
//! matches left are few enough to answer for the rest of the season, each
//! contender also has a page of its own ([`super::clinching_team_page`]), and
//! before that an outlook ([`super::clinching_outlook`]).

use std::collections::{BTreeMap, BTreeSet};

use askama::Template;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use nwsl_engine::clinching_team::{self, DecisionsRequest};
use serde::Serialize;

use super::clinching::{
    Chance, Clinching, Condition, NoHelpState, Opportunity, Settled, Standing, is_rest_of_season,
};
use super::clinching_data;
use super::clinching_outlook;
use super::clinching_scenarios::{Game, Group};
use super::clinching_team_page::{self, Contender};
use super::clinching_words::{Row, Words};
use super::forecasts::Season;
use super::layout::Layout;
use super::menu::{Menu, Section};
use super::numbers::word;
use super::stage::{self, CLINCHING, Phase, TeamText};
use super::table;
use super::timing::Timing;
use super::{Input, Page as Planned, explore_paths, teams_in};
use crate::catalog::{self, League, Stage};
use crate::records::{self, Team};

/// Without answers from the engine.
const NO_ANSWERS: &str =
    "No answers about the next matchday: the schedule is incomplete, or a match was abandoned.";

#[derive(Template)]
#[template(path = "clinching.html")]
struct Page {
    layout: Layout,
    season: &'static str,
    view_control: Option<ViewControl>,
    /// Why there are no answers.
    warning: Option<&'static str>,
    /// Nothing can be settled this matchday, so each team's own wins are listed.
    wins_only: bool,
    slate: Option<SlateText>,
    note: Option<&'static str>,
    entries: Vec<Entry>,
    eliminated: Vec<TeamText>,
}

/// Switches between this matchday and a team's finishes.
struct ViewControl {
    matchday: String,
    team: String,
}

struct SlateText {
    starts: Timestamp,
    latest: Timestamp,
    start_date: String,
    latest_date: String,
    /// The latest date without its month when that's the same.
    latest_day: String,
}

/// What the page says about a team.
struct Entry {
    team: TeamText,
    /// The best outcome it has clinched, which implies the others.
    clinched: Option<&'static str>,
    /// On decision day, what each result clinches, and what ends its season,
    /// drawn by the season engine.
    decisions: Vec<clinching_team::DecisionLine>,
    eliminated_by: String,
    clinching: Vec<Outcome>,
    elimination: Vec<Outcome>,
    /// What winning its own matches clinches, while nothing else can.
    no_help: Vec<Outcome>,
}

impl Entry {
    fn settles(&self) -> bool {
        !self.decisions.is_empty()
            || !self.eliminated_by.is_empty()
            || !self.clinching.is_empty()
            || !self.elimination.is_empty()
    }
}

/// An outcome the matchday can settle for a team, or that it clinches without
/// help.
#[derive(Clone)]
struct Outcome {
    team: String,
    elimination: bool,
    achievement: &'static str,
    places: usize,
    /// The team's place in the table per match, or 0 without one.
    position: usize,
    name: String,
    groups: Vec<Group>,
    rows: Vec<Row>,
    no_help: String,
    no_help_count: usize,
    /// The matches it has to win, as HTML.
    no_help_parts: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // These two are compiled in, so only a new program changes them.
    #[serde(skip)]
    stage: &'static Stage,
    #[serde(skip)]
    league: &'static League,
    phase: Phase,
    menu: Menu,
    teams: BTreeMap<&'a String, &'a Team>,
    /// In the order of the table per match, once it has a result.
    table: Vec<&'a String>,
    /// The matches the answers name.
    games: BTreeMap<&'a String, Game<'a>>,
    /// The fewest places each team has clinched.
    clinched: BTreeMap<&'a String, usize>,
    without_help: Vec<WithoutHelp<'a>>,
    /// Whether the matches left are few enough to answer for the rest of the
    /// season.
    rest_of_season: bool,
    /// None when the season can't be answered for: see
    /// [`Clinching::matchday`](super::clinching::Clinching::matchday).
    matchday: Option<Answers<'a>>,
    /// What the season engine answers from, on decision day.
    decision_day: Option<clinching_team::Data>,
}

/// Whether a team can clinch an outcome by winning its own matches.
#[derive(Serialize)]
struct WithoutHelp<'a> {
    team: &'a String,
    places: usize,
    state: NoHelpState,
    matches: Vec<&'a String>,
}

#[derive(Serialize)]
struct Answers<'a> {
    slate: Option<Slate<'a>>,
    results: Vec<Answer<'a>>,
}

#[derive(Serialize)]
struct Slate<'a> {
    matches: Vec<&'a String>,
    starts: Timestamp,
    latest: Timestamp,
}

/// What the matchday can do for a team and an outcome.
#[derive(Serialize)]
struct Answer<'a> {
    team: &'a String,
    places: usize,
    chance: Chance,
    already_eliminated: bool,
    /// The results of each scenario, as masks.
    clauses: Vec<Vec<(&'a String, u8)>>,
    eliminations: Vec<Vec<(&'a String, u8)>>,
    incomplete: bool,
}

/// Plans the clinching page of a regular season in progress, and its teams' pages
/// once there are any.
pub fn pages<'a>(
    stage: &'static Stage,
    league: &'static League,
    phase: Phase,
    record: &'a records::Stage,
    clinching: &Clinching<'a>,
    input: &'a Input,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let teams = teams_in(record, &input.teams)?;
    let rest_of_season = is_rest_of_season(record);
    let team_data = if rest_of_season {
        let season = Season::new(stage, record, input)?;
        let data = clinching_data::new(stage, league, record, &teams, input)?;
        Some(clinching_data::with_forecast(data, &season))
    } else {
        None
    };
    let decision_day = clinching.matchday.as_ref().is_some_and(|m| m.decision_day);
    let decision_day = if decision_day {
        Some(clinching_data::new(stage, league, record, &teams, input)?)
    } else {
        None
    };
    let table = if phase == Phase::Upcoming {
        vec![]
    } else {
        table::per_match_order(stage, league, record, &teams)
    };
    let mut clinched: BTreeMap<&String, usize> = BTreeMap::new();
    let statuses = clinching.statuses.iter();
    for status in statuses.filter(|s| s.status == Settled::Clinched) {
        let fewest = clinched.entry(status.team).or_insert(status.places);
        *fewest = (*fewest).min(status.places);
    }
    let without_help: Vec<_> = clinching
        .statuses
        .iter()
        .filter(|s| {
            matches!(
                s.without_help.state,
                NoHelpState::Guaranteed | NoHelpState::Impossible
            )
        })
        .map(|s| WithoutHelp {
            team: s.team,
            places: s.places,
            state: s.without_help.state,
            matches: s.without_help.matches.clone(),
        })
        .collect();
    let matchday = clinching.matchday.as_ref().map(|m| Answers {
        slate: m.slate.as_ref().map(|slate| Slate {
            matches: slate.matches.clone(),
            starts: slate.starts,
            latest: slate.latest,
        }),
        results: m.opportunities.iter().map(answer).collect(),
    });
    let mut named: BTreeSet<&String> = without_help
        .iter()
        .flat_map(|w| w.matches.iter().copied())
        .collect();
    if let Some(slate) = matchday.as_ref().and_then(|m| m.slate.as_ref()) {
        named.extend(slate.matches.iter().copied());
    }
    let games = record
        .matches
        .iter()
        .filter(|m| named.contains(&m.id))
        .map(|m| {
            let game = Game {
                home: &m.home,
                away: &m.away,
                kickoff: m.kickoff,
            };
            (&m.id, game)
        })
        .collect();
    let facts = Facts {
        stage,
        league,
        phase,
        menu: Menu::new(input, stage.season, Section::Clinching),
        teams,
        table,
        games,
        clinched,
        without_help,
        rest_of_season,
        matchday,
        decision_day,
    };
    let address = format!("{}{CLINCHING}", stage.path());
    let mut pages = team_pages(
        &facts,
        &address,
        record,
        input,
        &clinching.statuses,
        team_data,
    )?;
    pages.push((address, Planned::new(facts, draw)));
    Ok(pages)
}

/// The contenders' pages, which the front page links unless it's `wins_only`:
/// their full pages once the rest of the season can be answered, from `data`,
/// and an outlook before that.
fn team_pages<'a>(
    facts: &Facts<'a>,
    address: &str,
    record: &'a records::Stage,
    input: &'a Input,
    statuses: &[Standing],
    data: Option<clinching_team::Data>,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    if is_wins_only(facts) {
        return Ok(vec![]);
    }
    let contenders = contenders(facts, address);
    let contenders = contenders.into_iter().map(|(id, address)| Contender {
        id: id.clone(),
        name: facts.teams[id].name.clone(),
        address,
    });
    let contenders: Vec<_> = contenders.collect();
    let (stage, phase) = (facts.stage, facts.phase);
    if let Some(data) = data {
        return Ok(clinching_team_page::pages(
            stage,
            phase,
            input,
            data,
            &contenders,
        ));
    }
    let codes = codes(&facts.teams);
    let words = Words {
        codes: &codes,
        games: &facts.games,
    };
    clinching_outlook::pages(
        stage,
        facts.league,
        phase,
        record,
        input,
        &facts.teams,
        statuses,
        &words,
        &contenders,
    )
}

/// What the page is drawn from before the first result.
#[derive(Serialize)]
struct Before {
    // These two are compiled in, so only a new program changes them.
    #[serde(skip)]
    stage: &'static Stage,
    #[serde(skip)]
    league: &'static League,
    menu: Menu,
    timing: Timing,
}

#[derive(Template)]
#[template(path = "clinching_before.html")]
struct BeforePage {
    layout: Layout,
    season: &'static str,
    timing: String,
    /// Each thing to clinch, and what it takes.
    goals: Vec<(String, String)>,
}

/// Plans the page of a regular season without a result: what there is to clinch.
pub fn before<'a>(
    stage: &'static Stage,
    league: &'static League,
    timing: Timing,
    input: &Input,
) -> (String, Planned<'a>) {
    let facts = Before {
        stage,
        league,
        menu: Menu::new(input, stage.season, Section::Clinching),
        timing,
    };
    let address = format!("{}{CLINCHING}", stage.path());
    (address, Planned::new(facts, draw_before))
}

fn draw_before(facts: &Before) -> Result<String, String> {
    let stage = facts.stage;
    let goals = facts.league.outcomes.iter().map(|outcome| {
        let mut name = outcome.phrase.to_owned();
        if let Some(first) = name.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let what = if outcome.places == 1 {
            "Finish first in the regular season.".into()
        } else {
            format!("Finish in the top {}.", word(outcome.places))
        };
        (name, what)
    });
    let (title, description) = title_and_description(stage);
    let address = format!("{}{CLINCHING}", stage.path());
    let page = BeforePage {
        layout: Layout::new(&address, title, description, facts.menu.clone())
            .with_stage(stage.key(), Phase::Upcoming),
        season: stage.season,
        timing: facts.timing.text(),
        goals: goals.collect(),
    };
    page.render().map_err(|error| error.to_string())
}

/// The title and description.
fn title_and_description(stage: &Stage) -> (String, String) {
    let description = format!(
        "What each team needs to clinch a {} NWSL playoff spot, a better seed, or the Shield, and which results would eliminate it.",
        stage.season
    );
    (
        format!("{} clinching scenarios", stage::title(stage)),
        description,
    )
}

fn answer<'a>(o: &Opportunity<'a>) -> Answer<'a> {
    let masks = |clauses: &[Vec<Condition<'a>>]| {
        let each = clauses.iter().map(|clause| {
            let conditions = clause.iter().map(|c| {
                let mask = c.outcomes.iter().fold(0, |mask, &p| mask | 1 << p as u8);
                (c.game, mask)
            });
            conditions.collect()
        });
        each.collect()
    };
    Answer {
        team: o.team,
        places: o.places,
        chance: o.state,
        already_eliminated: o.already_eliminated,
        clauses: masks(&o.clauses),
        eliminations: masks(&o.eliminations),
        incomplete: o.is_incomplete(),
    }
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let codes = codes(&facts.teams);
    let words = Words {
        codes: &codes,
        games: &facts.games,
    };
    let results: &[Answer] = facts.matchday.as_ref().map_or(&[], |m| &m.results);
    let wins_only = is_wins_only(facts);
    let address = format!("{}{CLINCHING}", stage.path());
    let contenders = if wins_only {
        vec![]
    } else {
        contenders(facts, &address)
    };
    let view_control = contenders.first().map(|(_, team)| ViewControl {
        matchday: address.clone(),
        team: team.clone(),
    });
    let (warning, slate, mut settled) = match &facts.matchday {
        Some(matchday) => (
            None,
            matchday.slate.as_ref().map(slate_text),
            settled(facts, &words, matchday)?,
        ),
        None => (Some(NO_ANSWERS), None, Settles::default()),
    };
    let mut decisions = BTreeMap::new();
    if let Some(data) = &facts.decision_day {
        let teams = contenders.iter().map(|(id, _)| (*id).clone()).collect();
        let request = DecisionsRequest {
            data: data.clone(),
            teams,
        };
        for decision in clinching_team::decisions(&request)? {
            decisions.insert(decision.team.clone(), decision);
        }
        settled.clinching.clear();
        settled.elimination.clear();
        settled.no_help.clear();
    }
    let (entries, eliminated) = entries(facts, &settled, &mut decisions, wins_only)?;
    let note = if results.iter().any(|r| r.incomplete) {
        Some("Scenario search was incomplete.")
    } else if warning.is_none() && !wins_only && !entries.iter().any(Entry::settles) {
        Some("No team can clinch or be eliminated this matchday.")
    } else {
        None
    };

    let (title, description) = title_and_description(stage);
    let layout = Layout::new(&address, title, description, facts.menu.clone())
        .with_stage(stage.key(), facts.phase);
    let page = Page {
        layout,
        season: stage.season,
        view_control,
        warning,
        wins_only,
        slate,
        note,
        entries,
        eliminated,
    };
    page.render().map_err(|error| error.to_string())
}

/// Whether nothing can be settled this matchday, so that the page lists each
/// team's own wins, and teams have no pages.
fn is_wins_only(facts: &Facts) -> bool {
    let results: &[Answer] = facts.matchday.as_ref().map_or(&[], |m| &m.results);
    let can_settle = |r: &Answer| {
        r.chance == Chance::CanClinch
            || r.chance == Chance::AlreadyClinched
            || !r.eliminations.is_empty()
            || r.already_eliminated
    };
    !facts.rest_of_season && facts.clinched.is_empty() && !results.iter().any(can_settle)
}

fn codes<'a>(teams: &BTreeMap<&'a String, &'a Team>) -> BTreeMap<&'a String, &'a String> {
    teams.iter().map(|(id, team)| (*id, &team.code)).collect()
}

/// The teams that can still make the playoffs, in table order, with their pages.
fn contenders<'a>(facts: &Facts<'a>, address: &str) -> Vec<(&'a String, String)> {
    let results: &[Answer] = facts.matchday.as_ref().map_or(&[], |m| &m.results);
    let last = results.iter().map(|r| r.places).max().unwrap_or(0);
    let out: BTreeSet<_> = results
        .iter()
        .filter(|r| r.places == last && r.already_eliminated)
        .map(|r| r.team)
        .collect();
    let slugs = explore_paths::slugs(&facts.teams);
    let table = facts.table.iter().filter(|id| !out.contains(*id));
    table
        .map(|id| (*id, format!("{address}/{}", slugs[*id])))
        .collect()
}

/// What the matchday can settle, and what winning out clinches.
#[derive(Default)]
struct Settles<'a> {
    eliminated: BTreeSet<&'a String>,
    clinching: Vec<Outcome>,
    elimination: Vec<Outcome>,
    no_help: Vec<Outcome>,
}

fn settled<'a>(
    facts: &Facts<'a>,
    words: &Words,
    matchday: &Answers<'a>,
) -> Result<Settles<'a>, String> {
    let league = facts.league;
    let positions: BTreeMap<&String, usize> = facts
        .table
        .iter()
        .enumerate()
        .map(|(at, id)| (*id, at + 1))
        .collect();
    let slate_ids: BTreeSet<&String> = matchday
        .slate
        .iter()
        .flat_map(|s| s.matches.iter().copied())
        .collect();
    let base = |r: &Answer, achievement, elimination| Outcome {
        team: r.team.clone(),
        elimination,
        achievement,
        places: r.places,
        position: positions.get(r.team).copied().unwrap_or(0),
        name: facts.teams[r.team].name.clone(),
        groups: vec![],
        rows: vec![],
        no_help: String::new(),
        no_help_count: 0,
        no_help_parts: String::new(),
    };
    let mut out = Settles::default();
    for r in &matchday.results {
        if r.already_eliminated {
            out.eliminated.insert(r.team);
        } else if !r.eliminations.is_empty() {
            let achievement = if r.places == league.playoff_places() {
                "the playoffs"
            } else {
                outcome(league, r.places)?.phrase
            };
            let mut row = base(r, achievement, true);
            row.groups = words.groups(&owned(&r.eliminations), r.team);
            out.elimination.push(row);
        }
    }
    for r in &matchday.results {
        let achievement = outcome(league, r.places)?.phrase;
        let name = &facts.teams[r.team].name;
        let help = facts
            .without_help
            .iter()
            .find(|w| w.team == r.team && w.places == r.places);
        let mut row = base(r, achievement, false);
        let mut wins: Vec<String> = vec![];
        if let Some(help) = help {
            wins = help.matches.iter().map(|id| (*id).clone()).collect();
            row.no_help = no_help_text(help, name, achievement);
        }
        let guaranteed =
            help.is_some_and(|h| h.state == NoHelpState::Guaranteed) && !wins.is_empty();
        let can_clinch = r.chance == Chance::CanClinch;
        if !can_clinch && !guaranteed {
            continue;
        }
        row.groups = words.groups(&owned(&r.clauses), r.team);
        if guaranteed {
            row.no_help_count = wins.len();
            row.no_help_parts = words.html(&words.rival_matches(&wins, r.team));
        }
        if !can_clinch {
            out.no_help.push(row);
            continue;
        }
        // Keep a path over the rest of the season with the other no-help ones,
        // even where the outcome also has a matchday scenario.
        if guaranteed
            && !row.no_help_parts.is_empty()
            && wins.iter().any(|id| !slate_ids.contains(id))
        {
            out.no_help.push(row.clone());
            clear_no_help(&mut row);
        }
        if let [only] = wins.as_slice()
            && words
                .fixtures()
                .repeats_unconditional_win(&row.groups, r.team, only)
        {
            // Its own row already says that this win clinches.
            clear_no_help(&mut row);
        }
        out.clinching.push(row);
    }
    for row in out.clinching.iter_mut().chain(&mut out.elimination) {
        row.rows = words.rows(&row.groups, &row.team, row.elimination);
    }
    out.clinching.sort_by(row_order);
    out.elimination.sort_by(row_order);
    Ok(out)
}

/// Each team that has clinched something or can settle something, in table order,
/// and the teams out of the playoffs.
fn entries(
    facts: &Facts,
    settled: &Settles,
    decisions: &mut BTreeMap<String, clinching_team::TeamDecision>,
    wins_only: bool,
) -> Result<(Vec<Entry>, Vec<TeamText>), String> {
    let mut entries = vec![];
    let mut eliminated = vec![];
    for id in &facts.table {
        let team = TeamText::new(id, facts.teams[id]);
        if settled.eliminated.contains(id) {
            eliminated.push(team);
            continue;
        }
        let of_team = |rows: &[Outcome]| -> Vec<Outcome> {
            rows.iter().filter(|r| r.team == **id).cloned().collect()
        };
        let clinched = match facts.clinched.get(id) {
            Some(&places) => Some(outcome(facts.league, places)?.label),
            None => None,
        };
        let decision = decisions.remove(*id);
        let (decisions, eliminated_by) =
            decision.map_or_else(Default::default, |d| (d.lines, d.eliminated_html));
        let mut entry = Entry {
            team,
            clinched,
            decisions,
            eliminated_by,
            clinching: of_team(&settled.clinching),
            elimination: of_team(&settled.elimination),
            no_help: vec![],
        };
        if wins_only {
            entry.no_help = of_team(&settled.no_help);
            entry.no_help.sort_by_key(|r| r.places);
        }
        if entry.settles() || entry.clinched.is_some() || !entry.no_help.is_empty() {
            entries.push(entry);
        }
    }
    Ok((entries, eliminated))
}

fn outcome(league: &League, places: usize) -> Result<&'static catalog::Outcome, String> {
    let mut outcomes = league.outcomes.iter();
    let found = outcomes.find(|o| o.places == places);
    found.ok_or_else(|| format!("the league has no outcome for the top {places}"))
}

fn owned(clauses: &[Vec<(&String, u8)>]) -> Vec<Vec<(String, u8)>> {
    let each = clauses.iter().map(|clause| {
        let conditions = clause.iter().map(|(game, mask)| ((*game).clone(), *mask));
        conditions.collect()
    });
    each.collect()
}

fn clear_no_help(row: &mut Outcome) {
    row.no_help.clear();
    row.no_help_parts.clear();
    row.no_help_count = 0;
}

/// Says whether winning its own matches is enough for a team.
fn no_help_text(help: &WithoutHelp, team: &str, achievement: &str) -> String {
    match (help.state, help.matches.len()) {
        (NoHelpState::Guaranteed, 0) => String::new(),
        (NoHelpState::Guaranteed, 1) => format!("{team} can clinch {achievement} with a win."),
        (NoHelpState::Guaranteed, wins) => {
            format!("{team} can clinch {achievement} with {wins} wins.")
        }
        (NoHelpState::Impossible, _) => "Requires results elsewhere.".into(),
        _ => String::new(),
    }
}

/// Fewest places first, then by place in the table, with teams that have none
/// last, then by name.
fn row_order(a: &Outcome, b: &Outcome) -> std::cmp::Ordering {
    let position = |row: &Outcome| (row.position == 0, row.position);
    (a.places, position(a), &a.name, a.achievement).cmp(&(
        b.places,
        position(b),
        &b.name,
        b.achievement,
    ))
}

fn slate_text(slate: &Slate) -> SlateText {
    let starts = slate.starts.to_zoned_datetime(TimeZone::UTC);
    let latest = slate.latest.to_zoned_datetime(TimeZone::UTC);
    let start_date = starts.strftime("%b %-d").to_string();
    let latest_date = latest.strftime("%b %-d").to_string();
    let latest_day = if starts.month() == latest.month() {
        latest.strftime("%-d").to_string()
    } else {
        latest_date.clone()
    };
    SlateText {
        starts: slate.starts,
        latest: slate.latest,
        start_date,
        latest_date,
        latest_day,
    }
}
