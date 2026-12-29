//! How far a regular season has come.

use jiff::civil::Date;
use serde::Serialize;

use super::Input;
use super::stage::{Phase, month_day};
use crate::records::{self, Status};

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
    /// `latest` is the latest matchday with a result, and whether it has matches left
    /// ([`History::latest`](super::race::History::latest)).
    pub fn new(
        phase: Phase,
        record: &records::Stage,
        latest: Option<(u32, bool)>,
        input: &Input,
    ) -> Self {
        let results = record.matches.iter();
        let results = results.filter(|m| m.status == Status::FullTime);
        let last = results.max_by_key(|m| m.kickoff);
        let first = record.matches.iter().min_by_key(|m| m.kickoff);
        let is_upcoming = phase == Phase::Upcoming;
        let matchday = latest.filter(|(_, so_far)| !so_far);
        Self {
            phase,
            matchday: matchday
                .map(|(matchday, _)| matchday)
                .filter(|_| phase == Phase::Underway),
            through: last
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
