//! What the pages of a stage share: the season and competition pickers, the
//! links at the top, and how a team is shown.

use std::cmp::Ordering;

use serde::Serialize;

use super::Input;
use super::layout::NavigationItem;
use crate::catalog::{Kind, Stage};
use crate::records::Team;

// The addresses below a stage's of its other pages.
pub const MATCH_LIST: &str = "/fixtures";
pub const SCHEDULE_DIFFICULTY: &str = "/schedule-difficulty";
pub const CLINCHING: &str = "/clinching";
pub const FORECAST: &str = "/forecast";
pub const FORECAST_HISTORY: &str = "/forecast-history";

/// How far along a stage is.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// The seeds fill the Playoffs' bracket, but ASA hasn't listed a match yet.
    Unlisted,
    /// Nothing has been played.
    Upcoming,
    Underway,
    Over,
}

/// The season and competition pickers. They are part of a page's facts, because
/// the current season's stages appear in them over time.
#[derive(Serialize)]
pub struct Pickers {
    pub seasons: Vec<Choice>,
    pub stages: Vec<Choice>,
}

#[derive(Serialize)]
pub struct Choice {
    pub value: &'static str,
    pub label: &'static str,
    pub path: String,
    pub current: bool,
}

impl Pickers {
    /// The pickers on the page at an address below a stage's, or on its own page
    /// if that is empty. Each season leads to the same page of the same stage, or
    /// of its first stage if it has no such stage.
    pub fn new(input: &Input, stage: &Stage, below: &str) -> Self {
        let shown = |season| {
            input
                .catalog
                .season(season)
                .filter(|other| input.shows(other))
        };
        let seasons = input.catalog.seasons().map(|first| {
            let same = shown(first.season).find(|other| other.kind == stage.kind);
            Choice {
                value: first.season,
                label: first.season,
                path: format!("{}{below}", same.unwrap_or(first).path()),
                current: first.season == stage.season,
            }
        });
        let stages = shown(stage.season).map(|other| Choice {
            value: other.slug(),
            label: other.label(),
            path: other.path(),
            current: other == stage,
        });
        Self {
            seasons: seasons.collect(),
            stages: stages.collect(),
        }
    }
}

/// The address below a stage's of the page that lists its matches. The Challenge
/// Cup's groups have no other page.
pub fn match_list(stage: &Stage) -> &'static str {
    match stage.kind {
        Kind::CupGroups => "",
        _ => MATCH_LIST,
    }
}

/// The links at the top of a stage's page, which is at an address below the
/// stage's. The tools of a regular season, and the Playoffs' Forecast Lab, are there
/// until it is over. Forecast history is there from the first result, and stays.
pub fn navigation(stage: &Stage, below: &str, phase: Phase) -> Vec<NavigationItem> {
    let upcoming = phase == Phase::Upcoming;
    let main = match stage.kind {
        Kind::RegularSeason if upcoming => "Season overview",
        Kind::RegularSeason => "Standings",
        Kind::Playoffs => "Playoffs",
        Kind::CupGroups => "Group stage",
        Kind::CupKnockout => "Knockout round",
        Kind::CupFinal => "Final",
    };
    let mut pages = vec![(main, "")];
    if match_list(stage) == MATCH_LIST {
        let label = if upcoming { "Schedule" } else { "Matches" };
        pages.push((label, MATCH_LIST));
    }
    match stage.kind {
        Kind::RegularSeason => {
            if phase != Phase::Over {
                pages.push(("Schedule difficulty", SCHEDULE_DIFFICULTY));
                if !upcoming {
                    pages.push(("Clinching scenarios", CLINCHING));
                }
                pages.push(("Forecast lab", FORECAST));
            }
            if !upcoming {
                pages.push(("Forecast history", FORECAST_HISTORY));
            }
        }
        Kind::Playoffs if phase != Phase::Over => pages.push(("Forecast lab", FORECAST)),
        _ => {}
    }
    let mut items: Vec<_> = pages
        .into_iter()
        .map(|(label, page)| NavigationItem {
            label,
            path: format!("{}{page}", stage.path()),
            current: page == below,
            section: false,
        })
        .collect();
    items.push(NavigationItem {
        label: "Explore",
        path: "/explore".into(),
        current: false,
        section: false,
    });
    items
}

/// The stage at the start of a title, as in "2026 NWSL playoff bracket".
pub fn title(stage: &Stage) -> String {
    let season = stage.season;
    match stage.kind {
        Kind::RegularSeason => format!("{season} NWSL"),
        _ => adjective(stage),
    }
}

/// The stage before a noun in a sentence, as in "Every 2026 NWSL regular-season
/// result".
pub fn adjective(stage: &Stage) -> String {
    let season = stage.season;
    match stage.kind {
        Kind::RegularSeason => format!("{season} NWSL regular-season"),
        Kind::Playoffs => format!("{season} NWSL playoff"),
        _ => format!("{season} {}", stage.asa_name()),
    }
}

/// The start of the address of each match's page. The match's ID follows it.
pub fn match_pages(stage: &Stage) -> String {
    format!("{}/matches/", stage.path())
}

/// The address of a match's page, if it has one.
pub fn match_path(stage: &Stage, id: &str) -> Option<String> {
    stage.has_match_pages().then(|| match_pages(stage) + id)
}

/// Which side won, home being 0. A shootout decides a draw.
pub fn winner(score: [u32; 2], shootout: Option<[u32; 2]>) -> Option<usize> {
    let side = |[home, away]: [u32; 2]| match home.cmp(&away) {
        Ordering::Greater => Some(0),
        Ordering::Equal => None,
        Ordering::Less => Some(1),
    };
    side(score).or_else(|| side(shootout?))
}

pub fn shootout_text([home, away]: [u32; 2]) -> String {
    format!("Penalties {home}–{away}")
}

pub const AFTER_EXTRA_TIME: &str = "After extra time";

/// The address of a team's crest.
pub fn logo(id: &str) -> String {
    format!("https://american-soccer-analysis-headshots.s3.amazonaws.com/club_logos/{id}.png")
}

/// A team, as `team.html` shows it.
pub struct TeamText {
    /// Its place in the regular season, on pages that show it.
    pub seed: Option<usize>,
    pub id: String,
    pub name: String,
    pub code: String,
    pub logo: String,
}

impl TeamText {
    pub fn new(id: &str, team: &Team) -> Self {
        Self {
            seed: None,
            id: id.into(),
            name: team.name.clone(),
            code: team.code.clone(),
            logo: logo(id),
        }
    }

    #[must_use]
    pub fn with_seed(self, seed: Option<usize>) -> Self {
        Self { seed, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shootout_decides_only_a_draw() {
        assert_eq!(winner([2, 1], None), Some(0));
        assert_eq!(winner([1, 2], None), Some(1));
        assert_eq!(winner([1, 1], None), None);
        assert_eq!(winner([1, 1], Some([3, 4])), Some(1));
        assert_eq!(winner([2, 1], Some([3, 4])), Some(0));
        assert_eq!(winner([1, 1], Some([3, 3])), None);
    }
}
