//! What a team can still win in a season that isn't over, and how likely each is. Its
//! page and the image that links to it show the same chances.

use nwsl_engine::chance;
use nwsl_engine::forecast::TeamForecast;
use serde::Serialize;

use super::baseline::Baseline;

#[derive(Serialize, Clone)]
pub struct Chances {
    /// The team's number in the simulation.
    pub number: usize,
    pub lines: Vec<Line>,
    pub baseline: Baseline,
}

/// One thing a team can win.
#[derive(Serialize, Clone, Copy)]
pub struct Line {
    pub label: &'static str,
    /// How many places earn it. None for the championship.
    pub places: Option<usize>,
    pub state: State,
}

#[derive(Serialize, Clone, Copy)]
pub enum State {
    Clinched,
    OutOfReach,
    /// It clinches by winning this many matches, whatever the others do.
    Wins(usize),
    NeedsHelp,
    Open,
}

impl Chances {
    /// None if the engine refuses to forecast the season.
    pub fn team(&self) -> Option<&TeamForecast> {
        self.baseline.answer()?.teams.get(self.number)
    }

    /// The chances to make the playoffs, finish first, and win the championship, each
    /// with what it is a chance of. An image has no room for more.
    pub fn main(&self) -> Vec<(String, &'static str)> {
        let Some(team) = self.team() else {
            return Vec::new();
        };
        let places = self.lines.iter().filter_map(|line| line.places);
        let playoffs = places.max();
        let first = self.lines.iter().find(|line| line.places == Some(1));
        let playoffs = self
            .lines
            .iter()
            .find(|line| line.places == playoffs && line.places > Some(1));
        let championship = self.lines.iter().find(|line| line.places.is_none());
        [playoffs, first, championship]
            .into_iter()
            .flatten()
            .map(|line| (line.chance(team), line.label))
            .collect()
    }
}

impl Line {
    pub fn share(&self, team: &TeamForecast) -> f64 {
        match self.places {
            Some(places) => team.positions.iter().take(places).sum(),
            None => team.champion,
        }
    }

    pub fn is_certain(&self) -> bool {
        matches!(self.state, State::Clinched)
    }

    pub fn chance(&self, team: &TeamForecast) -> String {
        let never = matches!(self.state, State::OutOfReach);
        chance(self.share(team), self.is_certain(), never).into_owned()
    }
}
