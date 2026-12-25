//! What the pages of a stage share: their addresses, and how a team is shown.

use std::cmp::Ordering;

use jiff::civil::Date;
use serde::Serialize;

use super::Input;
use super::race::History;
use crate::catalog::{Kind, Stage};
use crate::records::{self, Status, Team};

// The addresses below a regular season's of its other pages.
pub const SCHEDULE_DIFFICULTY: &str = "/schedule-difficulty";
pub const CLINCHING: &str = "/clinching";
pub const RACE: &str = "/race";

/// The address of the forecast, which is always about the current season.
pub const FORECAST: &str = "/forecast";

/// The address of the page that lists a season's matches.
pub fn matches(season: &str) -> String {
    format!("/seasons/{season}/matches")
}

/// The address of a season's Challenge Cup, if it was played beside a regular season.
pub fn challenge_cup(season: &str) -> String {
    format!("/seasons/{season}/challenge-cup")
}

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

/// How far a regular season has come, for the line under a heading.
#[derive(Serialize, Clone)]
pub struct Timing {
    phase: Phase,
    /// The latest matchday with a result, unless it has matches left.
    matchday: Option<u32>,
    /// The day of the latest result, where it was played.
    through: Option<Date>,
    /// The day of the first match.
    first: Option<Date>,
}

impl Timing {
    pub fn new(phase: Phase, record: &records::Stage, history: &History, input: &Input) -> Self {
        let results = record.matches.iter();
        let results = results.filter(|m| m.status == Status::FullTime);
        let latest = results.max_by_key(|m| m.kickoff);
        let first = record.matches.iter().min_by_key(|m| m.kickoff);
        let is_upcoming = phase == Phase::Upcoming;
        let matchday = history.latest().filter(|(_, so_far)| !so_far);
        Self {
            phase,
            matchday: matchday
                .map(|(matchday, _)| matchday)
                .filter(|_| phase == Phase::Underway),
            through: latest
                .filter(|_| phase == Phase::Underway)
                .map(|m| input.zones.day(m)),
            first: first.filter(|_| is_upcoming).map(|m| input.zones.day(m)),
        }
    }

    /// As in "Through Matchday 22, September 20."
    pub fn text(&self) -> String {
        if let Some(first) = self.first {
            return format!("The season starts {}.", month_day(first));
        }
        match (self.phase, self.through.map(month_day), self.matchday) {
            (Phase::Over, ..) => "Final.".into(),
            (_, Some(day), Some(matchday)) => format!("Through Matchday {matchday}, {day}."),
            (_, Some(day), None) => format!("Through {day}."),
            _ => String::new(),
        }
    }
}

pub fn month_day(day: Date) -> String {
    day.strftime("%B %-d").to_string()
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
