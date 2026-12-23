//! Serves a test site, as `nwsl-publisher preview` would, on a free port. The browser
//! tests run it (`mise run test-e2e`).
//!
//! Given a scenario and an empty folder, it saves the scenario's records there and
//! serves them. It can also be given a time, such as `2027-01-15T12:00:00Z`, to use as
//! today's. Given nothing, it serves the season that the publisher's own tests use, with
//! a made-up Challenge Cup final of the current season that hasn't been played, between
//! two 2016 teams. That is for what the site does while a stage has matches left.

#[path = "../../tests/common/mod.rs"]
mod common;
mod scenarios;

use std::env;

use nwsl_publisher::catalog::{Kind, League, Size, Stage};
use nwsl_publisher::records::{Folder, Match, Stage as Record, Status};
use nwsl_publisher::{disk, preview};

/// The kickoff of the made-up final. The browser tests read it from
/// `/last-fetched.json`.
const KICKOFF: &str = "2026-03-14T02:00:00Z";

/// When ASA was last asked, unless the test says. Only the seasons with numbered teams
/// have matches that depend on it.
const TODAY: &str = "2026-12-01T12:00:00Z";

fn main() -> Result<(), String> {
    disk::skip_waiting();
    let arguments: Vec<_> = env::args().skip(1).collect();
    match arguments.as_slice() {
        [] => serve_2016(),
        [scenario, folder, today @ ..] if today.len() < 2 => {
            let folder = Folder::new(folder);
            let today = today.first().map_or(TODAY, String::as_str);
            let today = today
                .parse()
                .map_err(|error| format!("today is {today:?}: {error}"))?;
            let stages = scenarios::save(scenario, &folder, today)?;
            preview::serve(preview::build(&folder, stages)?, 0)
        }
        _ => Err("usage: preview_tests [<scenario> <folder> [<today>]]".into()),
    }
}

fn serve_2016() -> Result<(), String> {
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
    preview::serve(preview::build(&site.folder, stages)?, 0)
}
