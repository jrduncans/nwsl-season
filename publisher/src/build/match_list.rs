//! A season's matches, such as `/seasons/2016/matches`: its Playoffs, then its regular
//! season. While either is underway, upcoming matches show the chance of each result.

use std::collections::{BTreeMap, BTreeSet};

use askama::Template;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nwsl_engine::forecast_models::{Model, Outcomes};
use serde::Serialize;

use super::bracket::{self, Odds};
use super::forecasts::{self, PlayoffOdds, Season};
use super::layout::Layout;
use super::menu::{self, Menu, Section, Tab};
use super::stage::{self, Phase, TeamText};
use super::{Input, Page as Planned, Seeds, phase, teams_in};
use crate::catalog::{Kind, Stage};
use crate::records::{self, Penalty, Status, Team};

/// A match this long before the latest result won't be played on its listed date.
/// `last-fetched.js` gives up on a result after as long.
const POSTPONED: SignedDuration = SignedDuration::from_hours(72);

/// What a postponed match's row says.
pub const POSTPONED_TAG: &str = "Postponed";

/// Whether a match without a result was most likely postponed, and ASA has no new date for
/// it. `latest` is the kickoff of the latest result.
pub fn is_postponed(kickoff: Timestamp, latest: Option<Timestamp>) -> bool {
    latest.is_some_and(|latest| kickoff + POSTPONED < latest)
}

/// A match this long after the one before it in its matchday was rescheduled, or the
/// ones before it were, so it gets a heading of its own.
const MATCHDAY_BREAK: SignedDuration = SignedDuration::from_hours(120);

#[derive(Template)]
#[template(path = "match_list.html")]
struct Page<'a> {
    layout: Layout,
    heading: String,
    tabs: &'a [Tab],
    /// How many matches schedule difficulty leaves out, while a regular season
    /// is underway.
    abandoned: usize,
    /// By name, for the filter.
    teams: Vec<TeamText>,
    /// Newest first.
    results: Vec<Group>,
    /// In order of kickoff.
    upcoming: Vec<Group>,
    /// Whether any upcoming match shows its chances.
    has_outlooks: bool,
    /// What the outlooks are from.
    outlook_basis: &'static str,
    /// Why there are no matches yet.
    notice: Option<&'static str>,
    /// ASA's last answer about the current Playoffs' matches couldn't be used.
    out_of_date: bool,
    /// The address of the forecast, while the regular season is underway.
    forecast: Option<&'static str>,
    model: &'static str,
}

impl Page<'_> {
    /// Whether a visitor picks between results and upcoming matches.
    fn has_toggle(&self) -> bool {
        !self.results.is_empty() && !self.upcoming.is_empty()
    }
}

/// Matches under one heading.
pub struct Group {
    pub(super) label: String,
    pub(super) start: Timestamp,
    /// Some of its matches have a result, and some don't yet.
    pub(super) in_progress: bool,
    /// Its matches have no new date yet, so the list keeps them out of the results.
    pub(super) postponed: bool,
    pub(super) matches: Vec<Row>,
}

pub struct Row {
    pub(super) path: Option<String>,
    pub(super) kickoff: Timestamp,
    pub(super) kickoff_text: String,
    /// Under a heading that is a date, the row shows only the time.
    pub(super) heading_date: Option<String>,
    pub(super) home: TeamText,
    pub(super) away: TeamText,
    pub(super) score: Option<String>,
    pub(super) abandoned: bool,
    pub(super) winner: Option<&'static str>,
    pub(super) statistics: Vec<Statistic>,
    /// How a knockout match went.
    pub(super) tags: Vec<String>,
    /// The chance of each result, home first, if it is left to play.
    pub(super) outlook: Option<[Chance; 3]>,
    /// Instead, in the Playoffs.
    pub(super) odds: Option<Odds>,
}

impl Row {
    pub(super) fn names(&self) -> [&str; 2] {
        [self.home.name.as_str(), self.away.name.as_str()]
    }

    pub(super) fn codes(&self) -> [&str; 2] {
        [self.home.code.as_str(), self.away.code.as_str()]
    }

    /// A side's chance to go on, home first, and what to call it.
    pub(super) fn advance(&self, side: usize) -> Option<(&'static str, &String)> {
        let odds = self.odds.as_ref()?;
        Some((odds.advance_label(), &odds.advance[side]))
    }
}

pub struct Chance {
    pub(super) text: String,
    /// Of the bar's width.
    pub(super) share: String,
}

/// A number for each team, on either side of a label.
pub struct Statistic {
    pub(super) label: &'static str,
    pub(super) title: Option<&'static str>,
    pub(super) home: String,
    pub(super) away: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    menu: Menu,
    tabs: Vec<Tab>,
    /// The latest first.
    stages: Vec<(Phase, Listed<'a>)>,
}

/// What the page is drawn from before there are any matches.
#[derive(Serialize)]
struct Waiting {
    #[serde(skip)]
    stage: &'static Stage,
    menu: Menu,
    out_of_date: bool,
}

/// The matches of a stage, and what their rows show.
#[derive(Serialize)]
pub struct Listed<'a> {
    // Compiled in, so only a new program changes it.
    #[serde(skip)]
    stage: &'static Stage,
    teams: BTreeMap<&'a String, &'a Team>,
    seeds: Seeds<'a>,
    /// In order of kickoff.
    matches: Vec<Match<'a>>,
}

#[derive(Serialize, Clone)]
struct Match<'a> {
    id: &'a String,
    kickoff: Timestamp,
    matchday: Option<u32>,
    home: &'a String,
    away: &'a String,
    /// Only a finished match has one.
    score: Option<[u32; 2]>,
    abandoned: bool,
    shootout: Option<[u32; 2]>,
    extra_time: bool,
    /// How long a knockout match took, if we know.
    knockout_minutes: Option<u32>,
    knockout: bool,
    xg: Option<[f64; 2]>,
    penalty_xg: Option<[f64; 2]>,
    /// The chance of each result, home first, from the default model.
    chances: Option<[f64; 3]>,
    /// In the Playoffs, the chances there instead, and whether it is the final.
    playoff_odds: Option<(PlayoffOdds, bool)>,
}

/// Plans the page of a season from those of its stages that have matches. The Challenge
/// Cup has a page of its own, unless it was all there was.
pub fn page<'a>(season: &'static str, input: &'a Input) -> Result<Option<Planned<'a>>, String> {
    let only_cup = input
        .catalog
        .season(season)
        .all(|stage| stage.league.is_none());
    let listed = input.stages.iter().filter(|(stage, _)| {
        let is_listed = match stage.kind {
            Kind::RegularSeason | Kind::Playoffs => true,
            Kind::CupGroups | Kind::CupKnockout | Kind::CupFinal => only_cup,
        };
        stage.season == season && is_listed
    });
    let mut stages = Vec::new();
    for (stage, record) in listed.filter(|(_, record)| !record.matches.is_empty()) {
        let Some(phase) = phase(stage, record, input) else {
            continue;
        };
        stages.push((phase, with_chances(stage, phase, record, input)?));
    }
    // The catalog has the knockout matches after the ones that lead to them.
    stages.reverse();
    if stages.is_empty() {
        return Ok(None);
    }
    let facts = Facts {
        menu: Menu::new(input, season, Section::Matches),
        tabs: menu::match_tabs(input, season, Section::Matches),
        stages,
    };
    Ok(Some(Planned::new(facts, draw)))
}

/// Plans the page at the current Playoffs' own address until they have a bracket,
/// which needs a final table or a match. It says only that there are no matches yet.
pub fn waiting<'a>(stage: &'static Stage, input: &Input) -> Planned<'a> {
    let facts = Waiting {
        stage,
        menu: Menu::new(input, stage.season, Section::Playoffs),
        out_of_date: input.is_out_of_date(stage),
    };
    Planned::new(facts, draw_waiting)
}

/// The matches of a stage, with the default model's chances in those left to play.
pub fn with_chances<'a>(
    stage: &'static Stage,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Listed<'a>, String> {
    let outcomes = match (phase, &stage.league) {
        (Phase::Over, _) | (_, None) => BTreeMap::new(),
        (_, Some(_)) => Season::new(stage, record, input)?.outcomes(Model::DEFAULT),
    };
    let playoff_odds = match (phase, stage.kind) {
        (Phase::Over, _) => BTreeMap::new(),
        (_, Kind::Playoffs) => bracket::match_odds(stage, record, input)?,
        _ => BTreeMap::new(),
    };
    listed(stage, record, input, &outcomes, &playoff_odds)
}

impl<'a> Listed<'a> {
    /// Only one team's matches.
    pub fn of_team(&self, id: &String) -> Self {
        let matches = self.matches.iter().filter(|m| m.home == id || m.away == id);
        let matches: Vec<_> = matches.cloned().collect();
        let shown: BTreeSet<_> = matches.iter().flat_map(|m| [m.home, m.away]).collect();
        let is_shown = |id: &&'a String| shown.contains(*id);
        Self {
            stage: self.stage,
            teams: self
                .teams
                .iter()
                .filter(|(id, _)| is_shown(id))
                .map(|(id, team)| (*id, *team))
                .collect(),
            seeds: self
                .seeds
                .iter()
                .filter(|(id, _)| is_shown(id))
                .map(|(id, seed)| (*id, *seed))
                .collect(),
            matches,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.matches.is_empty()
    }

    /// A row for each match, in order of kickoff, with its date.
    pub fn rows(&self) -> impl Iterator<Item = Row> {
        self.matches.iter().map(|m| row(self, m, false))
    }
}

/// The matches of a stage, with the chances that the rows show.
pub fn listed<'a>(
    stage: &'static Stage,
    record: &'a records::Stage,
    input: &'a Input,
    outcomes: &BTreeMap<&String, Outcomes>,
    playoff_odds: &BTreeMap<&String, (PlayoffOdds, bool)>,
) -> Result<Listed<'a>, String> {
    Ok(Listed {
        stage,
        teams: teams_in(record, &input.teams)?,
        seeds: input.seeds(stage, record),
        matches: record
            .matches
            .iter()
            .map(|m| {
                let xg = m.xg.as_ref();
                let knockout = m.knockout == Some(true);
                let penalty = xg.and_then(|xg| xg.penalty.as_ref());
                Match {
                    id: &m.id,
                    kickoff: m.kickoff,
                    matchday: m.matchday,
                    home: &m.home,
                    away: &m.away,
                    score: m.score.filter(|_| m.status == Status::FullTime),
                    abandoned: m.status == Status::Abandoned,
                    shootout: m.shootout,
                    extra_time: m.extra_time == Some(true),
                    knockout_minutes: m.minutes.filter(|_| knockout),
                    knockout,
                    xg: xg.map(|xg| xg.all),
                    penalty_xg: penalty.map(|Penalty { xg, .. }| *xg),
                    chances: outcomes
                        .get(&m.id)
                        .map(|chances| [chances.home_win, chances.draw, chances.away_win]),
                    playoff_odds: playoff_odds.get(&m.id).copied(),
                }
            })
            .collect(),
    })
}

fn draw_waiting(facts: &Waiting) -> Result<String, String> {
    let stage = facts.stage;
    let mut layout = Layout::new(
        &stage.path(),
        format!("{} bracket", stage::title(stage)),
        format!("Every {} match.", stage::adjective(stage)),
        facts.menu.clone(),
    )
    .with_stage(stage.key(), Phase::Unlisted);
    // A stage without matches shows no fetch time.
    layout.last_fetched = None;
    let page = Page {
        layout,
        heading: format!("{} playoffs", stage.season),
        tabs: &[],
        abandoned: 0,
        teams: Vec::new(),
        results: Vec::new(),
        upcoming: Vec::new(),
        has_outlooks: false,
        outlook_basis: "",
        out_of_date: facts.out_of_date,
        notice: Some(
            "Playoffs matches have not been loaded yet. ASA hasn't published the playoff schedule yet, or this site hasn't picked it up.",
        ),
        forecast: None,
        model: forecasts::DEFAULT_NAME,
    };
    page.render().map_err(|error| error.to_string())
}

fn draw(facts: &Facts) -> Result<String, String> {
    let (_, newest) = facts.stages.first().ok_or("a season without matches")?;
    let season = newest.stage.season;
    let (mut results, mut upcoming) = (Vec::new(), Vec::new());
    for (_, listed) in &facts.stages {
        let (mut played, mut left) = groups(listed);
        let label = match listed.stage.kind {
            Kind::Playoffs => Some("Playoffs"),
            Kind::CupKnockout => Some("Knockout round"),
            _ => None,
        };
        if let Some(label) = label {
            for group in played.iter_mut().chain(&mut left) {
                group.label = label.into();
            }
        }
        results.append(&mut played);
        // Those to come are in order of kickoff.
        left.append(&mut upcoming);
        upcoming = left;
    }
    let only_cup = !facts
        .stages
        .iter()
        .any(|(_, listed)| listed.stage.kind == Kind::RegularSeason);
    let name = if only_cup {
        format!("{season} NWSL Challenge Cup")
    } else {
        format!("{season} NWSL")
    };
    let (title, description) = match (results.is_empty(), upcoming.is_empty()) {
        (false, false) => (
            "results and fixtures",
            "result and upcoming fixture, with scores and xG",
        ),
        (false, true) => ("results", "result, with scores and xG"),
        (true, _) => ("fixtures", "fixture, with kickoff times"),
    };
    let (checked, phase) = {
        let mut stages = facts.stages.iter();
        let live = stages.find(|(phase, _)| *phase != Phase::Over);
        let (phase, listed) = live.unwrap_or(&facts.stages[0]);
        (listed.stage, *phase)
    };
    let layout = Layout::new(
        &stage::matches(season),
        format!("{name} {title}"),
        format!("Every {name} {description}."),
        facts.menu.clone(),
    )
    .with_stage(checked.key(), phase);
    let all = || facts.stages.iter().flat_map(|(_, listed)| &listed.teams);
    let teams: BTreeMap<_, _> = all().collect();
    let mut teams: Vec<_> = teams
        .into_iter()
        .map(|(id, team)| TeamText::new(id, team))
        .collect();
    teams.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    let mut live = facts
        .stages
        .iter()
        .filter(|(phase, _)| *phase != Phase::Over);
    let regular = live
        .clone()
        .find(|(_, listed)| listed.stage.league.is_some());
    let page = Page {
        forecast: regular.map(|_| stage::FORECAST),
        layout,
        heading: if only_cup {
            format!("{season} Challenge Cup matches")
        } else {
            format!("{season} matches")
        },
        tabs: &facts.tabs,
        abandoned: regular.map_or(0, |(_, listed)| {
            listed.matches.iter().filter(|m| m.abandoned).count()
        }),
        teams,
        has_outlooks: live.any(|(_, listed)| {
            let mut matches = listed.matches.iter();
            matches.any(|m| m.chances.is_some() || m.playoff_odds.is_some())
        }),
        outlook_basis: if regular.is_some() {
            "Outlooks use expected goals from this season and last, venue, recovery time, and recent schedule load."
        } else {
            "Outlooks use regular-season data and playoff venue assumptions."
        },
        out_of_date: false,
        notice: None,
        results,
        upcoming,
        model: forecasts::DEFAULT_NAME,
    };
    page.render().map_err(|error| error.to_string())
}

/// Puts the matches under headings: those with a result or abandoned, newest first,
/// and those to come, in order of kickoff. Matches under one heading stay together, so
/// a matchday is with the results once it has one. But a rescheduled match has its own
/// heading, where its new date puts it, so it is to come until it's played. A postponed
/// match without a new date has its own too, after the others to come. A knockout stage
/// has only one heading for its results, and one for matches without a result.
pub fn groups(listed: &Listed) -> (Vec<Group>, Vec<Group>) {
    let results = listed.matches.iter().filter(|m| m.score.is_some());
    let latest = results.map(|m| m.kickoff).max();
    let (postponed, others): (Vec<_>, Vec<_>) = listed
        .matches
        .iter()
        .partition(|m| m.score.is_none() && !m.abandoned && is_postponed(m.kickoff, latest));
    let has_result = |row: &Row| row.score.is_some() || row.abandoned;
    let mut groups = under_headings(listed, &others);
    for group in &mut groups {
        let finished = group.matches.iter().filter(|row| has_result(row)).count();
        group.in_progress = finished > 0 && finished < group.matches.len();
    }
    let (mut results, mut upcoming): (Vec<_>, Vec<_>) = groups
        .into_iter()
        .partition(|group| group.matches.iter().any(has_result));
    results.reverse();
    let mut postponed = under_headings(listed, &postponed);
    for group in &mut postponed {
        group.postponed = true;
        for row in &mut group.matches {
            row.tags.push(POSTPONED_TAG.into());
        }
    }
    upcoming.append(&mut postponed);
    (results, upcoming)
}

/// The matches to play next: what is left of a matchday that is underway, or the whole
/// one after it. Postponed ones are left out.
pub fn next(listed: &Listed) -> Option<Group> {
    let (results, upcoming) = groups(listed);
    let groups = results.into_iter().chain(upcoming);
    let left = groups.filter(|group| !group.postponed).map(|mut group| {
        group
            .matches
            .retain(|row| row.score.is_none() && !row.abandoned);
        group
    });
    left.filter(|group| !group.matches.is_empty())
        .min_by_key(|group| group.matches[0].kickoff)
}

/// Puts matches, in order of kickoff, under their headings.
fn under_headings(listed: &Listed, matches: &[&Match]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for m in matches {
        let kickoff = m.kickoff.to_zoned_datetime(TimeZone::UTC);
        let heading = match (listed.stage.kind, m.matchday) {
            (Kind::RegularSeason, Some(matchday)) => Some(format!("Matchday {matchday}")),
            (Kind::RegularSeason | Kind::CupGroups, _) => None,
            _ if m.score.is_some() => Some("Results".into()),
            _ => Some("Schedule".into()),
        };
        let dated = heading.is_none();
        let label = heading.unwrap_or_else(|| kickoff.strftime("%A, %B %-d").to_string());
        let row = row(listed, m, dated);
        // The latest with this label, because a matchday can have more than one.
        let group = groups.iter_mut().rfind(|group| group.label == label);
        let rescheduled = |group: &Group| {
            let previous = group.matches.last().expect("a group has a match").kickoff;
            listed.stage.kind == Kind::RegularSeason
                && m.kickoff.duration_since(previous) > MATCHDAY_BREAK
        };
        if let Some(group) = group.filter(|group| !rescheduled(group)) {
            group.matches.push(row);
        } else {
            groups.push(Group {
                label,
                start: m.kickoff,
                in_progress: false,
                postponed: false,
                matches: vec![row],
            });
        }
    }
    groups
}

/// A match's row. `dated` is whether the heading above it is its date.
fn row(listed: &Listed, m: &Match, dated: bool) -> Row {
    let team = |id: &String| {
        let seed = listed.seeds.get(id).copied();
        TeamText::new(id, listed.teams[id]).with_seed(seed)
    };
    // The browser changes it to the visitor's time zone.
    let kickoff = m.kickoff.to_zoned_datetime(TimeZone::UTC);
    let text = if dated {
        "%-I:%M %p UTC"
    } else {
        "%a %b %-d, %-I:%M %p UTC"
    };
    Row {
        path: stage::match_path(listed.stage, m.id),
        kickoff: m.kickoff,
        kickoff_text: kickoff.strftime(text).to_string(),
        heading_date: dated.then(|| kickoff.date().to_string()),
        home: team(m.home),
        away: team(m.away),
        score: m.score.map(|[home, away]| format!("{home}–{away}")),
        abandoned: m.abandoned,
        winner: m
            .score
            .and_then(|score| stage::winner(score, m.shootout))
            .map(|side| ["home", "away"][side]),
        statistics: statistics(m),
        tags: tags(m),
        outlook: m.chances.map(|chances| {
            chances.map(|chance| Chance {
                text: format!("{:.1}%", chance * 100.0),
                share: chance.to_string(),
            })
        }),
        odds: m
            .playoff_odds
            .map(|(odds, is_final)| Odds::new(odds, is_final)),
    }
}

fn tags(m: &Match) -> Vec<String> {
    let tags = [
        m.knockout.then(|| "Knockout match".into()),
        m.extra_time.then(|| stage::AFTER_EXTRA_TIME.into()),
        m.shootout.map(stage::shootout_text),
        m.knockout_minutes
            .map(|minutes| format!("{minutes} minutes")),
    ];
    tags.into_iter().flatten().collect()
}

/// The xG under a score, and without penalties if there were any.
fn statistics(m: &Match) -> Vec<Statistic> {
    let (Some(_), Some(all)) = (m.score, m.xg) else {
        return Vec::new();
    };
    let statistic = |label, title, [home, away]: [f64; 2]| Statistic {
        label,
        title,
        home: format!("{home:.2}"),
        away: format!("{away:.2}"),
    };
    let mut lines = vec![statistic("xG", None, all)];
    if let Some(penalty) = m.penalty_xg.filter(|xg| xg.iter().any(|xg| *xg > 0.0)) {
        let rest = [0, 1].map(|side| (all[side] - penalty[side]).max(0.0));
        lines.push(statistic("npxG", Some("Non-penalty expected goals"), rest));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played() -> Match<'static> {
        static ID: String = String::new();
        Match {
            id: &ID,
            kickoff: Timestamp::UNIX_EPOCH,
            matchday: None,
            home: &ID,
            away: &ID,
            score: Some([1, 0]),
            abandoned: false,
            shootout: None,
            extra_time: false,
            knockout_minutes: None,
            knockout: false,
            xg: Some([0.75, 1.5]),
            penalty_xg: Some([0.0, 0.0]),
            chances: None,
            playoff_odds: None,
        }
    }

    fn lines(m: &Match) -> Vec<(&'static str, String, String)> {
        let lines = statistics(m).into_iter();
        lines
            .map(|line| (line.label, line.home, line.away))
            .collect()
    }

    #[test]
    fn xg_without_penalties_shows_only_if_there_were_any() {
        let line = |label, home: &str| (label, home.to_owned(), "1.50".to_owned());
        assert_eq!(lines(&played()), [line("xG", "0.75")]);
        let unknown = Match {
            penalty_xg: None,
            ..played()
        };
        assert_eq!(lines(&unknown), [line("xG", "0.75")]);
        let penalty = Match {
            penalty_xg: Some([0.76, 0.0]),
            ..played()
        };
        assert_eq!(lines(&penalty), [line("xG", "0.75"), line("npxG", "0.00")]);
    }
}
