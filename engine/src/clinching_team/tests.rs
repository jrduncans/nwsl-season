use crate::clinching::Played;
use crate::clinching_answers::{
    Answer as EngineAnswer, AnswerKind, AnswerRow, LevelRule, Match as Game, Request as Question,
    RivalLimit, ScoreRecord, SingleMatch, Tiebreak, answer,
};
use crate::forecast::{Forecast, Seeding, TeamForecast};
use crate::web::{Assumed, Fixture, Match, Team};

use super::parts::{chance_text, likelihood_text, parts_text};
use super::words::{
    clinch_words, clinching_answer_row, finish_words, merged_match_rows, own_result_parts,
    rival_limit_parts,
};
use super::{Achievement, Answer, Data, ForecastData, Request, draw, draw_baseline};

fn sample_teams() -> Vec<Team> {
    [
        ("c", "Chicago", "CHI"),
        ("k", "Kansas City", "KC"),
        ("l", "Angel City", "LA"),
        ("w", "Washington", "WAS"),
    ]
    .into_iter()
    .map(|(id, name, code)| Team {
        id: id.into(),
        name: name.into(),
        code: code.into(),
        logo: format!("/static/logos/{id}.png"),
    })
    .collect()
}

// Team indices: 0=CHI(c), 1=KC(k), 2=LA(l), 3=WAS(w).
// Matches in kickoff order: 0=cl (CHI vs LA), 1=kw (KC vs WAS), 2=lk (LA vs KC), 3=wc (WAS vs CHI).
fn sample_matches() -> Vec<Match> {
    [("cl", 0, 2), ("kw", 1, 3), ("lk", 2, 1), ("wc", 3, 0)]
        .into_iter()
        .map(|(id, home, away)| Match {
            id: id.into(),
            home,
            away,
            score: None,
        })
        .collect()
}

fn tb_single(gain: i32, own: i32, rival: i32, shared: bool) -> Tiebreak {
    Tiebreak {
        gain,
        team_goal_difference: 0,
        rival_goal_difference: 0,
        team_goals: 0,
        rival_goals: 0,
        rule: LevelRule::Wins,
        undecided: false,
        head_to_head: 0,
        goals_only: false,
        fewest_goals: 0,
        single: Some(SingleMatch { shared, own, rival }),
    }
}

fn tb_many(gain: i32) -> Tiebreak {
    Tiebreak {
        gain,
        team_goal_difference: 0,
        rival_goal_difference: 0,
        team_goals: 0,
        rival_goals: 0,
        rule: LevelRule::Wins,
        undecided: false,
        head_to_head: 0,
        goals_only: false,
        fewest_goals: 0,
        single: None,
    }
}

fn tb_goals(lead: i32) -> Tiebreak {
    Tiebreak {
        gain: 0,
        team_goal_difference: 0,
        rival_goal_difference: 0,
        team_goals: 40 + lead,
        rival_goals: 40,
        rule: LevelRule::Goals,
        undecided: false,
        head_to_head: 0,
        goals_only: true,
        fewest_goals: 0,
        single: Some(SingleMatch {
            shared: false,
            own: 0,
            rival: 0,
        }),
    }
}

fn check_limits(cases: &[(RivalLimit, &str)]) {
    let teams = sample_teams();
    let matches = sample_matches();
    for (limit, want) in cases {
        let got = parts_text(&rival_limit_parts(limit, 1, &teams, &matches));
        assert_eq!(got, *want, "limit = {limit:?}");
    }
}

#[test]
fn single_match_rival_limit_sentences() {
    let lim =
        |games: Vec<usize>, ahead: bool, points: i32, tiebreak: Option<Tiebreak>| RivalLimit {
            rival: 3,
            games,
            ahead,
            points,
            tiebreak,
        };
    let one = vec![3]; // wc
    check_limits(&[
        (lim(one.clone(), false, 0, None), "WAS loses vs CHI"),
        (
            lim(one.clone(), false, 1, None),
            "WAS draws or loses vs CHI",
        ),
        (lim(one.clone(), true, 1, None), "WAS wins or draws vs CHI"),
        (lim(one.clone(), true, 3, None), "WAS wins vs CHI"),
        (
            lim(one.clone(), false, 0, Some(tb_single(-7, 1, -1, false))),
            "WAS loses vs CHI, and its margin and KC’s add up to 7 or more",
        ),
        (
            lim(one.clone(), false, 3, Some(tb_single(6, -1, 1, false))),
            "If WAS wins vs CHI, its margin and KC’s add up to 6 or less",
        ),
        (
            lim(one.clone(), false, 3, Some(tb_single(2, -1, 1, false))),
            "If WAS wins vs CHI, both matches are decided by one goal",
        ),
        (
            lim(one.clone(), false, 3, Some(tb_single(4, 0, 1, false))),
            "If WAS wins vs CHI, it wins by 4 or less",
        ),
        (
            lim(one.clone(), false, 3, Some(tb_single(0, 1, 1, false))),
            "If WAS wins vs CHI, KC wins by at least as much as WAS",
        ),
        (
            lim(one.clone(), false, 3, Some(tb_single(-1, 1, 1, false))),
            "If WAS wins vs CHI, KC wins by more than WAS",
        ),
        (
            lim(one.clone(), false, 3, Some(tb_single(-3, 1, 1, false))),
            "If WAS wins vs CHI, KC wins by at least 3 more goals than WAS",
        ),
        (
            lim(one.clone(), false, 3, Some(tb_single(2, 1, 1, false))),
            "If WAS wins vs CHI, it wins by at most 2 goals more than KC",
        ),
        (
            lim(one.clone(), false, 1, Some(tb_single(-2, 1, 0, false))),
            "WAS loses vs CHI, or draws but KC wins by 2 or more",
        ),
        (
            lim(one.clone(), false, 1, Some(tb_single(3, -1, 0, false))),
            "WAS loses vs CHI, or draws but KC loses by 3 or less",
        ),
        (
            lim(one.clone(), true, 1, Some(tb_single(3, -1, 0, false))),
            "WAS wins vs CHI, or draws and KC loses by 4 or more",
        ),
        (
            lim(one.clone(), true, 0, Some(tb_single(-3, 0, -1, false))),
            "If WAS loses vs CHI, it loses by 2 or less",
        ),
        (
            lim(one.clone(), false, 0, Some(tb_single(1, -1, -1, false))),
            "WAS loses vs CHI, and KC loses by at most 1 goal more than WAS",
        ),
        (
            lim(one.clone(), false, 1, Some(tb_goals(2))),
            "WAS loses vs CHI, or draws but doesn’t outscore KC by 2 or more",
        ),
        (
            lim(one, false, 1, Some(tb_goals(-1))),
            "WAS loses vs CHI, or draws but KC outscores WAS by 2 or more",
        ),
        (
            lim(vec![], false, 0, Some(tb_single(7, -1, 1, true))),
            "KC loses by 3 or less",
        ),
        (
            lim(vec![], false, 0, Some(tb_single(-7, 1, -1, true))),
            "KC wins by 4 or more",
        ),
    ]);
}

#[test]
fn multi_match_rival_limit_sentences() {
    let lim = |ahead: bool, points: i32, tiebreak: Option<Tiebreak>| RivalLimit {
        rival: 0,
        games: vec![0, 3], // cl, wc in kickoff order
        ahead,
        points,
        tiebreak,
    };
    check_limits(&[
        (
            lim(false, 0, None),
            "CHI loses both matches (vs LA, at WAS)",
        ),
        (
            lim(false, 1, None),
            "CHI earns at most 1 point (vs LA, at WAS)",
        ),
        (
            lim(false, 4, None),
            "CHI doesn’t win both matches (vs LA, at WAS)",
        ),
        (
            lim(false, 4, Some(tb_many(5))),
            "CHI earns at most 3 points (vs LA, at WAS), or earns 4 but gains 5 or less on KC in goal difference",
        ),
        (
            lim(false, 1, Some(tb_many(5))),
            "CHI loses both matches (vs LA, at WAS), or earns 1 but gains 5 or less on KC in goal difference",
        ),
        (
            lim(false, 6, Some(tb_many(6))),
            "CHI doesn’t win both (vs LA, at WAS), or does but gains 6 or less on KC in goal difference",
        ),
        (
            lim(false, 0, Some(tb_many(1))),
            "CHI loses both (vs LA, at WAS), and gains 1 or less on KC in goal difference",
        ),
        (
            lim(false, 6, Some(tb_many(-3))),
            "CHI doesn’t win both (vs LA, at WAS), or does but KC gains 3 or more on CHI in goal difference",
        ),
        (
            lim(true, 4, Some(tb_many(5))),
            "CHI wins both matches (vs LA, at WAS), or earns 4 and gains 6 or more on KC in goal difference",
        ),
        (
            lim(true, 6, Some(tb_many(-1))),
            "CHI wins both (vs LA, at WAS), and KC gains nothing on CHI in goal difference",
        ),
        (
            lim(true, 4, None),
            "CHI earns at least 4 points (vs LA, at WAS)",
        ),
        (lim(true, 6, None), "CHI wins both matches (vs LA, at WAS)"),
    ]);
}

fn check_rows(cases: &[(AnswerRow, super::words::AnswerWords, &str, &str, &[&str])]) {
    let teams = sample_teams();
    let matches = sample_matches();
    let own_games = vec![1, 2]; // kw, lk
    for (row, words, want_own, want_result, want_needs) in cases {
        let view = clinching_answer_row(1, &own_games, row, words, &teams, &matches);
        let got_needs: Vec<_> = view.needs.iter().map(|n| parts_text(n)).collect();
        assert_eq!(parts_text(&view.own), *want_own);
        assert_eq!(view.result, *want_result);
        assert_eq!(got_needs, *want_needs);
    }
}

fn mk_row(answer: EngineAnswer, own: Vec<Vec<Played>>) -> AnswerRow {
    AnswerRow {
        own,
        chance: Some(0.2),
        answer,
    }
}

fn plain_ans(kind: AnswerKind, matter: usize) -> EngineAnswer {
    EngineAnswer {
        kind,
        need: 0,
        rivals: vec![],
        matter,
        assumed: vec![],
    }
}

fn needs_ans(need: usize, rivals: Vec<RivalLimit>) -> EngineAnswer {
    EngineAnswer {
        kind: AnswerKind::Needs,
        need,
        rivals,
        matter: 0,
        assumed: vec![],
    }
}

#[test]
fn answer_row_sentences() {
    let lim = |rival: usize, game: usize, points: i32| RivalLimit {
        rival,
        games: vec![game],
        ahead: false,
        points,
        tiebreak: None,
    };
    let limits = vec![lim(3, 3, 1), lim(0, 3, 1), lim(2, 0, 0)];
    let wb = vec![vec![Played::HomeWin, Played::AwayWin]];
    let all_three = &[
        "WAS draws or loses vs CHI",
        "CHI draws or loses at WAS",
        "LA loses at CHI",
    ][..];
    check_rows(&[
        (
            mk_row(plain_ans(AnswerKind::Yes, 0), wb.clone()),
            clinch_words(),
            "Win both (vs WAS, at LA)",
            "Clinches",
            &[],
        ),
        (
            mk_row(
                plain_ans(AnswerKind::No, 0),
                vec![
                    vec![Played::HomeWin, Played::Draw],
                    vec![Played::Draw, Played::AwayWin],
                ],
            ),
            clinch_words(),
            "Win one, draw one (vs WAS, at LA)",
            "Misses out",
            &[],
        ),
        (
            mk_row(
                plain_ans(AnswerKind::No, 0),
                vec![vec![Played::HomeWin, Played::HomeWin]],
            ),
            finish_words(4),
            "Win vs WAS, lose at LA",
            "Can’t finish 4th",
            &[],
        ),
        (
            mk_row(
                plain_ans(AnswerKind::Many, 5),
                vec![vec![Played::Draw, Played::Draw]],
            ),
            clinch_words(),
            "Draw both (vs WAS, at LA)",
            "20% chance; depends on results for 5 teams",
            &[],
        ),
        (
            mk_row(needs_ans(1, vec![limits[2].clone()]), wb.clone()),
            finish_words(3),
            "Win both (vs WAS, at LA)",
            "Finishes 3rd if",
            &["LA loses at CHI"],
        ),
        (
            mk_row(needs_ans(3, limits.clone()), wb.clone()),
            clinch_words(),
            "Win both (vs WAS, at LA)",
            "Clinches if all of",
            all_three,
        ),
        (
            mk_row(needs_ans(1, limits.clone()), wb.clone()),
            clinch_words(),
            "Win both (vs WAS, at LA)",
            "Clinches if any of",
            all_three,
        ),
        (
            mk_row(needs_ans(2, limits.clone()), wb.clone()),
            clinch_words(),
            "Win both (vs WAS, at LA)",
            "Clinches if at least 2 of",
            all_three,
        ),
        (
            mk_row(needs_ans(2, limits[..2].to_vec()), wb),
            clinch_words(),
            "Win both (vs WAS, at LA)",
            "Clinches if",
            &["WAS draws vs CHI"],
        ),
    ]);
}

#[test]
fn merged_single_match_rows() {
    let teams = sample_teams();
    let matches = sample_matches();
    let mk = |kind: AnswerKind, outcome: Played| AnswerRow {
        own: vec![vec![outcome]],
        chance: Some(0.2),
        answer: EngineAnswer {
            kind,
            need: 0,
            rivals: vec![],
            matter: 0,
            assumed: vec![],
        },
    };
    let last = vec![2]; // lk
    let rows = merged_match_rows(
        &last,
        &[
            mk(AnswerKind::Yes, Played::AwayWin),
            mk(AnswerKind::Yes, Played::Draw),
            mk(AnswerKind::No, Played::HomeWin),
        ],
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(
        parts_text(&own_result_parts(1, &last, &rows[0].own, &teams, &matches)),
        "Win or draw at LA"
    );
}

/// Three draws earn as much as a win and two losses, so they can share a row.
#[test]
fn a_row_of_three_matches_names_every_way_to_earn_its_points() {
    let teams = sample_teams();
    // Kansas City's three matches left, against the leader first.
    let mut matches: Vec<Match> = [("ck", 0, 1), ("kl", 1, 2), ("wk", 3, 1)]
        .into_iter()
        .map(|(id, home, away)| Match {
            id: id.into(),
            home,
            away,
            score: None,
        })
        .collect();
    matches.push(Match {
        id: "cl".into(),
        home: 0,
        away: 2,
        score: Some([3, 0]),
    });
    let answers = answer(&Question {
        deductions: vec![],
        teams: teams.len(),
        matches: matches
            .iter()
            .map(|m| Game {
                home: m.home,
                away: m.away,
                score: m.score,
                assumed: None,
            })
            .collect(),
        team: 1,
        achievements: vec![1],
        places: 0,
        record: ScoreRecord::default(),
        complete: false,
        finishes: None,
    })
    .unwrap();
    // A win over Chicago can bring them level, and three draws can't.
    let rows = &answers.lines[0].rows;
    let row = rows.iter().find(|row| row.own[0] == [Played::Draw; 3]);
    let row = row.expect("three draws start a row");
    assert_eq!(row.own.len(), 3);
    assert_eq!(
        parts_text(&own_result_parts(
            1,
            &answers.games,
            &row.own,
            &teams,
            &matches
        )),
        "Draw at CHI, draw vs LA, draw at WAS; or lose at CHI, win vs LA, lose at WAS; \
         or lose at CHI, lose vs LA, win at WAS"
    );
}

#[test]
fn a_possible_finish_is_never_0_percent() {
    let texts = [0.0049, 0.005, 0.0051, 0.015, 0.994, 0.995].map(|p| likelihood_text(p, false));
    assert_eq!(texts, ["<1%", "1%", "1%", "2%", "99%", ">99%"]);
    assert_eq!(chance_text(Some(100.0 / 20_000.0)), "1%");
}

fn dummy_team_forecast() -> TeamForecast {
    TeamForecast {
        expected_points: 0.0,
        points_range: [0, 0],
        points: vec![],
        expected_position: 1.0,
        position_range: [1, 1],
        positions: vec![1.0, 0.0, 0.0, 0.0],
        shield: 1.0,
        top_four: 1.0,
        playoffs: 1.0,
        reach: vec![],
        lose: vec![],
        miss: 0.0,
        champion: 0.0,
        settled: None,
    }
}

fn opposite_order_data() -> Data {
    let teams: Vec<Team> = ["Alpha", "Bravo", "Charlie", "Delta"]
        .into_iter()
        .map(|name| Team {
            id: name.to_lowercase(),
            name: name.into(),
            code: name[..3].to_uppercase(),
            logo: String::new(),
        })
        .collect();
    Data {
        deductions: vec![],
        season: "2026".into(),
        playoff_places: 2,
        achievements: vec![
            Achievement {
                id: "shield".into(),
                top_k: 1,
            },
            Achievement {
                id: "playoffs".into(),
                top_k: 2,
            },
        ],
        seed_pairs: vec![[1, 2]],
        record: ScoreRecord::default(),
        complete: false,
        teams,
        matches: vec![
            Match {
                id: "c1".into(),
                home: 0,
                away: 3,
                score: Some([1, 0]),
            },
            Match {
                id: "c2".into(),
                home: 0,
                away: 1,
                score: Some([0, 0]),
            },
            Match {
                id: "c3".into(),
                home: 1,
                away: 2,
                score: Some([1, 1]),
            },
            Match {
                id: "c4".into(),
                home: 1,
                away: 3,
                score: Some([1, 0]),
            },
            Match {
                id: "c5".into(),
                home: 2,
                away: 3,
                score: Some([1, 0]),
            },
            Match {
                id: "c6".into(),
                home: 2,
                away: 3,
                score: Some([0, 0]),
            },
            // Pending matches in ID order ("m_a" < "m_b"), OPPOSITE to kickoff order!
            Match {
                id: "m_a".into(),
                home: 0,
                away: 2,
                score: None,
            }, // index 6, Nov 1
            Match {
                id: "m_b".into(),
                home: 0,
                away: 3,
                score: None,
            }, // index 7, Oct 24
        ],
        fixtures: vec![
            Fixture {
                at: 7,
                kickoff: "Sat Oct 24, 7:00 PM UTC".into(),
                kickoff_utc: "2026-10-24T19:00:00Z".into(),
                matchday: None,
            },
            Fixture {
                at: 6,
                kickoff: "Sun Nov 1, 7:00 PM UTC".into(),
                kickoff_utc: "2026-11-01T19:00:00Z".into(),
                matchday: None,
            },
        ],
        forecast: Some(ForecastData {
            spread: vec![],
            model_name: "Test".into(),
            iterations: 100,
            seed: 1,
            expected: vec![[1.5, 1.0], [1.5, 1.0]],
        }),
    }
}

/// Converts between `Data::matches` (ID order, used by `forecast.seedings[].own`
/// including assumed matches) and `Data::fixtures` (kickoff order, used by
/// `clinching_answers` excluding assumed matches).
#[test]
fn converts_opposite_id_and_kickoff_match_orders() {
    let data = opposite_order_data();
    let seeding = |seed: usize, opp: usize, own: Vec<Played>, chance: f64| Seeding {
        team: 0,
        seed,
        opponent: Some(opp),
        own,
        chance,
    };

    // 1. No assumptions: forecast own is [m_a, m_b]; kickoff own is [m_b, m_a].
    let base_fc = Forecast {
        teams: vec![dummy_team_forecast(); 4],
        slots: vec![],
        seedings: vec![
            seeding(1, 1, vec![Played::HomeWin, Played::AwayWin], 0.45),
            seeding(2, 2, vec![Played::HomeWin, Played::AwayWin], 0.05),
            seeding(1, 1, vec![Played::AwayWin, Played::HomeWin], 0.10),
            seeding(2, 2, vec![Played::AwayWin, Played::HomeWin], 0.40),
        ],
    };
    let ans =
        super::solve_answers(&data, 0, &Assumed::new(), Some(&base_fc.seedings)).expect("solve");
    assert_eq!(ans.games, vec![7, 6]);
    let find_chance = |rows: &[AnswerRow], combo: Vec<Played>| {
        rows.iter()
            .find(|r| r.own.contains(&combo))
            .unwrap()
            .chance
            .unwrap()
    };
    // Kickoff [AwayWin (m_b), HomeWin (m_a)] matches forecast [HomeWin (m_a), AwayWin (m_b)] -> 90%.
    assert!(
        (find_chance(&ans.lines[0].rows, vec![Played::AwayWin, Played::HomeWin]) - 0.90).abs()
            < 1e-9
    );
    assert!(
        (find_chance(&ans.lines[0].rows, vec![Played::HomeWin, Played::AwayWin]) - 0.20).abs()
            < 1e-9
    );

    // 2. Assume m_b (index 7, kicks off first): only m_a (index 6, pos 0 in seeding.own) stays.
    let mut assume_first_kickoff = Assumed::new();
    assume_first_kickoff.insert(7, Played::AwayWin);
    let first_fc = Forecast {
        teams: vec![dummy_team_forecast(); 4],
        slots: vec![],
        seedings: vec![
            seeding(1, 1, vec![Played::HomeWin, Played::AwayWin], 0.75),
            seeding(2, 2, vec![Played::HomeWin, Played::AwayWin], 0.25),
        ],
    };
    let first_ans = super::solve_answers(&data, 0, &assume_first_kickoff, Some(&first_fc.seedings))
        .expect("solve first");
    assert_eq!(first_ans.games, vec![6]);
    assert!((find_chance(&first_ans.lines[0].rows, vec![Played::HomeWin]) - 0.75).abs() < 1e-9);

    // 3. Assume m_a (index 6, kicks off second): only m_b (index 7, pos 1 in seeding.own) stays.
    let mut assume_second_kickoff = Assumed::new();
    assume_second_kickoff.insert(6, Played::HomeWin);
    let second_fc = Forecast {
        teams: vec![dummy_team_forecast(); 4],
        slots: vec![],
        seedings: vec![
            seeding(1, 1, vec![Played::HomeWin, Played::Draw], 0.60),
            seeding(2, 2, vec![Played::HomeWin, Played::Draw], 0.40),
        ],
    };
    let second_ans =
        super::solve_answers(&data, 0, &assume_second_kickoff, Some(&second_fc.seedings))
            .expect("solve second");
    assert_eq!(second_ans.games, vec![7]);
    assert!((find_chance(&second_ans.lines[0].rows, vec![Played::Draw]) - 0.60).abs() < 1e-9);
}

/// A page drawn with the shared baseline forecast is the page drawn with the one
/// that the engine runs itself.
#[test]
fn the_baseline_forecast_draws_the_same_page() {
    let data = opposite_order_data();
    let baseline = data.baseline_forecast().expect("forecast");
    assert!(baseline.is_some());
    let request = Request {
        data: data.clone(),
        team: "alpha".into(),
        assumed: vec![],
    };
    let Answer::Html(page) = draw(&request).expect("draw") else {
        panic!("refused");
    };
    assert!(page.contains("Test forecast"), "{page}");
    let shared = draw_baseline(&data, "alpha", baseline.as_ref());
    assert_eq!(shared.expect("draw"), page);

    let without = Data {
        forecast: None,
        ..data.clone()
    };
    assert!(without.baseline_forecast().expect("no forecast").is_none());
    assert!(draw_baseline(&without, "alpha", None).is_ok());
    assert!(draw_baseline(&without, "alpha", baseline.as_ref()).is_err());
    assert!(draw_baseline(&data, "alpha", None).is_err());
}

#[test]
fn no_forecast_still_shows_seed_pair_matchups_and_escape_names() {
    let mut teams = sample_teams();
    teams[0].name = r#"<script>"CHI"</script>"#.into();
    let data = Data {
        deductions: vec![],
        season: "2026".into(),
        playoff_places: 2,
        achievements: vec![
            Achievement {
                id: "shield".into(),
                top_k: 1,
            },
            Achievement {
                id: "playoffs".into(),
                top_k: 2,
            },
        ],
        seed_pairs: vec![[1, 2]],
        record: ScoreRecord::default(),
        complete: true,
        teams,
        matches: vec![
            Match {
                id: "m1".into(),
                home: 0,
                away: 1,
                score: None,
            },
            Match {
                id: "m2".into(),
                home: 2,
                away: 3,
                score: None,
            },
        ],
        fixtures: vec![
            Fixture {
                at: 0,
                kickoff: "Sat".into(),
                kickoff_utc: "2026-11-01T20:00:00Z".into(),
                matchday: None,
            },
            Fixture {
                at: 1,
                kickoff: "Sat".into(),
                kickoff_utc: "2026-11-01T20:00:00Z".into(),
                matchday: None,
            },
        ],
        forecast: None,
    };
    let Answer::Html(html) = draw(&Request {
        data: data.clone(),
        team: "c".into(),
        assumed: vec![],
    })
    .expect("draw without forecast") else {
        panic!("expected HTML");
    };
    assert!(
        html.contains("Hosts 2nd"),
        "missing seed-pair matchup: {html}"
    );
    assert!(html.contains("Chances are unavailable right now."));
    assert!(!html.contains("<script>"), "unescaped team name: {html}");

    let Answer::Refused(why) = draw(&Request {
        data,
        team: "c".into(),
        assumed: vec!["missing:h".into()],
    })
    .expect("refuse stale") else {
        panic!("expected Refused");
    };
    assert!(why.contains("out of date"), "refusal = {why:?}");
}

#[test]
fn odd_gd_gap_head_to_head_only_omits_if_they_finish_level_sentence() {
    // Team 0 (6 pts, +3 GD, 1 win, 3 GF) vs Team 1 (3 pts, 0 GD, 0 wins, 8 GF)
    // with only their head-to-head match remaining: Team 1 has scored more goals,
    // and an odd GD gap can never finish level, so the math explanation must
    // not claim "If they finish level, ... has scored more goals."
    let mk_team = |id: &str, name: &str, code: &str| Team {
        id: id.into(),
        name: name.into(),
        code: code.into(),
        logo: String::new(),
    };
    let mk_match = |id: &str, home, away, score| Match {
        id: id.into(),
        home,
        away,
        score,
    };
    let data = Data {
        deductions: vec![],
        season: "2026".into(),
        playoff_places: 1,
        achievements: vec![Achievement {
            id: "shield".into(),
            top_k: 1,
        }],
        seed_pairs: vec![],
        record: ScoreRecord {
            margin: 6,
            goals: 6,
        },
        complete: true,
        teams: vec![
            mk_team("t0", "Zero FC", "ZRO"),
            mk_team("t1", "One SC", "ONE"),
            mk_team("t2", "Two United", "TWO"),
        ],
        matches: vec![
            mk_match("m0", 0, 2, Some([3, 0])),
            mk_match("m1", 0, 2, Some([0, 0])),
            mk_match("m2", 0, 2, Some([0, 0])),
            mk_match("m3", 1, 2, Some([4, 4])),
            mk_match("m4", 1, 2, Some([4, 4])),
            mk_match("m5", 0, 1, Some([0, 0])),
            mk_match("m6", 0, 1, None),
        ],
        fixtures: vec![Fixture {
            at: 6,
            kickoff: "Sun".into(),
            kickoff_utc: "2026-11-01T20:00:00Z".into(),
            matchday: None,
        }],
        forecast: None,
    };
    let Answer::Html(html) = draw(&Request {
        data,
        team: "t0".into(),
        assumed: vec![],
    })
    .expect("draw") else {
        panic!("expected HTML");
    };
    assert!(
        !html.contains("If they finish level"),
        "should omit impossible level-GD sentence: {html}"
    );
    assert!(
        !html.contains("has scored more goals"),
        "should not make false goals-scored claim: {html}"
    );
}
