//! The match list of a finished regular season, such as
//! `/seasons/2016/regular-season/fixtures`.

use std::collections::BTreeMap;

use askama::Template;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::layout::Layout;
use super::stage::{self, MATCH_LIST, Pickers, TeamText};
use super::{Input, Page as Planned, teams_in};
use crate::catalog::Stage;
use crate::records::{self, Penalty, Status, Team};

#[derive(Template)]
#[template(path = "match_list.html")]
struct Page<'a> {
    layout: Layout,
    pickers: &'a Pickers,
    /// By name, for the filter.
    teams: Vec<TeamText>,
    groups: Vec<Group>,
}

/// Matches under one heading.
struct Group {
    label: String,
    start: Timestamp,
    matches: Vec<Row>,
}

struct Row {
    path: String,
    kickoff: Timestamp,
    kickoff_text: String,
    /// Under a heading that is a date, the row shows only the time.
    heading_date: Option<String>,
    home: TeamText,
    away: TeamText,
    /// An abandoned match has none.
    score: Option<String>,
    winner: Option<&'static str>,
    statistics: Vec<Statistic>,
}

/// A number for each team, on either side of a label.
struct Statistic {
    label: &'static str,
    title: Option<&'static str>,
    home: String,
    away: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // Compiled in, so only a new program changes it.
    #[serde(skip)]
    stage: &'static Stage,
    pickers: Pickers,
    teams: BTreeMap<&'a String, &'a Team>,
    /// In order of kickoff.
    matches: Vec<Match<'a>>,
}

#[derive(Serialize)]
struct Match<'a> {
    id: &'a String,
    kickoff: Timestamp,
    matchday: Option<u32>,
    home: &'a String,
    away: &'a String,
    /// An abandoned match has none.
    score: Option<[u32; 2]>,
    xg: Option<[f64; 2]>,
    penalty_xg: Option<[f64; 2]>,
}

/// Plans the page from a finished regular season's record.
pub fn page<'a>(
    stage: &'static Stage,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let facts = Facts {
        stage,
        pickers: Pickers::new(input, stage, MATCH_LIST),
        teams: teams_in(record, &input.teams)?,
        matches: record
            .matches
            .iter()
            .map(|m| {
                let xg = m.xg.as_ref();
                let penalty = xg.and_then(|xg| xg.penalty.as_ref());
                Match {
                    id: &m.id,
                    kickoff: m.kickoff,
                    matchday: m.matchday,
                    home: &m.home,
                    away: &m.away,
                    score: m.score.filter(|_| m.status == Status::FullTime),
                    xg: xg.map(|xg| xg.all),
                    penalty_xg: penalty.map(|Penalty { xg, .. }| *xg),
                }
            })
            .collect(),
    };
    Ok(Planned::new(facts, draw))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let Facts { stage, pickers, .. } = facts;
    let season = stage.season;
    let layout = Layout::new(
        format!("{}{MATCH_LIST}", stage.path()),
        format!("{season} NWSL results"),
        format!("Every {season} NWSL regular-season result, with scores and xG."),
    )
    .with_stage(stage.key(), stage::navigation(stage, MATCH_LIST));
    let mut teams: Vec<_> = facts
        .teams
        .iter()
        .map(|(id, team)| TeamText::new(id, team))
        .collect();
    teams.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    let page = Page {
        layout,
        pickers,
        teams,
        groups: groups(facts),
    };
    page.render().map_err(|error| error.to_string())
}

/// Puts the matches under headings, the newest first. One without a matchday goes
/// under its date.
fn groups(facts: &Facts) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for m in &facts.matches {
        // The browser changes it to the visitor's time zone.
        let kickoff = m.kickoff.to_zoned_datetime(TimeZone::UTC);
        let dated = m.matchday.is_none();
        let label = match m.matchday {
            Some(matchday) => format!("Matchday {matchday}"),
            None => kickoff.strftime("%A, %B %-d").to_string(),
        };
        let text = if dated {
            "%-I:%M %p UTC"
        } else {
            "%a %b %-d, %-I:%M %p UTC"
        };
        let row = Row {
            path: format!("{}/matches/{}", facts.stage.path(), m.id),
            kickoff: m.kickoff,
            kickoff_text: kickoff.strftime(text).to_string(),
            heading_date: dated.then(|| kickoff.date().to_string()),
            home: TeamText::new(m.home, facts.teams[m.home]),
            away: TeamText::new(m.away, facts.teams[m.away]),
            score: m.score.map(|[home, away]| format!("{home}–{away}")),
            winner: m.score.and_then(winner),
            statistics: statistics(m),
        };
        if let Some(group) = groups.iter_mut().find(|group| group.label == label) {
            group.matches.push(row);
        } else {
            groups.push(Group {
                label,
                start: m.kickoff,
                matches: vec![row],
            });
        }
    }
    groups.reverse();
    groups
}

fn winner([home, away]: [u32; 2]) -> Option<&'static str> {
    match home.cmp(&away) {
        std::cmp::Ordering::Greater => Some("home"),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Less => Some("away"),
    }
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
            xg: Some([0.75, 1.5]),
            penalty_xg: Some([0.0, 0.0]),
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

    #[test]
    fn a_draw_has_no_winner() {
        assert_eq!(winner([2, 1]), Some("home"));
        assert_eq!(winner([1, 2]), Some("away"));
        assert_eq!(winner([1, 1]), None);
    }
}
