//! Builds the 2016 season and publishes it to a stand-in for Cloudflare.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use common::{Received, Site, load, season_2016, start};
use nwsl_site::build::saved::{List, differences};
use nwsl_site::preview;
use nwsl_site::publish::Cloudflare;
use nwsl_site::records::Folder;
use serde_json::{Value, json};

const PAGE: &str = "/seasons/2016/regular-season";
/// Planned at these addresses. Each is served with the fingerprint of its contents.
const EXPLORE_DATA: [&str; 4] = [
    "/explore/data/all.json",
    "/explore/data/non-penalty.json",
    "/explore/data/shared.json",
    "/explore/data/views.json",
];
const MATCHES: &str = "/seasons/2016/regular-season/fixtures";

/// What the tests below do to a site.
trait Changes {
    fn files(&self) -> usize;
    fn change_a_score(&self);
    fn change_check_times(&self);
}

impl Changes for Site {
    fn files(&self) -> usize {
        let files = self.directory.path().join("site/files");
        std::fs::read_dir(files).unwrap().count()
    }

    /// Changes the first match, which its page shows.
    fn change_a_score(&self) {
        let stage = season_2016();
        let mut record = self.folder.stage(stage).unwrap().unwrap();
        record.matches[0].score = Some([9, 0]);
        self.folder.save_stage(stage, &record).unwrap();
    }

    fn change_check_times(&self) {
        let mut checks = self.folder.checks().unwrap();
        let times = checks.get_mut("2016/regular-season").unwrap();
        times.xg = Some("2026-12-20T12:00:00Z".parse().unwrap());
        self.folder.save_checks(&checks).unwrap();
    }
}

#[test]
fn the_page_has_the_final_table() {
    let site = load();
    let built = preview::build(&site.folder, site.stages).unwrap();
    let page = String::from_utf8(built.files[PAGE].body.clone()).unwrap();
    let names: Vec<_> = page
        .match_indices("data-team-name=\"")
        .map(|(at, found)| page[at + found.len()..].split('"').next().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "Portland Thorns FC",
            "Washington Spirit",
            "Chicago Stars FC",
            "Western New York Flash",
            "Seattle Reign FC",
            "FC Kansas City",
            "NJ/NY Gotham FC",
            "Houston Dash",
            "Orlando Pride",
            "Boston Breakers",
        ]
    );
    assert!(!page.contains("Incomplete xG"));
    assert_eq!(page.matches("result-badge").count(), 4);
}

#[test]
fn a_build_writes_only_what_changed() {
    let site = load();
    let first = site.saved.build(&site.folder, site.stages, "one").unwrap();
    let every_page = [
        "/404.html",
        "/community",
        "/explore",
        "/explore/2016",
        EXPLORE_DATA[0],
        EXPLORE_DATA[1],
        EXPLORE_DATA[2],
        EXPLORE_DATA[3],
        "/explore/goal-distribution",
        "/explore/head-to-head",
        "/explore/home-advantage",
        "/explore/match-by-match",
        "/explore/parity",
        "/explore/playoff-thresholds",
        "/explore/rankings",
        "/explore/scoring-table",
        "/explore/scoring-trend",
        "/explore/season-by-season",
        "/explore/team-seasons",
        "/model-evaluation",
        "/privacy",
        PAGE,
        MATCHES,
    ];
    // Each team also has a page in each of its views.
    let of_a_team = |address: &str| {
        let views = [
            "head-to-head",
            "match-by-match",
            "rankings",
            "season-by-season",
        ];
        let mut views = views.iter();
        views.any(|view| address.starts_with(&format!("/explore/{view}/")))
    };
    let drawn = first.drawn.iter().filter(|address| !of_a_team(address));
    let (match_pages, others): (Vec<_>, Vec<_>) =
        drawn.partition(|address| address.contains("/matches/"));
    assert_eq!(others, every_page);
    let record = site.folder.stage(season_2016()).unwrap().unwrap();
    assert_eq!(match_pages.len(), record.matches.len());
    assert_eq!(
        first.changed.len(),
        site.saved.built().unwrap().unwrap().len()
    );
    let files = site.files();
    let again = site.saved.build(&site.folder, site.stages, "one").unwrap();
    assert_eq!((again.drawn.len(), again.changed.len()), (0, 0));

    // A new program builds it all again, and it comes out the same.
    let again = site.saved.build(&site.folder, site.stages, "two").unwrap();
    assert_eq!((again.drawn, again.changed.len()), (first.drawn, 0));

    site.change_check_times();
    let again = site.saved.build(&site.folder, site.stages, "two").unwrap();
    assert_eq!(
        (again.drawn.len(), again.changed),
        (0, vec!["/last-fetched.json".into()])
    );

    // It changes the ranks on the pages of later matches too.
    site.change_a_score();
    let again = site.saved.build(&site.folder, site.stages, "two").unwrap();
    let not_matches = |addresses: &[String]| {
        let addresses = addresses
            .iter()
            .filter(|address| !address.contains("/matches/") && !of_a_team(address));
        addresses.cloned().collect::<Vec<_>>()
    };
    let compare = ["/explore", "/explore/2016"];
    let pages = [
        "/explore/goal-distribution",
        "/explore/home-advantage",
        "/explore/rankings",
        "/explore/scoring-table",
        "/explore/season-by-season",
        PAGE,
        MATCHES,
    ];
    assert_eq!(
        not_matches(&again.drawn),
        [&compare[..], &EXPLORE_DATA, &pages].concat()
    );
    // Explore's data files have new names, each with a header rule of its own, and
    // the file that names them does too.
    let mut changed = not_matches(&again.changed);
    let versions = changed.extract_if(.., |address| address == "/explore/data/current.json");
    assert_eq!(versions.count(), 1);
    assert_eq!(changed[0], "/_headers");
    assert_eq!(changed[1..=2], compare);
    let names = &changed[3..][..2 * EXPLORE_DATA.len()];
    for (planned, names) in EXPLORE_DATA.iter().zip(names.chunks(2)) {
        let start = planned.strip_suffix("json").unwrap();
        for name in names {
            assert!(name.starts_with(start), "{name}");
        }
    }
    assert_eq!(changed[3 + names.len()..], pages);
    let record = site.folder.stage(season_2016()).unwrap().unwrap();
    let first_match = format!("{PAGE}/matches/{}", record.matches[0].id);
    assert!(again.changed.contains(&first_match));
    // The old pages went, since they were never published.
    assert_eq!(site.files(), files);
}

#[test]
fn a_file_names_the_current_version_of_each_data_file() {
    let site = load();
    let build = || {
        let built = site.saved.build(&site.folder, site.stages, "one");
        built.unwrap();
        site.saved.built().unwrap().unwrap()
    };
    let check = |built: List| {
        let versions = site.saved.read(&built["/explore/data/current.json"]);
        let versions: BTreeMap<String, String> =
            serde_json::from_slice(&versions.unwrap()).unwrap();
        assert_eq!(versions.len(), EXPLORE_DATA.len());
        for (name, file) in &versions {
            assert!(file.starts_with(&format!("{name}.")), "{file}");
            assert!(
                built.contains_key(&format!("/explore/data/{file}")),
                "{file}"
            );
        }
        versions
    };
    let first = check(build());
    site.change_a_score();
    assert_ne!(check(build()), first);
}

#[test]
fn a_season_that_is_not_loaded_stops_the_build() {
    let site = load();
    let empty = Folder::new(site.directory.path().join("empty"));
    let error = site.saved.build(&empty, site.stages, "one").unwrap_err();
    assert_eq!(error, "2016/regular-season hasn't been loaded");
    assert_eq!(site.saved.built().unwrap(), None);
}

#[derive(Default)]
struct State {
    /// Fails this step with a status, this many times.
    fail: Option<(&'static str, u16, usize)>,
    /// Content types and contents by hash.
    stored: BTreeMap<String, (String, Vec<u8>)>,
    wanted: usize,
    versions: Vec<Value>,
    live: String,
    steps: Vec<&'static str>,
}

struct FakeCloudflare {
    state: Arc<Mutex<State>>,
    client: Cloudflare,
}

impl FakeCloudflare {
    fn start() -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        let url = start(move |request| shared.lock().unwrap().answer(&request));
        let client = Cloudflare::new("account", "worker", "api-token").at(url);
        Self { state, client }
    }

    fn steps(&self) -> String {
        std::mem::take(&mut self.state.lock().unwrap().steps).join(" ")
    }
}

impl State {
    fn answer(&mut self, request: &Received) -> (u16, String) {
        let (step, token) = match request.path.as_str() {
            "/accounts/account/workers/scripts/worker/assets-upload-session" => {
                ("list", "api-token")
            }
            "/accounts/account/workers/assets/upload" => ("upload", "upload-token"),
            "/accounts/account/workers/scripts/worker/versions" => ("version", "api-token"),
            "/accounts/account/workers/scripts/worker/deployments" => ("deploy", "api-token"),
            other => panic!("unexpected request {other:?}"),
        };
        assert_eq!(request.method, "POST");
        assert_eq!(request.authorization, format!("Bearer {token}"));
        self.steps.push(step);
        if let Some((failing, status, times)) = &mut self.fail
            && *failing == step
            && *times > 0
        {
            *times -= 1;
            let errors = json!([{"code": 10000, "message": "not today"}]);
            return (
                *status,
                json!({"success": false, "errors": errors}).to_string(),
            );
        }
        let result = match step {
            "list" => self.list(&parse(&request.body)),
            "upload" => self.upload(request),
            "version" => {
                let parts = parts(request);
                let (head, metadata) = &parts[0];
                assert!(head.contains("name=\"metadata\""), "{head}");
                self.versions.push(parse(metadata));
                json!({"id": format!("version-{}", self.versions.len())})
            }
            _ => {
                let version = &parse(&request.body)["versions"][0];
                assert_eq!(version["percentage"], 100);
                self.live = version["version_id"].as_str().unwrap().into();
                json!({})
            }
        };
        (
            200,
            json!({"success": true, "errors": [], "result": result}).to_string(),
        )
    }

    /// Asks for what it lacks, two files at a time.
    fn list(&mut self, request: &Value) -> Value {
        let files = request["manifest"].as_object().unwrap().values();
        let mut wanted: Vec<_> = files
            .map(|file| file["hash"].as_str().unwrap().to_owned())
            .filter(|hash| !self.stored.contains_key(hash))
            .collect();
        wanted.sort();
        wanted.dedup();
        self.wanted = wanted.len();
        let groups: Vec<_> = wanted.chunks(2).collect();
        let token = if groups.is_empty() {
            "complete"
        } else {
            "upload-token"
        };
        json!({"jwt": token, "buckets": groups})
    }

    fn upload(&mut self, request: &Received) -> Value {
        assert_eq!(request.query, "base64=true");
        for (head, body) in parts(request) {
            let hash = head.split('"').nth(1).unwrap().to_owned();
            assert!(head.contains(&format!("filename=\"{hash}\"")), "{head}");
            let (_, content_type) = head.split_once("Content-Type: ").unwrap();
            let body = BASE64_STANDARD.decode(body).unwrap();
            self.stored.insert(hash, (content_type.into(), body));
            self.wanted -= 1;
        }
        if self.wanted == 0 {
            json!({"jwt": "complete"})
        } else {
            json!({})
        }
    }
}

fn parse(body: &str) -> Value {
    serde_json::from_str(body).unwrap()
}

/// The parts of a multipart form, each with its headers and contents.
fn parts(request: &Received) -> Vec<(String, String)> {
    let boundary = request
        .content_type
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    let body = request
        .body
        .strip_suffix(&format!("--{boundary}--\r\n"))
        .unwrap();
    body.split(&format!("--{boundary}\r\n"))
        .skip(1)
        .map(|part| {
            let (head, body) = part.split_once("\r\n\r\n").unwrap();
            (head.into(), body.strip_suffix("\r\n").unwrap().into())
        })
        .collect()
}

#[test]
fn a_publish_uploads_only_what_changed() {
    let site = load();
    site.saved.build(&site.folder, site.stages, "one").unwrap();
    let cloudflare = FakeCloudflare::start();
    let published = cloudflare.client.publish(&site.saved, "first").unwrap();
    assert_eq!(published.version, "version-1");
    let list = site.saved.built().unwrap().unwrap();
    assert_eq!(site.saved.published().unwrap().as_ref(), Some(&list));
    {
        let state = cloudflare.state.lock().unwrap();
        assert_eq!(state.live, "version-1");
        assert_eq!(published.uploaded, state.stored.len());
        let page = site.saved.read(&list[PAGE]).unwrap();
        let html = "text/html; charset=utf-8".to_owned();
        assert!(
            state
                .stored
                .values()
                .any(|stored| *stored == (html.clone(), page.clone()))
        );
        let assets = &state.versions[0]["assets"];
        assert_eq!(assets["jwt"], "complete");
        assert_eq!(assets["config"]["not_found_handling"], "404-page");
        let redirects = assets["config"]["_redirects"].as_str().unwrap();
        assert!(redirects.starts_with("/ /seasons/2016/regular-season 303\n"));
        let headers = assets["config"]["_headers"].as_str().unwrap();
        assert!(headers.starts_with("/*\n  Cache-Control: public, max-age=0\n"));
    }

    // A score changes the ranks on the pages of later matches too.
    site.change_a_score();
    site.saved.build(&site.folder, site.stages, "one").unwrap();
    let rebuilt = site.saved.built().unwrap().unwrap();
    // Cloudflare's rules go with the version, not as files.
    let changed = rebuilt
        .iter()
        .filter(|(address, _)| !address.starts_with("/_"))
        .filter(|(address, file)| list.get(*address) != Some(file));
    let changed: BTreeSet<_> = changed.map(|(_, file)| file).collect();
    let again = cloudflare.client.publish(&site.saved, "next").unwrap();
    assert_eq!(
        (again.version.as_str(), again.uploaded),
        ("version-2", changed.len())
    );
}

#[test]
fn a_failure_at_any_step_leaves_the_site_as_it_was() {
    let site = load();
    site.saved.build(&site.folder, site.stages, "one").unwrap();
    for step in ["list", "upload", "version", "deploy"] {
        let cloudflare = FakeCloudflare::start();
        cloudflare.state.lock().unwrap().fail = Some((step, 403, 1));
        let error = cloudflare.client.publish(&site.saved, "first").unwrap_err();
        assert!(error.contains("HTTP 403, 10000: not today"), "{error}");
        assert!(!error.contains("token"), "{error}");
        assert!(cloudflare.steps().ends_with(step));
        assert_eq!(cloudflare.state.lock().unwrap().live, "");

        // So there is still something to publish, though nothing to build.
        assert_eq!(
            site.saved
                .build(&site.folder, site.stages, "one")
                .unwrap()
                .changed,
            [""; 0]
        );
        let list = site.saved.built().unwrap().unwrap();
        let published = site.saved.published().unwrap().unwrap_or_default();
        assert_eq!(differences(&published, &list).len(), list.len());
    }
}

#[test]
fn a_busy_cloudflare_is_asked_again() {
    let site = load();
    site.saved.build(&site.folder, site.stages, "one").unwrap();
    for (status, works) in [(503, true), (429, true), (400, false)] {
        let cloudflare = FakeCloudflare::start();
        cloudflare.state.lock().unwrap().fail = Some(("version", status, 4));
        let result = cloudflare.client.publish(&site.saved, "first");
        assert_eq!(result.is_ok(), works, "{status}");
    }
}
