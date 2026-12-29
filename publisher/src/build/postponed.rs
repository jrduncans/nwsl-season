//! Which matches were most likely postponed, though ASA doesn't say so.

use jiff::{SignedDuration, Timestamp};

use crate::records::{self, Status};

/// A match this long before the latest result won't be played on its listed date.
/// `last-fetched.js` gives up on a result after as long.
const POSTPONED: SignedDuration = SignedDuration::from_hours(72);

/// Whether a match without a result was most likely postponed, and ASA has no new date for
/// it. `latest` is the kickoff of the latest result.
pub fn is_postponed(kickoff: Timestamp, latest: Option<Timestamp>) -> bool {
    latest.is_some_and(|latest| kickoff + POSTPONED < latest)
}

/// The kickoff of a stage's latest result.
pub fn latest_result(record: &records::Stage) -> Option<Timestamp> {
    let results = record.matches.iter();
    let results = results.filter(|m| m.status == Status::FullTime);
    results.map(|m| m.kickoff).max()
}
