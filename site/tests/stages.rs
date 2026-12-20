//! Loads stages of every kind from a stand-in for ASA, with made-up matches.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{stage, start};
use jiff::{SignedDuration, Timestamp};
use nwsl_site::asa::Client;
use nwsl_site::catalog::{STAGES, Size, Stage};
use nwsl_site::records::Folder;
use nwsl_site::sync::{self, Loading, Report};
use serde_json::{Value, json};
use tempfile::TempDir;

/// In minutes.
const WEEK: i64 = 7 * 24 * 60;

type Lists = BTreeMap<(String, String), Vec<Value>>;

/// ASA, with a list of matches for each season and stage. Every finished match
/// has xG.
struct Asa {
    lists: Arc<Mutex<Lists>>,
    client: Client,
    folder: Folder,
    _directory: TempDir,
}

impl Asa {
    fn start() -> Self {
        let lists = Arc::new(Mutex::new(Lists::new()));
        let shared = Arc::clone(&lists);
        let url = start(move |request| {
            let lists = shared.lock().unwrap();
            let query = request.query.replace("%20", " ").replace('+', " ");
            let value = |name: &str| {
                let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
                pairs
                    .find(|(n, _)| *n == name)
                    .map_or("", |(_, v)| v)
                    .to_owned()
            };
            let list = lists.get(&(value("season_name"), value("stage_name")));
            let list = list.map_or(&[][..], Vec::as_slice);
            let body: Vec<_> = match request.path.as_str() {
                "/nwsl/teams" => {
                    let lists = lists.values().flatten();
                    let teams: BTreeSet<_> = lists
                        .flat_map(|m| [&m["home_team_id"], &m["away_team_id"]])
                        .filter_map(Value::as_str)
                        .collect();
                    teams.iter().map(|id| json!({"team_id": id})).collect()
                }
                "/nwsl/games" => list.to_vec(),
                "/nwsl/games/xgoals" => list.iter().filter(is_played).map(xg).collect(),
                _ => list
                    .iter()
                    .filter(is_played)
                    .flat_map(no_penalties)
                    .collect(),
            };
            (200, Value::from(body).to_string())
        });
        let directory = TempDir::new().unwrap();
        Self {
            lists,
            client: Client::new(url).without_waiting(),
            folder: Folder::new(directory.path()),
            _directory: directory,
        }
    }

    fn list(&self, stage: &Stage, matches: Vec<Value>) {
        let key = (stage.season.into(), stage.asa_name().into());
        self.lists.lock().unwrap().insert(key, matches);
    }

    fn pass(&self, stages: &'static [Stage], minutes: i64) -> Report {
        let now = first() + SignedDuration::from_mins(minutes);
        sync::run(&self.folder, &self.client, stages, now).unwrap()
    }

    fn ids(&self, stage: &Stage) -> Vec<String> {
        let record = self.folder.stage(stage).unwrap();
        let matches = record.map_or_else(Vec::new, |record| record.matches);
        matches.into_iter().map(|m| m.id).collect()
    }
}

fn first() -> Timestamp {
    "2026-12-19T12:00:00Z".parse().unwrap()
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "for filter")]
fn is_played(m: &&Value) -> bool {
    m["status"] == "FullTime"
}

fn played(id: &str, home: &str, away: &str) -> Value {
    json!({
        "game_id": id, "date_time_utc": "2026-11-08 00:00:00 UTC", "status": "FullTime",
        "home_team_id": home, "away_team_id": away, "home_score": 1, "away_score": 0,
    })
}

fn xg(m: &Value) -> Value {
    json!({
        "game_id": m["game_id"], "home_team_id": m["home_team_id"],
        "away_team_id": m["away_team_id"], "home_team_xgoals": 1.5, "away_team_xgoals": 0.5,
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

/// As many matches as a stage has, less any that were awarded.
fn every_match(stage: &Stage) -> Vec<Value> {
    let id = |n: usize| format!("{}-{n}", stage.key());
    match stage.size {
        Size::Matches(count) | Size::Filling(count) => {
            (0..count).map(|n| played(&id(n), "home", "away")).collect()
        }
        Size::Even {
            teams,
            matches_each,
            awarded,
        } => {
            // The awarded matches' teams, and then others.
            let mut names: Vec<String> = Vec::new();
            for team in awarded.iter().flatten() {
                if !names.iter().any(|name| name == team) {
                    names.push((*team).into());
                }
            }
            names.extend((names.len()..teams).map(|n| format!("team {n}")));
            // Seat them in a circle, and pair each with those at each distance.
            let mut matches = Vec::new();
            for round in 0..matches_each / 2 {
                let distance = round % (teams - 1) + 1;
                for home in 0..teams {
                    let away = (home + distance) % teams;
                    matches.push(played(&id(matches.len()), &names[home], &names[away]));
                }
            }
            for pair in awarded {
                let at = matches.iter().position(|m| {
                    let teams = [&m["home_team_id"], &m["away_team_id"]];
                    pair.iter().all(|team| teams.contains(&&json!(team)))
                });
                matches.remove(at.unwrap());
            }
            matches
        }
    }
}

#[test]
fn every_stage_loads_and_then_nothing_is_due() {
    let asa = Asa::start();
    for stage in STAGES {
        asa.list(stage, every_match(stage));
    }
    let mut passes = 0;
    let loading = sync::run_until_loaded(
        &asa.folder,
        &asa.client,
        STAGES,
        Duration::ZERO,
        || Ok(first()),
        |report| {
            assert_eq!(report.problems, [""; 0]);
            assert!(report.done.len() <= 3);
            passes += 1;
        },
    );
    assert_eq!(loading.unwrap(), Loading::Done);
    // Matches and xG for each, three to a pass.
    assert_eq!(passes, (2 * STAGES.len()).div_ceil(3));
    // Without the two that were awarded.
    assert_eq!(asa.ids(stage("2021/regular-season")).len(), 118);
    assert_eq!(asa.pass(STAGES, 1).done, [""; 0]);
}

#[test]
fn loading_stops_when_the_rest_must_wait() {
    let asa = Asa::start();
    let [good, short] = [stage("2016/playoffs"), stage("2016/regular-season")];
    for stage in STAGES {
        asa.list(stage, every_match(stage));
    }
    asa.list(short, every_match(short)[1..].to_vec());
    let load = |client: &Client| {
        let clock = || Ok(first());
        sync::run_until_loaded(&asa.folder, client, STAGES, Duration::ZERO, clock, |_| {})
    };
    assert_eq!(load(&asa.client).unwrap(), Loading::Stuck);
    // It didn't hold up the one after it.
    assert_eq!(asa.ids(good).len(), 3);
    assert_eq!(asa.ids(short), [""; 0]);

    // Without an answer, everything would stay due and it would never stop.
    let nobody = Client::new(start(|_| (503, String::new()))).without_waiting();
    let later = first() + SignedDuration::from_hours(1);
    let report = sync::run(&asa.folder, &nobody, STAGES, later).unwrap();
    assert_eq!(report.loading, Loading::Stuck);
}

#[test]
fn only_the_current_season_can_be_unpublished() {
    let asa = Asa::start();
    for key in ["2026/regular-season", "2026/playoffs"] {
        let report = asa.pass(from_ref(stage(key)), 0);
        assert_eq!((report.done.len(), report.loading), (1, Loading::Done));
    }
    let report = asa.pass(from_ref(stage("2025/playoffs")), 0);
    assert_eq!(
        report.problems,
        ["2025/playoffs matches: rejected, it has 0 matches, not 7"]
    );
    assert_eq!(report.loading, Loading::Stuck);
}

#[test]
fn a_past_season_without_xg_is_rejected() {
    let asa = Asa::start();
    let stage = stage("2025/challenge-cup-final");
    let client = Client::new(start(|request| match request.path.as_str() {
        "/nwsl/teams" => (
            200,
            json!([{"team_id": "home"}, {"team_id": "away"}]).to_string(),
        ),
        "/nwsl/games" => (200, json!([played("only", "home", "away")]).to_string()),
        _ => (200, "[]".into()),
    }));
    let report = sync::run(&asa.folder, &client, from_ref(stage), first()).unwrap();
    assert_eq!(
        report.problems,
        ["2025/challenge-cup-final xG: rejected, it has no xG"]
    );
    assert_eq!(report.loading, Loading::Stuck);
}

#[test]
fn a_match_missing_from_the_playoffs_goes_after_an_hour() {
    let playoffs = stage("2026/playoffs");
    let stages = from_ref(playoffs);
    let asa = Asa::start();
    let [a, b] = ["a", "b"].map(|id| played(id, "home", "away"));
    asa.list(playoffs, vec![a.clone(), b.clone()]);
    asa.pass(stages, 0);
    assert_eq!(asa.ids(playoffs), ["a", "b"]);
    let missing = || {
        asa.folder.checks().unwrap()["2026/playoffs"]
            .missing
            .clone()
    };

    // A week later one is gone. It stays, marked.
    asa.list(playoffs, vec![a.clone()]);
    asa.pass(stages, WEEK);
    assert_eq!(asa.ids(playoffs), ["a", "b"]);
    assert_eq!(missing().len(), 1);

    // An hour later it is back, and so the mark goes.
    asa.list(playoffs, vec![a.clone(), b]);
    asa.pass(stages, WEEK + 59);
    assert_eq!(missing().len(), 1);
    asa.pass(stages, WEEK + 60);
    assert_eq!(missing().len(), 0);

    // It goes again, and this time it stays away.
    asa.list(playoffs, vec![a]);
    asa.pass(stages, 2 * WEEK + 60);
    let marked = missing();
    assert_eq!(marked.len(), 1);
    // An empty list says nothing about any match, so it doesn't count.
    asa.list(playoffs, Vec::new());
    let report = asa.pass(stages, 2 * WEEK + 120);
    assert!(report.problems[0].ends_with("it has no matches"));
    assert_eq!(asa.ids(playoffs), ["a", "b"]);
    assert_eq!(missing(), marked);
    asa.list(playoffs, vec![played("a", "home", "away")]);
    asa.pass(stages, 2 * WEEK + 180);
    assert_eq!(asa.ids(playoffs), ["a"]);
    assert_eq!(missing().len(), 0);
}

#[test]
fn places_in_the_playoffs_are_looked_for_once_the_season_ends() {
    let asa = Asa::start();
    // The newest season, with its playoffs.
    let stages = &STAGES[..2];
    let [season, playoffs] = [&stages[0], &stages[1]];
    assert_eq!(playoffs.key(), "2026/playoffs");
    let mut matches = every_match(season);
    let last = matches.len() - 1;
    for (name, value) in [("status", json!("PreMatch")), ("home_score", Value::Null)] {
        matches[last][name] = value;
    }
    matches[last]["away_score"] = Value::Null;
    asa.list(season, matches);
    let report = asa.pass(stages, 0);
    assert_eq!(report.problems, [""; 0]);
    assert_eq!(asa.pass(stages, 60).done, [""; 0]);

    asa.list(season, every_match(season));
    asa.list(playoffs, every_match(playoffs)[..4].to_vec());
    asa.pass(stages, WEEK);
    assert_eq!(asa.ids(playoffs).len(), 4);
    asa.list(playoffs, every_match(playoffs));
    asa.pass(stages, WEEK + 59);
    assert_eq!(asa.ids(playoffs).len(), 4);
    asa.pass(stages, WEEK + 60);
    assert_eq!(asa.ids(playoffs).len(), 7);
}
