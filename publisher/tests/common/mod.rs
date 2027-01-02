//! Stand-ins for the services, and the 2016 season as ASA sent it.
#![allow(dead_code, reason = "each test file uses its own part")]

use std::net::Ipv4Addr;
use std::slice::from_ref;
use std::sync::mpsc;
use std::thread;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode};
use jiff::Timestamp;
use nwsl_publisher::asa::Client;
use nwsl_publisher::catalog::{Catalog, STAGES, Stage};
use nwsl_publisher::disk;
use nwsl_publisher::records::{Folder, Match, Status};
use nwsl_publisher::saved::Saved;
use nwsl_publisher::sync;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;

pub const TEAMS: &str = include_str!("../testdata/2016/teams.json");
pub const MATCHES: &str = include_str!("../testdata/2016/matches.json");
pub const XG: &str = include_str!("../testdata/2016/xg.json");
pub const PENALTIES: &str = include_str!("../testdata/2016/penalties.json");

pub fn stage(key: &str) -> &'static Stage {
    let mut stages = STAGES.iter();
    stages.find(|stage| stage.key() == key).unwrap()
}

/// These stages, while 2026 is the current season.
pub fn catalog(stages: &'static [Stage]) -> Catalog {
    Catalog::new(stages).with_current("2026")
}

pub fn season_2016() -> &'static Stage {
    stage("2016/regular-season")
}

/// A match that hasn't been played, with nothing that ASA can leave out. A test says what
/// else its match has with `Match { score, ..scheduled(…) }`. The library's own tests have
/// the same as `Match::scheduled`, which these can't reach.
pub fn scheduled(id: &str, kickoff: Timestamp, [home, away]: [&str; 2]) -> Match {
    Match {
        id: id.into(),
        kickoff,
        matchday: None,
        home: home.into(),
        away: away.into(),
        stadium: None,
        status: Status::PreMatch,
        score: None,
        minutes: None,
        knockout: None,
        extra_time: None,
        penalties: None,
        shootout: None,
        asa_updated: None,
        xg: None,
    }
}

/// A request that a stand-in got.
pub struct Received {
    pub method: String,
    pub path: String,
    pub query: String,
    pub authorization: String,
    pub honeycomb_key: String,
    pub content_type: String,
    pub body: String,
}

/// Starts a stand-in that answers each request with a status and JSON. Returns
/// its address. It stops with the test. The test's files then don't wait for the disk.
pub fn start(answer: impl Fn(Received) -> (u16, String) + Send + Sync + Clone + 'static) -> String {
    disk::skip_waiting();
    let handle = move |request: Request<Body>| {
        let answer = answer.clone();
        async move {
            let (parts, body) = request.into_parts();
            let header = |name| {
                let value = parts.headers.get(name);
                value.map_or("", |v| v.to_str().unwrap()).to_owned()
            };
            let body = to_bytes(body, usize::MAX).await.unwrap();
            let (status, body) = answer(Received {
                method: parts.method.to_string(),
                path: parts.uri.path().into(),
                query: parts.uri.query().unwrap_or_default().into(),
                authorization: header("Authorization"),
                honeycomb_key: header("x-honeycomb-team"),
                content_type: header("Content-Type"),
                body: String::from_utf8(body.to_vec()).unwrap(),
            });
            Response::builder()
                .status(StatusCode::from_u16(status).unwrap())
                .body(Body::from(body))
                .unwrap()
        }
    };
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            sender.send(listener.local_addr().unwrap()).unwrap();
            let router = Router::new().fallback(handle);
            axum::serve(listener, router).await.unwrap();
        });
    });
    format!("http://{}", receiver.recv().unwrap())
}

/// The 2016 season, in a folder of its own.
pub struct Site {
    pub folder: Folder,
    /// The only stage that is loaded.
    pub stages: &'static [Stage],
    pub saved: Saved,
    pub directory: TempDir,
}

impl Site {
    pub fn catalog(&self) -> Catalog {
        catalog(self.stages)
    }
}

/// Starts a stand-in for ASA that has the season. Returns its address.
pub fn start_asa() -> String {
    start(|request| {
        let body = match request.path.as_str() {
            "/nwsl/teams" => TEAMS,
            "/nwsl/games" => MATCHES,
            "/nwsl/games/xgoals" => XG,
            "/nwsl/games/shots" => return (200, shots_of(&request.query, MATCHES)),
            "/nwsl/teams/xpass" => return (200, passing_of(&request.query, MATCHES)),
            _ => PENALTIES,
        };
        (200, body.into())
    })
}

/// Loads the season into a new folder.
pub fn load() -> Site {
    let url = start_asa();
    let stages = from_ref(season_2016());
    let directory = TempDir::new().unwrap();
    let folder = Folder::new(directory.path().join("records"));
    let now = "2026-12-19T12:00:00Z".parse().unwrap();
    // The second gets the rest of the shots, and the passes.
    for _ in 0..2 {
        let report = sync::run(&folder, &Client::new(&url), catalog(stages), now).unwrap();
        assert!(report.problems.is_empty(), "{report:?}");
    }
    Site {
        folder,
        stages,
        saved: Saved::new(directory.path().join("site")),
        directory,
    }
}

/// Leaves only the matches that ASA would list: the finished ones, unless the
/// request asks for others.
pub fn keep_asked_statuses(query: &str, matches: &mut Vec<Value>) {
    let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
    let asked = pairs.find(|(name, _)| *name == "status");
    let asked = asked.map_or("FullTime".into(), |(_, value)| value.replace("%2C", ","));
    // Statuses that ASA doesn't have are for testing what happens if it did.
    let known = ["Abandoned", "FullTime", "PreMatch"];
    matches.retain(|m| {
        let status = m["status"].as_str().unwrap();
        !known.contains(&status) || asked.split(',').any(|asked| asked == status)
    });
}

/// Answers a request for shots, given ASA's answer about the matches. The shots are made
/// up from the scores.
pub fn shots_of(query: &str, matches: &str) -> String {
    let matches: Vec<Value> = serde_json::from_str(matches).unwrap();
    let query = query.replace("%2C", ",").replace("%2F", "/");
    let query = query.replace("%20", " ").replace('+', " ");
    let ids = query.strip_prefix("game_id=").expect("it takes only IDs");
    let ids: Vec<_> = ids.split(',').collect();
    assert!(ids.len() <= 40, "it was asked about {} at once", ids.len());
    let asked = matches
        .iter()
        .filter(|m| m["status"] == "FullTime" && ids.contains(&m["game_id"].as_str().unwrap()));
    Value::from_iter(asked.flat_map(shots)).to_string()
}

/// A miss, and then the shots that make a match's score, the home team's first.
pub fn shots(m: &Value) -> Vec<Value> {
    let shot = |order: u64, team: &str, goal: bool, [home, away]: [u64; 2]| {
        json!({
            "game_id": m["game_id"], "team_id": m[team], "period_id": 1, "game_minute": order,
            "expanded_minute": order + 1, "shot_order": order, "goal": u8::from(goal),
            "pattern_of_play": "Regular", "shot_xg": 0.1, "shot_psxg": 0,
            "home_score": home, "away_score": away,
        })
    };
    let [home, away] = ["home_score", "away_score"].map(|name| m[name].as_u64().unwrap());
    let mut shots = vec![shot(0, "home_team_id", false, [0, 0])];
    shots.extend((0..home).map(|n| shot(n + 1, "home_team_id", true, [n, 0])));
    shots.extend((0..away).map(|n| shot(home + n + 1, "away_team_id", true, [home, n])));
    shots
}

/// Answers a request for passes from a third of the field, given ASA's answer about the
/// matches. It has every played match's, whatever the dates are.
pub fn passing_of(query: &str, matches: &str) -> String {
    let third = third_of(query);
    let matches: Vec<Value> = serde_json::from_str(matches).unwrap();
    let played = matches.iter().filter(|m| m["status"] == "FullTime");
    Value::from_iter(played.flat_map(|m| passing(m, third))).to_string()
}

/// Which third of the field a request for passes asks about, from the passing team's own.
pub fn third_of(query: &str) -> usize {
    let asked = |third: &&str| query.contains(&format!("pass_origin_third={third}"));
    let third = ["Defensive", "Middle", "Attacking"].iter().position(asked);
    third.expect("it names a third")
}

/// A match's passes from one third, as each team's row has them. The home team tries 300 of
/// the 500 from all three, and completes 230.
pub fn passing(m: &Value, third: usize) -> [Value; 2] {
    let (home, away) = ([100, 150, 50][third], [80, 90, 30][third]);
    let completed = [0.8, 0.8, 0.6][third];
    [("home_team_id", home, away), ("away_team_id", away, home)].map(|(team, own, other)| {
        json!({
            "game_id": m["game_id"], "team_id": m[team], "attempted_passes_for": own,
            "pass_completion_percentage_for": completed, "attempted_passes_against": other,
        })
    })
}

/// Changes the rows of an answer.
pub fn edit(answer: &str, change: impl FnOnce(&mut Vec<Value>)) -> String {
    let mut rows: Vec<Value> = serde_json::from_str(answer).unwrap();
    change(&mut rows);
    serde_json::to_string(&rows).unwrap()
}
