//! Serves the season that the tests use, as `nwsl-publisher preview` would, on a free port.
//! The browser tests run it (`mise run test-publisher-e2e`).
//!
//! It adds a made-up Challenge Cup final of the current season that hasn't been
//! played, between two 2016 teams, for what the site does while a stage has
//! matches left.

#[path = "../tests/common/mod.rs"]
mod common;

use nwsl_publisher::catalog::{Kind, League, Size, Stage};
use nwsl_publisher::preview;
use nwsl_publisher::records::{Match, Stage as Record, Status};

/// The kickoff of the made-up final. The browser tests read it from
/// `/last-fetched.json`.
const KICKOFF: &str = "2026-03-14T02:00:00Z";

fn main() {
    let site = common::load();
    let regular = common::season_2016();
    let League {
        outcomes,
        deductions,
    } = regular.league.as_ref().unwrap();
    let stages = Box::leak(Box::new([
        Stage {
            season: "2026",
            kind: Kind::CupFinal,
            size: Size::Matches(1),
            league: None,
        },
        Stage {
            season: regular.season,
            kind: regular.kind,
            size: regular.size,
            league: Some(League {
                outcomes,
                deductions,
            }),
        },
    ]));
    let played = site.folder.stage(regular).unwrap().unwrap();
    let first = &played.matches[0];
    let final_match = Match {
        id: "made-up-final".into(),
        kickoff: KICKOFF.parse().unwrap(),
        matchday: None,
        home: first.home.clone(),
        away: first.away.clone(),
        stadium: None,
        status: Status::PreMatch,
        score: None,
        minutes: None,
        knockout: None,
        extra_time: None,
        penalties: None,
        shootout: None,
        asa_updated: None,
        xg: None,
    };
    let record = Record {
        changed: KICKOFF.parse().unwrap(),
        matches: vec![final_match],
    };
    site.folder.save_stage(&stages[0], &record).unwrap();
    preview::serve(preview::build(&site.folder, stages).unwrap(), 0).unwrap();
}
