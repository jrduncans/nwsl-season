//! Builds the 2016 season and publishes it to a stand-in for Cloudflare.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use common::{Received, Site, load, season_2016, start};
use nwsl_publisher::asa::Client;
use nwsl_publisher::build::saved::{Built, List, Live, differences};
use nwsl_publisher::pass::Pass;
use nwsl_publisher::preview;
use nwsl_publisher::publish::{self, Cloudflare, Published};
use nwsl_publisher::records::Folder;
use nwsl_publisher::telemetry::Trace;
use serde_json::{Value, json};

const PAGE: &str = "/seasons/2016/regular-season";
/// Planned at these addresses. Each is served with the fingerprint of its contents.
const EXPLORE_DATA: [&str; 5] = [
    "/explore/data/all.json",
    "/explore/data/common.json",
    "/explore/data/matches.json",
    "/explore/data/non-penalty.json",
    "/explore/data/views.json",
];
const MATCHES: &str = "/seasons/2016/matches";
const RACE: &str = "/seasons/2016/regular-season/race";
/// Explore's views of a team.
const TEAM_VIEWS: [&str; 4] = [
    "head-to-head",
    "match-by-match",
    "rankings",
    "season-by-season",
];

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
    let built = preview::build(&site.folder, site.catalog()).unwrap();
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

fn build(site: &Site, program: &str) -> Built {
    let built = site.saved.build(&site.folder, site.catalog(), program);
    built.unwrap()
}

#[test]
fn a_build_writes_only_what_changed() {
    let site = load();
    let build = |program| build(&site, program);
    let first = build("one");
    let every_page = [
        "/",
        "/404.html",
        "/community",
        "/explore",
        "/explore/2016",
        EXPLORE_DATA[0],
        EXPLORE_DATA[1],
        EXPLORE_DATA[2],
        EXPLORE_DATA[3],
        EXPLORE_DATA[4],
        "/explore/goal-distribution",
        "/explore/head-to-head",
        "/explore/home-advantage",
        "/explore/match-by-match",
        "/explore/matches",
        "/explore/parity",
        "/explore/playoff-thresholds",
        "/explore/rankings",
        "/explore/scoring-table",
        "/explore/scoring-trend",
        "/explore/season-by-season",
        "/explore/team-seasons",
        "/forecast",
        "/model-evaluation",
        "/privacy",
        MATCHES,
        PAGE,
        RACE,
        "/sitemap.xml",
    ];
    // Each team also has a page for its season, and one in each of its views.
    let of_a_team = |address: &str| {
        let mut views = TEAM_VIEWS.iter();
        address.contains("/teams/")
            || views.any(|view| address.starts_with(&format!("/explore/{view}/")))
    };
    let drawn = first.drawn.iter().filter(|address| !of_a_team(address));
    let (match_pages, others): (Vec<_>, Vec<_>) =
        drawn.partition(|address| address.contains("/matches/"));
    assert_eq!(others, every_page);
    let record = site.folder.stage(season_2016()).unwrap().unwrap();
    // Each has an image too.
    assert_eq!(match_pages.len(), 2 * record.matches.len());
    assert_eq!(
        first.changed.len(),
        site.saved.built().unwrap().unwrap().len()
    );
    let files = site.files();
    let again = build("one");
    assert_eq!((again.drawn.len(), again.changed.len()), (0, 0));

    // A new program builds it all again, and it comes out the same. An image's address
    // says what drew it, so the ones there are stay.
    let again = build("two");
    let mut pages = first.drawn;
    pages.retain(|address| !address.starts_with("/share/"));
    assert_eq!((again.drawn, again.changed.len()), (pages, 0));

    site.change_check_times();
    let again = build("two");
    assert_eq!(
        (again.drawn.len(), again.changed),
        (0, vec!["/last-fetched.json".into()])
    );

    // It changes the ranks on the pages of later matches too.
    site.change_a_score();
    let again = build("two");
    let not_matches = |addresses: &[String]| {
        let mut addresses = addresses.to_vec();
        addresses.retain(|address| !address.contains("/matches/") && !of_a_team(address));
        addresses
    };
    let compare = ["/explore", "/explore/2016"];
    let pages = [
        "/explore/goal-distribution",
        "/explore/home-advantage",
        "/explore/rankings",
        "/explore/scoring-table",
        "/explore/season-by-season",
        MATCHES,
        PAGE,
        RACE,
    ];
    let mut drawn = [&["/"], &compare[..], &EXPLORE_DATA, &pages].concat();
    drawn.sort_unstable();
    assert_eq!(not_matches(&again.drawn), drawn);
    // Explore's data files have new names, each with a header rule of its own, and
    // the file that names them does too.
    let mut changed = not_matches(&again.changed);
    let versions = changed.extract_if(.., |address| address == "/explore/data/current.json");
    assert_eq!(versions.count(), 1);
    assert_eq!(changed[..2], ["/", "/_headers"]);
    assert_eq!(changed[2..=3], compare);
    let names = &changed[4..][..2 * EXPLORE_DATA.len()];
    for (planned, names) in EXPLORE_DATA.iter().zip(names.chunks(2)) {
        let start = planned.strip_suffix("json").unwrap();
        for name in names {
            assert!(name.starts_with(start), "{name}");
        }
    }
    assert_eq!(changed[4 + names.len()..], pages);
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
        let built = site.saved.build(&site.folder, site.catalog(), "one");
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
    let error = site.saved.build(&empty, site.catalog(), "one").unwrap_err();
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
    /// The addresses in each list of files.
    listed: Vec<BTreeSet<String>>,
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

    /// Publishes what a site has at noon.
    fn publish(&self, site: &Site, message: &str) -> Result<Published, String> {
        self.publish_at(site, message, "2026-12-19T12:00:00Z")
    }

    fn publish_at(&self, site: &Site, message: &str, time: &str) -> Result<Published, String> {
        let release = publish::next_release(&site.saved, true, time.parse().unwrap())?;
        self.client.publish(&site.saved, &release, message)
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
        let files = request["manifest"].as_object().unwrap();
        self.listed.push(files.keys().cloned().collect());
        let mut wanted: Vec<_> = files
            .values()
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
    build(&site, "one");
    let cloudflare = FakeCloudflare::start();
    let published = cloudflare.publish(&site, "first").unwrap();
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
        assert!(redirects.contains("\n/seasons /seasons/2016/regular-season 303\n"));
        let headers = assets["config"]["_headers"].as_str().unwrap();
        assert!(headers.starts_with("/*\n  Cache-Control: public, max-age=0\n"));
    }

    // A score changes the ranks on the pages of later matches too.
    site.change_a_score();
    build(&site, "one");
    let rebuilt = site.saved.built().unwrap().unwrap();
    // Cloudflare's rules go with the version, not as files.
    let changed = rebuilt
        .iter()
        .filter(|(address, _)| !address.starts_with("/_"))
        .filter(|(address, file)| list.get(*address) != Some(file));
    let changed: BTreeSet<_> = changed.map(|(_, file)| file).collect();
    let again = cloudflare.publish(&site, "next").unwrap();
    assert_eq!(
        (again.version.as_str(), again.uploaded),
        ("version-2", changed.len())
    );
}

#[test]
fn a_failure_at_any_step_leaves_the_site_as_it_was() {
    let site = load();
    build(&site, "one");
    for step in ["list", "upload", "version", "deploy"] {
        let cloudflare = FakeCloudflare::start();
        cloudflare.state.lock().unwrap().fail = Some((step, 403, 1));
        let error = cloudflare.publish(&site, "first").unwrap_err();
        assert!(error.contains("HTTP 403, 10000: not today"), "{error}");
        assert!(!error.contains("token"), "{error}");
        assert!(cloudflare.steps().ends_with(step));
        assert_eq!(cloudflare.state.lock().unwrap().live, "");

        // So there is still something to publish, though nothing to build.
        assert_eq!(build(&site, "one").changed, [""; 0]);
        let list = site.saved.built().unwrap().unwrap();
        let published = site.saved.published().unwrap().unwrap_or_default();
        assert_eq!(differences(&published, &list).len(), list.len());
    }
}

#[test]
fn a_busy_cloudflare_is_asked_again() {
    let site = load();
    build(&site, "one");
    for (status, works) in [(503, true), (429, true), (400, false)] {
        let cloudflare = FakeCloudflare::start();
        cloudflare.state.lock().unwrap().fail = Some(("version", status, 4));
        let result = cloudflare.publish(&site, "first");
        assert_eq!(result.is_ok(), works, "{status}");
    }
}

/// The site as if an older program had published it, with another style.
fn publish_an_older_style(site: &Site, cloudflare: &FakeCloudflare) -> [String; 2] {
    build(site, "one");
    cloudflare.publish(site, "first").unwrap();
    let mut list = site.saved.published().unwrap().unwrap();
    let is_style = |address: &String| address.starts_with("/static/site.");
    let new = list
        .keys()
        .find(|address| is_style(address))
        .unwrap()
        .clone();
    let old = "/static/site.000000000000.css".to_owned();
    let name = list.remove(&new).unwrap();
    list.insert(old.clone(), name);
    site.saved.set_published(&list).unwrap();
    let mut state = cloudflare.state.lock().unwrap();
    state.listed.clear();
    state.steps.clear();
    [old, new]
}

#[test]
fn a_new_style_goes_live_first_and_the_old_one_stays_a_day() {
    let site = load();
    let cloudflare = FakeCloudflare::start();
    let [old, new] = publish_an_older_style(&site, &cloudflare);
    // A page that only the new site has must wait for the style too.
    let mut list = site.saved.published().unwrap().unwrap();
    list.remove(MATCHES);
    site.saved.set_published(&list).unwrap();

    cloudflare.publish(&site, "next").unwrap();
    assert_eq!(
        cloudflare.steps(),
        "list version deploy list version deploy"
    );
    let page = format!("{MATCHES}.html");
    {
        let state = cloudflare.state.lock().unwrap();
        let has = |at: usize, address: &String| state.listed[at].contains(address);
        assert_eq!([&old, &new, &page].map(|a| has(0, a)), [true, true, false]);
        assert_eq!([&old, &new, &page].map(|a| has(1, a)), [true, true, true]);
        // Header rules are limited, so the old style has none.
        let headers = &state.versions.last().unwrap()["assets"]["config"]["_headers"];
        let headers = headers.as_str().unwrap();
        assert!(headers.contains(&new) && !headers.contains(&old));
    }
    let retired = site.saved.retired().unwrap();
    assert_eq!(retired.keys().collect::<Vec<_>>(), [&old]);
    // A build keeps its file while it is published.
    build(&site, "two");
    let name = site.saved.published().unwrap().unwrap()[&old].clone();
    site.saved.read(&name).unwrap();

    cloudflare
        .publish_at(&site, "a day later", "2026-12-20T12:00:00Z")
        .unwrap();
    assert_eq!(cloudflare.steps(), "list version deploy");
    assert!(site.saved.retired().unwrap().is_empty());
    assert_eq!(site.saved.published(), site.saved.built());
}

#[test]
fn a_release_that_stops_halfway_is_finished_by_the_next() {
    let site = load();
    let cloudflare = FakeCloudflare::start();
    let [old, new] = publish_an_older_style(&site, &cloudflare);
    let noon = "2026-12-19T12:00:00Z".parse().unwrap();
    let mut release = publish::next_release(&site.saved, true, noon).unwrap();
    // The second list has a file that isn't on disk.
    release.site.insert("/lost".into(), "lost.html".into());
    let error = cloudflare.client.publish(&site.saved, &release, "next");
    assert!(error.unwrap_err().contains("lost.html"));
    assert_eq!(cloudflare.steps(), "list version deploy");
    let live = site.saved.published().unwrap().unwrap();
    assert!(live.contains_key(&old) && live.contains_key(&new));

    // The new style is there now, so only the pages are left.
    cloudflare.publish(&site, "again").unwrap();
    assert_eq!(cloudflare.steps(), "list version deploy");
    let retired = site.saved.retired().unwrap();
    assert_eq!(retired.keys().collect::<Vec<_>>(), [&old]);
}

#[test]
fn a_pass_publishes_again_when_the_site_may_not_be_live() {
    let site = load();
    let FakeCloudflare { state, client } = FakeCloudflare::start();
    let pass = Pass {
        folder: site.folder,
        saved: site.saved.clone(),
        listed: site.stages,
        asa: Client::new(start(|_| panic!("nothing is due"))),
        cloudflare: Some(client),
        until_loaded: false,
        program: "one".into(),
    };
    let steps = || {
        let clock = || Ok("2026-12-19T12:00:00Z".parse().unwrap());
        pass.run(clock, &mut Trace::start("version")).unwrap();
        std::mem::take(&mut state.lock().unwrap().steps).join(" ")
    };
    assert!(steps().ends_with("upload version deploy"));
    assert_eq!(steps(), "");
    let live = site.saved.live().unwrap().unwrap();
    assert_eq!(live.version, "version-1");

    // It went to another Worker.
    let other = Live {
        worker: "another".into(),
        ..live
    };
    site.saved.set_live(&other).unwrap();
    assert_eq!(steps(), "list version deploy");
    assert_eq!(steps(), "");

    // The owner put back an older version, and then resumed the job.
    std::fs::remove_file(site.directory.path().join("site/live.json")).unwrap();
    assert_eq!(steps(), "list version deploy");
    assert_eq!(steps(), "");
}

#[test]
fn old_files_get_another_day_when_an_older_version_may_have_been_live() {
    let site = load();
    let cloudflare = FakeCloudflare::start();
    let [old, _] = publish_an_older_style(&site, &cloudflare);
    cloudflare.publish(&site, "new").unwrap();
    let later = "2026-12-22T12:00:00Z".parse().unwrap();
    let has_old = |is_live| {
        let release = publish::next_release(&site.saved, is_live, later).unwrap();
        release.site.contains_key(&old)
    };
    assert_eq!((has_old(true), has_old(false)), (false, true));
}
