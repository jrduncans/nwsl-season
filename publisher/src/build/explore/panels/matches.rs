//! Matches: those where a team had the most xG over its opponent and didn't win.
//! `explore.js` draws one season's, the other measures, and the table of every match. The
//! page leaves out the table, so that only a match among the first few changes it.

use askama::Template;
use serde::Serialize;

use super::super::archive::Summary;
use super::super::controls::Segmented;
use super::super::matches::{self, Measure, Ranked};
use super::{Club, NO_VENUE_DATE, Panel, gap, rate, score};

/// How many matches the chart has.
const SHOWN: usize = 10;

const MEASURE: Segmented = Segmented::new(
    "Measure",
    "matches-measure",
    "matches-controls",
    &[
        ("edge", "Biggest xG edge without a win"),
        ("any-edge", "Biggest xG edge"),
        ("xg", "Most xG"),
        ("wins", "Biggest wins"),
        ("goals", "Most goals"),
        ("points", "Points vs xPoints"),
    ],
    "edge",
)
.subject();

#[derive(Serialize, Template)]
#[template(path = "explore/matches.html")]
pub struct Matches {
    /// Newest first.
    seasons: Vec<String>,
    list: Vec<Match>,
    /// The xG where the scale ends, which is the same for every match.
    most: String,
    /// How many have no xG.
    unranked: usize,
}

#[derive(Serialize)]
struct Match {
    id: String,
    rank: usize,
    path: String,
    /// Home first, as the score has them.
    teams: [Club; 2],
    score: String,
    date: String,
    result: &'static str,
    margin: String,
    /// The team with more xG, and then the other.
    sides: [Side; 2],
    /// The line between them, as percentages of the scale.
    left: String,
    width: String,
}

#[derive(Serialize)]
struct Side {
    team: String,
    xg: String,
    at: String,
}

impl Matches {
    pub fn new(all: &[Summary], every: &[matches::Match]) -> Self {
        let seasons = all.iter().rev().filter(|summary| summary.compares_teams());
        let mut ranked = matches::rank(every, Measure::Edge);
        ranked.truncate(SHOWN);
        let xg = ranked.iter().filter_map(|m| m.of.xg).flatten();
        let most = xg.fold(1.0, f64::max).ceil();
        Self {
            seasons: seasons.map(|summary| summary.season.year.into()).collect(),
            list: ranked.iter().filter_map(|m| shown(m, most)).collect(),
            most: most.to_string(),
            unranked: every.iter().filter(|m| m.xg.is_none()).count(),
        }
    }
}

fn shown(Ranked { rank, of: m }: &Ranked, most: f64) -> Option<Match> {
    let undated = || format!("{} · {NO_VENUE_DATE}", m.season);
    let position = |xg: f64| format!("{:.4}%", xg / most * 100.0);
    let xg = m.xg?;
    let (more, margin) = m.edge()?;
    let is_draw = m.score[0] == m.score[1];
    Some(Match {
        id: m.id.into(),
        rank: *rank,
        path: m.path.clone(),
        teams: m.teams.each_ref().map(|team| Club {
            id: String::new(),
            name: team.name.into(),
            logo: team.logo.clone(),
        }),
        score: score(m.score),
        date: m.date.clone().unwrap_or_else(undated),
        result: if is_draw { "drew" } else { "lost" },
        margin: gap(margin),
        sides: [more, 1 - more].map(|side| Side {
            team: m.teams[side].name.into(),
            xg: rate(xg[side]),
            at: position(xg[side]),
        }),
        left: position(xg[1 - more]),
        width: position(xg[more] - xg[1 - more]),
    })
}

impl Panel for Matches {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
