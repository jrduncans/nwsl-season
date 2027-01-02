//! Syncs the preview against a stand-in for ASA, with no network.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::common::{
    MATCHES, PENALTIES, Site, TEAMS, XG, edit, load, passing_of, season_2016, shots_of, start,
};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::Client;
use nwsl_publisher::build::{self, LAST_FETCHED};
use nwsl_publisher::catalog::Catalog;
use nwsl_publisher::preview::{self, Synced, Syncing};
use serde_json::json;

const PAGE: &str = "/seasons/2016/regular-season";
const HOUR: SignedDuration = SignedDuration::from_hours(1);

/// A stand-in for ASA, and what it was asked.
struct Asa {
    matches: Arc<Mutex<(u16, String)>>,
    asked: Arc<Mutex<Vec<String>>>,
    url: String,
}

impl Asa {
    fn start() -> Self {
        let matches = Arc::new(Mutex::new((200, MATCHES.to_owned())));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (answer, log) = (Arc::clone(&matches), Arc::clone(&asked));
        let url = start(move |request| {
            log.lock().unwrap().push(request.path.clone());
            match request.path.as_str() {
                "/nwsl/games" => answer.lock().unwrap().clone(),
                "/nwsl/teams" => (200, TEAMS.into()),
                "/nwsl/games/xgoals" => (200, XG.into()),
                "/nwsl/games/shots" => (200, shots_of(&request.query, &answer.lock().unwrap().1)),
                "/nwsl/teams/xpass" => (200, passing_of(&request.query, MATCHES)),
                _ => (200, PENALTIES.into()),
            }
        });
        Self {
            matches,
            asked,
            url,
        }
    }

    fn answer(&self, status: u16, matches: impl Into<String>) {
        *self.matches.lock().unwrap() = (status, matches.into());
    }

    /// Starts a preview of the site, as Pitchfork does after an edit too.
    fn preview(&self, site: &Site) -> Syncing {
        let client = Client::new(&self.url).without_waiting();
        Syncing::new(site.folder.clone(), site.stages, client).unwrap()
    }

    /// How many requests it got since the last time.
    fn count(&self) -> usize {
        std::mem::take(&mut *self.asked.lock().unwrap()).len()
    }
}

/// A month after the season was loaded, when it is due for another look.
fn later() -> Timestamp {
    "2027-01-20T12:00:00Z".parse().unwrap()
}

/// The season with a different score in its first match.
fn corrected() -> String {
    edit(MATCHES, |rows| {
        rows[0]["home_score"] = json!(9);
        rows[0]["last_updated_utc"] = json!("2026-12-31 12:00:00 UTC");
    })
}

#[test]
fn a_sync_that_changes_the_records_changes_the_site() {
    let (asa, site) = (Asa::start(), load());
    asa.answer(200, corrected());
    let mut preview = asa.preview(&site);
    let before = preview.site();
    assert_eq!(preview.sync_if_due(later()), Ok(Synced::Rebuilt));
    assert_ne!(preview.site().files[PAGE], before.files[PAGE]);
    let from_nothing = preview::build(&site.folder, Catalog::new(site.stages)).unwrap();
    assert_eq!(differences(&preview.site(), &from_nothing), [""; 0]);
}

#[test]
fn the_browser_tests_site_lacks_only_link_previews() {
    let site = load();
    let mut whole = preview::build(&site.folder, site.catalog()).unwrap();
    let part = preview::build_without_link_previews(&site.folder, site.catalog()).unwrap();
    let count = whole.files.len();
    whole
        .files
        .retain(|address, _| !address.starts_with("/share/"));
    assert!(whole.files.len() < count);
    assert_eq!(differences(&part, &whole), [""; 0]);
    assert_eq!(part.redirects, whole.redirects);
}

#[test]
fn a_sync_that_changes_nothing_keeps_the_pages() {
    let (asa, site) = (Asa::start(), load());
    let mut preview = asa.preview(&site);
    let before = preview.site();
    assert_eq!(preview.sync_if_due(later()), Ok(Synced::Unchanged));
    // The matches, their xG, and their penalties.
    assert_eq!(asa.count(), 3);
    let after = preview.site();
    // It says when ASA last answered, which isn't drawn on a page.
    assert_eq!(differences(&after, &before), [LAST_FETCHED]);
    let from_nothing = preview::build(&site.folder, Catalog::new(site.stages)).unwrap();
    assert_eq!(differences(&after, &from_nothing), [""; 0]);
}

#[test]
fn it_syncs_once_an_hour_however_often_it_starts() {
    let (asa, site) = (Asa::start(), load());
    // A failure counts too, though it leaves everything due.
    asa.answer(500, "");
    let mut preview = asa.preview(&site);
    assert_eq!(preview.sync_if_due(later()), Ok(Synced::Unchanged));
    assert_ne!(asa.count(), 0);
    let soon = later() + SignedDuration::from_mins(59);
    assert_eq!(preview.sync_if_due(soon), Ok(Synced::NotDue));
    let mut restarted = asa.preview(&site);
    assert_eq!(restarted.sync_if_due(soon), Ok(Synced::NotDue));
    assert_eq!(asa.count(), 0);
    // An hour after the last sync, not after the restart.
    asa.answer(200, corrected());
    let next = later() + HOUR;
    assert_eq!(restarted.sync_if_due(next), Ok(Synced::Rebuilt));
    assert_ne!(asa.count(), 0);
}

#[test]
fn a_failure_keeps_the_site() {
    let (asa, site) = (Asa::start(), load());
    asa.answer(500, "");
    let mut preview = asa.preview(&site);
    let before = preview.site();
    assert_eq!(preview.sync_if_due(later()), Ok(Synced::Unchanged));
    assert_eq!(differences(&preview.site(), &before), [""; 0]);
}

#[test]
fn it_leaves_the_records_to_a_pass_that_is_running() {
    let (asa, site) = (Asa::start(), load());
    let mut preview = asa.preview(&site);
    let before = preview.site();
    let lock = site.folder.lock().unwrap();
    let busy = Err("another pass is running".into());
    assert_eq!(preview.sync_if_due(later()), busy);
    assert_eq!(asa.count(), 0);
    assert_eq!(differences(&preview.site(), &before), [""; 0]);
    drop(lock);
    assert_eq!(preview.sync_if_due(later() + HOUR), Ok(Synced::Unchanged));
    // The matches, their xG, and their penalties.
    assert_eq!(asa.count(), 3);
}

#[test]
fn it_shows_records_that_were_loaded_by_hand() {
    let (asa, site) = (Asa::start(), load());
    let mut preview = asa.preview(&site);
    let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
    record.matches[0].score = Some([9, 0]);
    site.folder.save_stage(season_2016(), &record).unwrap();
    let now = "2026-12-20T12:00:00Z".parse().unwrap();
    assert_eq!(preview.sync_if_due(now), Ok(Synced::Rebuilt));
    // Only for the shots of the match that changed.
    assert_eq!(asa.count(), 1);
}

#[test]
fn it_answers_while_asa_is_slow() {
    let (asa, site) = (Asa::start(), load());
    // ASA can't answer about matches while this is held.
    let slow = asa.matches.lock().unwrap();
    let port = free_port();
    let preview = asa.preview(&site);
    thread::spawn(move || preview::serve_and_sync(preview, || Ok(later()), port));
    let first = get(port);
    assert!(first.contains("200 OK"));
    wait_for(|| !asa.asked.lock().unwrap().is_empty());
    assert_eq!(body(&get(port)), body(&first));
    drop(slow);
}

#[test]
fn it_shows_the_new_site_while_it_runs() {
    let (asa, site) = (Asa::start(), load());
    let before = asa.preview(&site).site().files[PAGE].body.clone();
    asa.answer(200, corrected());
    let port = free_port();
    let preview = asa.preview(&site);
    thread::spawn(move || preview::serve_and_sync(preview, || Ok(later()), port));
    wait_for(|| body(&get(port)).as_bytes() != before);
}

#[test]
fn it_never_syncs_unless_it_is_told_to() {
    let site = load();
    let port = free_port();
    let built = preview::build(&site.folder, Catalog::new(site.stages)).unwrap();
    let checks = site.folder.checks().unwrap();
    thread::spawn(move || preview::serve(built, port));
    assert!(get(port).contains("200 OK"));
    thread::sleep(Duration::from_millis(200));
    assert_eq!(site.folder.preview_synced(), Ok(None));
    assert_eq!(site.folder.checks().unwrap(), checks);
}

#[test]
fn a_snapshot_refuses_to_sync() {
    let program = env!("CARGO_BIN_EXE_nwsl-publisher");
    let arguments = "preview --records none --port 0 --snapshot md25 --sync";
    let output = Command::new(program)
        .args(arguments.split(' '))
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(error, "a snapshot can't use --sync\n");
}

/// The addresses whose files aren't the same.
fn differences(one: &build::Site, other: &build::Site) -> Vec<String> {
    let addresses: BTreeSet<_> = one.files.keys().chain(other.files.keys()).collect();
    let differ = |address: &&&String| one.files.get(**address) != other.files.get(**address);
    addresses
        .iter()
        .filter(differ)
        .map(|a| (*a).clone())
        .collect()
}

fn free_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

/// The page's response, once the preview is up.
fn get(port: u16) -> String {
    let mut stream = None;
    wait_for(|| {
        stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok();
        stream.is_some()
    });
    let mut stream = stream.unwrap();
    write!(
        stream,
        "GET {PAGE} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

fn wait_for(mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "it took too long"
        );
        thread::sleep(Duration::from_millis(20));
    }
}
