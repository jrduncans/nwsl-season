//! A team's season, such as `/seasons/2026/teams/gotham-fc`: its place in the table, its
//! next match, what it can still win and how likely that is, and its other matches in
//! every competition of the season. Each team in a regular season has one.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use askama::Template;
use jiff::Timestamp;
use jiff::civil::Date;
use nwsl_engine::forecast_lab::percent;
use serde::Serialize;

use super::baseline::Baseline;
use super::clinching::{Clinching, NoHelpState};
use super::forecast_lab::certain;
use super::forecasts;
use super::layout::Layout;
use super::match_list::{self, Listed, Row};
use super::numbers::ordinal;
use super::share::{Card, Standing, TeamFacts};
use super::stage::{self, CLINCHING, FORECAST, Phase, SCHEDULE_DIFFICULTY, logo};
use super::standings::{self, Summary};
use super::team_chances::{Chances, Line, State};
use super::{Input, Page as Planned, explore_paths, phase, teams_in};
use crate::catalog::{Kind, League, Stage};
use crate::records::{self, Status, Team};

#[derive(Template)]
#[template(path = "team_page.html")]
struct Page<'a> {
    layout: Layout,
    name: &'a str,
    logo: String,
    season: &'static str,
    seasons: &'a [Choice],
    teams: &'a [Choice],
    /// None until the season has a result.
    summary: Option<SummaryText<'a>>,
    through: Option<String>,
    /// The address of the final, if the team won it.
    championship: Option<&'a String>,
    /// The next match, with its competition if that isn't the regular season.
    next: Option<(Row, Option<&'static str>)>,
    forecast: Option<ForecastText>,
    clinching: Option<&'a String>,
    /// The address of schedule difficulty, while matches are left.
    difficulty: String,
    upcoming: Vec<Group>,
    results: Vec<Group>,
    /// Whether the headings name each competition.
    has_competitions: bool,
    links: &'a [Link],
    model: &'static str,
}

struct SummaryText<'a> {
    place: String,
    of: usize,
    summary: &'a Summary,
}

/// The matches of one competition.
struct Group {
    label: &'static str,
    matches: Vec<Row>,
}

struct ForecastText {
    /// The projected points, and the range they are in 80% of the time.
    points: String,
    range: [usize; 2],
    lines: Vec<LineText>,
    address: String,
}

struct LineText {
    label: &'static str,
    chance: String,
    width: String,
    note: String,
}

/// Another page that a picker leads to.
#[derive(Serialize, Clone)]
struct Choice {
    label: String,
    path: String,
    current: bool,
}

#[derive(Serialize)]
struct Link {
    label: &'static str,
    path: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // Compiled in, so only a new program changes it.
    #[serde(skip)]
    stage: &'static Stage,
    /// The regular season's phase.
    phase: Phase,
    /// The stage that the footer and the late-results notice are about.
    #[serde(skip)]
    checked: &'static Stage,
    checked_phase: Phase,
    id: &'a String,
    team: &'a Team,
    address: String,
    seasons: Vec<Choice>,
    teams: Vec<Choice>,
    summary: Option<Summary>,
    through: Option<Date>,
    /// The kickoff of the regular season's latest result, whoever played.
    latest: Option<Timestamp>,
    /// The address of the final, if the team won it.
    championship: Option<String>,
    forecast: Option<Chances>,
    clinching: Option<String>,
    competitions: Vec<Competition<'a>>,
    links: Vec<Link>,
    /// The image that links to it show.
    card: Card<'a>,
}

/// A team's matches in one stage.
#[derive(Serialize)]
struct Competition<'a> {
    label: &'static str,
    is_regular: bool,
    listed: Listed<'a>,
}

/// The address of each team's page in a regular season. `teams` are those that play in
/// it.
pub fn addresses<'a>(
    stage: &Stage,
    teams: &BTreeMap<&'a String, &Team>,
) -> BTreeMap<&'a String, String> {
    let slugs = explore_paths::slugs(teams).into_iter();
    slugs
        .map(|(id, slug)| (id, format!("/seasons/{}/teams/{slug}", stage.season)))
        .collect()
}

/// A regular season, and what its teams' pages share.
struct Season<'a> {
    stage: &'static Stage,
    league: &'static League,
    record: &'a records::Stage,
    teams: BTreeMap<&'a String, &'a Team>,
    addresses: BTreeMap<&'a String, String>,
}

/// Plans the page of each team in each regular season, and its image. `has_page` tells
/// which of the site's other pages there are.
pub fn pages(
    input: &Input,
    has_page: impl Fn(&str) -> bool,
) -> Result<Vec<(String, Planned<'_>)>, String> {
    let mut seasons = Vec::new();
    for (stage, record) in &input.stages {
        let Some(league) = &stage.league else {
            continue;
        };
        let teams = teams_in(record, &input.teams)?;
        seasons.push(Season {
            stage,
            league,
            record,
            addresses: addresses(stage, &teams),
            teams,
        });
    }
    let mut pages = Vec::new();
    for season in &seasons {
        let Some(phase) = phase(season.stage, season.record, input) else {
            continue;
        };
        let planned = season_pages(season, phase, &seasons, input, &has_page);
        pages.extend(planned.map_err(|error| format!("{} teams: {error}", season.stage.season))?);
    }
    Ok(pages)
}

fn season_pages<'a>(
    season: &Season<'a>,
    regular_phase: Phase,
    seasons: &[Season<'a>],
    input: &'a Input,
    has_page: &impl Fn(&str) -> bool,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let Season {
        stage,
        league,
        record,
        teams,
        addresses,
    } = season;
    let Standings {
        mut summaries,
        through,
        chances: mut forecasts,
    } = Standings::new(stage, league, regular_phase, record, input)?;

    let latest = latest_result(record);
    let stages = competitions(stage.season, input)?;
    let champion = champion(stage.season, input);
    let mut by_name: Vec<_> = teams.iter().collect();
    by_name.sort_by_key(|(id, team)| (&team.name, *id));
    let mut pages = Vec::new();
    for (&id, &team) in teams {
        let address = addresses[id].clone();
        let slug = address.rsplit('/').next().unwrap_or_default();
        let mut competitions = Vec::new();
        let (mut checked, mut checked_phase) = (*stage, regular_phase);
        for (other, phase, listed) in &stages {
            let listed = listed.of_team(id);
            if listed.is_empty() {
                continue;
            }
            if regular_phase == Phase::Over && other.kind == Kind::Playoffs {
                (checked, checked_phase) = (*other, *phase);
            }
            competitions.push(Competition {
                label: other.label(),
                is_regular: other == stage,
                listed,
            });
        }
        let clinching = format!("{}{CLINCHING}/{slug}", stage.path());
        let has_result = summaries.get(id).is_some_and(|summary| summary.played > 0);
        let summary = summaries.remove(id);
        let forecast = forecasts.remove(id);
        let championship = champion.as_ref().filter(|(winner, _)| *winner == id);
        let championship = championship.map(|(_, address)| address.clone());
        let card = Card::of_team(TeamFacts {
            is_champion: championship.is_some(),
            ..card_facts(stage, team, summary.as_ref(), forecast.clone(), through)
        });
        pages.push(card.clone().plan(&address));
        let facts = Facts {
            stage,
            phase: regular_phase,
            checked,
            checked_phase,
            id,
            team,
            address: address.clone(),
            seasons: seasons
                .iter()
                .filter_map(|other| {
                    Some(Choice {
                        label: other.stage.season.into(),
                        path: other.addresses.get(id)?.clone(),
                        current: other.stage == *stage,
                    })
                })
                .collect(),
            teams: by_name
                .iter()
                .map(|(other, team)| Choice {
                    label: team.name.clone(),
                    path: addresses[**other].clone(),
                    current: **other == id,
                })
                .collect(),
            summary,
            through,
            latest,
            championship,
            forecast,
            clinching: has_page(&clinching).then_some(clinching),
            competitions,
            links: links(season, slug, has_result, input, has_page),
            card,
        };
        pages.push((address, Planned::new(facts, draw)));
    }
    Ok(pages)
}

/// Where every team in a regular season stands.
pub struct Standings<'a> {
    /// By ID. Empty until there is a result.
    pub summaries: BTreeMap<String, Summary>,
    /// The day of the latest result, while the season is underway.
    pub through: Option<Date>,
    /// What each team can still win. Empty once the season is over.
    pub chances: BTreeMap<&'a String, Chances>,
}

impl<'a> Standings<'a> {
    pub fn new(
        stage: &'static Stage,
        league: &'static League,
        phase: Phase,
        record: &'a records::Stage,
        input: &'a Input,
    ) -> Result<Self, String> {
        let clinching = if phase == Phase::Over {
            None
        } else {
            Some(Clinching::new(stage, record)?)
        };
        let underway = clinching.as_ref().filter(|_| phase == Phase::Underway);
        let (summaries, through) = if phase == Phase::Upcoming {
            (BTreeMap::new(), None)
        } else {
            standings::summaries(stage, league, phase, record, input, underway)?
        };
        let teams = teams_in(record, &input.teams)?;
        let chances = match &clinching {
            Some(clinching) => forecasts(stage, league, record, &teams, phase, clinching, input)?,
            None => BTreeMap::new(),
        };
        Ok(Self {
            summaries,
            through,
            chances,
        })
    }
}

/// The kickoff of a stage's latest result.
pub fn latest_result(record: &records::Stage) -> Option<Timestamp> {
    let results = record.matches.iter();
    let results = results.filter(|m| m.status == Status::FullTime);
    results.map(|m| m.kickoff).max()
}

/// What a team's image says, besides whether it won the championship.
fn card_facts<'a>(
    stage: &'a Stage,
    team: &'a Team,
    summary: Option<&Summary>,
    chances: Option<Chances>,
    through: Option<Date>,
) -> TeamFacts<'a> {
    TeamFacts {
        stage,
        name: &team.name,
        standing: summary.map(|summary| Standing {
            place: (!summary.level).then_some(summary.place),
            points: summary.points,
            record: summary.record,
            earned: summary.earned.as_ref().map(|(_, title)| title.clone()),
        }),
        is_champion: false,
        chances,
        through,
    }
}

/// Who won a season's Playoffs, once they're over, and the address of the final.
pub fn champion<'a>(season: &str, input: &'a Input) -> Option<(&'a String, String)> {
    let mut stages = input.stages.iter();
    let (stage, record) =
        stages.find(|(stage, _)| stage.season == season && stage.kind == Kind::Playoffs)?;
    if phase(stage, record, input) != Some(Phase::Over) {
        return None;
    }
    let last = record.matches.iter().max_by_key(|m| m.kickoff)?;
    let winner = stage::winner(last.score?, last.shootout)?;
    let address = stage::match_path(stage, &last.id)?;
    Some(([&last.home, &last.away][winner], address))
}

/// The stages of a season that have matches, the one with the latest match first.
fn competitions<'a>(
    season: &str,
    input: &'a Input,
) -> Result<Vec<(&'static Stage, Phase, Listed<'a>)>, String> {
    let of_season = input.stages.iter().filter(|(s, _)| s.season == season);
    let mut stages: Vec<_> = of_season
        .filter_map(|(stage, record)| {
            let last = record.matches.iter().map(|m| m.kickoff).max()?;
            Some((last, stage, phase(stage, record, input)?, record))
        })
        .collect();
    stages.sort_by_key(|(last, ..)| Reverse(*last));
    let stages = stages.into_iter().map(|(_, stage, phase, record)| {
        let listed = match_list::with_chances(stage, phase, record, input)?;
        Ok((*stage, phase, listed))
    });
    stages.collect()
}

/// The site's other pages about a team's season.
fn links(
    season: &Season,
    slug: &str,
    has_result: bool,
    input: &Input,
    has_page: &impl Fn(&str) -> bool,
) -> Vec<Link> {
    let mut links = Vec::new();
    let mut stages = input.catalog.season(season.stage.season);
    let playoffs = stages.find(|other| other.kind == Kind::Playoffs);
    if let Some(playoffs) = playoffs.filter(|_| season.record.has_final_table()) {
        links.push(Link {
            label: "Playoff bracket",
            path: playoffs.path(),
        });
    }
    let trend = format!("/explore/match-by-match/{slug}");
    // A season without a result can't be chosen.
    if has_result && has_page(&trend) {
        links.push(Link {
            label: "Match by match",
            path: format!("{trend}#season={}", season.stage.season),
        });
    }
    let history = format!("/explore/season-by-season/{slug}");
    if has_page(&history) {
        links.push(Link {
            label: "Season by season",
            path: history,
        });
    }
    links
}

/// What each team can still win. Every page shares one run of the forecast.
fn forecasts<'a>(
    stage: &'static Stage,
    league: &'static League,
    record: &'a records::Stage,
    teams: &BTreeMap<&'a String, &'a Team>,
    phase: Phase,
    clinching: &Clinching,
    input: &'a Input,
) -> Result<BTreeMap<&'a String, Chances>, String> {
    let baseline = Baseline::new(stage, league, record, input)?;
    let (clinched, eliminated) = if phase == Phase::Underway {
        certain(clinching, league, record, teams)
    } else {
        // Nothing is before the first result.
        (vec![vec![]; teams.len()], vec![vec![]; teams.len()])
    };
    let mut forecasts = BTreeMap::new();
    for (number, id) in teams.keys().enumerate() {
        let how_far = |places: usize| {
            if clinched[number].contains(&places) {
                return State::Clinched;
            }
            if eliminated[number].contains(&places) {
                return State::OutOfReach;
            }
            let mut statuses = clinching.statuses.iter();
            let status = statuses.find(|s| s.team == *id && s.places == places);
            match status.map(|s| (s.without_help.state, s.without_help.matches.len())) {
                Some((NoHelpState::Guaranteed, wins)) if wins > 0 => State::Wins(wins),
                Some((NoHelpState::Impossible, _)) => State::NeedsHelp,
                _ => State::Open,
            }
        };
        let mut lines: Vec<_> = league
            .outcomes
            .iter()
            .map(|outcome| Line {
                label: outcome.label,
                places: Some(outcome.places),
                state: how_far(outcome.places),
            })
            .collect();
        if baseline.has_bracket() {
            let is_out = eliminated[number].contains(&league.playoff_places());
            lines.push(Line {
                label: "Championship",
                places: None,
                state: if is_out {
                    State::OutOfReach
                } else {
                    State::Open
                },
            });
        }
        let forecast = Chances {
            number,
            lines,
            baseline: baseline.clone(),
        };
        forecasts.insert(*id, forecast);
    }
    Ok(forecasts)
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let season = stage.season;
    let name = &facts.team.name;
    let description = if facts.championship.is_some() {
        format!(
            "How {name} won the {season} NWSL championship: place, record, xG, and every result."
        )
    } else if facts.phase == Phase::Over {
        format!("How {name} did in the {season} NWSL season: place, record, xG, and every result.")
    } else {
        format!(
            "{name} in the {season} NWSL season: place, next match, results, xG, and chances of making the playoffs."
        )
    };
    let mut navigation = stage::navigation(stage, "/teams", facts.phase);
    for item in &mut navigation {
        item.section = item.path == stage.path();
    }
    let layout = Layout::new(
        &facts.address,
        format!("{name} {season} season"),
        description,
    )
    .with_stage(facts.checked.key(), facts.checked_phase, navigation)
    .with_image(facts.card.link(&facts.address));

    let (next, upcoming, results) = matches(facts);
    let page = Page {
        layout,
        name,
        logo: logo(facts.id),
        season,
        seasons: &facts.seasons,
        teams: &facts.teams,
        summary: facts.summary.as_ref().map(|summary| SummaryText {
            place: ordinal(summary.place),
            of: facts.teams.len(),
            summary,
        }),
        // So that the day never starts a line of its own.
        through: facts
            .through
            .map(|day| day.strftime("%b\u{a0}%-d").to_string()),
        championship: facts.championship.as_ref(),
        next,
        forecast: facts
            .forecast
            .as_ref()
            .and_then(|forecast| forecast_text(forecast, stage)),
        clinching: facts.clinching.as_ref(),
        difficulty: format!("{}{SCHEDULE_DIFFICULTY}", stage.path()),
        upcoming,
        results,
        has_competitions: facts.competitions.len() > 1,
        links: &facts.links,
        model: forecasts::DEFAULT_NAME,
    };
    page.render().map_err(|error| error.to_string())
}

/// The next match, the others to come, in order of kickoff, and the results, newest
/// first.
#[expect(clippy::type_complexity, reason = "it is three lists")]
fn matches(facts: &Facts) -> (Option<(Row, Option<&'static str>)>, Vec<Group>, Vec<Group>) {
    let (mut upcoming, mut results) = (Vec::new(), Vec::new());
    for competition in &facts.competitions {
        let (left, mut done): (Vec<_>, Vec<_>) = competition
            .listed
            .rows()
            .partition(|row| row.score.is_none() && !row.abandoned);
        done.reverse();
        for row in &mut done {
            // A shootout decides a draw.
            let result = row.winner.map(|side| {
                let winner = if side == "home" { &row.home } else { &row.away };
                if winner.id == *facts.id {
                    "Win"
                } else {
                    "Loss"
                }
            });
            if !row.abandoned {
                row.tags.insert(0, result.unwrap_or("Draw").into());
            }
        }
        upcoming.push((competition, left));
        results.push(Group {
            label: competition.label,
            matches: done,
        });
    }
    let latest = results.iter().flat_map(|group| &group.matches);
    let latest = latest.map(|row| row.kickoff).max().max(facts.latest);
    let is_postponed = |kickoff| match_list::is_postponed(kickoff, latest);
    // One without a new date yet comes after those with one.
    for (_, left) in &mut upcoming {
        for row in left.iter_mut().filter(|row| is_postponed(row.kickoff)) {
            row.tags.push(match_list::POSTPONED_TAG.into());
        }
        left.sort_by_key(|row| (is_postponed(row.kickoff), row.kickoff));
    }
    let first = upcoming
        .iter_mut()
        .filter(|(_, left)| left.first().is_some_and(|row| !is_postponed(row.kickoff)))
        .min_by_key(|(_, left)| left[0].kickoff);
    let next = first.map(|(competition, left)| {
        let label = (!competition.is_regular).then_some(competition.label);
        (left.remove(0), label)
    });
    let upcoming = upcoming.into_iter().map(|(competition, matches)| Group {
        label: competition.label,
        matches,
    });
    let mut upcoming: Vec<_> = upcoming.collect();
    upcoming.reverse();
    upcoming.retain(|group| !group.matches.is_empty());
    results.retain(|group| !group.matches.is_empty());
    (next, upcoming, results)
}

/// None if the engine refuses to forecast the season.
fn forecast_text(forecast: &Chances, stage: &Stage) -> Option<ForecastText> {
    let team = forecast.team()?;
    let lines = forecast.lines.iter().map(|line| {
        let share = if line.is_certain() {
            1.0
        } else {
            line.share(team)
        };
        LineText {
            label: line.label,
            chance: line.chance(team),
            width: percent(share),
            note: match line.state {
                State::Clinched => "Clinched".into(),
                State::OutOfReach => "Out of reach".into(),
                State::Wins(1) => "Clinches by winning its next match".into(),
                State::Wins(wins) => format!("Clinches by winning its next {wins} matches"),
                State::NeedsHelp => "Can’t clinch by winning alone".into(),
                State::Open => String::new(),
            },
        }
    });
    Some(ForecastText {
        points: format!("{:.1}", team.expected_points),
        range: team.points_range,
        lines: lines.collect(),
        address: format!("{}{FORECAST}", stage.path()),
    })
}
