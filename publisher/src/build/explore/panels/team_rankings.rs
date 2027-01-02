//! Rankings: where a team ranked in a season, measure by measure.

use askama::Template;
use serde::Serialize;

use super::super::comparison::{PASSING, Ranking, Season, Team};
use super::super::controls::Segmented;
use super::super::text::both;
use super::{Club, Panel, UNAVAILABLE};
use crate::build::numbers::ordinal;

const UNITS: Segmented = Segmented::new(
    "Values",
    "units",
    "team-rankings-controls",
    &[("per-match", "Per match"), ("total", "Totals")],
    "per-match",
);

#[derive(Serialize, Template)]
#[template(path = "explore/team_rankings.html")]
pub struct TeamRankings {
    /// Every season, newest first, and every team.
    seasons: Vec<String>,
    teams: Vec<Club>,
    team: Club,
    /// The team, as the season named it.
    named: Club,
    shown: String,
    active: bool,
    /// How many teams have a rank.
    count: usize,
    played: usize,
    /// None if the team has no result in the season.
    rows: Vec<Ranking>,
    missing_xg: bool,
    missing_passes: bool,
}

impl TeamRankings {
    /// `shown` is one of the seasons.
    pub fn new(seasons: &[Season], teams: &[Club], team: &Club, shown: &str) -> Self {
        let season = seasons.iter().find(|season| season.year == shown);
        let all = season.map_or(&[][..], |season| &season.teams);
        let own = all.iter().find(|other| other.id == team.id);
        Self {
            seasons: seasons.iter().map(|season| season.year.into()).collect(),
            teams: teams.to_vec(),
            team: team.clone(),
            named: own.map_or_else(|| team.clone(), Club::in_season),
            shown: shown.into(),
            active: season.is_some_and(|season| season.active),
            count: all.len(),
            played: own.map_or(0, |own| own.played),
            rows: own.map_or(vec![], |own| own.rankings[0].clone()),
            missing_xg: all.iter().any(|team| team.values[0].expected.is_none()),
            missing_passes: {
                let passing = |team: &Team| [team.share_of_passes, team.pass_completion];
                all.iter().any(|team| passing(team).contains(&None))
            },
        }
    }
}

impl Panel for TeamRankings {
    fn html(&self) -> Result<String, askama::Error> {
        self.render()
    }
}
