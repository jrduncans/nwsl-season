//! What each view shows. A panel's facts are the text and numbers in
//! it, and nothing else that the summaries have, so a result redraws only the
//! views it changes. Each view is drawn as its address without a fragment asks;
//! `explore.js` applies the rest.

pub mod head_to_head;
pub mod matches;
pub mod parity;
pub mod scoring;
pub mod season_trend;
pub mod team_history;
pub mod team_rankings;
pub mod team_seasons;
pub mod teams;
pub mod thresholds;
mod tiles;

use serde::Serialize;

use super::archive::TeamMatch;
use super::comparison;
use super::payload::{fixed, rounded};
use super::text::Pair;
use crate::build::numbers::{exact, minus, signed};

const UNAVAILABLE: &str = "Unavailable";

/// A view's facts, which its template draws.
pub trait Panel: Serialize {
    /// `layout` is the page's, for links.
    fn html(&self) -> Result<String, askama::Error>;
}

/// A number in a table: every digit for the script that sorts it, and the text.
#[derive(Serialize, Clone)]
struct Shown {
    /// Empty for none.
    value: String,
    text: String,
}

impl Shown {
    fn new(value: Option<f64>, text: impl Fn(f64) -> String) -> Self {
        let value = value.map(rounded);
        Self {
            value: value.map_or(String::new(), exact),
            text: value.map_or(UNAVAILABLE.into(), text),
        }
    }
}

/// A team in a picker or a heading.
#[derive(Serialize, Clone, Default)]
pub struct Club {
    pub id: String,
    pub name: String,
    pub logo: String,
}

impl Club {
    /// The team as a season named it.
    fn in_season(team: &comparison::Team) -> Self {
        Self {
            id: team.id.into(),
            name: team.name.into(),
            logo: team.logo.clone(),
        }
    }
}

const NO_VENUE_DATE: &str = "Venue date unavailable";

/// Where a team played a match.
fn venue(m: &TeamMatch) -> &'static str {
    if m.home { "Home" } else { "Away" }
}

fn score([own, other]: [i64; 2]) -> String {
    format!("{own}–{other}")
}

fn result(m: &TeamMatch) -> &'static str {
    match m.points {
        3 => "Win",
        1 => "Draw",
        _ => "Loss",
    }
}

/// Two decimal places.
fn rate(value: f64) -> String {
    minus(&fixed(value, 2))
}

/// The same, with a plus sign if it's more than zero.
fn gap(value: f64) -> String {
    signed(&fixed(value, 2))
}

/// A percentage, with one decimal place.
pub(super) fn percent(value: f64) -> String {
    format!("{}%", fixed(value, 1))
}

/// What a season in progress says of itself.
fn progress(season: &str, played: usize) -> String {
    format!("{season}: in progress through {played} matches")
}

/// A text about the seasons on each basis.
fn pair<T>([all, non_penalty]: [T; 2], text: impl Fn(T) -> String) -> Pair {
    Pair {
        all: text(all),
        non_penalty: text(non_penalty),
    }
}
