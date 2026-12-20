//! What the pages of a stage share: the season and competition pickers, the
//! links at the top, and how a team is shown.

use serde::Serialize;

use super::Input;
use super::layout::NavigationItem;
use crate::catalog::{self, Stage};
use crate::records::Team;

/// The address below a stage's of its match list.
pub const MATCH_LIST: &str = "/fixtures";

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
        let shown = |season| catalog::season(season).filter(|other| input.shows(other));
        let seasons = catalog::seasons().map(|first| {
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

/// The links at the top of a finished regular season's page, which is at an
/// address below the stage's.
pub fn navigation(stage: &Stage, below: &str) -> Vec<NavigationItem> {
    let mut items: Vec<_> = [("Standings", ""), ("Matches", MATCH_LIST)]
        .map(|(label, page)| NavigationItem {
            label,
            path: format!("{}{page}", stage.path()),
            current: page == below,
        })
        .into();
    items.push(NavigationItem {
        label: "Explore",
        path: "/explore".into(),
        current: false,
    });
    items
}

/// A team, as `team.html` shows it.
pub struct TeamText {
    pub id: String,
    pub name: String,
    pub code: String,
    pub logo: String,
}

impl TeamText {
    pub fn new(id: &str, team: &Team) -> Self {
        Self {
            id: id.into(),
            name: team.name.clone(),
            code: team.code.clone(),
            logo: format!(
                "https://american-soccer-analysis-headshots.s3.amazonaws.com/club_logos/{id}.png"
            ),
        }
    }
}
