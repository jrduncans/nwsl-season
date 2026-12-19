//! Clinching and elimination, from points alone.
//!
//! [`season`] reads a request, [`group`] decides the one hard question,
//! [`matchday`] walks the matchday's results, and [`results`] turns the sets of
//! results that work into scenarios. `docs/clinching-logic-guide.md` explains
//! the method.

mod group;
mod matchday;
mod results;
mod season;
mod share;
mod status;
mod steps;

pub use crate::league::Played;
pub use matchday::{Matchday, MatchdayOutcome, matchday};
pub use season::{Match, Request};
pub use status::{Clinched, Status, StatusOutcome, WithoutHelp, status};
pub use steps::Work;
