//! Matches: those where a team's points were furthest above its xPoints. `explore.js`
//! draws one season's, the other measures, and the table of every match. The page
//! leaves out the table, so that only a match among the first few changes it.

use askama::Template;
use serde::Serialize;

use super::super::archive::Summary;
use super::super::controls::Segmented;
use super::super::matches::{Ranked, Ranking};
use super::super::text::count;
use super::{Club, NO_VENUE_DATE, Panel, gap, rate, score};

/// The most points a match can earn, where the scale ends.
const MOST_POINTS: f64 = 3.0;

/// How many matches the chart has.
const SHOWN: usize = 10;

const MEASURE: Segmented = Segmented::new(
    "Measure",
    "matches-measure",
    "matches-controls",
    &[
        ("points", "Points vs xPoints"),
        ("margin", "Biggest wins"),
        ("goals", "Most goals"),
    ],
    "points",
)
.subject();

#[derive(Serialize, Template)]
#[template(path = "explore/matches.html")]
pub struct Matches {
    /// Newest first.
    seasons: Vec<String>,
    list: Vec<Match>,
    /// How many have no xPoints.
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
    /// The ranked team's name, points, xPoints, and the first less the second.
    team: String,
    points: String,
    xpoints: String,
    gap: String,
    /// Percentages of the scale: where its points and xPoints are, and the line
    /// between them.
    points_at: String,
    xpoints_at: String,
    left: String,
    width: String,
}

impl Matches {
    pub fn new(all: &[Summary], ranking: &Ranking) -> Self {
        let seasons = all.iter().rev().filter(|summary| summary.compares_teams());
        Self {
            seasons: seasons.map(|summary| summary.season.year.into()).collect(),
            list: ranking.ranked.iter().take(SHOWN).map(shown).collect(),
            unranked: ranking.unranked,
        }
    }
}

fn shown(m: &Ranked) -> Match {
    let undated = || format!("{} · {NO_VENUE_DATE}", m.season);
    let position = |points: f64| format!("{:.4}%", points / MOST_POINTS * 100.0);
    let team = &m.sides[m.furthest];
    let points = f64::from(team.points);
    Match {
        id: m.id.into(),
        rank: m.rank,
        path: m.path.clone(),
        teams: m.sides.each_ref().map(|side| Club {
            id: String::new(),
            name: side.name.into(),
            logo: side.logo.clone(),
        }),
        score: score(m.score),
        date: m.date.clone().unwrap_or_else(undated),
        team: team.name.into(),
        points: count(team.points as usize, "point"),
        xpoints: rate(team.xpoints),
        gap: gap(team.gap()),
        points_at: position(points),
        xpoints_at: position(team.xpoints),
        left: position(points.min(team.xpoints)),
        width: position((points - team.xpoints).abs()),
    }
}

impl Panel for Matches {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
