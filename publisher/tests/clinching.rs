//! What a made-up season has clinched, and what its next matchday can settle.

use jiff::Timestamp;
use jiff::civil::date;
use nwsl_publisher::build::clinching::{
    Bound, Chance, Clause, Clinching, Method, NoHelpState, Settled,
};
use nwsl_publisher::catalog::{Deduction, Kind, League, Outcome, Size, Stage};
use nwsl_publisher::records::{Match, Stage as Record, Status};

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

/// A postponed match without a new date waits for the others, but it can still decide the
/// season once it's the only one left.
#[test]
fn a_postponed_match_is_the_slate_once_no_other_is_left() {
    let (stage, mut record) = made_up(6);
    // Cedar beat dogwood in the first round. Take that back, so it's still to play.
    let m = &mut record.matches[1];
    (m.status, m.score) = (Status::PreMatch, None);
    let clinching = Clinching::new(stage, &record).unwrap();
    let matchday = clinching.matchday.unwrap();
    assert_eq!(matchday.slate.unwrap().matches, ["m01"]);
    assert!(matchday.decision_day);
    let out = matchday.opportunities.iter().filter(|o| o.places == 2);
    let out = out.filter(|o| o.already_eliminated);
    let out: Vec<_> = out.map(|o| o.team.as_str()).collect();
    assert!(out.contains(&"dogwood"), "{out:?}");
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

/// A match moved into another matchday makes the matchdays' numbers no guide to what is
/// next.
#[test]
fn a_match_moved_into_the_next_matchday_is_in_its_slate() {
    let (stage, mut record) = made_up(3);
    record.matches[10].kickoff = "2026-03-19T12:30:00Z".parse().unwrap();
    let clinching = Clinching::new(stage, &record).unwrap();
    let matchday = clinching.matchday.expect("there are matches left");
    let slate = matchday.slate.unwrap();
    assert_eq!(slate.matches, ["m06", "m10", "m07"]);
    assert_eq!(slate.matchday, None);
    assert_eq!(slate.cutoff, "2026-03-24T12:00:00Z".parse().unwrap());
    assert_eq!(matchday.opportunities[0].total, 27);
}

/// Two pairs of level teams, one above the other, are two ties and not one of four.
#[test]
fn a_tie_does_not_reach_into_the_tie_below_it() {
    let (stage, mut record) = made_up(6);
    // Ash and birch beat the others, and nothing separates either pair.
    for m in &mut record.matches {
        let is_top = |team: &str| team == "ash" || team == "birch";
        m.score = Some(match (is_top(&m.home), is_top(&m.away)) {
            (true, false) => [1, 0],
            (false, true) => [0, 1],
            _ => [0, 0],
        });
    }
    let clinching = Clinching::new(stage, &record).unwrap();
    let settled = |team: &str, places| {
        let mut statuses = clinching.statuses.iter();
        let found = statuses.find(|s| s.team == team && s.places == places);
        found.unwrap().status
    };
    assert_eq!(settled("ash", 1), Settled::Unresolved);
    for (team, status) in [
        ("ash", Settled::Clinched),
        ("birch", Settled::Clinched),
        ("cedar", Settled::NotClinched),
        ("dogwood", Settled::NotClinched),
    ] {
        assert_eq!(settled(team, 2), status, "{team}");
    }
}

/// With a match left, ash has 11 points and birch 9.
#[test]
fn points_that_the_league_took_count_before_the_season_is_over() {
    static DOCKED: [Deduction; 1] = [Deduction {
        team: "ash",
        from: date(2026, 3, 20),
        points: 9,
    }];
    let (stage, record) = made_up(5);
    let settled = |stage: &Stage, team: &str, places| {
        let clinching = Clinching::new(stage, &record).unwrap();
        let mut statuses = clinching.statuses.iter();
        let found = statuses.find(|s| s.team == team && s.places == places);
        found.unwrap().status
    };
    assert_eq!(settled(stage, "ash", 2), Settled::Clinched);
    let league = League {
        deductions: &DOCKED,
        ..stage.league.unwrap()
    };
    let docked = Stage {
        league: Some(league),
        ..*stage
    };
    assert_eq!(settled(&docked, "ash", 2), Settled::NotClinched);
    assert_eq!(settled(&docked, "birch", 2), Settled::Clinched);
}
