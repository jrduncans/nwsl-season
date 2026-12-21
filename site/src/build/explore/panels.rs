//! What each league-wide view shows. A panel's facts are the text and numbers in
//! it, and nothing else that the summaries have, so a result redraws only the
//! views it changes. Each view is drawn as its address without a fragment asks;
//! `explore.js` applies the rest.

pub mod parity;
pub mod scoring;
pub mod team_seasons;
pub mod teams;
pub mod thresholds;

use serde::Serialize;

use super::text::Pair;
use crate::build::layout::Layout;
use crate::build::numbers::{exact, minus, signed};

const UNAVAILABLE: &str = "Unavailable";

/// A view's facts, which its template draws.
pub trait Panel: Serialize {
    /// `layout` is the page's, for links.
    fn html(&self, layout: &Layout) -> Result<String, askama::Error>;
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
        Self {
            value: value.map_or(String::new(), exact),
            text: value.map_or(UNAVAILABLE.into(), text),
        }
    }
}

/// Two decimal places.
fn rate(value: f64) -> String {
    minus(&format!("{value:.2}"))
}

/// The same, with a plus sign if it's more than zero.
fn gap(value: f64) -> String {
    signed(&format!("{value:.2}"))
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
