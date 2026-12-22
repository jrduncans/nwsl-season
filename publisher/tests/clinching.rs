//! Clinching gives the same answers as Go's qualification and scenario batches.

use std::path::PathBuf;
use std::{env, fs};

use jiff::Timestamp;
use nwsl_publisher::build::clinching::{
    Bound, Chance, Clause, Clinching, Method, NoHelpState, Settled, outcome_name,
};
use nwsl_publisher::catalog::{Kind, League, Outcome, STAGES, Size, Stage};
use nwsl_publisher::records::{Folder, Match, Stage as Record, Status};
use serde_json::{Value, json};

/// Our answers, in the shape `scripts/publisher-clinching.sql` writes Go's.
fn as_go(clinching: &Clinching) -> Value {
    let clauses = |clauses: &[Clause]| -> Value {
        let each = clauses.iter().map(|clause| {
            let conditions = clause.iter().map(|c| {
                let outcomes: Vec<_> = c.outcomes.iter().map(|&p| outcome_name(p)).collect();
                json!({"game_id": c.game, "allowed_outcomes": outcomes})
            });
            json!({"conditions": conditions.collect::<Vec<_>>()})
        });
        each.collect()
    };
    let statuses = clinching.statuses.iter().map(|s| {
        json!({
            "team": s.team,
            "places": s.places,
            "status": s.status,
            "method": s.method,
            "reason": s.reason,
            "ahead": s.ahead,
            "level": s.level,
            "no_help": {
                "state": s.without_help.state,
                "matches": s.without_help.matches,
                "reason": s.without_help.reason,
            },
        })
    });
    let matchday = clinching
        .matchday
        .as_ref()
        .expect("Go has a scenario batch");
    let slate = matchday.slate.as_ref().map(|slate| {
        json!({
            "matches": slate.matches,
            "matchday": slate.matchday,
            "starts": slate.starts.to_string(),
            "latest": slate.latest.to_string(),
            "cutoff": slate.cutoff.to_string(),
        })
    });
    let opportunities = matchday.opportunities.iter().map(|o| {
        json!({
            "team": o.team,
            "places": o.places,
            "state": o.state,
            "clauses": clauses(&o.clauses),
            "limitation": o.limitation,
            "total": o.total,
            "certified": o.certified,
            "unresolved": o.unresolved,
            "already_eliminated": o.already_eliminated,
            "eliminations": clauses(&o.eliminations),
        })
    });
    json!({
        "statuses": statuses.collect::<Vec<_>>(),
        "slate": slate,
        "opportunities": opportunities.collect::<Vec<_>>(),
    })
}

/// Compares the answers for a copy of the data that `scripts/publisher-check` made with
/// the batches Go stored in it.
#[test]
#[ignore = "it needs a copy of the Go site; run mise run publisher-check"]
fn clinching_matches_a_copy_of_the_go_site() {
    let copy = PathBuf::from(env::var_os("NWSL_PUBLISHER_COPY").expect("NWSL_PUBLISHER_COPY"));
    let go: Value =
        serde_json::from_slice(&fs::read(copy.join("clinching.json")).unwrap()).unwrap();
    let mut stages = STAGES.iter();
    let stage = stages
        .find(|stage| stage.is_current() && stage.league.is_some())
        .unwrap();
    let record = Folder::new(copy.join("records"))
        .stage(stage)
        .unwrap()
        .unwrap();
    let ours = as_go(&Clinching::new(stage, &record).unwrap());
    assert_eq!(ours["slate"], go["slate"], "the slates differ");
    for list in ["statuses", "opportunities"] {
        let (ours, theirs) = (ours[list].as_array().unwrap(), go[list].as_array().unwrap());
        assert_eq!(ours.len(), theirs.len(), "{list}");
        for (ours, theirs) in ours.iter().zip(theirs) {
            assert_eq!(ours, theirs, "{list}");
        }
    }
    let count = ours["statuses"].as_array().unwrap().len();
    println!("{count} statuses and the matchday's chances are the same");
}

const TEAMS: [&str; 4] = ["ash", "birch", "cedar", "dogwood"];

/// Four teams who play each other twice, a matchday every six days. The team with the lower
/// ID wins at home, and draws away.
fn made_up(played: usize) -> (&'static Stage, Record) {
    let stage = Box::leak(Box::new(Stage {
        season: "2026",
        kind: Kind::RegularSeason,
        size: Size::Even {
            teams: 4,
            matches_each: 6,
            awarded: &[],
        },
        league: Some(League {
            outcomes: &[
                Outcome {
                    label: "First",
                    phrase: "first",
                    places: 1,
                },
                Outcome {
                    label: "Playoffs",
                    phrase: "a playoff spot",
                    places: 2,
                },
            ],
            deductions: &[],
        }),
    }));
    let rounds = [[(0, 1), (2, 3)], [(0, 2), (1, 3)], [(0, 3), (1, 2)]];
    let reversed = rounds.map(|round| round.map(|(home, away)| (away, home)));
    let pairs = rounds.iter().chain(&reversed).flatten();
    let matches = pairs.zip(0_usize..).map(|(&(home, away), at)| {
        let round = at / 2;
        let is_played = round < played;
        Match {
            id: format!("m{at:02}"),
            kickoff: format!("2026-03-{:02}T{:02}:00:00Z", 1 + 6 * round, 12 + at % 2)
                .parse()
                .unwrap(),
            matchday: Some(u32::try_from(round + 1).unwrap()),
            home: TEAMS[home].into(),
            away: TEAMS[away].into(),
            stadium: None,
            status: if is_played {
                Status::FullTime
            } else {
                Status::PreMatch
            },
            score: is_played.then_some(if home < away { [1, 0] } else { [1, 1] }),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        }
    });
    let record = Record {
        changed: "2026-05-15T00:00:00Z".parse().unwrap(),
        matches: matches.collect(),
    };
    (stage, record)
}

#[test]
fn an_abandoned_match_leaves_everything_unresolved() {
    let (stage, mut record) = made_up(3);
    record.matches[0].status = Status::Abandoned;
    let clinching = Clinching::new(stage, &record).unwrap();
    assert_eq!(clinching.statuses.len(), 8);
    for status in &clinching.statuses {
        assert_eq!(status.status, Settled::Unresolved);
        assert_eq!(status.method, Method::IncompleteSchedule);
        assert_eq!(status.without_help.state, NoHelpState::Unresolved);
    }
    assert!(clinching.matchday.is_none());
}

#[test]
fn a_missing_match_leaves_everything_unresolved_but_the_matchday_is_known() {
    let (stage, mut record) = made_up(3);
    record.matches.pop();
    let clinching = Clinching::new(stage, &record).unwrap();
    assert!(
        clinching
            .statuses
            .iter()
            .all(|s| s.status == Settled::Unresolved)
    );
    let matchday = clinching.matchday.unwrap();
    let unresolved = matchday.opportunities.iter();
    assert!(unresolved.into_iter().all(
        |o| o.state == Chance::Unresolved && o.limitation == "fixture inventory is incomplete"
    ));
}

#[test]
fn a_finished_season_reads_its_table() {
    let (stage, record) = made_up(6);
    let clinching = Clinching::new(stage, &record).unwrap();
    assert!(clinching.has_clinched("ash", 1));
    assert!(clinching.has_clinched("birch", 2));
    assert!(!clinching.has_clinched("cedar", 2));
    let cedar = clinching
        .statuses
        .iter()
        .find(|s| s.team == "cedar")
        .unwrap();
    assert_eq!((cedar.ahead.value, cedar.ahead.kind), (2, Bound::Exact));
    assert_eq!(cedar.method, Method::AccessibleTiebreak);
    assert_eq!(cedar.without_help.state, NoHelpState::Impossible);
    let matchday = clinching.matchday.unwrap();
    assert!(matchday.slate.is_none());
    let dogwood = &matchday.opportunities[6];
    assert_eq!(
        (dogwood.team.as_str(), dogwood.state),
        ("dogwood", Chance::CannotClinch)
    );
}

#[test]
fn ash_needs_two_wins_to_clinch_first() {
    let (stage, record) = made_up(3);
    let clinching = Clinching::new(stage, &record).unwrap();
    // Ash has 9 points and birch 6, and they play next. Beating birch would leave
    // birch able to draw level.
    let ash = &clinching.statuses[0];
    assert_eq!((ash.places, ash.status), (1, Settled::NotClinched));
    assert_eq!(ash.without_help.state, NoHelpState::Guaranteed);
    assert_eq!(ash.without_help.matches, ["m06", "m08"]);
    let matchday = clinching.matchday.unwrap();
    let slate = matchday.slate.unwrap();
    assert_eq!(slate.matches, ["m06", "m07"]);
    assert_eq!(slate.matchday, Some(4));
    assert_eq!(slate.cutoff, slate.latest);
    assert!(!matchday.decision_day);
    let ash = &matchday.opportunities[0];
    assert_eq!(ash.state, Chance::TiebreakDependent);
    assert_eq!((ash.total, ash.certified), (9, 0));
    assert_eq!(ash.clauses, Vec::<Clause>::new());
}

#[test]
fn the_last_matchday_finds_only_eliminations() {
    let (stage, record) = made_up(5);
    let clinching = Clinching::new(stage, &record).unwrap();
    let matchday = clinching.matchday.unwrap();
    assert!(matchday.decision_day);
    for o in matchday
        .opportunities
        .iter()
        .filter(|o| o.state != Chance::AlreadyClinched)
    {
        assert!(o.clauses.is_empty(), "{} {}", o.team, o.places);
        if o.places == 1 {
            assert_eq!(o.state, Chance::Unresolved);
            assert!(o.limitation.starts_with("decision day"));
        }
    }
}

#[test]
fn a_slate_without_matchdays_takes_the_next_120_hours() {
    let (stage, mut record) = made_up(3);
    for m in &mut record.matches {
        m.matchday = None;
    }
    // Into the window, which ends before the next matchday's matches.
    record.matches[8].kickoff = "2026-03-24T11:00:00Z".parse().unwrap();
    let clinching = Clinching::new(stage, &record).unwrap();
    let slate = clinching.matchday.unwrap().slate.unwrap();
    assert_eq!(slate.matches, ["m06", "m07", "m08"]);
    assert_eq!(slate.matchday, None);
    let cutoff: Timestamp = "2026-03-24T12:00:00Z".parse().unwrap();
    assert_eq!(slate.cutoff, cutoff);
}
