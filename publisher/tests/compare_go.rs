//! Loads every stage from the rows that the Go server got from ASA, and checks
//! that the records match its database. `mise run publisher-check-sync` runs it.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};

use common::start;
use nwsl_publisher::asa::Client;
use nwsl_publisher::catalog::STAGES;
use nwsl_publisher::records::Folder;
use nwsl_publisher::sync::{self, Loading};
use serde_json::Value;
use tempfile::TempDir;

#[test]
#[ignore = "it needs the Go server's database; run mise run publisher-check-sync"]
fn records_match_the_go_database() {
    let export =
        PathBuf::from(env::var_os("NWSL_PUBLISHER_GO_EXPORT").expect("NWSL_PUBLISHER_GO_EXPORT"));
    let read = |name: &str| -> Value {
        serde_json::from_slice(&fs::read(export.join(name)).unwrap()).unwrap()
    };
    let teams = read("teams.json");
    // ASA's answers, by what was asked for.
    let mut answers = BTreeMap::new();
    let mut stages = BTreeSet::new();
    for row in read("matches.json").as_array().unwrap() {
        let part = |name: &str| row[name].as_str().unwrap().to_owned();
        stages.insert((part("season"), part("stage")));
        let mut add = |subject: &str, rows: &[Value]| {
            let key = (subject.to_owned(), part("season"), part("stage"));
            let answer: &mut Vec<Value> = answers.entry(key).or_default();
            answer.extend_from_slice(rows);
        };
        add("/nwsl/games", &[row["match"].clone()]);
        if !row["xg"].is_null() {
            add("/nwsl/games/xgoals", &[row["xg"].clone()]);
        }
        if let Some(rows) = row["penalties"].as_array() {
            add("/nwsl/teams/xgoals", rows);
        }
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

    let go = Folder::new(export.join("records"));
    assert_eq!(folder.teams().unwrap(), go.teams().unwrap());
    let mut compared = 0;
    for stage in STAGES {
        stages.remove(&(stage.season.to_owned(), stage.asa_name().to_owned()));
        let matches = |folder: &Folder| {
            let record = folder.stage(stage).unwrap();
            record.map_or_else(Vec::new, |record| record.matches)
        };
        let (ours, go) = (matches(&folder), matches(&go));
        assert_eq!(ours.len(), go.len(), "{}", stage.key());
        for (ours, go) in ours.iter().zip(&go) {
            assert_eq!(ours, go, "{}", stage.key());
        }
        compared += ours.len();
    }
    assert!(stages.is_empty(), "stages that only Go has: {stages:?}");
    println!("{compared} matches in {} stages are the same", STAGES.len());
}
