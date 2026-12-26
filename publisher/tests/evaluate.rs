//! `nwsl-publisher evaluate` agrees with Go's `cmd/backtest`, and refuses records that
//! aren't good enough.

use std::process::Command;

use nwsl_publisher::catalog::{self, Catalog, Kind, League, Outcome, Size, Stage};
use nwsl_publisher::evaluate::report::{ModelResult, Report, Status as Finished};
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
    let teams = TEAMS.map(|id| (id.to_owned(), team(id)));
    folder.save_teams(&teams.into()).unwrap();
    for (stage, record) in STAGES.iter().zip(records) {
        folder.save_stage(stage, record).unwrap();
    }
    (directory, folder)
}

/// The same, with xG for enough matches of each.
fn with_enough_xg() -> Vec<Record> {
    let mut records = made_up();
    records[1].matches[9].xg = records[1].matches[8].xg.clone();
    records
}

/// With the site's settings.
fn protocol() -> Protocol {
    Protocol {
        seasons: list("2023,2024,2025").unwrap(),
        tune: false,
        iterations: 200,
        ..Protocol::default()
    }
}

/// With settings chosen for each season.
fn tuned() -> Protocol {
    Protocol {
        tune: true,
        iterations: 50,
        ..protocol()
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
/// For each model, over every day of every season: its match log loss, playoff Brier
/// score, and points CRPS.
#[test]
#[allow(clippy::unreadable_literal, reason = "as Go writes them")]
fn the_results_match_go() {
    let go = [
        (
            "straight-line-pace-v1",
            [1.110445867716312, 0.2734053333333333, 1.6866211666666664],
        ),
        (
            "results-poisson-home-two-seasons-v1",
            [1.0382072506499578, 0.27128541666666667, 1.669785833333333],
        ),
        (
            "xg-poisson-recent-form-v1",
            [1.0244084264912847, 0.24650549999999985, 1.5050031666666668],
        ),
        (
            "xg-poisson-schedule-load-v1",
            [1.0252984429442469, 0.24998975, 1.5098651666666667],
        ),
    ];
    let report = run(&made_up(), &protocol()).unwrap();
    // Go never had the last one.
    let (carry_over, models) = report.models.split_last().unwrap();
    assert_eq!(carry_over.id, "xg-poisson-schedule-load-carry-over-v2");
    let ours = models.iter().map(|model| {
        let metrics = &model.stages["overall"];
        let scores = [
            metrics.match_log_loss.mean,
            metrics.playoff_brier.mean,
            metrics.points_crps.mean,
        ];
        (model.id.as_str(), scores)
    });
    // Only the simulated scores depend on the random numbers, which aren't Go's.
    let tolerances = [1e-12, 0.01, 0.05];
    assert_eq!(models.len(), go.len());
    for ((id, ours), (go_id, go)) in ours.zip(go) {
        assert_eq!(id, go_id);
        for ((ours, go), tolerance) in ours.into_iter().zip(go).zip(tolerances) {
            assert!((ours - go).abs() < tolerance, "{id}: {ours} and {go}");
        }
    }
}

#[test]
fn a_season_is_scored_with_the_settings_that_did_best_in_the_others() {
    let report = run(&with_enough_xg(), &tuned()).unwrap();
    assert_eq!(report.status, Finished::Complete);
    assert_eq!(report.problems(), Vec::<String>::new());
    let fixed = run(&with_enough_xg(), &protocol()).unwrap();
    assert_eq!(fixed.status, Finished::Incomplete);
    assert_ne!(fixed.problems(), Vec::<String>::new());

    let settings = |report: &Report, season: &str| -> Vec<_> {
        let models = report.models.iter();
        models.map(|model| model.seasons[season].settings).collect()
    };
    let site: Vec<_> = fixed.models.iter().map(|model| model.settings).collect();
    assert!(site[0].is_none() && site[1..].iter().all(Option::is_some));
    for season in SEASONS {
        assert_eq!(settings(&fixed, season), site);
    }
    assert_ne!(settings(&report, "2025"), site);

    // The last season isn't history for the others, so its results could only change
    // which settings it is scored with. They don't.
    let mut records = with_enough_xg();
    for m in &mut records[0].matches {
        m.score = m.score.map(|[home, away]| [away, home]);
    }
    let changed = run(&records, &tuned()).unwrap();
    assert_eq!(settings(&changed, "2025"), settings(&report, "2025"));
    let points = |report: &Report| {
        let model = report.models.last().unwrap();
        model.seasons["2025"].scores["points_crps"]
    };
    assert!((points(&changed) - points(&report)).abs() > 1e-9);
}

#[test]
fn seasons_count_the_same_in_a_models_scores() {
    let report = run(&made_up(), &protocol()).unwrap();
    for model in &report.models {
        assert_eq!(model.seasons.len(), 3);
        for (name, mean) in &model.scores {
            let sum: f64 = model.seasons.values().map(|s| s.scores[name]).sum();
            assert!((sum / 3.0 - mean).abs() < 1e-12, "{} {name}", model.id);
        }
    }
}

#[test]
fn the_chart_has_the_sites_settings_and_seasons_count_the_same() {
    // Leaves one season with fewer days than the others.
    let mut records = with_enough_xg();
    for m in &mut records[0].matches[12..] {
        m.status = Status::Abandoned;
        m.score = None;
        m.xg = None;
    }
    let site = Protocol {
        iterations: tuned().iterations,
        ..protocol()
    };
    let fixed = run(&records, &site).unwrap();
    let tuned = run(&records, &tuned()).unwrap();
    for (fixed, tuned) in fixed.models.iter().zip(&tuned.models) {
        let overall = |model: &ModelResult| model.stages["overall"].points_crps.mean;
        assert!((overall(tuned) - fixed.scores["points_crps"]).abs() < 1e-12);
        assert!((overall(fixed) - fixed.scores["points_crps"]).abs() < 1e-12);
    }
    // One whose site's settings aren't the best for these seasons.
    let schedule_load = |report: &Report| report.models[3].scores["points_crps"];
    assert!((schedule_load(&fixed) - schedule_load(&tuned)).abs() > 1e-9);
}

#[test]
fn a_model_can_be_tried_without_the_others() {
    let all = run(&made_up(), &protocol()).unwrap();
    let mut protocol = protocol();
    protocol.models = list("xg-poisson-schedule-load-v1").unwrap();
    let two = run(&made_up(), &protocol).unwrap();
    let ids: Vec<_> = two.models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "xg-poisson-schedule-load-v1",
            "xg-poisson-schedule-load-carry-over-v2"
        ]
    );
    assert_eq!(two.models[0].scores, all.models[3].scores);
    protocol.tune = true;
    protocol.iterations = 10;
    let tuned = run(&made_up(), &protocol).unwrap();
    assert_eq!(tuned.status, Finished::Incomplete);
    assert_eq!(tuned.selected_model, tuned.incumbent_model);
}

#[test]
fn the_report_says_how_often_ranges_of_points_were_right() {
    let report = run(&made_up(), &protocol()).unwrap();
    assert!(report.markdown().contains("## 80% ranges of points"));
    for model in &report.models {
        let found = &model.stages["overall"];
        assert!((0.0..=1.0).contains(&found.in_range.mean), "{}", model.id);
        assert!(
            (0.8..=1.0).contains(&found.range_chance.mean),
            "{}",
            model.id
        );
    }
}

#[test]
fn last_season_sets_where_a_team_starts() {
    let losses = |records: &[Record]| -> Vec<f64> {
        let report = run(records, &protocol()).unwrap();
        let models = report.models.iter();
        models
            .map(|model| model.seasons["2024"].scores["match_log_loss"])
            .collect()
    };
    // Trading one team's results for another's leaves the league's averages alone, which
    // are all that the other models take from last season.
    let mut records = made_up();
    let before = losses(&records);
    let last = records[2].matches.iter_mut();
    for m in last.filter(|m| m.status == Status::FullTime) {
        for id in [&mut m.home, &mut m.away] {
            *id = match id.as_str() {
                "ash" => "birch".into(),
                "birch" => "ash".into(),
                other => other.into(),
            };
        }
    }
    let after = losses(&records);
    let changed = before.iter().zip(&after).map(|(a, b)| (a - b).abs() > 1e-9);
    let changed: Vec<_> = changed.collect();
    assert_eq!(changed, [false, false, false, false, true]);
}

#[test]
fn the_current_season_counts_once_all_of_it_has_been_played() {
    let mut records = with_enough_xg();
    let evaluate = |records: &[Record]| {
        let (_directory, folder) = save(records);
        let now = "2026-01-01T00:00:00Z".parse().unwrap();
        let catalog = Catalog::new(&STAGES).with_current("2025");
        evaluate(&folder, catalog, &tuned(), now, None)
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
        let problems = report.problems();
        let named = problems[0].starts_with("2023: ") && problems[0].contains(reason);
        assert!(named, "{problems:?} should have {reason:?}");
        // The other two are still scored.
        let matches = report.models[0].stages["overall"].match_log_loss.count;
        assert_eq!(matches, 38, "{reason}");
    }
}

#[test]
fn a_season_needs_xg_for_nearly_every_match() {
    // 18 of 19 is just under 95%.
    let mut records = with_enough_xg();
    records[0].matches[0].xg = None;
    let report = run(&records, &tuned()).unwrap();
    assert!(report.seasons.iter().all(|audit| audit.included));
    assert_eq!(report.status, Finished::Incomplete);
    let problems = report.problems();
    assert!(problems[0].contains("have xG"), "{problems:?}");
}

#[test]
fn a_protocol_that_breaks_the_rules_is_refused() {
    type Change = fn(&mut Protocol);
    let cases: [(Change, &str); 4] = [
        (|p| p.iterations = 0, "at least 1"),
        (
            |p| p.models = list("new-v1").unwrap(),
            "no model is called new-v1",
        ),
        (|p| p.incumbent = "new-v1".into(), "no model is called"),
        (
            |p| {
                p.seasons.insert("2022".into());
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
        error.contains("the evaluation is incomplete (2016: "),
        "{error}"
    );
    assert!(!folder.path().join("out").exists());

    assert!(command(&["--allow-incomplete"]).status.success());
    for name in ["report.json", "report.md"] {
        let report = std::fs::read_to_string(folder.path().join("out").join(name)).unwrap();
        assert!(report.contains("incomplete"), "{name}");
    }
}
