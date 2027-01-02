//! Asks a stand-in for ASA for shots. The matches and shots are real, and each match is
//! a different case.

use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};

use crate::common::{catalog, passing, stage, start, third_of};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::Client;
use nwsl_publisher::catalog::Stage;
use nwsl_publisher::goals::From;
use nwsl_publisher::records::{Folder, MatchShots, StageChecks};
use nwsl_publisher::sync::{self, Loading, Report};
use serde_json::{Value, json};
use tempfile::TempDir;

const MATCHES: &str = include_str!("testdata/recorded/shots.json");

const NORMAL: &str = "gpMOgKWDMz";
const GOALLESS: &str = "NWMWkv9EMl";
const OWN_GOAL: &str = "KXMeXvbPQ6";
const OWN_GOAL_AT_END: &str = "2vQ1gWnG5r";
const EXTRA_TIME: &str = "eV5D389aMK";
const OWN_GOAL_IN_EXTRA_TIME: &str = "odMXxmjoMY";
const SHOOTOUT: &str = "7VqGX8zAQv";

const MINUTE: SignedDuration = SignedDuration::from_mins(1);
const HOUR: SignedDuration = SignedDuration::from_hours(1);
const DAY: SignedDuration = SignedDuration::from_hours(24);

/// The matches kicked off this long before the first pass.
const PLAYED: SignedDuration = SignedDuration::from_hours(3);

struct State {
    matches: Vec<Value>,
    xg: f64,
    /// Every match's shots, unless ASA is having trouble with them.
    shots: Option<Vec<Value>>,
    /// The number of matches in each request for shots.
    asked: Vec<usize>,
}

impl State {
    fn answer(&mut self, path: &str, query: &str) -> Option<Vec<Value>> {
        let matches = self.matches.iter();
        Some(match path {
            "/nwsl/teams" => {
                let ids = matches.flat_map(|m| [&m["home_team_id"], &m["away_team_id"]]);
                let teams = ids.map(|id| (id.to_string(), json!({"team_id": id})));
                let teams: BTreeMap<_, _> = teams.collect();
                teams.into_values().collect()
            }
            "/nwsl/games" => self.matches.clone(),
            "/nwsl/games/xgoals" => matches.map(|m| xg(m, self.xg)).collect(),
            "/nwsl/teams/xgoals" => matches.flat_map(no_penalties).collect(),
            "/nwsl/games/shots" => {
                let ids = query.strip_prefix("game_id=").unwrap();
                let ids = ids.replace("%2C", ",");
                // One of a match that nobody asked about is always there.
                let ids: Vec<_> = ids.split(',').chain(["another"]).collect();
                self.asked.push(ids.len() - 1);
                let mut shots = self.shots.clone()?;
                shots.retain(|s| ids.contains(&s["game_id"].as_str().unwrap()));
                shots
            }
            // `tests/passing.rs` has the tests of these.
            "/nwsl/teams/xpass" => matches.flat_map(|m| passing(m, third_of(query))).collect(),
            other => panic!("unexpected request {other:?}"),
        })
    }
}

struct Asa {
    state: Arc<Mutex<State>>,
    client: Client,
    folder: Folder,
    stage: &'static Stage,
    directory: TempDir,
}

impl Asa {
    /// A season's Playoffs that have all seven matches. 2026 is the current season.
    fn start(season: &str) -> Self {
        let mut all: Vec<Value> = serde_json::from_str(MATCHES).unwrap();
        for each in &mut all {
            each["match"]["date_time_utc"] = json!((first() - PLAYED).to_string());
        }
        let shots = all.iter().flat_map(|m| m["shots"].as_array().unwrap());
        let state = Arc::new(Mutex::new(State {
            shots: Some(shots.cloned().collect()),
            matches: all.iter().map(|m| m["match"].clone()).collect(),
            xg: 1.5,
            asked: Vec::new(),
        }));
        let shared = Arc::clone(&state);
        let url = start(move |request| {
            let mut state = shared.lock().unwrap();
            match state.answer(&request.path, &request.query) {
                Some(rows) => (200, Value::from(rows).to_string()),
                None => (503, String::new()),
            }
        });
        let directory = TempDir::new().unwrap();
        Self {
            state,
            client: Client::new(url).without_waiting(),
            folder: Folder::new(directory.path()),
            stage: stage(&format!("{season}/playoffs")),
            directory,
        }
    }

    fn pass(&self, after: SignedDuration) -> Report {
        self.pass_with(from_ref(self.stage), after)
    }

    fn pass_with(&self, stages: &'static [Stage], after: SignedDuration) -> Report {
        let now = first() + after;
        sync::run(&self.folder, &self.client, catalog(stages), now).unwrap()
    }

    /// Changes the shots that ASA has.
    fn change(&self, change: impl FnOnce(&mut Vec<Value>)) {
        let mut state = self.state.lock().unwrap();
        change(state.shots.as_mut().unwrap());
    }

    /// The requests for shots since the last time.
    fn asked(&self) -> Vec<usize> {
        std::mem::take(&mut self.state.lock().unwrap().asked)
    }

    fn count(&self) -> usize {
        self.folder.shots(self.stage).unwrap().len()
    }

    fn shots(&self, id: &str) -> Option<MatchShots> {
        self.folder.shots(self.stage).unwrap().remove(id)
    }

    /// Each goal's side, and what it came from.
    fn goals(&self, id: &str) -> Vec<(usize, From)> {
        let matches = self.folder.stage(self.stage).unwrap().unwrap().matches;
        let m = matches.iter().find(|m| m.id == id).unwrap();
        let goals = self.shots(id).unwrap().goals(m).unwrap().into_iter();
        goals.map(|goal| (goal.side, goal.from)).collect()
    }

    fn checks(&self) -> StageChecks {
        self.folder.checks().unwrap()[&self.stage.key()].clone()
    }
}

fn first() -> Timestamp {
    "2026-12-19T12:00:00Z".parse().unwrap()
}

fn xg(m: &Value, xg: f64) -> Value {
    json!({
        "game_id": m["game_id"], "home_team_id": m["home_team_id"],
        "away_team_id": m["away_team_id"], "home_team_xgoals": xg, "away_team_xgoals": 0.5,
    })
}

fn no_penalties(m: &Value) -> [Value; 2] {
    ["home_team_id", "away_team_id"].map(|team| {
        json!({
            "game_id": m["game_id"], "team_id": m[team], "xgoals_for": 0, "xgoals_against": 0,
            "shots_for": 0, "shots_against": 0, "goals_for": 0, "goals_against": 0,
        })
    })
}

/// The shots of the normal match. The home team scores the fourth, the away team the
/// fifth, and the home team the thirteenth, of 15.
fn normal(rows: &mut [Value]) -> Vec<&mut Value> {
    let rows = rows.iter_mut();
    rows.filter(|row| row["game_id"] == NORMAL).collect()
}

fn a_goal_too_many(rows: &mut [Value]) {
    normal(rows)[14]["goal"] = json!(1);
}

fn without_the_normal_match(rows: &mut Vec<Value>) {
    rows.retain(|row| row["game_id"] != NORMAL);
}

#[test]
fn every_kind_of_match_has_its_goals_in_order() {
    let asa = Asa::start("2025");
    let report = asa.pass(MINUTE);
    assert_eq!(report.problems, [""; 0]);
    assert_eq!(report.done[2], "2025/playoffs shots of 7: 7 changed");
    // The passes wait for the next pass, which has room for them.
    assert_eq!(report.loading, Loading::More);
    assert_eq!(asa.pass(2 * MINUTE).loading, Loading::Done);

    let shot = |side, at| (side, From::Shot(at));
    assert_eq!(asa.goals(NORMAL), [shot(0, 3), shot(1, 4), shot(0, 12)]);
    assert_eq!(asa.goals(GOALLESS), []);
    assert_eq!(asa.shots(GOALLESS).unwrap().shots.len(), 16);
    // 2–2, and then an own goal between two shots.
    let own = asa.goals(OWN_GOAL);
    assert_eq!((own.len(), own[4]), (5, (1, From::OwnGoalBefore(10))));
    // Only the final score tells of this one.
    assert_eq!(asa.goals(OWN_GOAL_AT_END), [(0, From::OwnGoalAtEnd)]);
    assert_eq!(asa.goals(EXTRA_TIME), [shot(0, 29)]);
    assert_eq!(asa.shots(EXTRA_TIME).unwrap().shots[29].period, 3);
    let late = [(0, From::OwnGoalBefore(37)), shot(0, 38)];
    assert_eq!(asa.goals(OWN_GOAL_IN_EXTRA_TIME)[3..], late);
    // It was 1–1, and then 3–1 in the shootout, which ASA doesn't list.
    assert_eq!(asa.goals(SHOOTOUT), [shot(0, 18), shot(1, 24)]);
}

#[test]
fn the_shots_have_a_file_of_their_own() {
    let asa = Asa::start("2025");
    asa.pass(MINUTE);
    let file = asa.directory.path().join("2025/playoffs.shots.json");
    let text = std::fs::read_to_string(file).unwrap();
    // A match on each line.
    assert_eq!(text.lines().count(), 9);
    let line = text.lines().find(|line| line.contains(NORMAL)).unwrap();
    let start =
        r#" "gpMOgKWDMz": {"score": [2, 1], "xg": [1.5, 0.5], "shots": [{"period": 1, "minute": "#;
    assert!(line.starts_with(start), "{line}");
    let shots = asa.shots(NORMAL).unwrap().shots;
    assert_eq!(shots.iter().filter(|shot| shot.penalty).count(), 1);
}

#[test]
fn kicks_in_a_shootout_would_not_count() {
    let asa = Asa::start("2025");
    asa.change(|rows| {
        let shot = rows.iter().find(|row| row["game_id"] == SHOOTOUT);
        let mut kick = shot.unwrap().clone();
        let names = ["goal", "home_score", "away_score"];
        for name in names {
            kick[name] = json!(1);
        }
        kick["period_id"] = json!(5);
        rows.push(kick);
    });
    assert_eq!(asa.pass(MINUTE).problems, [""; 0]);
    let shots = asa.shots(SHOOTOUT).unwrap().shots;
    assert_eq!((shots.len(), asa.goals(SHOOTOUT).len()), (46, 2));
}

#[test]
fn shots_that_do_not_add_up_hold_up_no_other_match() {
    let cases: [fn(&mut Vec<Value>); 3] = [
        |rows| a_goal_too_many(rows),
        // The list stops before the first goal, so three are missing.
        |rows| {
            let mut kept = 0;
            rows.retain(|row| {
                kept += usize::from(row["game_id"] == NORMAL);
                row["game_id"] != NORMAL || kept <= 3
            });
        },
        // Both teams got an own goal between the same two shots.
        |rows| {
            let mut shots = normal(rows);
            shots[3]["goal"] = json!(0);
            shots[4]["goal"] = json!(0);
            shots[4]["home_score"] = json!(0);
        },
    ];
    for (n, change) in cases.into_iter().enumerate() {
        let asa = Asa::start("2026");
        asa.change(change);
        let report = asa.pass(MINUTE);
        let problem = "2026/playoffs shots of 7: 1 matches' shots don't add up, such as gpMOgKWDMz";
        assert_eq!(report.problems, [problem], "{n}");
        assert_eq!((asa.shots(NORMAL), asa.count()), (None, 6));
        // The results and xG are there all the same.
        let matches = asa.folder.stage(asa.stage).unwrap().unwrap().matches;
        assert!(matches.iter().all(|m| m.xg.is_some()));

        // Passes are good ones again, until it is asked for again.
        assert_eq!(asa.pass(6 * HOUR).problems, [""; 0]);
        assert_eq!(asa.asked(), [7]);
        assert_eq!(asa.pass(6 * HOUR + MINUTE).problems.len(), 1);
        assert_eq!(asa.asked(), [7]);
    }
}

#[test]
fn shots_we_have_stay_when_new_ones_do_not_add_up() {
    let asa = Asa::start("2026");
    asa.pass(MINUTE);
    let before = asa.shots(NORMAL);
    asa.change(|rows| a_goal_too_many(rows));
    assert_eq!(asa.pass(7 * HOUR).problems.len(), 1);
    assert!(before.is_some());
    assert_eq!(asa.shots(NORMAL), before);
}

#[test]
fn an_answer_that_makes_no_sense_is_rejected_and_waits_an_hour() {
    type Change = fn(&mut Vec<Value>);
    let cases: [(&str, Change); 6] = [
        ("match \"another\" weren't asked for", |rows| {
            rows[0]["game_id"] = json!("another");
        }),
        ("are by another team", |rows| {
            rows[0]["team_id"] = json!("another");
        }),
        ("have a score that goes down", |rows| {
            normal(rows)[14]["home_score"] = json!(0);
        }),
        ("have an unknown period", |rows| {
            rows[0]["period_id"] = json!(6);
        }),
        ("have xG below zero", |rows| {
            rows[0]["shot_xg"] = json!(-0.1);
        }),
        ("it can't be read", |rows| {
            rows[0]["home_score"] = json!(null);
        }),
    ];
    for (reason, change) in cases {
        let asa = Asa::start("2026");
        asa.change(change);
        let report = asa.pass(MINUTE);
        assert_eq!(report.problems.len(), 1, "{reason}");
        assert!(report.problems[0].contains(reason), "{report:?}");
        assert_eq!((asa.count(), asa.asked()), (0, vec![7]));
        asa.pass(60 * MINUTE);
        assert_eq!(asa.asked(), [0; 0]);
        asa.pass(61 * MINUTE);
        assert_eq!(asa.asked(), [7]);
    }
}

#[test]
fn a_match_without_shots_yet_is_asked_about_in_every_pass() {
    let asa = Asa::start("2026");
    asa.change(without_the_normal_match);
    assert_eq!(asa.pass(MINUTE).problems, [""; 0]);
    assert_eq!((asa.count(), asa.asked()), (6, vec![7]));
    for minutes in [6, 11] {
        assert_eq!(asa.pass(minutes * MINUTE).problems, [""; 0]);
        assert_eq!(asa.asked(), [1]);
    }
    // After five days, it's every six hours, as for xG.
    asa.pass(5 * DAY);
    asa.asked();
    asa.pass(5 * DAY + 5 * HOUR);
    assert_eq!(asa.asked(), [0; 0]);
    asa.pass(5 * DAY + 6 * HOUR);
    assert_eq!(asa.asked(), [1]);
}

#[test]
fn a_past_match_is_asked_about_again_only_if_it_changes() {
    let asa = Asa::start("2025");
    asa.pass(MINUTE);
    assert_eq!(asa.asked(), [7]);
    // A month later, the matches and xG are looked at again, and are the same.
    for minutes in [0, 5, 10] {
        asa.pass(31 * DAY + minutes * MINUTE);
    }
    assert_eq!(asa.asked(), [0; 0]);
    assert_eq!(asa.checks().match_shots.len(), 0);

    asa.state.lock().unwrap().xg = 1.25;
    for minutes in [0, 5, 10] {
        asa.pass(62 * DAY + minutes * MINUTE);
    }
    assert_eq!(asa.asked(), [7]);
    assert_eq!(asa.shots(NORMAL).unwrap().xg, Some([1.25, 0.5]));
}

#[test]
fn goals_have_their_scorers() {
    let asa = Asa::start("2025");
    asa.change(|rows| {
        let mut shots = normal(rows);
        for shot in &mut shots {
            shot["shooter_player_name"] = json!("Scorer");
            shot["assist_player_name"] = json!("0");
        }
        shots[4]["assist_player_name"] = json!("Playmaker");
        shots[12]["shooter_player_name"] = json!(null);
    });
    asa.pass(MINUTE);
    let shots = asa.shots(NORMAL).unwrap().shots;
    let named = |at: usize| (shots[at].scorer.as_deref(), shots[at].assist.as_deref());
    assert_eq!(named(3), (Some("Scorer"), None));
    assert_eq!(named(4), (Some("Scorer"), Some("Playmaker")));
    // ASA doesn't say who this was, and we don't ask again.
    assert_eq!(named(12), (Some(""), None));
    // A miss needs no name.
    assert_eq!(named(0), (None, None));
    assert_eq!(asa.asked(), [7]);
    asa.pass(6 * MINUTE);
    assert_eq!(asa.asked(), [0; 0]);
}

#[test]
fn matches_kept_without_scorers_are_asked_about_once_more() {
    let asa = Asa::start("2025");
    asa.pass(MINUTE);
    let mut kept = asa.folder.shots(asa.stage).unwrap();
    for shot in kept.values_mut().flat_map(|kept| &mut kept.shots) {
        shot.scorer = None;
    }
    asa.folder.save_shots(asa.stage, &kept).unwrap();
    asa.asked();
    // All but the match without a goal, and the one with only an own goal.
    asa.pass(6 * MINUTE);
    assert_eq!(asa.asked(), [5]);
    asa.pass(11 * MINUTE);
    assert_eq!(asa.asked(), [0; 0]);
}

#[test]
fn a_past_match_without_shots_waits_a_month() {
    let asa = Asa::start("2025");
    asa.change(without_the_normal_match);
    asa.pass(MINUTE);
    let report = asa.pass(2 * MINUTE);
    // It was asked for, so nothing is left to load.
    assert_eq!((report.problems.len(), report.loading), (0, Loading::Done));
    assert_eq!(asa.asked(), [7]);
    asa.pass(29 * DAY);
    assert_eq!(asa.asked(), [0; 0]);
    for minutes in [1, 6, 11] {
        asa.pass(30 * DAY + minutes * MINUTE);
    }
    assert_eq!(asa.asked(), [1]);
}

#[test]
fn trouble_with_only_the_shots_holds_up_nothing_else() {
    let asa = Asa::start("2026");
    let shots = asa.state.lock().unwrap().shots.take();
    let stages: &'static [Stage] = vec![*asa.stage, *stage("2025/playoffs")].leak();
    let problem = "ASA /nwsl/games/shots: answered HTTP 503";
    let report = asa.pass_with(stages, MINUTE);
    assert_eq!(
        (report.done.len(), &*report.problems),
        (2, &[problem.into()][..])
    );
    // Then the passes and the season before load, though the shots fail again.
    let mut done = Vec::new();
    for minutes in [6, 11, 16] {
        let report = asa.pass_with(stages, minutes * MINUTE);
        assert_eq!(report.problems, [problem]);
        done.extend(report.done);
    }
    let loaded = [
        "2026/playoffs passes of 7",
        "2025/playoffs matches",
        "2025/playoffs xG",
    ];
    assert_eq!(done[..3], loaded.map(|what| format!("{what}: 7 changed")));

    asa.state.lock().unwrap().shots = shots;
    asa.pass_with(stages, 21 * MINUTE);
    let report = asa.pass_with(stages, 26 * MINUTE);
    assert_eq!((report.problems.len(), report.loading), (0, Loading::Done));
}
