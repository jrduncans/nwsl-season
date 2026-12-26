use crate::clinching::Played;

use super::{
    AnswerKind, FinishShare, LevelRule, LineState, Match, Request, ScoreRecord, SingleMatch, answer,
};

fn played(home: usize, away: usize, h: i32, a: i32) -> Match {
    Match {
        home,
        away,
        score: Some([h, a]),
        assumed: None,
    }
}

fn pending(home: usize, away: usize) -> Match {
    Match {
        home,
        away,
        score: None,
        assumed: None,
    }
}

fn assumed(home: usize, away: usize, outcome: Played) -> Match {
    Match {
        home,
        away,
        score: None,
        assumed: Some(outcome),
    }
}

#[test]
fn goals_only_and_goals_margin() {
    // Team 0 and Team 1 are level on points (3 each), wins (1), GD (+1),
    // with Team 0 leading GF (3 vs 2) and H2H points (3 vs 0 from 2-1).
    // Both play their last match against teams 2 and 3; if both draw, GD stays
    // level so only goals scored can separate them (GoalsOnly).
    let req = Request {
        deductions: vec![],
        teams: 4,
        matches: vec![
            played(0, 1, 2, 1), // T0: 3pts 1W +1GD 2GF; T1: 0pts 0W -1GD 1GF
            played(1, 2, 2, 0), // T1: 3pts 1W +1GD 3GF; T2: 0pts 0W -2GD 0GF
            played(0, 3, 1, 1), // T0: 4pts 1W +1GD 3GF; T3: 1pt 0W 0GD 1GF
            played(1, 3, 0, 0), // T1: 4pts 1W +1GD 3GF; T3: 2pts 0W 0GD 1GF
            pending(0, 2),
            pending(1, 2),
        ],
        team: 0,
        achievements: vec![1],
        places: 4,
        record: ScoreRecord::default(),
        complete: true,
        finishes: None,
    };
    let ans = answer(&req).expect("valid request");
    assert_eq!(ans.lines[0].state, LineState::Open);
    // Draw row for Team 0 (index 1: win, draw, loss).
    let draw_row = &ans.lines[0].rows[1];
    assert_eq!(draw_row.own, vec![vec![Played::Draw]]);
    assert_eq!(draw_row.answer.kind, AnswerKind::Needs);
    let limit = &draw_row.answer.rivals[0];
    assert_eq!(limit.rival, 1);
    assert_eq!(limit.points, 1);
    let tb = limit.tiebreak.expect("tiebreak on draw-draw");
    assert!(tb.goals_only);
    assert_eq!(tb.rule, LevelRule::Goals);
    assert_eq!(tb.head_to_head, 1);
    assert!(!tb.undecided);
    assert_eq!(tb.goals_margin(), 0);
    assert_eq!(
        tb.single,
        Some(SingleMatch {
            shared: false,
            own: 0,
            rival: 0,
        })
    );
}

#[test]
fn score_record_exception_and_fewest_goals() {
    // Case 1: Team 0 leads Team 1 by 3 points and +10 GD, with equal wins if
    // Team 0 loses and Team 1 wins. Teams 2 and 3 cannot pass Team 0 (4 pts).
    // With ScoreRecord { margin: 2, goals: 3 }, Team 1 cannot gain +10 GD in
    // one match, so Team 0 is assumed ahead on a loss, with `past: true`.
    let req = Request {
        deductions: vec![],
        teams: 5,
        matches: vec![
            played(0, 1, 1, 1), // T0: 1pt 0W 0GD 1GF; T1: 1pt 0W 0GD 1GF
            played(0, 2, 9, 0), // T0: 4pts 1W +9GD 10GF; T2: 0pts -9GD
            played(1, 2, 0, 1), // T1: 1pt 0W -1GD 1GF; T2: 3pts -8GD (no more matches)
            pending(0, 3),      // T3: 0pts (max 3pts < 4pts)
            pending(1, 4),      // T4: 0pts (max 3pts < 4pts); if T1 wins, T1 has 4pts 1W
        ],
        team: 0,
        achievements: vec![1],
        places: 2,
        record: ScoreRecord {
            margin: 2,
            goals: 3,
        },
        complete: true,
        finishes: None,
    };
    let ans = answer(&req).expect("valid request");
    let loss_row = ans.lines[0]
        .rows
        .iter()
        .find(|r| r.own.contains(&vec![Played::AwayWin]))
        .expect("loss row");
    assert_eq!(loss_row.answer.kind, AnswerKind::Yes);
    assert_eq!(loss_row.answer.assumed.len(), 1);
    let assumed_tb = &loss_row.answer.assumed[0];
    assert_eq!(assumed_tb.rival, 1);
    assert!(assumed_tb.team_ahead);
    assert!(assumed_tb.past);
    assert_eq!(assumed_tb.tiebreak.level_gain(), 10);

    // Without a score record, no tiebreak is assumed.
    let mut no_record = req;
    no_record.record = ScoreRecord::default();
    let ans_no_rec = answer(&no_record).expect("valid request");
    for row in &ans_no_rec.lines[0].rows {
        assert_eq!(row.answer.assumed, []);
    }

    // Case 2: Team 0 leads Team 1 by only +2 GD (reachable within margin 2),
    // but 10 GF vs 1 GF. Finishing level on GD within record always puts Team 0
    // ahead (`one_way`), so `fewest_goals` records the 10 goals Team 1 would
    // need to pass Team 0 on goals scored when level on GD.
    let req_fewest = Request {
        deductions: vec![],
        teams: 4,
        matches: vec![
            played(0, 1, 1, 1), // T0: 1pt 0W 0GD 1GF; T1: 1pt 0W 0GD 1GF
            played(0, 2, 9, 7), // T0: 4pts 1W +2GD 10GF; T2: 0pts -2GD
            pending(0, 3),      // T3: 0pts (max 3pts < 4pts)
            pending(1, 2),      // if T1 wins, T1 has 4pts 1W
        ],
        team: 0,
        achievements: vec![1],
        places: 2,
        record: ScoreRecord {
            margin: 2,
            goals: 3,
        },
        complete: true,
        finishes: None,
    };
    let ans_fewest = answer(&req_fewest).expect("valid request");
    let loss_row = ans_fewest.lines[0]
        .rows
        .iter()
        .find(|r| r.own.contains(&vec![Played::AwayWin]))
        .expect("loss row");
    assert_eq!(loss_row.answer.kind, AnswerKind::Needs);
    let tb = loss_row.answer.rivals[0]
        .tiebreak
        .expect("tiebreak condition");
    assert_eq!(tb.level_gain(), 2);
    assert_eq!(tb.fewest_goals, 10);
    assert!(tb.undecided);
}

#[test]
fn multiway_tie_clears_head_to_head() {
    // Teams 0, 1, 2 all have 3 pts, 1 win, 0 GD, 1 GF.
    // 0 beat 1 (1-0), 1 beat 2 (1-0), 2 beat 0 (1-0).
    // Each plays a 0-point bottom team (3, 4, 5), so only Teams 1 and 2 can
    // reach Team 0's 4 points on a draw, and all three can finish level through
    // goals scored -> multiway = true -> head_to_head = 0.
    let req = Request {
        deductions: vec![],
        teams: 6,
        matches: vec![
            played(0, 1, 1, 0),
            played(1, 2, 1, 0),
            played(2, 0, 1, 0),
            pending(0, 3),
            pending(1, 4),
            pending(2, 5),
        ],
        team: 0,
        achievements: vec![1],
        places: 6,
        record: ScoreRecord::default(),
        complete: true,
        finishes: None,
    };
    let ans = answer(&req).expect("valid request");
    let draw_row = ans.lines[0]
        .rows
        .iter()
        .find(|r| r.own.contains(&vec![Played::Draw]))
        .expect("draw row");
    assert_eq!(draw_row.answer.kind, AnswerKind::Needs);
    assert_eq!(draw_row.answer.rivals.len(), 2);
    for rival in &draw_row.answer.rivals {
        let tb = rival.tiebreak.expect("tiebreak expected");
        assert_eq!(tb.head_to_head, 0);
        assert!(tb.undecided);
    }
}

#[test]
fn shared_single_match_and_assumed_result() {
    // Team 0 plays Team 1 directly in their only remaining match, and Team 2
    // has an assumed loss so Team 0 vs Team 1 is for 1st.
    let req = Request {
        deductions: vec![],
        teams: 4,
        matches: vec![
            played(0, 2, 2, 0), // T0: 3pts +2GD 2GF
            played(1, 3, 2, 0), // T1: 3pts +2GD 2GF
            played(2, 3, 1, 0), // T2: 3pts -1GD 1GF
            pending(0, 1),
            assumed(2, 3, Played::AwayWin),
        ],
        team: 0,
        achievements: vec![1],
        places: 2,
        record: ScoreRecord::default(),
        complete: true,
        finishes: Some(vec![
            FinishShare {
                place: 1,
                opponent: Some(2),
                own: vec![Played::HomeWin],
                share: 0.4,
            },
            FinishShare {
                place: 1,
                opponent: Some(1),
                own: vec![Played::Draw],
                share: 0.2,
            },
            FinishShare {
                place: 2,
                opponent: Some(3),
                own: vec![Played::AwayWin],
                share: 0.4,
            },
        ]),
    };
    let ans = answer(&req).expect("valid request");
    assert_eq!(ans.games, vec![3]);
    let shield = &ans.lines[0];
    assert!(shield.misses.is_some());
    assert!((shield.chance.unwrap() - 0.6).abs() < 1e-9);
    // First finish opponents sorted by share desc: team 2 (2/3), team 1 (1/3).
    let first = &ans.finishes[0];
    assert_eq!(first.place, 1);
    assert_eq!(first.opponents.len(), 2);
    assert_eq!(first.opponents[0].team, 2);
    assert!((first.opponents[0].share - (0.4 / 0.6)).abs() < 1e-9);
    assert_eq!(first.opponents[1].team, 1);
}

#[test]
fn invalid_requests_are_rejected() {
    let base = Request {
        deductions: vec![],
        teams: 2,
        matches: vec![pending(0, 1)],
        team: 0,
        achievements: vec![1],
        places: 2,
        record: ScoreRecord::default(),
        complete: false,
        finishes: None,
    };
    for mut bad in [
        Request {
            teams: 0,
            ..base.clone()
        },
        Request {
            team: 2,
            ..base.clone()
        },
        Request {
            places: 3,
            ..base.clone()
        },
        Request {
            achievements: vec![0],
            ..base.clone()
        },
        Request {
            places: 1,
            achievements: vec![2],
            finishes: Some(vec![]),
            ..base.clone()
        },
        Request {
            record: ScoreRecord {
                margin: -1,
                goals: 0,
            },
            ..base.clone()
        },
        Request {
            record: ScoreRecord {
                margin: 99,
                goals: 99,
            },
            ..base.clone()
        },
        Request {
            matches: vec![played(0, 0, 1, 0)],
            ..base.clone()
        },
        Request {
            matches: vec![played(0, 1, -1, 0)],
            ..base.clone()
        },
        Request {
            matches: vec![Match {
                home: 0,
                away: 1,
                score: Some([1, 0]),
                assumed: Some(Played::HomeWin),
            }],
            ..base.clone()
        },
        Request {
            matches: vec![pending(0, 1); 5], // > MAX_ANSWER_OWN_MATCHES (4)
            ..base.clone()
        },
    ] {
        assert!(answer(&bad).is_err(), "accepted invalid request: {bad:?}");
        bad.complete = true;
        assert!(answer(&bad).is_err(), "accepted invalid complete request");
    }
}

#[test]
fn invalid_finishes_are_rejected() {
    let base = Request {
        deductions: vec![],
        teams: 2,
        matches: vec![pending(0, 1)],
        team: 0,
        achievements: vec![1],
        places: 2,
        record: ScoreRecord::default(),
        complete: false,
        finishes: None,
    };
    for finishes in [
        vec![FinishShare {
            place: 1,
            opponent: None,
            own: vec![Played::HomeWin],
            share: f64::NAN,
        }],
        vec![FinishShare {
            place: 1,
            opponent: Some(99),
            own: vec![Played::HomeWin],
            share: 0.5,
        }],
        vec![FinishShare {
            place: 1,
            opponent: Some(0), // target team itself
            own: vec![Played::HomeWin],
            share: 0.5,
        }],
        vec![FinishShare {
            place: 1,
            opponent: Some(1),
            own: vec![], // expected 1 own result
            share: 0.5,
        }],
        vec![FinishShare {
            place: 1,
            opponent: Some(1),
            own: vec![Played::HomeWin, Played::Draw], // expected 1 own result
            share: 0.5,
        }],
        vec![FinishShare {
            place: 3, // out of range for 2 teams
            opponent: None,
            own: vec![Played::HomeWin],
            share: 0.5,
        }],
    ] {
        let bad = Request {
            finishes: Some(finishes),
            ..base.clone()
        };
        assert!(answer(&bad).is_err(), "accepted invalid finish: {bad:?}");
    }
}

#[test]
fn odd_gd_gap_head_to_head_only_cannot_finish_level_on_gd() {
    // Target (0) starts on 6 pts, +3 GD (odd), 1 win, 3 GF.
    // Rival (1) starts on 3 pts, 0 GD, 0 wins, 8 GF (more goals than target).
    // Their only remaining match is against each other: if rival wins, both
    // finish on 6 pts and 1 win, and every margin m moves GD by 2m (even), so
    // level-on-GD is unreachable.
    let req = Request {
        deductions: vec![],
        teams: 3,
        team: 0,
        places: 1,
        achievements: vec![1],
        record: ScoreRecord {
            margin: 6,
            goals: 6,
        },
        complete: false,
        matches: vec![
            played(0, 2, 3, 0), // team 0: 3 pts, +3 GD, 1 win, 3 GF
            played(0, 2, 0, 0), // team 0: 4 pts
            played(0, 2, 0, 0), // team 0: 5 pts
            played(1, 2, 4, 4), // team 1: 1 pt,  0 GD, 0 wins, 4 GF
            played(1, 2, 4, 4), // team 1: 2 pts, 0 GD, 0 wins, 8 GF
            played(0, 1, 0, 0), // team 0: 6 pts, team 1: 3 pts
            pending(0, 1),      // H2H only: rival win ties on 6 pts & 1 win
        ],
        finishes: None,
    };
    let ans = answer(&req).expect("answers");
    let loss_row = ans.lines[0]
        .rows
        .iter()
        .find(|r| r.own.contains(&vec![Played::AwayWin]))
        .expect("loss row");
    assert_eq!(loss_row.answer.kind, AnswerKind::Needs);
    let rival = loss_row.answer.rivals.first().expect("rival tiebreak");
    let tb = rival.tiebreak.expect("tiebreak detail");
    assert_eq!(tb.rule, LevelRule::NeverLevel);
    assert!(!tb.undecided);
}

#[test]
fn rejects_oversized_completed_scores() {
    let req = Request {
        deductions: vec![],
        teams: 2,
        team: 0,
        places: 1,
        achievements: vec![1],
        record: ScoreRecord::default(),
        complete: false,
        matches: vec![played(0, 1, 10_000, 0)],
        finishes: None,
    };
    assert!(answer(&req).is_err());
}
