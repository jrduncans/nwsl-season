//! `nwsl-publisher evaluate` agrees with Go's `cmd/backtest`, and refuses records that
//! aren't good enough.

use std::process::Command;

use nwsl_publisher::catalog::{self, Catalog, Kind, League, Outcome, Size, Stage};
use nwsl_publisher::evaluate::report::{Report, Status as Finished};
use nwsl_publisher::evaluate::trial::{Standing, Trial};
use nwsl_publisher::evaluate::{Protocol, evaluate, list};
use nwsl_publisher::records::{Folder, Match, Penalty, Stage as Record, Status, Team, Xg};
use tempfile::TempDir;

const TEAMS: [&str; 5] = ["ash", "birch", "cedar", "dogwood", "elm"];
const SEASONS: [&str; 3] = ["2025", "2024", "2023"];

const fn stage(season: &'static str) -> Stage {
    Stage {
        season,
        kind: Kind::RegularSeason,
        size: Size::Matches(20),
        league: Some(League {
            outcomes: &[Outcome {
                label: "Playoffs",
                phrase: "a playoff spot",
                places: 2,
            }],
            deductions: &[],
        }),
    }
}
static STAGES: [Stage; 3] = [stage(SEASONS[0]), stage(SEASONS[1]), stage(SEASONS[2])];

/// Three made-up seasons of five teams, who play each other twice. In each, some
/// matches share a day, one was abandoned, one has no xG, and one's xG isn't split.
fn made_up() -> Vec<Record> {
    let record = |(nth, season): (u32, &&str)| {
        let pairs = (0..5).flat_map(|gap| (0..5).map(move |home| (home, (home + gap) % 5)));
        let pairs = pairs.filter(|(home, away)| home != away);
        // Matches are in order of kickoff, and IDs aren't.
        let matches = pairs.zip(0_u32..).map(|((home, away), at)| {
            let number = 20 * nth + at;
            let all = [89, 53].map(|step| f64::from(number * step % 211) / 97.0);
            Match {
                id: format!("{season}-{:02}", at * 7 % 20),
                kickoff: format!(
                    "{season}-04-{:02}T{:02}:30:00Z",
                    1 + at / 2 * 3,
                    12 + at % 2 * 8
                )
                .parse()
                .unwrap(),
                matchday: None,
                home: TEAMS[home].into(),
                away: TEAMS[away].into(),
                stadium: None,
                status: if at == 4 {
                    Status::Abandoned
                } else {
                    Status::FullTime
                },
                score: (at != 4).then_some([number * 7 % 4, number * 5 % 3]),
                minutes: None,
                knockout: None,
                extra_time: None,
                penalties: None,
                shootout: None,
                asa_updated: None,
                xg: (at != 4 && (nth, at) != (1, 9)).then(|| Xg {
                    all,
                    points: None,
                    penalty: (at != 6).then(|| Penalty {
                        xg: all.map(|xg| if at % 3 == 0 { xg / 3.0 } else { 0.0 }),
                        goals: [0, 0],
                    }),
                }),
            }
        });
        Record {
            changed: "2025-05-01T00:00:00Z".parse().unwrap(),
            matches: matches.collect(),
        }
    };
    (0..).zip(&SEASONS).map(record).collect()
}

fn save(records: &[Record]) -> (TempDir, Folder) {
    let directory = TempDir::new().unwrap();
    let folder = Folder::new(directory.path());
    let team = |id: &str| Team {
        name: id.into(),
        short_name: id.into(),
        code: id.into(),
    };
    let teams = TEAMS.into_iter().chain(["fir"]);
    let teams: Vec<_> = teams.map(|id| (id.to_owned(), team(id))).collect();
    folder.save_teams(&teams.into_iter().collect()).unwrap();
    for (stage, record) in STAGES.iter().zip(records) {
        folder.save_stage(stage, record).unwrap();
    }
    (directory, folder)
}

/// 2024 for development, and the others held out.
fn protocol() -> Protocol {
    Protocol {
        seasons: list("2023,2024,2025").unwrap(),
        development: list("2024").unwrap(),
        held_out: list("2023,2025").unwrap(),
        iterations: 200,
        bootstrap_resamples: 100,
        ..Protocol::default()
    }
}

fn run(records: &[Record], protocol: &Protocol) -> Result<Report, String> {
    let (_directory, folder) = save(records);
    let now = "2026-01-01T00:00:00Z".parse().unwrap();
    evaluate(
        &folder,
        Catalog::new(&STAGES).with_current("2026"),
        protocol,
        now,
        None,
    )
}

/// Go's answers for these seasons, recorded from commit 57bca1f on ARM. They can't be
/// recorded again, because Go's evaluation is gone, so never edit them to make a test
/// pass.
///
/// For each model, over every season: its match log loss, playoff Brier score, and
/// points CRPS, then the top of the range for how much worse its points CRPS was than
/// the incumbent's in the final test.
#[test]
#[allow(clippy::unreadable_literal, reason = "as Go writes them")]
fn the_results_match_go() {
    let go = [
        (
            "straight-line-pace-v1",
            [
                1.110445867716312,
                0.2734053333333333,
                1.6866211666666664,
                0.26837300000000003,
            ],
        ),
        (
            "results-poisson-home-two-seasons-v1",
            [
                1.0382072506499578,
                0.27128541666666667,
                1.669785833333333,
                0.30527999999999994,
            ],
        ),
        (
            "xg-poisson-recent-form-v1",
            [
                1.0244084264912847,
                0.24650549999999985,
                1.5050031666666668,
                0.04910750000000012,
            ],
        ),
        (
            "xg-poisson-schedule-load-v1",
            [1.0252984429442469, 0.24998975, 1.5098651666666667, 0.0],
        ),
    ];
    let report = run(&made_up(), &protocol()).unwrap();
    let ours = report.models.iter().map(|model| {
        let metrics = &model.windows["all"].metrics;
        let mut comparisons = report.comparisons.iter();
        let comparison = comparisons.find(|comparison| comparison.candidate == model.id);
        let scores = [
            metrics.match_log_loss.mean,
            metrics.playoff_brier.mean,
            metrics.points_crps.mean,
            comparison.map_or(0.0, |comparison| comparison.metrics["points_crps"].high),
        ];
        (model.id.as_str(), scores)
    });
    // Only the simulated scores depend on the random numbers, which aren't Go's.
    let tolerances = [1e-12, 0.01, 0.05, 0.05];
    assert_eq!(report.models.len(), go.len());
    for ((id, ours), (go_id, go)) in ours.zip(go) {
        assert_eq!(id, go_id);
        for ((ours, go), tolerance) in ours.into_iter().zip(go).zip(tolerances) {
            assert!((ours - go).abs() < tolerance, "{id}: {ours} and {go}");
        }
    }
    assert_eq!(report.status, Finished::Complete);
    assert_eq!(report.problems(), Vec::<String>::new());
}

#[test]
fn only_the_seasons_asked_for_are_scored() {
    let mut protocol = protocol();
    protocol.score_seasons = list("2024").unwrap();
    let report = run(&made_up(), &protocol).unwrap();
    for model in &report.models {
        let matches = |window| model.windows[window].metrics.match_log_loss.count;
        assert_eq!((matches("development"), matches("held_out")), (19, 0));
    }
    assert_eq!(report.status, Finished::Incomplete);
    assert!(report.selection.candidates.is_none());
    assert_ne!(report.problems(), Vec::<String>::new());
    assert!(
        report
            .markdown()
            .contains("Final-test results: **not scored**")
    );

    // The season before still counts as history.
    let mut records = made_up();
    records[2].matches[0].score = Some([9, 9]);
    let changed = run(&records, &protocol).unwrap();
    let loss = |report: &Report| {
        let model = report.models.iter().find(|m| m.id.starts_with("results"));
        model.unwrap().windows["development"]
            .metrics
            .match_log_loss
            .mean
    };
    assert!((loss(&report) - loss(&changed)).abs() > 1e-9);
}

#[test]
fn a_model_can_be_tried_without_the_others() {
    let mut protocol = protocol();
    protocol.score_seasons = list("2024").unwrap();
    protocol.candidates = list("xg-poisson-recent-form-v1").unwrap();
    let all = run(&made_up(), &protocol).unwrap();
    protocol.only_candidates = true;
    let two = run(&made_up(), &protocol).unwrap();
    let ids: Vec<_> = two.models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(
        ids,
        ["xg-poisson-recent-form-v1", "xg-poisson-schedule-load-v1"]
    );
    let scores = |report: &Report| {
        let mut models = report.models.iter();
        let model = models.find(|model| model.id == protocol.incumbent);
        let metrics = &model.unwrap().windows["development"].metrics;
        [metrics.match_log_loss, metrics.points_crps].map(|score| (score.mean, score.count))
    };
    assert_eq!(scores(&all), scores(&two));

    protocol.only_matches = true;
    let matches = run(&made_up(), &protocol).unwrap();
    assert_eq!(scores(&matches)[0], scores(&all)[0]);
    assert_eq!(scores(&matches)[1].1, 0);
    let differences = matches.differences();
    assert!(differences.contains("match_log_loss"), "{differences}");
    assert!(!differences.contains("points_crps"), "{differences}");
}

#[test]
fn the_current_season_counts_once_all_of_it_has_been_played() {
    let mut records = made_up();
    let evaluate = |records: &[Record]| {
        let (_directory, folder) = save(records);
        let now = "2026-01-01T00:00:00Z".parse().unwrap();
        let catalog = Catalog::new(&STAGES).with_current("2025");
        evaluate(&folder, catalog, &protocol(), now, None)
    };
    let status = |records: &[Record]| evaluate(records).unwrap().status;
    assert_eq!(status(&records), Finished::Complete);
    records[0].matches[19].status = Status::PreMatch;
    assert_eq!(status(&records), Finished::Incomplete);
}

#[test]
fn a_season_that_is_not_good_enough_is_left_out() {
    type Change = fn(&mut Record);
    let cases: [(Change, &str); 6] = [
        (|r| r.matches.clear(), "invalid team"),
        (
            |r| r.matches[3].status = Status::PreMatch,
            "remains PreMatch",
        ),
        (|r| r.matches[3].score = None, "invalid score"),
        (
            |r| r.matches[3].id = r.matches[2].id.clone(),
            "duplicate game ID",
        ),
        (
            |r| r.matches[3].xg.as_mut().unwrap().all[0] = -0.1,
            "invalid values",
        ),
        (
            |r| r.matches[1].kickoff = r.matches[0].kickoff,
            "two matches at",
        ),
    ];
    for (spoil, reason) in cases {
        let mut records = made_up();
        spoil(&mut records[2]);
        let report = run(&records, &protocol()).unwrap();
        assert_eq!(report.status, Finished::Incomplete, "{reason}");
        assert!(!report.selection.coverage_gate, "{reason}");
        let problems = report.problems();
        let named = problems[0].starts_with("2023: ") && problems[0].contains(reason);
        assert!(named, "{problems:?} should have {reason:?}");
        // The other two are still scored.
        let matches = report.models[0].windows["all"].metrics.match_log_loss.count;
        assert_eq!(matches, 38, "{reason}");
    }
}

#[test]
fn a_final_test_season_needs_xg_for_nearly_every_match() {
    // 18 of 19 is just under 95%.
    let mut records = made_up();
    records[0].matches[0].xg = None;
    let report = run(&records, &protocol()).unwrap();
    assert!(report.seasons.iter().all(|audit| audit.included));
    assert!(!report.selection.coverage_gate);
    let problems = report.problems();
    assert!(problems[0].contains("95% xG coverage gate"), "{problems:?}");
}

#[test]
fn a_protocol_that_breaks_the_rules_is_refused() {
    type Change = fn(&mut Protocol);
    let cases: [(Change, &str); 11] = [
        (|p| p.iterations = 0, "at least 1"),
        (|p| p.only_candidates = true, "can't be evidence"),
        (|p| p.only_matches = true, "can't be evidence"),
        (
            |p| p.development = list("2024,2025").unwrap(),
            "both windows",
        ),
        (
            |p| p.held_out = list("2025").unwrap(),
            "2023 isn't in a window",
        ),
        (|p| p.score_seasons = list("2024,2025").unwrap(), "not 2025"),
        (
            |p| {
                p.score_seasons = list("2024").unwrap();
                p.seasons = list("2025").unwrap();
            },
            "isn't one of the seasons",
        ),
        (
            |p| p.candidates = list("new-v1").unwrap(),
            "need score seasons",
        ),
        (
            |p| {
                p.score_seasons = list("2024").unwrap();
                p.candidates = list("new-v1").unwrap();
            },
            "no model in development",
        ),
        (|p| p.incumbent = "new-v1".into(), "no model is called"),
        (
            |p| {
                p.seasons.insert("2022".into());
                p.held_out.insert("2022".into());
            },
            "2022 has no regular season",
        ),
    ];
    for (change, reason) in cases {
        let mut protocol = protocol();
        change(&mut protocol);
        let error = run(&made_up(), &protocol).unwrap_err();
        assert!(error.contains(reason), "{error:?} should have {reason:?}");
    }
    assert!(list("2024,2024").is_err());
    assert!(list("2024,").is_err());
}

/// Go listed the places in its evaluation, which ended with 2025. They can't change with the catalog, or
/// new results couldn't be compared with old ones.
#[test]
fn the_default_seasons_have_the_playoff_places_that_go_had() {
    let protocol = Protocol::default();
    let places = protocol.seasons.iter().map(|season| {
        let mut stages = Catalog::new(catalog::STAGES).season(season);
        let league = stages.find_map(|stage| stage.league.as_ref());
        league.unwrap().playoff_places()
    });
    assert_eq!(places.collect::<Vec<_>>(), [4, 4, 4, 4, 6, 6, 6, 8, 8, 8]);
}

#[test]
fn the_command_writes_nothing_when_it_refuses() {
    let folder = TempDir::new().unwrap();
    let command = |more: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nwsl-publisher"));
        command.current_dir(folder.path());
        command.args(["evaluate", "--records", "records", "--iterations", "1"]);
        command.args(["--json", "out/report.json", "--markdown", "out/report.md"]);
        command.args(more).output().unwrap()
    };
    let refused = command(&[]);
    assert!(!refused.status.success());
    let error = String::from_utf8(refused.stderr).unwrap();
    assert!(
        error.contains("evaluation data is incomplete (2016: "),
        "{error}"
    );
    assert!(!folder.path().join("out").exists());

    assert!(command(&["--allow-incomplete"]).status.success());
    for name in ["report.json", "report.md"] {
        let report = std::fs::read_to_string(folder.path().join("out").join(name)).unwrap();
        assert!(report.contains("incomplete"), "{name}");
    }
}

/// The made-up seasons with some goals from penalties, and with a team that was new in
/// 2025 in place of one that left.
fn with_penalties_and_a_new_team() -> Vec<Record> {
    let mut records = made_up();
    // The trial needs xG for nearly every match of the seasons before.
    records[1].matches[9].xg = records[1].matches[8].xg.clone();
    for (nth, record) in records.iter_mut().enumerate() {
        for (at, m) in record.matches.iter_mut().enumerate() {
            let penalty = m.xg.as_mut().and_then(|xg| xg.penalty.as_mut());
            if let (Some(penalty), Some(score), 0) = (penalty, m.score, at % 3) {
                penalty.goals = score.map(|goals| goals.min(1));
            }
            for id in [&mut m.home, &mut m.away] {
                if nth > 0 && id == "elm" {
                    *id = "fir".into();
                }
            }
        }
    }
    records
}

fn try_rival(records: &[Record]) -> Result<Standing, String> {
    let (_directory, folder) = save(records);
    let trial = Trial {
        season: "2025".into(),
        before: ["2023", "2024"].map(Into::into),
        iterations: 200,
    };
    trial.run(&folder, Catalog::new(&STAGES).with_current("2025"))
}

/// Both models' answers, recorded from commit 08658ef, which had the rival as it was in its
/// final test. The trial means nothing if either changes, so never edit these to make a
/// test pass. A changed model needs a new ID, and its own trial.
#[test]
#[allow(clippy::unreadable_literal, reason = "as they were recorded")]
fn the_models_on_trial_are_locked() {
    let standing = try_rival(&with_penalties_and_a_new_team()).unwrap();
    for (metrics, log_loss, points_crps) in [
        (&standing.default, 1.0375413723260551, 1.8896505),
        (&standing.rival, 1.0122432504639205, 1.719073),
    ] {
        let found = [metrics.match_log_loss, metrics.points_crps];
        assert_eq!(found.map(|score| score.count), [19, 50]);
        let [matches, points] = found.map(|score| score.mean);
        assert!((matches - log_loss).abs() < 1e-12, "{matches}");
        // The simulation isn't locked, so it may draw other random numbers.
        assert!((points - points_crps).abs() < 0.05, "{points}");
    }
    let trial = Trial::default();
    assert_eq!(trial.season, "2027");
    assert_eq!(trial.before, ["2025", "2026"]);
}

#[test]
fn only_matches_are_scored_while_the_season_goes_on() {
    let mut records = with_penalties_and_a_new_team();
    let left = records[0].matches.iter_mut().skip(12);
    for m in left {
        (m.status, m.score, m.xg) = (Status::PreMatch, None, None);
    }
    let standing = try_rival(&records).unwrap();
    assert_eq!((standing.played, standing.left), (11, 8));
    let counts = |metrics: &nwsl_publisher::evaluate::report::Metrics| {
        [metrics.match_log_loss.count, metrics.points_crps.count]
    };
    assert_eq!(counts(&standing.default), [11, 0]);
    assert_eq!(counts(&standing.rival), [11, 0]);
    assert!(standing.failures().is_none());
    let text = standing.to_string();
    assert!(text.contains("Nothing is decided"), "{text}");
    assert!(!text.contains("Final points"), "{text}");
}

#[test]
fn the_rival_has_to_win_at_final_points_and_lose_at_nothing() {
    type Change = fn(&mut Standing);
    let cases: [(Change, &[&str]); 8] = [
        (|_| {}, &[]),
        (|s| s.rival.points_crps.mean = 3.0, &["Final points"]),
        (|s| s.rival.match_log_loss.mean = 1.001, &["Match results"]),
        (|s| s.rival.playoff_brier.mean = 0.106, &["Playoffs"]),
        (|s| s.rival.shield_brier.mean = 0.106, &["Shield"]),
        (|s| s.rival.position_rps.mean = 0.106, &["Final places"]),
        (|s| s.rival.position_rps.mean = 0.104, &[]),
        (|s| s.coverage = 0.94, &["xG"]),
    ];
    for (change, reasons) in cases {
        let mut standing = try_rival(&with_penalties_and_a_new_team()).unwrap();
        for metrics in [&mut standing.default, &mut standing.rival] {
            metrics.points_crps.mean = 3.0;
            metrics.match_log_loss.mean = 1.0;
            metrics.playoff_brier.mean = 0.1;
            metrics.shield_brier.mean = 0.1;
            metrics.position_rps.mean = 0.1;
        }
        standing.coverage = 1.0;
        standing.rival.points_crps.mean = 2.9;
        change(&mut standing);
        let failures = standing.failures().unwrap();
        assert_eq!(failures.len(), reasons.len(), "{failures:?}");
        for (failure, reason) in failures.iter().zip(reasons) {
            assert!(failure.contains(reason), "{failure:?}");
        }
        let passed = standing.to_string().contains("The rival passed");
        assert_eq!(passed, reasons.is_empty());
    }
}

#[test]
fn a_trial_needs_both_seasons_before_and_a_match() {
    type Change = fn(&mut [Record]);
    let cases: [(Change, &str); 4] = [
        (|r| r[2].matches.clear(), "2023: invalid team"),
        (
            |r| r[1].matches[3].status = Status::PreMatch,
            "2024: game \"2024-01\" remains PreMatch",
        ),
        (
            |r| r[1].matches[3].xg = None,
            "2024: too few of its matches have xG",
        ),
        (|r| r[0].matches.clear(), "2025: none of its matches"),
    ];
    for (spoil, reason) in cases {
        let mut records = with_penalties_and_a_new_team();
        spoil(&mut records);
        let error = try_rival(&records).unwrap_err();
        assert!(error.contains(reason), "{error:?} should have {reason:?}");
    }
}
