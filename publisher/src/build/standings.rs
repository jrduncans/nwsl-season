//! The standings page of a regular season, such as `/seasons/2016/regular-season`.
//! Before the first result it lists every team without a place.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use askama::Template;
use jiff::civil::Date;
use nwsl_engine::schedule_difficulty::Difficulty;
use nwsl_engine::standings::{Game, Order, Place, Record, Rules, rank, records};
use serde::Serialize;

use super::clinching::{Clinching, Settled};
use super::layout::Layout;
use super::menu::{self, Menu, Section, Tab};
use super::numbers::{decimal, signed};
use super::race::History;
use super::schedule_difficulty::{self, Schedule};
use super::simple_table;
use super::stage::{Phase, TeamText, Timing};
use super::{Input, Page as Planned, team_page, teams_in};
use crate::catalog::{Kind, League, Outcome, Stage};
use crate::records::{self, Status, Team};

#[derive(Template)]
#[template(path = "standings.html")]
struct Page<'a> {
    layout: Layout,
    season: &'static str,
    /// How current the table is.
    timing: String,
    tabs: &'a [Tab],
    /// Every team, before the first result.
    unplayed: Vec<simple_table::Row>,
    phase: Phase,
    caption: Caption,
    /// Why the rules couldn't separate two teams.
    level: &'static str,
    note: String,
    abandoned: usize,
    xg_warning: Option<String>,
    /// The schedule difficulty column, while matches are left.
    difficulty: bool,
    has_eliminated: bool,
    rows: Vec<Row>,
}

impl Page<'_> {
    /// Nothing has been played, so there is no table.
    fn upcoming(&self) -> bool {
        self.phase == Phase::Upcoming
    }

    /// While the season is underway, the table is per match.
    fn per_match(&self) -> bool {
        self.phase != Phase::Over
    }

    /// Whether the badges show what each place earned.
    fn seeding(&self) -> bool {
        self.phase == Phase::Over
    }
}

struct Caption {
    goals: String,
    xg: String,
    /// How current the table is, while the season is underway.
    through: Option<String>,
}

struct Row {
    team: TeamText,
    /// The address of its page.
    path: String,
    position: usize,
    position_per_match: usize,
    playoff_line: Line,
    badge: Option<Badge>,
    /// What it can no longer lose, while the season is underway.
    clinched: Option<Badge>,
    eliminated: bool,
    schedule: Option<ScheduleText>,
    /// The rules couldn't separate it from a neighbor.
    level: bool,
    record: Record,
    goals_for_per_match: String,
    goals_against_per_match: String,
    goal_difference: String,
    goal_difference_per_match: String,
    points_per_match: String,
    xg: XgText,
}

/// Whether the playoff line is under a team, in each order.
struct Line {
    total: bool,
    per_match: bool,
}

/// The best thing a place earned, with a title that lists them all.
struct Badge {
    label: &'static str,
    title: String,
}

/// How hard a team's remaining matches are.
struct ScheduleText {
    label: &'static str,
    difference: String,
    direction: &'static str,
    position: String,
    scale: String,
    opacity: String,
    matches: usize,
    home: usize,
    away: usize,
}

struct XgText {
    for_against: String,
    for_against_per_match: String,
    difference: String,
    difference_per_match: String,
    points: String,
    points_per_match: String,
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
    /// The table is the last word on the season.
    is_final: bool,
    teams: BTreeMap<&'a String, &'a Team>,
    /// In order of kickoff, because adding xG in another order can change the
    /// last digit.
    played: Vec<Played<'a>>,
    /// The day of the latest result where it was played, while the season is underway.
    through: Option<Date>,
    /// While matches are left.
    schedule: Option<Schedule<'a>>,
    /// The places each team has clinched, fewest first, while the season is
    /// underway.
    clinched: BTreeMap<&'a String, Vec<usize>>,
    /// The teams that can't reach the playoffs, while the season is underway.
    eliminated: BTreeSet<&'a String>,
}

/// What the page has around the table.
#[derive(Serialize)]
struct Shown<'a> {
    menu: Menu,
    tabs: Vec<Tab>,
    timing: Timing,
    /// The Playoffs aren't over yet.
    playoffs_on: bool,
    table: Facts<'a>,
}

/// A finished match.
#[derive(Serialize)]
struct Played<'a> {
    home: &'a String,
    away: &'a String,
    score: [u32; 2],
    xg: Option<[f64; 2]>,
    xg_points: Option<[f64; 2]>,
}

/// Plans a regular season's page from its record.
pub fn page<'a>(
    stage: &'static Stage,
    league: &'static League,
    phase: Phase,
    record: &'a records::Stage,
    history: &History,
    clinching: Option<&Clinching<'a>>,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let marks = if phase == Phase::Underway {
        marks(league, clinching.expect("underway season has clinching"))
    } else {
        Marks::default()
    };
    let mut stages = input.stages.iter();
    let playoffs = stages.find(|(other, _)| {
        other.season == stage.season && other.kind == Kind::Playoffs && input.shows(other)
    });
    let shown = Shown {
        menu: Menu::new(input, stage.season, Section::Standings),
        tabs: menu::standings_tabs(stage, phase, Section::Standings),
        timing: Timing::new(phase, record, history, input),
        playoffs_on: playoffs.is_some_and(|(stage, record)| !super::is_over(stage, record)),
        table: facts(stage, league, phase, record, input, marks)?,
    };
    Ok(Planned::new(shown, draw))
}

fn facts<'a>(
    stage: &'static Stage,
    league: &'static League,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
    (clinched, eliminated): Marks<'a>,
) -> Result<Facts<'a>, String> {
    let underway = phase == Phase::Underway;
    let results = record
        .matches
        .iter()
        .filter(|m| m.status == Status::FullTime);
    Ok(Facts {
        stage,
        league,
        phase,
        is_final: record.has_final_table(),
        teams: teams_in(record, &input.teams)?,
        through: results
            .max_by_key(|m| m.kickoff)
            .filter(|_| underway)
            .map(|m| input.zones.day(m)),
        schedule: match phase {
            Phase::Over => None,
            Phase::Unlisted | Phase::Upcoming | Phase::Underway => {
                Some(Schedule::new(stage, record, input)?)
            }
        },
        clinched,
        eliminated,
        played: record
            .matches
            .iter()
            .filter(|m| m.status == Status::FullTime)
            .filter_map(|m| {
                Some(Played {
                    home: &m.home,
                    away: &m.away,
                    score: m.score?,
                    xg: m.xg.as_ref().map(|xg| xg.all),
                    xg_points: m.xg.as_ref().and_then(|xg| xg.points),
                })
            })
            .collect(),
    })
}

/// How a team's season stands, as its own page says it.
#[derive(Serialize)]
pub struct Summary {
    /// Its place, and whether the rules couldn't separate it from a neighbor.
    pub place: usize,
    pub level: bool,
    pub points: i32,
    pub points_per_match: String,
    pub played: i32,
    /// Wins, draws, and losses.
    pub record: [i32; 3],
    pub goals: [i32; 2],
    pub goal_difference: String,
    pub xg: String,
    pub xg_difference: String,
    pub xg_points: String,
    /// The best thing it earned or has clinched, and a sentence about all of them.
    pub earned: Option<(String, String)>,
    pub eliminated: bool,
    pub schedule: Option<ScheduleSummary>,
}

/// How hard the matches a team has left are.
#[derive(Serialize)]
pub struct ScheduleSummary {
    pub label: &'static str,
    pub difference: String,
    pub home: usize,
    pub away: usize,
}

/// Each team's line in the table that the standings open on, and the day that they are
/// current through, while the season is underway. `clinching` has that season's answers.
pub fn summaries<'a>(
    stage: &'static Stage,
    league: &'static League,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
    clinching: Option<&Clinching<'a>>,
) -> Result<(BTreeMap<String, Summary>, Option<Date>), String> {
    let marks = clinching.map_or_else(Marks::default, |clinching| marks(league, clinching));
    let facts = facts(stage, league, phase, record, input, marks)?;
    let difficulty = facts.schedule.as_ref().map(Schedule::difficulty);
    let over = phase == Phase::Over;
    let summaries = rows(&facts, difficulty.as_ref()).into_iter().map(|row| {
        let earned = if over {
            row.badge.map(|badge| (badge.label.into(), badge.title))
        } else {
            let clinched = row.clinched;
            clinched.map(|badge| (format!("✓ {}", badge.label), badge.title))
        };
        let summary = Summary {
            place: if over {
                row.position
            } else {
                row.position_per_match
            },
            level: row.level,
            points: row.record.points(),
            points_per_match: row.points_per_match,
            played: row.record.played,
            record: [row.record.wins, row.record.draws, row.record.losses],
            goals: [row.record.goals_for, row.record.goals_against],
            goal_difference: row.goal_difference,
            xg: row.xg.for_against,
            xg_difference: row.xg.difference,
            xg_points: row.xg.points,
            earned,
            eliminated: row.eliminated,
            schedule: row
                .schedule
                .filter(|schedule| schedule.matches > 0)
                .map(|schedule| ScheduleSummary {
                    label: schedule.label,
                    difference: schedule.difference,
                    home: schedule.home,
                    away: schedule.away,
                }),
        };
        (row.team.id, summary)
    });
    Ok((summaries.collect(), facts.through))
}

/// What a season underway has settled: the places each team has clinched, and
/// the teams out of the playoffs.
type Marks<'a> = (BTreeMap<&'a String, Vec<usize>>, BTreeSet<&'a String>);

fn marks<'a>(league: &League, clinching: &Clinching<'a>) -> Marks<'a> {
    let mut clinched: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let statuses = clinching.statuses.iter();
    for status in statuses.filter(|s| s.status == Settled::Clinched) {
        clinched.entry(status.team).or_default().push(status.places);
    }
    for places in clinched.values_mut() {
        places.sort_unstable();
    }
    let opportunities = clinching.matchday.iter().flat_map(|m| &m.opportunities);
    let eliminated = opportunities
        .filter(|o| o.places == league.playoff_places() && o.already_eliminated)
        .map(|o| o.team)
        .collect();
    (clinched, eliminated)
}

fn draw(shown: &Shown) -> Result<String, String> {
    let facts = &shown.table;
    let stage = facts.stage;
    let upcoming = facts.phase == Phase::Upcoming;
    let difficulty = facts.schedule.as_ref().map(Schedule::difficulty);
    let rows = if upcoming {
        Vec::new()
    } else {
        rows(facts, difficulty.as_ref())
    };
    let title = format!("{} NWSL standings", stage.season);
    let description = format!(
        "{} NWSL regular-season table with points, goal difference, and expected goals for all {} teams.",
        stage.season,
        facts.teams.len()
    );
    let layout = Layout::new(&stage.path(), title, description, shown.menu.clone())
        .with_stage(stage.key(), facts.phase);
    let mut timing = shown.timing.text();
    if shown.playoffs_on && facts.phase == Phase::Over {
        timing.push_str(" The playoffs are on.");
    }
    let label = format!("{} Regular Season", stage.season);
    let caption = match facts.phase {
        Phase::Over => {
            let last = if facts.is_final { " final" } else { "" };
            Caption {
                goals: format!("{label}{last} standings"),
                xg: format!("{label}{last} xG standings, ordered by xPoints"),
                through: None,
            }
        }
        Phase::Unlisted | Phase::Upcoming | Phase::Underway => Caption {
            xg: format!("{label} xG, ordered by xPoints"),
            goals: label,
            // So that the day never starts a line of its own.
            through: facts
                .through
                .map(|day| day.strftime("%b\u{a0}%-d").to_string()),
        },
    };
    let page = Page {
        layout,
        season: stage.season,
        timing,
        tabs: &shown.tabs,
        unplayed: if upcoming {
            unplayed(facts)
        } else {
            Vec::new()
        },
        phase: facts.phase,
        caption,
        abandoned: facts.schedule.as_ref().map_or(0, |s| s.abandoned),
        difficulty: difficulty.is_some(),
        has_eliminated: !facts.eliminated.is_empty(),
        level: match rules(stage.season) {
            Rules::Through2021 => "coin toss or drawing of lots is not available from match data",
            Rules::Since2022 => "disciplinary points are not available from match data",
        },
        note: note(stage, facts.league),
        xg_warning: xg_warning(&facts.played),
        rows,
    };
    page.render().map_err(|error| error.to_string())
}

/// Every team by name, without a place.
fn unplayed(facts: &Facts) -> Vec<simple_table::Row> {
    let paths = team_page::addresses(facts.stage, &facts.teams);
    let mut teams: Vec<_> = facts.teams.iter().collect();
    teams.sort_by_key(|(id, team)| (&team.name, *id));
    let rows = teams.into_iter().map(|(id, team)| {
        let path = Some(paths[*id].clone());
        simple_table::Row::new(None, TeamText::new(id, team), path, Record::default())
    });
    rows.collect()
}

/// How a season separates teams that are level on points.
pub fn rules(season: &str) -> Rules {
    if season < "2022" {
        Rules::Through2021
    } else {
        Rules::Since2022
    }
}

/// How the table is worked out.
fn note(stage: &Stage, league: &League) -> String {
    let mut note = match rules(stage.season) {
        Rules::Through2021 => {
            "Ties: head-to-head, goal difference, goals scored, then away and home records."
        }
        Rules::Since2022 => {
            "Ties: goal difference, wins, goals scored, head-to-head points, then head-to-head goals scored."
        }
    }
    .to_owned();
    if !stage.awarded().is_empty() {
        note += " Official records include awarded 3–0 forfeits; xG includes played matches only.";
    }
    for deduction in league.deductions {
        let points = deduction.points;
        let _ = write!(
            note,
            " Official points include a {points}-point disciplinary deduction."
        );
    }
    note
}

fn xg_warning(played: &[Played]) -> Option<String> {
    let missing = played.iter().filter(|m| m.xg.is_none()).count();
    (missing > 0).then(|| {
        format!(
            "xG is unavailable for {missing} of {} completed matches, so the xG columns are incomplete.",
            played.len()
        )
    })
}

fn rows(facts: &Facts, difficulty: Option<&Difficulty>) -> Vec<Row> {
    let Facts {
        stage,
        league,
        teams,
        played,
        ..
    } = facts;
    let over = facts.phase == Phase::Over;
    let mut schedules = facts
        .schedule
        .as_ref()
        .zip(difficulty)
        .map(|(schedule, difficulty)| schedule_texts(schedule, difficulty));
    let mut ids: Vec<&String> = teams.keys().copied().collect();
    // Teams that are level are listed by name.
    ids.sort_by_key(|id| (&teams[*id].name, *id));

    let played_games = played.iter().map(|m| (m.home, m.away, m.score));
    let (records, games) = results(stage, league, &ids, played_games);
    let per_match = rank(rules(stage.season), Order::PerMatch, &records, &games);
    let total = rank(rules(stage.season), Order::Total, &records, &games);
    let xg = xg_totals(played);
    let paths = team_page::addresses(stage, teams);

    let mut rows: Vec<_> = total
        .iter()
        .enumerate()
        .map(|(at, place)| {
            let id = ids[place.team];
            let team = teams[id];
            let record = records[place.team];
            let at_per_match = per_match
                .iter()
                .position(|other| other.team == place.team)
                .expect("both tables have every team");
            Row {
                team: TeamText::new(id, team),
                path: paths[id].clone(),
                position: at + 1,
                position_per_match: at_per_match + 1,
                playoff_line: Line {
                    total: at + 1 == league.playoff_places(),
                    per_match: at_per_match + 1 == league.playoff_places(),
                },
                badge: badge(league.outcomes, at + 1, *place).filter(|_| over),
                clinched: facts
                    .clinched
                    .get(id)
                    .and_then(|places| clinched(league.outcomes, places)),
                eliminated: facts.eliminated.contains(id),
                schedule: schedules
                    .as_mut()
                    .and_then(|texts| texts.remove(id.as_str()))
                    .flatten(),
                level: per_match[at_per_match].level,
                goals_for_per_match: decimal(per(record.goals_for, record.played)),
                goals_against_per_match: decimal(per(record.goals_against, record.played)),
                goal_difference: signed(&record.goal_difference().to_string()),
                goal_difference_per_match: signed(&decimal(per(
                    record.goal_difference(),
                    record.played,
                ))),
                points_per_match: decimal(per(record.points(), record.played)),
                record,
                xg: xg_text(xg.get(id)),
            }
        })
        .collect();
    if !over {
        rows.sort_by_key(|row| row.position_per_match);
    }
    rows
}

/// A badge for the outcomes a team has clinched: the best of them, with a title
/// that lists them all.
fn clinched(outcomes: &[Outcome], places: &[usize]) -> Option<Badge> {
    let labels = places.iter().filter_map(|places| {
        let mut outcomes = outcomes.iter();
        outcomes.find(|o| o.places == *places).map(|o| o.label)
    });
    let labels: Vec<_> = labels.collect();
    Some(Badge {
        label: labels.first()?,
        title: format!("Guaranteed achievements: {}", labels.join(", ")),
    })
}

/// Each team's mark in the schedule difficulty column, by ID. A team has none
/// unless all can be compared with the league's average.
fn schedule_texts<'a>(
    schedule: &Schedule<'a>,
    difficulty: &Difficulty,
) -> BTreeMap<&'a str, Option<ScheduleText>> {
    let average = difficulty.average.map(|average| average.venue_and_load);
    let differences: Vec<_> = difficulty
        .teams
        .iter()
        .map(|team| Some(team.difficulty?.venue_and_load - average?))
        .collect();
    let largest = differences
        .iter()
        .flatten()
        .fold(0.0, |largest: f64, d| largest.max(d.abs()));
    let texts = schedule
        .teams
        .iter()
        .zip(&difficulty.teams)
        .zip(differences);
    texts
        .map(|((team, found), difference)| {
            let text = difference.map(|difference| {
                let ratio = if largest > 0.0 {
                    difference.abs() / largest
                } else {
                    0.0
                };
                let position = if largest > 0.0 {
                    // Rounds once, not twice.
                    (difference / largest).mul_add(38.0, 50.0)
                } else {
                    50.0
                };
                let shown = schedule_difficulty::shown(difference);
                let (label, direction) = schedule_difficulty::judge(shown);
                let home = found.opponents.iter().filter(|o| o.at_home).count();
                ScheduleText {
                    label,
                    difference: signed(&decimal(shown)),
                    direction,
                    position: format!("{position:.1}"),
                    scale: decimal(ratio.mul_add(0.55, 0.85)),
                    opacity: decimal(ratio.mul_add(0.55, 0.45)),
                    matches: found.opponents.len(),
                    home,
                    away: found.opponents.len() - home,
                }
            });
            (team.id.as_str(), text)
        })
        .collect()
}

/// Each team's record, and the matches behind them, with the teams numbered as in
/// `ids`. They include the league's own decisions.
fn results<'a>(
    stage: &Stage,
    league: &League,
    ids: &[&String],
    played: impl Iterator<Item = (&'a String, &'a String, [u32; 2])>,
) -> (Vec<Record>, Vec<Game>) {
    let number = |team: &str| ids.iter().position(|id| *id == team);
    let awarded = stage.awarded().iter().map(|m| (m.home, m.away, m.score));
    let games: Vec<_> = played
        .map(|(home, away, score)| (home.as_str(), away.as_str(), score))
        .chain(awarded)
        .filter_map(|(home, away, score)| {
            Some(Game {
                home: number(home)?,
                away: number(away)?,
                goals: score.map(u32::cast_signed),
            })
        })
        .collect();
    let mut records = records(ids.len(), &games);
    for deduction in league.deductions {
        if let Some(team) = number(deduction.team) {
            records[team].deducted += deduction.points.cast_signed();
        }
    }
    (records, games)
}

/// The teams in the order of the table per match, from the results so far.
pub(super) fn per_match_order<'a>(
    stage: &Stage,
    league: &League,
    record: &records::Stage,
    teams: &BTreeMap<&'a String, &Team>,
) -> Vec<&'a String> {
    let mut ids: Vec<&String> = teams.keys().copied().collect();
    // Teams that are level are listed by name.
    ids.sort_by_key(|id| (&teams[*id].name, *id));
    let played = record
        .matches
        .iter()
        .filter(|m| m.status == Status::FullTime);
    let played = played.filter_map(|m| Some((&m.home, &m.away, m.score?)));
    let (records, games) = results(stage, league, &ids, played);
    let table = rank(rules(stage.season), Order::PerMatch, &records, &games);
    table.iter().map(|place| ids[place.team]).collect()
}

/// Each team's place in a final table. One that the rules couldn't separate from
/// another has none, and nor does any team until the table is final.
pub fn places<'a>(
    stage: &Stage,
    league: &League,
    record: &'a records::Stage,
) -> BTreeMap<&'a String, usize> {
    if !record.has_final_table() {
        return BTreeMap::new();
    }
    let (ids, table) = table(stage, league, record);
    table
        .iter()
        .enumerate()
        .filter(|(_, place)| !place.level)
        .map(|(at, place)| (ids[place.team], at + 1))
        .collect()
}

/// The table by totals, from the results so far, with the teams numbered in order
/// of ID.
pub(super) fn table<'a>(
    stage: &Stage,
    league: &League,
    record: &'a records::Stage,
) -> (Vec<&'a String>, Vec<Place>) {
    let ids: BTreeSet<_> = record
        .matches
        .iter()
        .flat_map(|m| [&m.home, &m.away])
        .collect();
    let ids: Vec<_> = ids.into_iter().collect();
    let played = record.matches.iter();
    let played = played.filter_map(|m| Some((&m.home, &m.away, m.score?)));
    let (records, games) = results(stage, league, &ids, played);
    let table = rank(rules(stage.season), Order::Total, &records, &games);
    (ids, table)
}

/// Places the rules couldn't settle earn no badge.
fn badge(outcomes: &[Outcome], position: usize, place: Place) -> Option<Badge> {
    let earned: Vec<_> = outcomes
        .iter()
        .filter(|outcome| !place.level && position <= outcome.places)
        .collect();
    let phrases: Vec<_> = earned.iter().map(|outcome| outcome.phrase).collect();
    Some(Badge {
        label: earned.first()?.label,
        title: format!("Earned {}.", list(&phrases)),
    })
}

/// Joins phrases as a sentence would.
fn list(phrases: &[&str]) -> String {
    match phrases {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [first, second] => format!("{first} and {second}"),
        [most @ .., last] => format!("{}, and {last}", most.join(", ")),
    }
}

#[derive(Default)]
struct XgTotal {
    matches: i32,
    scored: f64,
    allowed: f64,
    points: f64,
    matches_with_points: i32,
}

/// Each team's xG over the matches that have it.
fn xg_totals<'a>(played: &[Played<'a>]) -> BTreeMap<&'a String, XgTotal> {
    let mut totals: BTreeMap<_, XgTotal> = BTreeMap::new();
    for m in played {
        let Some(xg) = m.xg else { continue };
        for (side, team) in [m.home, m.away].into_iter().enumerate() {
            let total = totals.entry(team).or_default();
            total.matches += 1;
            total.scored += xg[side];
            total.allowed += xg[1 - side];
            if let Some(points) = m.xg_points {
                total.points += points[side];
                total.matches_with_points += 1;
            }
        }
    }
    totals
}

fn xg_text(total: Option<&XgTotal>) -> XgText {
    let unknown = || "—".to_owned();
    let Some(total) = total else {
        return XgText {
            for_against: unknown(),
            for_against_per_match: unknown(),
            difference: unknown(),
            difference_per_match: unknown(),
            points: unknown(),
            points_per_match: unknown(),
        };
    };
    let matches = f64::from(total.matches);
    let difference = total.scored - total.allowed;
    // A total that left out matches would look like a whole one.
    let has_points = total.matches_with_points == total.matches;
    let points = |points: f64| {
        if has_points {
            decimal(points)
        } else {
            unknown()
        }
    };
    XgText {
        for_against: format!("{:.2}/{:.2}", total.scored, total.allowed),
        for_against_per_match: format!(
            "{:.2}/{:.2}",
            total.scored / matches,
            total.allowed / matches
        ),
        difference: signed(&decimal(difference)),
        difference_per_match: signed(&decimal(difference / matches)),
        points: points(total.points),
        points_per_match: points(total.points / matches),
    }
}

fn per(total: i32, matches: i32) -> f64 {
    if matches == 0 {
        0.0
    } else {
        f64::from(total) / f64::from(matches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Catalog, STAGES};

    #[test]
    fn a_place_shows_the_best_it_earned() {
        let outcomes = |season| {
            let mut stages = Catalog::new(STAGES).season(season);
            stages.find_map(|s| s.league.as_ref()).unwrap().outcomes
        };
        let in_season = |season, position, level| {
            badge(
                outcomes(season),
                position,
                Place {
                    team: 0,
                    level,
                    first: 0,
                },
            )
            .map(|badge| (badge.label, badge.title))
        };
        let badge = |position, level| in_season("2016", position, level);
        let earned = |label, title: &str| Some((label, title.to_owned()));
        assert_eq!(
            badge(1, false),
            earned(
                "Shield",
                "Earned the Shield, a home playoff game, and a playoff spot."
            )
        );
        assert_eq!(
            badge(2, false),
            earned(
                "Home playoff game",
                "Earned a home playoff game and a playoff spot."
            )
        );
        assert_eq!(
            badge(4, false),
            earned("Playoffs", "Earned a playoff spot.")
        );
        assert_eq!(badge(5, false), None);
        assert_eq!(
            in_season("2023", 2, false),
            earned(
                "Playoff bye",
                "Earned a playoff bye, a home playoff game, and a playoff spot."
            )
        );
        assert_eq!(badge(4, true), None);
    }
}
