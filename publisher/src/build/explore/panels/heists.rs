//! Heists and hard-luck losses: the wins with the fewest xPoints for the winner.
//! `explore.js` draws one season's, draws, and the table of every match. The page
//! leaves out the table, so that only a match among the first few changes it.

use askama::Template;
use serde::Serialize;

use super::super::archive::Summary;
use super::super::controls::Segmented;
use super::super::heists;
use super::{NO_VENUE_DATE, Panel, rate, score};

/// The most points a match can earn, where the scale ends.
const MOST_POINTS: f64 = 3.0;

/// How many matches the chart has.
const SHOWN: usize = 10;

const SHOW: Segmented = Segmented::new(
    "Show",
    "heists-show",
    "heists-controls",
    &[("wins", "Wins"), ("draws", "Draws")],
    "wins",
)
.subject()
.unlabeled();

#[derive(Serialize, Template)]
#[template(path = "explore/heists.html")]
pub struct Heists {
    /// Newest first.
    seasons: Vec<String>,
    matches: Vec<Match>,
    /// How many wins have no xPoints.
    unranked: usize,
}

#[derive(Serialize)]
struct Match {
    id: String,
    rank: usize,
    path: String,
    /// The winner's goals first.
    score: String,
    date: String,
    winner: Side,
    loser: Side,
}

#[derive(Serialize)]
struct Side {
    name: String,
    logo: String,
    xpoints: String,
    /// A percentage of the scale.
    width: String,
    xg: String,
}

impl Heists {
    pub fn new(all: &[Summary], heists: &heists::Heists) -> Self {
        let seasons = all.iter().rev().filter(|summary| summary.compares_teams());
        Self {
            seasons: seasons.map(|summary| summary.season.year.into()).collect(),
            matches: heists.ranked.iter().take(SHOWN).map(shown).collect(),
            unranked: heists.unranked,
        }
    }
}

fn shown(heist: &heists::Heist) -> Match {
    let undated = || format!("{} · {NO_VENUE_DATE}", heist.season);
    Match {
        id: heist.id.into(),
        rank: heist.rank,
        path: heist.path.clone(),
        score: score([heist.winner.goals, heist.loser.goals]),
        date: heist.date.clone().unwrap_or_else(undated),
        winner: side(&heist.winner),
        loser: side(&heist.loser),
    }
}

fn side(side: &heists::Side) -> Side {
    Side {
        name: side.name.into(),
        logo: side.logo.clone(),
        xpoints: rate(side.xpoints),
        width: format!("{:.4}%", side.xpoints / MOST_POINTS * 100.0),
        xg: side.xg.map_or("unavailable".into(), rate),
    }
}

impl Panel for Heists {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
