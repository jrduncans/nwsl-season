//! Runs passes against a stand-in for ASA, with no network.

use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};

use crate::common::{
    MATCHES, PENALTIES, TEAMS, XG, catalog, edit, passing_of, scheduled, season_2016, shots_of,
    start,
};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::Client;
use nwsl_publisher::records::{Folder, Match, Penalty, StageChecks, Status};
use nwsl_publisher::sync::{self, Report};
use serde_json::json;
use tempfile::TempDir;

#[derive(Default)]
struct State {
    /// What to answer instead of the 2016 season, by subject.
    answers: BTreeMap<&'static str, (u16, String)>,
    asked: Vec<String>,
}

struct Asa {
    state: Arc<Mutex<State>>,
    client: Client,
    folder: Folder,
    directory: TempDir,
}

impl Asa {
    fn start() -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        let url = start(move |request| {
            let whole = "season_name=2016&stage_name=Regular%20Season";
            let every = format!("{whole}&status=Abandoned%2CFullTime%2CPreMatch");
            let split = format!("split_by_games=true&shot_pattern=Penalty&{whole}");
            let query = request.query.replace('+', "%20");
            let mut state = shared.lock().unwrap();
            if request.path == "/nwsl/games/shots" {
                // `tests/shots.rs` has the tests of these.
                let matches = state.answers.get("matches").map(|(_, body)| body.as_str());
                return (200, shots_of(&request.query, matches.unwrap_or(MATCHES)));
            }
            if request.path == "/nwsl/teams/xpass" {
                // And `tests/passing.rs` of these.
                let matches = state.answers.get("matches").map(|(_, body)| body.as_str());
                return (200, passing_of(&request.query, matches.unwrap_or(MATCHES)));
            }
            let (subject, body) = match (request.path.as_str(), query.as_str()) {
                ("/nwsl/teams", "") => ("teams", TEAMS),
                ("/nwsl/stadia", "") => ("stadiums", "[]"),
                ("/nwsl/games", q) if q == every => ("matches", MATCHES),
                ("/nwsl/games/xgoals", q) if q == whole => ("xg", XG),
                ("/nwsl/teams/xgoals", q) if q == split => ("penalties", PENALTIES),
                other => panic!("unexpected request {other:?}"),
            };
            state.asked.push(subject.into());
            let other = state.answers.get(subject).cloned();
            other.unwrap_or((200, body.into()))
        });
        let directory = TempDir::new().unwrap();
        Self {
            state,
            client: Client::new(url).without_waiting(),
            folder: Folder::new(directory.path()),
            directory,
        }
    }

    fn answer(&self, subject: &'static str, status: u16, body: impl Into<String>) {
        let mut state = self.state.lock().unwrap();
        state.answers.insert(subject, (status, body.into()));
    }

    /// Goes back to answering with the season as it was.
    fn recover(&self) {
        self.state.lock().unwrap().answers.clear();
    }

    /// Makes a pass some days after the first. Returns what it asked for too.
    fn pass(&self, day: i64) -> (Report, String) {
        self.pass_at(at(day))
    }

    fn pass_at(&self, now: Timestamp) -> (Report, String) {
        self.state.lock().unwrap().asked.clear();
        let stages = from_ref(season_2016());
        let report = sync::run(&self.folder, &self.client, catalog(stages), now).unwrap();
        (report, self.state.lock().unwrap().asked.join(" "))
    }

    fn matches(&self) -> Vec<Match> {
        let record = self.folder.stage(season_2016()).unwrap();
        record.map_or_else(Vec::new, |record| record.matches)
    }

    fn checks(&self) -> StageChecks {
        let checks = self.folder.checks().unwrap();
        checks
            .get("2016/regular-season")
            .cloned()
            .unwrap_or_default()
    }

    fn rejected(&self) -> String {
        let path = self
            .directory
            .path()
            .join("2016/regular-season.rejected.json");
        std::fs::read_to_string(path).unwrap_or_default()
    }
}

const HOUR: SignedDuration = SignedDuration::from_hours(1);

fn at(day: i64) -> Timestamp {
    let first: Timestamp = "2026-12-19T12:00:00Z".parse().unwrap();
    first + SignedDuration::from_hours(24 * day)
}

#[test]
fn one_pass_loads_a_season_and_the_next_asks_for_nothing() {
    let asa = Asa::start();
    let (report, asked) = asa.pass(0);
    assert_eq!(report.problems, [""; 0]);
    assert_eq!(asked, "matches teams xg penalties");
    let matches = asa.matches();
    assert_eq!(matches.len(), 100);
    assert!(matches.is_sorted_by_key(|m| m.kickoff));
    assert!(
        matches
            .iter()
            .all(|m| m.xg.as_ref().unwrap().penalty.is_some())
    );
    assert_eq!(asa.folder.teams().unwrap().len(), 10);
    let now = Some(at(0));
    assert_eq!(
        asa.checks(),
        StageChecks {
            matches: now,
            xg: now,
            ..StageChecks::default()
        }
    );

    // Each match is a line, with only what ASA sent.
    let file = asa.directory.path().join("2016/regular-season.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.lines().count(), 103);
    let line = text
        .lines()
        .find(|line| line.contains("p6qbxzV4M0"))
        .unwrap();
    let start = r#"  {"id": "p6qbxzV4M0", "kickoff": "2016-09-26T01:30:00Z", "matchday": 22, "home": "4JMAk47qKg", "away": "7vQ7BBzqD1", "stadium": "0x5g6ojM7O", "status": "FullTime", "score": [2, 3], "minutes": 96, "knockout": false, "asa_updated": "2017-03-10T15:14:06Z", "xg": {"all": ["#;
    assert!(line.starts_with(start), "{line}");

    // The shots of 40 matches came with them. The rest take two more requests, and all of
    // the passes take one.
    let (report, asked) = asa.pass(1);
    assert_eq!((report.done.len(), asked.as_str()), (3, ""));
    let (report, asked) = asa.pass(2);
    assert_eq!((report.done.len(), asked.as_str()), (0, ""));
}

#[test]
fn a_routine_check_takes_corrections_and_leaves_the_rest() {
    let asa = Asa::start();
    asa.pass(0);
    let before = asa.matches();
    // Nothing changed, so neither does the file.
    asa.pass(30);
    let record = asa.folder.stage(season_2016()).unwrap().unwrap();
    assert_eq!(record.changed, at(0));
    assert_eq!(asa.checks().matches, Some(at(30)));

    asa.answer(
        "matches",
        200,
        edit(MATCHES, |rows| {
            rows[0]["home_score"] = json!(9);
            rows[0]["last_updated_utc"] = json!("2026-12-01 00:00:00 UTC");
            // Older than ours, so it is the one that is out of date.
            rows[1]["home_score"] = json!(9);
            rows[1]["last_updated_utc"] = json!("2016-01-01 00:00:00 UTC");
            // A finished match doesn't go back to unfinished.
            rows[2]["status"] = json!("PreMatch");
            rows[2]["last_updated_utc"] = json!("2026-12-01 00:00:00 UTC");
        }),
    );
    asa.pass(60);
    let after = asa.matches();
    assert_eq!(after[0].score.unwrap()[0], 9);
    assert_eq!(after[0].xg, before[0].xg);
    assert_eq!(after[1..], before[1..]);
}

#[test]
fn matches_saved_without_a_stadium_get_one() {
    let asa = Asa::start();
    asa.pass(0);
    let loaded = asa.matches();
    assert!(loaded.iter().all(|m| m.stadium.is_some()));
    let mut record = asa.folder.stage(season_2016()).unwrap().unwrap();
    for m in &mut record.matches {
        m.stadium = None;
        // Later than ASA's, so nothing else of ours is replaced.
        m.asa_updated = Some(at(0));
        m.minutes = Some(1);
    }
    asa.folder.save_stage(season_2016(), &record).unwrap();
    asa.pass(30);
    for (ours, loaded) in asa.matches().iter().zip(&loaded) {
        assert_eq!((&ours.stadium, ours.minutes), (&loaded.stadium, Some(1)));
    }
}

#[test]
fn a_new_stadium_is_looked_up_once_a_week_until_asa_says_where_it_is() {
    let asa = Asa::start();
    let (first, _) = asa.pass(0);
    assert!(first.stadiums.is_none(), "the program lists all of them");
    // The rest of the shots, so that nothing else is due.
    asa.pass(1);
    let mut record = asa.folder.stage(season_2016()).unwrap().unwrap();
    record.matches[0].stadium = Some("new".into());
    record.matches[1].stadium = Some("new".into());
    asa.folder.save_stage(season_2016(), &record).unwrap();

    // The site guesses without an answer, so a bad one isn't a problem.
    for (status, body) in [(503, ""), (200, "{")] {
        asa.answer("stadiums", status, body);
        let (report, _) = asa.pass(2);
        assert!(report.stadiums.unwrap().is_err());
        assert_eq!(report.problems, [""; 0]);
        assert_eq!(asa.folder.stadiums().unwrap().len(), 0);
    }

    let row = |more: &str| format!(r#"[{{"stadium_id": "old"}}, {{"stadium_id": "new"{more}}}]"#);
    let kept = || {
        let stadiums = asa.folder.stadiums().unwrap();
        assert_eq!(stadiums.len(), 1);
        let new = &stadiums["new"];
        (new.name.clone(), new.state.clone())
    };
    let pair = |name: &str, state: &str| (name.to_owned(), state.to_owned());
    asa.recover();
    assert_eq!(asa.pass(3).1, "stadiums");
    assert_eq!(kept(), pair("", ""));
    asa.answer(
        "stadiums",
        200,
        row(r#", "stadium_name": "New", "province": null"#),
    );
    assert_eq!(asa.pass(9).1, "");
    assert_eq!(asa.pass(10).1, "stadiums");
    assert_eq!(kept(), pair("New", ""));
    asa.answer(
        "stadiums",
        200,
        row(r#", "stadium_name": "New", "province": "Texas""#),
    );
    assert_eq!(asa.pass(17).1, "stadiums");
    assert_eq!(kept(), pair("New", "Texas"));
    assert_eq!(asa.pass(29).1, "");
}

#[test]
fn a_rejected_answer_changes_nothing_and_is_asked_for_again_in_an_hour() {
    type Change = fn(&mut Vec<serde_json::Value>);
    let cases: [(&str, Change); 7] = [
        ("it has 0 matches, not 100", |rows| rows.clear()),
        ("it has 99 matches, not 100", |rows| drop(rows.pop())),
        ("is listed twice", |rows| rows[1] = rows[0].clone()),
        ("is finished without a score", |rows| {
            rows[0]["home_score"] = json!(null);
            rows[0]["away_score"] = json!(null);
        }),
        ("has one score", |rows| rows[0]["home_score"] = json!(null)),
        ("has the status \\\"Halftime\\\"", |rows| {
            rows[0]["status"] = json!("Halftime");
        }),
        // Sizes that add up, with one team's match given to another.
        ("has 19 matches, not 20", |rows| {
            let home = rows[0]["home_team_id"].clone();
            let other = rows
                .iter_mut()
                .find(|row| row["home_team_id"] != home && row["away_team_id"] != home);
            other.unwrap()["home_team_id"] = home;
        }),
    ];
    for (reason, change) in cases {
        let asa = Asa::start();
        asa.answer("matches", 200, edit(MATCHES, change));
        let (report, _) = asa.pass(0);
        assert_eq!(report.problems.len(), 1, "{reason}");
        assert!(
            asa.rejected().contains(reason),
            "{reason}: {:?}",
            report.problems
        );
        assert_eq!(asa.matches(), []);
        let failed = StageChecks {
            matches_failed: Some(at(0)),
            matches_failing_since: Some(at(0)),
            ..StageChecks::default()
        };
        assert_eq!(asa.checks(), failed);

        asa.recover();
        assert_eq!(asa.pass(0).1, "");
        asa.pass_at(at(0) + HOUR);
        assert_eq!(asa.matches().len(), 100);
    }
}

#[test]
fn a_team_that_asa_does_not_list_is_rejected() {
    let asa = Asa::start();
    asa.answer("teams", 200, edit(TEAMS, |rows| drop(rows.pop())));
    let (report, asked) = asa.pass(0);
    assert_eq!(asked, "matches teams");
    assert!(report.problems[0].contains("unknown teams"), "{report:?}");
    assert_eq!(asa.matches(), []);
}

#[test]
fn a_match_without_teams_yet_is_left_out() {
    let asa = Asa::start();
    let undecided = json!({
        "game_id": "undecided", "date_time_utc": null, "status": "PreMatch",
        "home_team_id": null, "away_team_id": null, "home_score": null, "away_score": null,
    });
    asa.answer("matches", 200, edit(MATCHES, |rows| rows.push(undecided)));
    asa.pass(0);
    assert_eq!(asa.matches().len(), 100);
}

#[test]
fn trouble_at_asa_ends_the_pass_after_three_tries() {
    let asa = Asa::start();
    asa.answer("matches", 503, "");
    let (report, asked) = asa.pass(0);
    assert_eq!(asked, "matches matches matches");
    assert_eq!(report.problems, ["ASA /nwsl/games: answered HTTP 503"]);

    // It won't change its mind about this one.
    asa.answer("matches", 404, "");
    assert_eq!(asa.pass(0).1, "matches");
}

#[test]
fn missing_penalties_put_the_xg_off_an_hour_and_wrong_ones_do_not() {
    let asa = Asa::start();
    asa.answer("penalties", 404, "");
    let (report, _) = asa.pass(0);
    assert_eq!(report.problems.len(), 1);
    assert!(
        asa.matches()
            .iter()
            .all(|m| m.xg.as_ref().unwrap().penalty.is_none())
    );
    assert_eq!(asa.checks().xg, None);

    // One match's teams disagree about its penalties.
    let wrong = edit(PENALTIES, |rows| rows[0]["goals_for"] = json!(7));
    asa.answer("penalties", 200, wrong);
    assert_eq!(asa.pass(0).1, "");
    let (report, asked) = asa.pass_at(at(0) + HOUR);
    assert_eq!(asked, "xg penalties");
    assert!(report.problems[0].contains("1 matches' penalties don't add up"));
    assert_eq!(asa.checks().xg, Some(at(0) + HOUR));
    assert_eq!(asa.checks().xg_failed, None);
    let split = |m: &&Match| m.xg.as_ref().unwrap().penalty.is_some();
    assert_eq!(asa.matches().iter().filter(split).count(), 99);

    asa.recover();
    // One routine check a pass, and matches go first.
    assert_eq!(asa.pass(31).1, "matches");
    assert_eq!(asa.pass(31).1, "xg penalties");
    assert_eq!(asa.matches().iter().filter(split).count(), 100);
}

#[test]
fn xg_that_does_not_fit_our_matches_is_rejected() {
    let asa = Asa::start();
    asa.pass(0);
    let before = asa.matches();
    for (field, value) in [
        ("home_team_id", json!("another")),
        ("game_id", json!("another")),
        ("home_xpoints", json!(3.5)),
        ("home_xpoints", json!(null)),
        ("home_team_xgoals", json!(-1)),
    ] {
        asa.answer("xg", 200, edit(XG, |rows| rows[0][field] = value));
        let (report, _) = asa.pass(30);
        assert!(report.problems.is_empty(), "matches are checked first");
        let (report, asked) = asa.pass(30);
        assert_eq!(asked, "xg", "{field}");
        assert!(report.problems[0].contains("rejected"), "{field}");
        assert_eq!(asa.matches(), before);
        assert_eq!(asa.checks().xg, Some(at(0)));
        // Start the next case from the same place.
        let mut checks = asa.folder.checks().unwrap();
        let times = checks.get_mut("2016/regular-season").unwrap();
        times.matches = Some(at(0));
        times.xg_failed = None;
        asa.folder.save_checks(&checks).unwrap();
    }
}

#[test]
fn a_second_pass_waits_its_turn() {
    let asa = Asa::start();
    let lock = asa.folder.lock().unwrap();
    assert_eq!(asa.folder.lock().err().unwrap(), "another pass is running");
    drop(lock);
    assert!(asa.folder.lock().is_ok());
}

#[test]
fn records_read_back_as_they_were_written() {
    let asa = Asa::start();
    let shootout = Match {
        stadium: Some("stadium".into()),
        status: Status::FullTime,
        score: Some([1, 1]),
        knockout: Some(true),
        extra_time: Some(true),
        penalties: Some(true),
        shootout: Some([4, 3]),
        xg: Some(nwsl_publisher::records::Xg {
            all: [1.5168, 0.1 + 0.2],
            points: None,
            penalty: Some(Penalty {
                xg: [0.7884, 0.0],
                goals: [1, 0],
            }),
        }),
        ..scheduled("a \"quoted\" ID", at(0), ["home", "away"])
    };
    let record = nwsl_publisher::records::Stage {
        changed: at(1),
        matches: vec![shootout],
    };
    let stage = season_2016();
    asa.folder.save_stage(stage, &record).unwrap();
    assert_eq!(asa.folder.stage(stage).unwrap(), Some(record));
}
