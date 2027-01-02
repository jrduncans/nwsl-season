//! Loads stages of every kind from a stand-in for ASA, with made-up matches.

use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{
    catalog, keep_asked_statuses, passing, passing_of, shots, shots_of, stage, start, third_of,
};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::Client;
use nwsl_publisher::catalog::{Catalog, League, STAGES, Size, Stage};
use nwsl_publisher::records::{Folder, Status};
use nwsl_publisher::sync::{self, Loading, Report};
use serde_json::{Value, json};
use tempfile::TempDir;

/// In minutes.
const WEEK: i64 = 7 * 24 * 60;
const DAY: i64 = 24 * 60;

type Lists = BTreeMap<(String, String), Vec<Value>>;

/// ASA, with a list of matches for each season and stage. Every finished match
/// has xG.
struct Asa {
    lists: Arc<Mutex<Lists>>,
    /// What it was asked, less the season and stage.
    asked: Arc<Mutex<Vec<String>>>,
    /// Whether requests for penalties fail.
    no_penalties_now: Arc<Mutex<bool>>,
    client: Client,
    folder: Folder,
    _directory: TempDir,
}

impl Asa {
    fn start() -> Self {
        let lists = Arc::new(Mutex::new(Lists::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let no_penalties_now = Arc::new(Mutex::new(false));
        let shared = (
            Arc::clone(&lists),
            Arc::clone(&asked),
            Arc::clone(&no_penalties_now),
        );
        let url = start(move |request| {
            let lists = shared.0.lock().unwrap();
            if request.path == "/nwsl/games/shots" {
                // `tests/shots.rs` has the tests of these.
                let all = Value::from_iter(lists.values().flatten().cloned());
                return (200, shots_of(&request.query, &all.to_string()));
            }
            if request.path == "/nwsl/teams/xpass" {
                // And `tests/passing.rs` of these.
                let all = Value::from_iter(lists.values().flatten().cloned());
                return (200, passing_of(&request.query, &all.to_string()));
            }
            let query = request.query.replace("%20", " ").replace('+', " ");
            let query = query.replace("%2C", ",");
            let mut named: Vec<_> = query.split('&').collect();
            named.retain(|pair| pair.starts_with("game_id") || pair.contains("_date="));
            let asked = format!("{} {}", request.path, named.join(" "));
            shared.1.lock().unwrap().push(asked.trim().to_owned());
            let value = |name: &str| {
                let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
                pairs
                    .find(|(n, _)| *n == name)
                    .map_or("", |(_, v)| v)
                    .to_owned()
            };
            let mut list = if value("start_date").is_empty() {
                let list = lists.get(&(value("season_name"), value("stage_name")));
                list.cloned().unwrap_or_default()
            } else {
                // ASA takes dates or a season, not both.
                assert_eq!(value("season_name"), "");
                let stages = lists.iter().filter(|(key, _)| key.1 == value("stage_name"));
                let mut list: Vec<_> = stages.flat_map(|(_, list)| list.clone()).collect();
                list.retain(|m| {
                    let date = &m["date_time_utc"].as_str().unwrap()[..10];
                    (&*value("start_date")..=&*value("end_date")).contains(&date)
                });
                list
            };
            let ids = value("game_id");
            if request.path == "/nwsl/teams/xgoals" {
                assert_eq!(ids, "", "ASA fails when it's asked about IDs here");
                if *shared.2.lock().unwrap() {
                    return (404, String::new());
                }
            }
            if !ids.is_empty() {
                list.retain(|m| ids.split(',').any(|id| m["game_id"] == id));
            }
            let body: Vec<_> = match request.path.as_str() {
                "/nwsl/teams" => {
                    let lists = lists.values().flatten();
                    let teams: BTreeSet<_> = lists
                        .flat_map(|m| [&m["home_team_id"], &m["away_team_id"]])
                        .filter_map(Value::as_str)
                        .collect();
                    teams.iter().map(|id| json!({"team_id": id})).collect()
                }
                "/nwsl/games" => {
                    keep_asked_statuses(&query, &mut list);
                    list
                }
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
            asked,
            no_penalties_now,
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
        sync::run(&self.folder, &self.client, catalog(stages), now).unwrap()
    }

    fn ids(&self, stage: &Stage) -> Vec<String> {
        let record = self.folder.stage(stage).unwrap();
        let matches = record.map_or_else(Vec::new, |record| record.matches);
        matches.into_iter().map(|m| m.id).collect()
    }
}

/// The seasons as they were while 2026 was the newest.
fn through_2026() -> &'static [Stage] {
    Catalog::through(STAGES, "2026").stages()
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
            for team in awarded.iter().flat_map(|m| [m.home, m.away]) {
                if !names.iter().any(|name| name == team) {
                    names.push(team.into());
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
            for m in awarded {
                let pair = [m.home, m.away];
                let at = matches.iter().position(|m: &Value| {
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
    for stage in through_2026() {
        asa.list(stage, every_match(stage));
    }
    let (mut passes, mut requests) = (0, 0);
    let loading = sync::run_until_loaded(
        &asa.folder,
        &asa.client,
        Catalog::new(through_2026()),
        Duration::ZERO,
        || Ok(first()),
        |report| {
            assert_eq!(report.problems, [""; 0]);
            assert!(report.done.len() <= 3);
            requests += report.done.len();
            passes += 1;
        },
    );
    assert_eq!(loading.unwrap(), Loading::Done);
    // Matches and xG for each, the shots of 40 matches at a time, and a whole stage's
    // passes at once.
    let with_pages = through_2026()
        .iter()
        .filter(|stage| stage.has_match_pages());
    let shots_and_passes = with_pages.map(|stage| asa.ids(stage).len().div_ceil(40) + 1);
    assert_eq!(
        requests,
        2 * through_2026().len() + shots_and_passes.sum::<usize>()
    );
    // Three to a pass.
    assert_eq!(passes, requests.div_ceil(3));
    // Without the two that were awarded.
    assert_eq!(asa.ids(stage("2021/regular-season")).len(), 118);
    assert_eq!(asa.pass(through_2026(), 1).done, [""; 0]);
}

#[test]
fn loading_stops_when_the_rest_must_wait() {
    let asa = Asa::start();
    let [good, short] = [stage("2016/playoffs"), stage("2016/regular-season")];
    for stage in through_2026() {
        asa.list(stage, every_match(stage));
    }
    asa.list(short, every_match(short)[1..].to_vec());
    let load = |client: &Client| {
        let clock = || Ok(first());
        sync::run_until_loaded(
            &asa.folder,
            client,
            Catalog::new(through_2026()),
            Duration::ZERO,
            clock,
            |_| {},
        )
    };
    assert_eq!(load(&asa.client).unwrap(), Loading::Stuck);
    // It didn't hold up the one after it.
    assert_eq!(asa.ids(good).len(), 3);
    assert_eq!(asa.ids(short), [""; 0]);

    // Without an answer, everything would stay due and it would never stop.
    let nobody = Client::new(start(|_| (503, String::new()))).without_waiting();
    let later = first() + SignedDuration::from_hours(1);
    let report = sync::run(&asa.folder, &nobody, Catalog::new(through_2026()), later).unwrap();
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
    let report = sync::run(&asa.folder, &client, catalog(from_ref(stage)), first()).unwrap();
    assert_eq!(
        report.problems,
        ["2025/challenge-cup-final xG: rejected, it has no xG"]
    );
    assert_eq!(report.loading, Loading::Stuck);
}

/// A stage with a match that kicked off two hours before the second pass, and
/// another a day later.
fn playing() -> (Asa, &'static [Stage]) {
    let asa = Asa::start();
    let stages = from_ref(stage("2026/playoffs"));
    asa.list(&stages[0], vec![scheduled("a", 10), scheduled("b", 34)]);
    asa.pass(stages, 0);
    asa.asked.lock().unwrap().clear();
    (asa, stages)
}

fn scheduled(id: &str, hours: i64) -> Value {
    let kickoff = first() + SignedDuration::from_hours(hours);
    json!({
        "game_id": id, "date_time_utc": kickoff.to_string(), "status": "PreMatch",
        "home_team_id": "home", "away_team_id": "away",
    })
}

fn finish(mut row: Value) -> Value {
    for (name, value) in [("status", json!("FullTime")), ("home_score", json!(1))] {
        row[name] = value;
    }
    row["away_score"] = json!(0);
    row
}

const NOON: i64 = 12 * 60;

#[test]
fn a_match_is_asked_about_by_its_id_once_it_may_be_over() {
    let (asa, stages) = playing();
    let asked = || std::mem::take(&mut *asa.asked.lock().unwrap());
    asa.pass(stages, NOON - 1);
    assert_eq!(asked(), [""; 0]);

    // Nothing yet, and so again in the next pass.
    for pass in 0..2 {
        asa.pass(stages, NOON + 5 * pass);
        assert_eq!(asked(), ["/nwsl/games game_id=a"]);
    }

    // The result comes, and the stage's first xG with it.
    let result = [finish(scheduled("a", 10)), scheduled("b", 34)];
    asa.list(&stages[0], result.to_vec());
    asa.pass(stages, NOON + 10);
    let whole = ["/nwsl/games/xgoals", "/nwsl/teams/xgoals"];
    assert_eq!(asked(), [&["/nwsl/games game_id=a"][..], &whole].concat());
    asa.pass(stages, NOON + 15);
    assert_eq!(asked(), [""; 0]);

    // Six hours later, it looks for corrections. Penalties go by date.
    let report = asa.pass(stages, NOON + 10 + 6 * 60);
    assert_eq!(report.problems, [""; 0]);
    assert_eq!(
        asked(),
        [
            "/nwsl/games game_id=a",
            "/nwsl/games/xgoals game_id=a",
            "/nwsl/teams/xgoals start_date=2026-12-18 end_date=2026-12-20"
        ]
    );
}

#[test]
fn a_match_left_out_of_an_answer_by_id_is_not_missing() {
    let (asa, stages) = playing();
    asa.list(&stages[0], vec![scheduled("b", 34)]);
    for pass in 0..3 {
        let report = asa.pass(stages, NOON + 60 * pass);
        assert_eq!(report.problems, [""; 0]);
    }
    assert_eq!(asa.ids(&stages[0]), ["a", "b"]);
    assert_eq!(
        asa.folder.checks().unwrap()["2026/playoffs"].missing.len(),
        0
    );
}

#[test]
fn a_bad_answer_by_id_is_asked_for_again_in_the_next_pass() {
    let (asa, stages) = playing();
    let answering = |rows: Value| Client::new(start(move |_| (200, rows.to_string())));
    let pass = |client: &Client, minutes| {
        let now = first() + SignedDuration::from_mins(minutes);
        sync::run(&asa.folder, client, catalog(stages), now).unwrap()
    };
    let before = asa.folder.stage(&stages[0]).unwrap();
    // It answers about a match we didn't ask about.
    let other = answering(json!([finish(scheduled("b", 34))]));
    let report = pass(&other, NOON);
    assert_eq!(
        report.problems,
        ["2026/playoffs results of 1: rejected, match \"b\" wasn't asked about"]
    );
    assert_eq!(asa.folder.stage(&stages[0]).unwrap(), before);
    asa.pass(stages, NOON + 5);
    assert_eq!(*asa.asked.lock().unwrap(), ["/nwsl/games game_id=a"]);
}

#[test]
fn xg_does_not_go_away_all_at_once() {
    let asa = Asa::start();
    let stage = stage("2026/challenge-cup-final");
    asa.list(stage, every_match(stage));
    asa.pass(from_ref(stage), 0);
    // It is asked about the matches, and then the xG, after a month.
    let empty = Client::new(start(|request| match request.path.as_str() {
        "/nwsl/games" => (
            200,
            json!([played("2026/challenge-cup-final-0", "home", "away")]).to_string(),
        ),
        _ => (200, "[]".into()),
    }));
    let later = first() + SignedDuration::from_hours(30 * 24);
    let report = sync::run(&asa.folder, &empty, catalog(from_ref(stage)), later).unwrap();
    assert!(report.problems[0].ends_with("it has no xG"), "{report:?}");
}

#[test]
fn a_played_match_missing_from_the_playoffs_goes_after_a_day() {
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
    asa.pass(stages, 2 * WEEK + 60 + DAY - 1);
    assert_eq!(asa.ids(playoffs), ["a", "b"]);
    asa.pass(stages, 2 * WEEK + 60 + DAY + 60);
    assert_eq!(asa.ids(playoffs), ["a"]);
    assert_eq!(missing().len(), 0);
}

#[test]
fn an_unplayed_match_missing_from_the_playoffs_goes_after_an_hour() {
    let playoffs = stage("2026/playoffs");
    let stages = from_ref(playoffs);
    let asa = Asa::start();
    let a = played("a", "home", "away");
    let mut b = played("b", "home", "away");
    b["status"] = json!("PreMatch");
    b["date_time_utc"] = json!("2030-01-01 00:00:00 UTC");
    asa.list(playoffs, vec![a.clone(), b]);
    asa.pass(stages, 0);
    asa.list(playoffs, vec![a]);
    asa.pass(stages, WEEK);
    assert_eq!(asa.ids(playoffs), ["a", "b"]);
    asa.pass(stages, WEEK + 60);
    assert_eq!(asa.ids(playoffs), ["a"]);
}

#[test]
fn places_in_the_playoffs_are_looked_for_once_the_season_ends() {
    let asa = Asa::start();
    // The newest season, with its playoffs.
    let stages = &through_2026()[..2];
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
    // The rest of its shots, and its passes.
    for minutes in [5, 10, 15] {
        asa.pass(stages, minutes);
    }
    assert_eq!(asa.pass(stages, 60).done, [""; 0]);

    asa.list(season, every_match(season));
    asa.list(playoffs, every_match(playoffs)[..4].to_vec());
    // The season's last result, its xG, and the rest of the season come first.
    asa.pass(stages, WEEK);
    asa.pass(stages, WEEK + 5);
    assert_eq!(asa.ids(playoffs).len(), 4);
    asa.list(playoffs, every_match(playoffs));
    asa.pass(stages, WEEK + 64);
    assert_eq!(asa.ids(playoffs).len(), 4);
    asa.pass(stages, WEEK + 65);
    assert_eq!(asa.ids(playoffs).len(), 7);
}

/// A small regular season that is under way, with a match played and one to come.
fn small_season() -> &'static Stage {
    let season = stage("2026/regular-season");
    let size = Size::Even {
        teams: 2,
        matches_each: 2,
        awarded: &[],
    };
    let league = season.league.as_ref().map(|league| League {
        outcomes: league.outcomes,
        deductions: &[],
    });
    Box::leak(Box::new(Stage {
        season: season.season,
        kind: season.kind,
        size,
        league,
    }))
}

#[test]
fn a_season_that_is_under_way_loads_with_its_matches_to_come() {
    let asa = Asa::start();
    let season = small_season();
    asa.list(
        season,
        vec![played("a", "home", "away"), scheduled("b", 48)],
    );
    let report = asa.pass(from_ref(season), 0);
    assert_eq!(report.problems, [""; 0]);
    assert_eq!(asa.ids(season), ["a", "b"]);
}

#[test]
fn a_schedule_is_looked_for_every_hour_until_it_is_published() {
    let asa = Asa::start();
    let stages = from_ref(small_season());
    asa.pass(stages, 0);
    asa.list(&stages[0], vec![scheduled("a", 48), scheduled("b", 72)]);
    asa.pass(stages, 59);
    assert_eq!(asa.ids(&stages[0]), [""; 0]);
    asa.pass(stages, 60);
    assert_eq!(asa.ids(&stages[0]), ["a", "b"]);
}

#[test]
fn the_current_challenge_cup_is_looked_for_every_day_until_it_is_listed() {
    let asa = Asa::start();
    let stages = from_ref(stage("2026/challenge-cup-final"));
    asa.pass(stages, 0);
    // ASA lists it the day after a check, days before it is played.
    asa.list(&stages[0], vec![scheduled("cup", 72)]);
    asa.pass(stages, DAY - 1);
    assert_eq!(asa.ids(&stages[0]), [""; 0]);
    asa.pass(stages, DAY);
    assert_eq!(asa.ids(&stages[0]), ["cup"]);
    // Then only its result is.
    asa.asked.lock().unwrap().clear();
    asa.pass(stages, 2 * DAY);
    assert_eq!(*asa.asked.lock().unwrap(), [""; 0]);
}

#[test]
fn a_problem_that_lasts_leaves_no_good_pass_in_between() {
    let asa = Asa::start();
    let stages = from_ref(small_season());
    let good = vec![played("a", "home", "away"), scheduled("b", 480)];
    asa.list(&stages[0], good.clone());
    asa.pass(stages, 0);
    asa.list(&stages[0], good[..1].to_vec());

    let went_wrong = |minutes| !asa.pass(stages, minutes).problems.is_empty();
    assert!(went_wrong(WEEK));
    // It may have been a slip, so the wait for another try doesn't count yet.
    assert!(!went_wrong(WEEK + 5));
    for minutes in (60..=180).step_by(5) {
        assert!(went_wrong(WEEK + minutes), "{minutes}");
    }
    let report = asa.pass(stages, WEEK + 185);
    let since = first() + SignedDuration::from_mins(WEEK);
    let problem = format!("2026/regular-season matches: no answer we could use since {since}");
    assert_eq!(report.problems, [problem]);

    asa.list(&stages[0], good);
    assert!(!went_wrong(WEEK + 240));
    assert!(!went_wrong(WEEK + 245));
}

#[test]
fn a_past_season_that_keeps_failing_says_so_only_when_it_is_tried() {
    let asa = Asa::start();
    let stages = from_ref(stage("2025/challenge-cup-final"));
    asa.list(&stages[0], every_match(&stages[0]));
    asa.pass(stages, 0);
    asa.list(&stages[0], Vec::new());
    let month = 30 * 24 * 60;
    // The third is its xG, which waited for the matches.
    for (minutes, count) in [(0, 1), (60, 1), (65, 1), (70, 0)] {
        let report = asa.pass(stages, month + minutes);
        assert_eq!(report.problems.len(), count, "{minutes}");
    }
}

#[test]
fn an_abandoned_match_can_be_resumed_or_replayed() {
    let (asa, stages) = playing();
    let playoffs = &stages[0];
    let mut row = scheduled("a", 10);
    row["status"] = json!("Abandoned");
    asa.list(playoffs, vec![row, scheduled("b", 34)]);
    asa.pass(stages, NOON);
    let status = || {
        let matches = asa.folder.stage(playoffs).unwrap().unwrap().matches;
        matches.into_iter().find(|m| m.id == "a").unwrap()
    };
    assert_eq!(status().status, Status::Abandoned);

    // Six hours later, ASA has a new date, and then a result.
    asa.list(playoffs, vec![scheduled("a", 100), scheduled("b", 34)]);
    asa.pass(stages, NOON + 6 * 60);
    assert_eq!(status().status, Status::PreMatch);
    asa.list(
        playoffs,
        vec![finish(scheduled("a", 100)), scheduled("b", 34)],
    );
    asa.pass(stages, 102 * 60);
    assert_eq!(status().status, Status::FullTime);
}

#[test]
fn xg_for_a_match_that_is_not_finished_holds_up_no_other() {
    let asa = Asa::start();
    let season = small_season();
    let mut abandoned = played("b", "away", "home");
    abandoned["status"] = json!("Abandoned");
    let rows = [played("a", "home", "away"), abandoned];
    let client = Client::new(start(move |request| {
        let body = match request.path.as_str() {
            "/nwsl/teams" => json!([{"team_id": "home"}, {"team_id": "away"}]),
            "/nwsl/games" => json!(rows),
            "/nwsl/games/xgoals" => rows.iter().map(xg).collect(),
            "/nwsl/games/shots" => rows[..1].iter().flat_map(shots).collect(),
            "/nwsl/teams/xpass" => {
                let third = third_of(&request.query);
                rows[..1].iter().flat_map(|m| passing(m, third)).collect()
            }
            _ => rows.iter().flat_map(no_penalties).collect(),
        };
        (200, body.to_string())
    }));
    let report = sync::run(&asa.folder, &client, catalog(from_ref(season)), first()).unwrap();
    assert_eq!(report.problems, [""; 0]);
    let matches = asa.folder.stage(season).unwrap().unwrap().matches;
    let with_xg = matches.iter().filter(|m| m.xg.is_some());
    assert_eq!(with_xg.map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a"]);
}

#[test]
fn a_clock_that_was_ahead_holds_nothing_up() {
    let (asa, stages) = playing();
    asa.pass(stages, 365 * 24 * 60);
    asa.list(
        &stages[0],
        vec![finish(scheduled("a", 10)), scheduled("b", 34)],
    );
    asa.pass(stages, NOON);
    let matches = asa.folder.stage(&stages[0]).unwrap().unwrap().matches;
    assert_eq!(matches[0].status, Status::FullTime);
}

#[test]
fn a_check_that_failed_is_tried_again_though_the_season_has_just_ended() {
    let asa = Asa::start();
    let stages = from_ref(small_season());
    let [a, b] = [played("a", "home", "away"), scheduled("b", 166)];
    asa.list(&stages[0], vec![a.clone(), b.clone()]);
    asa.pass(stages, 0);
    asa.list(&stages[0], vec![a.clone()]);
    let report = asa.pass(stages, WEEK);
    assert!(report.problems[0].contains("it has 1 matches, not 2"));

    // The last result comes. A finished season is only checked every 30 days.
    asa.list(&stages[0], vec![finish(b.clone())]);
    asa.pass(stages, WEEK + 5);
    asa.list(&stages[0], vec![a, finish(b)]);
    for minutes in [60, 65] {
        let report = asa.pass(stages, WEEK + minutes);
        assert_eq!(report.problems, [""; 0], "{minutes}");
    }
}

#[test]
fn penalties_that_fail_to_load_are_asked_for_in_every_pass() {
    let (asa, stages) = playing();
    let [a, b] = [scheduled("a", 10), scheduled("b", 34)].map(finish);
    asa.list(&stages[0], vec![a.clone(), scheduled("b", 34)]);
    asa.pass(stages, NOON);
    asa.list(&stages[0], vec![a, b]);
    *asa.no_penalties_now.lock().unwrap() = true;
    let later = NOON + 24 * 60;
    for pass in 0..4 {
        let report = asa.pass(stages, later + 5 * pass);
        assert!(report.problems[0].contains("no penalties"), "{pass}");
    }
    *asa.no_penalties_now.lock().unwrap() = false;
    assert_eq!(asa.pass(stages, later + 20).problems, [""; 0]);
    let matches = asa.folder.stage(&stages[0]).unwrap().unwrap().matches;
    assert!(
        matches
            .iter()
            .all(|m| m.xg.as_ref().unwrap().penalty.is_some())
    );
}
