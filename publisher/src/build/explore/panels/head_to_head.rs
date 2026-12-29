//! Head to head: every meeting of two teams, from the side of the first.

use std::collections::BTreeMap;

use askama::Template;
use serde::Serialize;

use super::super::archive::TeamMatch;
use super::super::comparison::{self, ALLOWED, Season};
use super::super::controls::{Column, Segmented};
use super::super::text::{count, table_label};
use super::super::venues;
use super::tiles::{self, GapTile, MarginTile, PointsTile};
use super::{Club, NO_VENUE_DATE, Panel, UNAVAILABLE, gap, rate, result, score, venue};
use crate::build::numbers::signed;

const SERIES: Segmented = Segmented::new(
    "Chart",
    "h2h-series",
    "h2h-controls",
    &[
        ("actual", "Margins"),
        ("both", "Goals vs xG"),
        ("points", "Points vs xPoints"),
    ],
    "actual",
)
.subject()
.unlabeled();

/// The first columns. One without a key doesn't sort.
const COLUMNS: [Column; 7] = [
    Column::new("date", "Date", "Date").sorted("descending"),
    Column::new("", "Season", "Season"),
    Column::new("venue", "Venue", "Venue"),
    Column::new("", "Opponent", "Opponent"),
    Column::new("margin", "Score", "score, by goal margin"),
    Column::new("result", "Result", "Result"),
    Column::new("", "Points", "Points"),
];

#[derive(Serialize, Template)]
#[template(path = "explore/head_to_head.html")]
pub struct HeadToHead {
    teams: Vec<Club>,
    team: Club,
    /// The teams it has met, and the opponent if that isn't one.
    opponents: Vec<Club>,
    opponent: Club,
    /// The seasons, and how many meetings.
    scope: String,
    /// In the order played.
    meetings: Vec<Meeting>,
    /// All, home, and away.
    margins: Vec<MarginTile>,
    points: Vec<PointsTile>,
    gaps: Vec<GapTile>,
    /// How many meetings lack xG, if any does.
    coverage: String,
    /// Whether a meeting's venue has no known time zone.
    missing_date: bool,
}

#[derive(Serialize)]
struct Meeting {
    id: String,
    /// The address of its page.
    path: String,
    date: String,
    season: String,
    active: bool,
    venue: &'static str,
    /// As the season named it.
    opponent: String,
    score: String,
    result: &'static str,
    points: u32,
    goals: String,
    goal_margin: String,
    xg_for: String,
    xg_against: String,
    xg_margin: String,
    xpoints: String,
    /// Goals allowed less xG allowed.
    allowed_gap: String,
}

/// The teams that a team has met, in the order of `teams`, with how many times.
fn opponents<'c>(seasons: &[Season], teams: &'c [Club], team: &Club) -> Vec<(&'c Club, usize)> {
    let own = seasons.iter().flat_map(|season| &season.teams);
    let own = own.filter(|other| other.id == team.id);
    let mut met: BTreeMap<&str, usize> = BTreeMap::new();
    for m in own.flat_map(|own| own.matches) {
        *met.entry(m.opponent).or_default() += 1;
    }
    let teams = teams.iter();
    teams
        .filter_map(|other| Some((other, *met.get(&*other.id)?)))
        .collect()
}

impl HeadToHead {
    /// Without an opponent, it's the team met most often.
    pub fn new(seasons: &[Season], teams: &[Club], team: &Club, opponent: Option<&Club>) -> Self {
        let met = opponents(seasons, teams, team);
        // The last of the most is the first in reverse.
        let most = met.iter().rev().max_by_key(|(_, times)| *times);
        let opponent = opponent.or(most.map(|(club, _)| *club));
        let opponent = opponent.cloned().unwrap_or_default();
        let mut opponents: Vec<_> = met.iter().map(|(club, _)| (*club).clone()).collect();
        if !opponent.id.is_empty() && opponents.iter().all(|club| club.id != opponent.id) {
            opponents.push(opponent.clone());
        }
        let mut matches: Vec<(&Season, &str, &TeamMatch)> = Vec::new();
        for season in seasons {
            let named = |id: &str| season.teams.iter().find(|other| other.id == id);
            let (Some(own), Some(other)) = (named(&team.id), named(&opponent.id)) else {
                continue;
            };
            let meetings = own.matches.iter().filter(|m| m.opponent == opponent.id);
            matches.extend(meetings.map(|m| (season, other.name, m)));
        }
        matches.sort_by_key(|(_, _, m)| (m.kickoff, m.id));
        let lacking = matches.iter().filter(|(_, _, m)| m.xg.is_none()).count();
        let each: Vec<_> = matches.iter().map(|(_, _, m)| *m).collect();
        let meetings = matches.iter().map(|(season, name, m)| Meeting {
            path: format!("{}{}", season.pages, m.id),
            season: season.year.into(),
            active: season.active,
            opponent: (*name).into(),
            ..meeting(m)
        });
        let meetings: Vec<_> = meetings.collect();
        Self {
            teams: teams.to_vec(),
            team: team.clone(),
            opponents,
            opponent,
            scope: scope(&meetings),
            margins: tiles::margins(&each),
            points: tiles::points(&each),
            gaps: tiles::gaps(&each),
            coverage: match lacking {
                0 => String::new(),
                1 => "1 meeting lacks xG.".into(),
                _ => format!("{lacking} meetings lack xG."),
            },
            missing_date: meetings.iter().any(|m| m.date == NO_VENUE_DATE),
            meetings,
        }
    }
}

fn scope(meetings: &[Meeting]) -> String {
    let years = || meetings.iter().map(|m| &*m.season);
    let (Some(first), Some(last)) = (years().min(), years().max()) else {
        return "Regular season".into();
    };
    let years = if first == last {
        first.to_owned()
    } else {
        format!("{first}–{last}")
    };
    let times = count(meetings.len(), "meeting");
    let mut scope = format!("Regular season {years} · {times}");
    if let Some(current) = meetings.iter().find(|m| m.active) {
        scope = format!("{scope} · {} in progress", current.season);
    }
    scope
}

/// All but what the season says.
fn meeting(m: &TeamMatch) -> Meeting {
    let values = comparison::match_values(m);
    let shown = |value: Option<f64>| value.map_or(UNAVAILABLE.into(), rate);
    let [scored, allowed] = m.goals;
    let against = values[ALLOWED];
    let allowed_gap = against.expected.map(|expected| against.actual - expected);
    let date = m.zone.map(|zone| venues::date(m.kickoff, zone));
    Meeting {
        id: m.id.into(),
        path: String::new(),
        date: date.unwrap_or_else(|| NO_VENUE_DATE.into()),
        season: String::new(),
        active: false,
        venue: venue(m),
        opponent: String::new(),
        score: score(m.score),
        result: result(m),
        points: m.points,
        goals: score(m.goals),
        goal_margin: signed(&(scored - allowed).to_string()),
        xg_for: shown(m.xg.map(|xg| xg[0])),
        xg_against: shown(m.xg.map(|xg| xg[1])),
        xg_margin: m.xg.map_or(UNAVAILABLE.into(), |xg| gap(xg[0] - xg[1])),
        xpoints: shown(m.xpoints),
        allowed_gap: allowed_gap.map_or(UNAVAILABLE.into(), gap),
    }
}

impl Panel for HeadToHead {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
