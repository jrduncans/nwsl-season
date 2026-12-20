//! Loads every stage from the rows that the Go server got from ASA, and checks
//! that the records match its database. `mise run site-check-sync` runs it.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};

use common::start;
use jiff::Timestamp;
use nwsl_site::asa::Client;
use nwsl_site::catalog::STAGES;
use nwsl_site::records::{Folder, Match, Penalty, Status, Xg};
use nwsl_site::sync::{self, Loading};
use serde_json::Value;
use tempfile::TempDir;

/// A match as Go stored it.
fn expected(row: &Value) -> Match {
    let text = |name: &str| row[name].as_str().unwrap().to_owned();
    let number = |name: &str| row[name].as_u64().map(|n| u32::try_from(n).unwrap());
    let flag = |name: &str| row[name].as_u64().map(|n| n == 1);
    let time = |name: &str| -> Timestamp {
        let iso = text(name).replace(" UTC", "Z").replace(' ', "T");
        iso.parse().unwrap()
    };
    let pair = |home: &str, away: &str| Some([number(home)?, number(away)?]);
    let decimals = |home: &str, away: &str| Some([row[home].as_f64()?, row[away].as_f64()?]);
    Match {
        id: text("id"),
        kickoff: time("kickoff"),
        matchday: number("matchday"),
        home: text("home"),
        away: text("away"),
        stadium: row["stadium"].as_str().map(str::to_owned),
        status: match text("status").as_str() {
            "PreMatch" => Status::PreMatch,
            "FullTime" => Status::FullTime,
            "Abandoned" => Status::Abandoned,
            other => panic!("status {other:?}"),
        },
        score: pair("home_score", "away_score"),
        minutes: number("minutes"),
        knockout: flag("knockout"),
        extra_time: flag("extra_time"),
        penalties: flag("penalties"),
        shootout: pair("home_shootout", "away_shootout"),
        asa_updated: (!text("updated").is_empty()).then(|| time("updated")),
        xg: decimals("home_xg", "away_xg").map(|all| Xg {
            all,
            points: decimals("home_xpoints", "away_xpoints"),
            penalty: decimals("home_penalty_xg", "away_penalty_xg").map(|xg| Penalty {
                xg,
                goals: pair("home_penalty_goals", "away_penalty_goals").unwrap(),
            }),
        }),
    }
}

#[test]
#[ignore = "it needs the Go server's database; run mise run site-check-sync"]
fn records_match_the_go_database() {
    let export = PathBuf::from(env::var_os("NWSL_SITE_GO_EXPORT").expect("NWSL_SITE_GO_EXPORT"));
    let read = |name: &str| -> Value {
        serde_json::from_slice(&fs::read(export.join(name)).unwrap()).unwrap()
    };
    let teams = read("teams.json");
    // ASA's answers, by what was asked for.
    let mut answers = BTreeMap::new();
    let mut go = BTreeMap::<_, Vec<_>>::new();
    for row in read("matches.json").as_array().unwrap() {
        let key = |subject: &str| {
            let part = |name: &str| row[name].as_str().unwrap().to_owned();
            (subject.to_owned(), part("season"), part("stage"))
        };
        let mut add = |subject, rows: &[Value]| {
            let answer: &mut Vec<Value> = answers.entry(key(subject)).or_default();
            answer.extend_from_slice(rows);
        };
        add("/nwsl/games", &[row["asa_match"].clone()]);
        if !row["asa_xg"].is_null() {
            add("/nwsl/games/xgoals", &[row["asa_xg"].clone()]);
        }
        if let Some(rows) = row["asa_penalties"].as_array() {
            add("/nwsl/teams/xgoals", rows);
        }
        let (_, season, stage) = key("");
        go.entry((season, stage)).or_default().push(expected(row));
    }
    let url = start(move |request| {
        if request.path == "/nwsl/teams" {
            return (200, teams.to_string());
        }
        let query = request.query.replace("%20", " ").replace('+', " ");
        let value = |name: &str| {
            let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
            pairs.find(|(n, _)| *n == name).unwrap().1.to_owned()
        };
        let key = (request.path, value("season_name"), value("stage_name"));
        let rows = answers.get(&key).cloned().unwrap_or_default();
        (200, Value::from(rows).to_string())
    });

    let directory = TempDir::new().unwrap();
    let folder = Folder::new(directory.path());
    let mut problems = Vec::new();
    let loading = sync::run_until_loaded(
        &folder,
        &Client::new(url),
        STAGES,
        Duration::ZERO,
        || Ok("2026-12-19T12:00:00Z".parse().unwrap()),
        |report| problems.extend_from_slice(&report.problems),
    );
    assert_eq!(problems, [""; 0]);
    assert_eq!(loading.unwrap(), Loading::Done);

    let mut compared = 0;
    for stage in STAGES {
        let key = (stage.season.to_owned(), stage.asa_name().to_owned());
        let mut go = go.remove(&key).unwrap_or_default();
        go.sort_by(|a, b| (a.kickoff, &a.id).cmp(&(b.kickoff, &b.id)));
        let ours = folder
            .stage(stage)
            .unwrap()
            .map_or_else(Vec::new, |s| s.matches);
        assert_eq!(ours.len(), go.len(), "{}", stage.key());
        for (ours, go) in ours.iter().zip(&go) {
            assert_eq!(ours, go, "{}", stage.key());
        }
        compared += ours.len();
    }
    assert!(go.is_empty(), "stages that only Go has: {:?}", go.keys());
    println!("{compared} matches in {} stages are the same", STAGES.len());
}
