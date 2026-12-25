//! Makes passes that report to a stand-in for Honeycomb.

mod common;

use std::slice::from_ref;
use std::sync::{Arc, Mutex};

use common::{Received, season_2016, start, start_asa};
use jiff::Timestamp;
use nwsl_publisher::asa::Client;
use nwsl_publisher::backup::GitHub;
use nwsl_publisher::build::saved::Saved;
use nwsl_publisher::pass::Pass;
use nwsl_publisher::publish::Cloudflare;
use nwsl_publisher::records::Folder;
use nwsl_publisher::telemetry::{Honeycomb, Trace};
use serde_json::{Value, json};
use tempfile::TempDir;

const REGISTRY: &str = include_str!("../../telemetry/registry/publisher.yaml");

#[allow(clippy::unnecessary_wraps, reason = "a pass's clock can fail")]
fn clock() -> Result<Timestamp, String> {
    Ok("2026-12-19T12:00:00Z".parse().unwrap())
}

/// When the finished season is due for another look.
#[allow(clippy::unnecessary_wraps, reason = "a pass's clock can fail")]
fn next_month() -> Result<Timestamp, String> {
    Ok("2027-01-19T12:00:00Z".parse().unwrap())
}

fn pass(directory: &TempDir, asa: &str) -> Pass {
    Pass {
        folder: Folder::new(directory.path().join("records")),
        saved: Saved::new(directory.path().join("site")),
        listed: from_ref(season_2016()),
        asa: Client::new(asa).without_waiting(),
        cloudflare: None,
        github: None,
        until_loaded: false,
        program: "one".into(),
    }
}

/// Sends a pass to a stand-in. Returns the request.
fn report(trace: Trace, error: Option<&str>) -> Received {
    let got = Arc::new(Mutex::new(None));
    let keep = got.clone();
    let url = start(move |request| {
        *keep.lock().unwrap() = Some(request);
        (200, "{}".into())
    });
    let honeycomb = Honeycomb::new("the-key").at(url);
    honeycomb.send(trace, error).unwrap();
    got.lock().unwrap().take().unwrap()
}

fn spans(request: &Received) -> Vec<Value> {
    let body: Value = serde_json::from_str(&request.body).unwrap();
    let spans = &body["resourceSpans"][0]["scopeSpans"][0]["spans"];
    let spans = spans.as_array().unwrap().clone();
    for span in &spans {
        let mut names = vec![span["name"].as_str().unwrap()];
        let attributes = span["attributes"].as_array().unwrap();
        names.extend(attributes.iter().map(|a| a["key"].as_str().unwrap()));
        for name in names {
            let listed = REGISTRY.lines().any(|line| {
                line.trim_start_matches([' ', '-'])
                    .split_once(": ")
                    .is_some_and(|(_, v)| v == name)
            });
            assert!(listed, "the registry has no {name}");
        }
    }
    spans
}

fn value(span: &Value, name: &str) -> String {
    let mut attributes = span["attributes"].as_array().unwrap().iter();
    let found = attributes.find(|attribute| attribute["key"] == name);
    let value = found.unwrap_or_else(|| panic!("no {name} in {span}"))["value"].as_object();
    let value = value.unwrap().values().next().unwrap();
    value.as_str().map_or_else(|| value.to_string(), Into::into)
}

#[test]
fn a_good_pass_reports_each_step() {
    let directory = TempDir::new().unwrap();
    let mut trace = Trace::start("v1");
    let problems = pass(&directory, &start_asa()).run(clock, &mut trace);
    assert_eq!(problems.unwrap(), [""; 0]);

    let request = report(trace, None);
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/v1/traces")
    );
    assert_eq!(request.honeycomb_key, "the-key");
    assert_eq!(request.content_type, "application/json");
    let body: Value = serde_json::from_str(&request.body).unwrap();
    let resource = &body["resourceSpans"][0]["resource"];
    assert_eq!(value(resource, "service.name"), "nwsl-publisher");
    assert_eq!(value(resource, "service.version"), "v1");

    let spans = spans(&request);
    let names: Vec<_> = spans.iter().map(|span| &span["name"]).collect();
    assert_eq!(
        names,
        [
            "publisher.pass",
            "publisher.check",
            "publisher.check",
            "publisher.check",
            "publisher.build"
        ]
    );
    let time = |span: &Value, name: &str| -> u128 { span[name].as_str().unwrap().parse().unwrap() };
    let (start, end) = ("startTimeUnixNano", "endTimeUnixNano");
    let whole = &spans[0];
    assert_eq!(whole["parentSpanId"], "");
    assert_eq!(whole["traceId"].as_str().unwrap().len(), 32);
    for step in &spans[1..] {
        assert_eq!(step["parentSpanId"], whole["spanId"]);
        assert_eq!(step["traceId"], whole["traceId"]);
        assert_ne!(step["spanId"], whole["spanId"]);
        assert!(time(step, start) >= time(whole, start));
        assert!(time(step, end) >= time(step, start));
        assert!(time(step, end) <= time(whole, end));
    }
    assert!(
        spans
            .iter()
            .all(|span| span["status"] == serde_json::json!({}))
    );

    let [_, matches, xg, shots, build] = &spans[..] else {
        unreachable!()
    };
    assert_eq!(value(matches, "nwsl.season.name"), "2016");
    assert_eq!(value(matches, "nwsl.stage"), "Regular Season");
    assert_eq!(value(matches, "nwsl.publisher.check.subject"), "matches");
    assert_eq!(
        value(matches, "nwsl.publisher.check.requested_match_count"),
        "0"
    );
    assert_eq!(
        value(matches, "nwsl.publisher.check.changed_match_count"),
        "100"
    );
    assert_eq!(value(xg, "nwsl.publisher.check.subject"), "xg");
    assert_eq!(value(shots, "nwsl.publisher.check.subject"), "shots");
    assert_eq!(
        value(shots, "nwsl.publisher.check.requested_match_count"),
        "40"
    );
    assert_ne!(value(build, "nwsl.publisher.build.page_count"), "0");
}

#[test]
fn a_failed_pass_says_why() {
    let directory = TempDir::new().unwrap();
    let first = pass(&directory, &start_asa()).run(clock, &mut Trace::start("v1"));
    assert_eq!(first.unwrap(), [""; 0]);

    let down = start(|_| (503, String::new()));
    let mut failing = pass(&directory, &down);
    failing.cloudflare = Some(Cloudflare::new("account", "worker", "the-token").at(down));
    let mut trace = Trace::start("v1");
    let error = failing.run(next_month, &mut trace).unwrap_err();

    let request = report(trace, Some(&error));
    assert!(!request.body.contains("the-token"));
    assert!(!request.body.contains("the-key"));
    let spans = spans(&request);
    let names: Vec<_> = spans.iter().map(|span| &span["name"]).collect();
    assert_eq!(
        names,
        [
            "publisher.pass",
            "publisher.check",
            "publisher.build",
            "publisher.publish"
        ]
    );
    let [whole, check, build, publish] = &spans[..] else {
        unreachable!()
    };
    assert_eq!(build["status"], serde_json::json!({}));
    for (failed, reason) in [
        (whole, "Cloudflare answered HTTP 503"),
        (check, "ASA /nwsl/games: answered HTTP 503"),
        (publish, "Cloudflare answered HTTP 503"),
    ] {
        assert_eq!(failed["status"]["code"], 2);
        let message = failed["status"]["message"].as_str().unwrap();
        assert!(message.contains(reason), "{message}");
        assert_eq!(value(failed, "error.type"), "upstream_failure");
    }
    assert_eq!(value(publish, "nwsl.publisher.publish.worker"), "worker");
}

#[test]
fn a_backup_is_reported_and_its_failure_does_not_fail_the_pass() {
    let github = |private: bool| {
        start(move |request| {
            let same = json!({"sha": "a", "object": {"sha": "a"}, "tree": {"sha": "b"}});
            let answer = match request.path.as_str() {
                "/repos/owner/records" => json!({"private": private, "default_branch": "main"}),
                _ => same,
            };
            (200, answer.to_string())
        })
    };
    let directory = TempDir::new().unwrap();
    let back_up = |private| {
        let mut pass = pass(&directory, &start_asa());
        pass.github = Some(GitHub::new("owner/records", "the-token").at(github(private)));
        let mut trace = Trace::start("v1");
        assert_eq!(pass.run(clock, &mut trace).unwrap(), [""; 0]);
        let request = report(trace, None);
        assert!(!request.body.contains("the-token"));
        let spans = spans(&request);
        let mut spans = spans.into_iter();
        spans.find(|span| span["name"] == "publisher.backup")
    };

    let failed = back_up(false).unwrap();
    assert_eq!(failed["status"]["message"], "owner/records isn't private");
    // It has to wait an hour.
    assert!(back_up(true).is_none());

    std::fs::remove_file(directory.path().join("records/backup.json")).unwrap();
    let copied = back_up(true).unwrap();
    assert_eq!(value(&copied, "nwsl.publisher.backup.file_count"), "3");
    assert_eq!(value(&copied, "nwsl.publisher.backup.commit"), "a");
}

#[test]
fn says_when_honeycomb_refuses() {
    for (status, answer, problem) in [
        (401, "the-key is unknown", "Honeycomb answered HTTP 401"),
        (
            200,
            r#"{"partialSuccess": {"rejectedSpans": "1", "errorMessage": "too old"}}"#,
            "Honeycomb: too old",
        ),
    ] {
        let honeycomb = Honeycomb::new("the-key").at(start(move |_| (status, answer.into())));
        let sent = honeycomb.send(Trace::start("v1"), None);
        assert_eq!(sent, Err(problem.into()));
    }
}
