//! Backs up the 2016 season to a stand-in for GitHub.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use common::{Received, Site, load, season_2016, start};
use jiff::Timestamp;
use nwsl_publisher::backup::{self, Copied, GitHub};
use nwsl_publisher::build::fingerprint;
use nwsl_publisher::disk;
use nwsl_publisher::preview;
use nwsl_publisher::records::Folder;
use serde_json::{Value, json};

type Files = BTreeMap<String, String>;

/// A repository that names each tree and commit by its place in a list.
struct Repository {
    private: bool,
    /// Fails every request with this status.
    down: Option<u16>,
    /// A tree with the same files as an earlier one gets its name, as in Git.
    trees: Vec<Files>,
    /// The tree of each commit.
    commits: Vec<usize>,
    head: usize,
}

struct FakeGitHub {
    state: Arc<Mutex<Repository>>,
    client: GitHub,
}

impl FakeGitHub {
    /// It starts with a commit that has a readme.
    fn start() -> Self {
        let readme = Files::from([("README.md".into(), "Records".into())]);
        let state = Arc::new(Mutex::new(Repository {
            private: true,
            down: None,
            trees: vec![readme],
            commits: vec![0],
            head: 0,
        }));
        let shared = Arc::clone(&state);
        let url = start(move |request| shared.lock().unwrap().answer(&request));
        let client = GitHub::new("owner/records", "the-token").at(url);
        Self { state, client }
    }

    fn back_up(&self, site: &Site, time: &str) -> Result<Copied, String> {
        backup::back_up(&site.folder, &self.client, at(time))
    }

    fn is_due(&self, site: &Site, time: &str) -> bool {
        backup::is_due(&site.folder, &self.client, at(time)).unwrap()
    }

    fn problem(&self, site: &Site, time: &str) -> Option<String> {
        backup::problem(&site.folder, &self.client, at(time)).unwrap()
    }

    /// The files in a commit.
    fn files(&self, commit: usize) -> Files {
        let state = self.state.lock().unwrap();
        state.trees[state.commits[commit]].clone()
    }
}

impl Repository {
    fn answer(&mut self, request: &Received) -> (u16, String) {
        assert_eq!(request.authorization, "Bearer the-token");
        if let Some(status) = self.down {
            return (status, json!({"message": "Bad credentials"}).to_string());
        }
        let body: Value = serde_json::from_str(&request.body).unwrap_or_default();
        let place = |value: &Value| value.as_str().unwrap()[1..].parse::<usize>().unwrap();
        let path = request.path.strip_prefix("/repos/owner/records").unwrap();
        let answer = match (request.method.as_str(), path) {
            ("GET", "") => json!({"private": self.private, "default_branch": "main"}),
            ("GET", "/git/ref/heads/main") => {
                json!({"object": {"sha": format!("c{}", self.head)}})
            }
            ("GET", commit) => {
                let commit = commit.strip_prefix("/git/commits/c").unwrap();
                let commit: usize = commit.parse().unwrap();
                json!({"tree": {"sha": format!("t{}", self.commits[commit])}})
            }
            ("POST", "/git/trees") => {
                let mut files = self.trees[place(&body["base_tree"])].clone();
                for file in body["tree"].as_array().unwrap() {
                    assert_eq!(
                        (&file["mode"], &file["type"]),
                        (&json!("100644"), &json!("blob"))
                    );
                    let text = |name: &str| file[name].as_str().unwrap().to_owned();
                    files.insert(text("path"), text("content"));
                }
                let known = self.trees.iter().position(|tree| *tree == files);
                let tree = known.unwrap_or_else(|| {
                    self.trees.push(files);
                    self.trees.len() - 1
                });
                json!({"sha": format!("t{tree}")})
            }
            ("POST", "/git/commits") => {
                assert_eq!(body["parents"], json!([format!("c{}", self.head)]));
                self.commits.push(place(&body["tree"]));
                json!({"sha": format!("c{}", self.commits.len() - 1)})
            }
            ("PATCH", "/git/refs/heads/main") => {
                assert_eq!(body["force"], false);
                self.head = place(&body["sha"]);
                json!({"object": {"sha": body["sha"]}})
            }
            other => panic!("unexpected request {other:?}"),
        };
        (200, answer.to_string())
    }
}

fn at(time: &str) -> Timestamp {
    time.parse().unwrap()
}

fn change_a_score(site: &Site) {
    let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
    record.matches[0].score = Some([9, 0]);
    site.folder.save_stage(season_2016(), &record).unwrap();
}

#[test]
fn a_restored_backup_builds_the_same_site() {
    let site = load();
    let github = FakeGitHub::start();
    github.back_up(&site, "2027-01-01T00:00:00Z").unwrap();

    let restored = Folder::new(site.directory.path().join("restored"));
    for (name, body) in github.files(1) {
        disk::replace(&restored.as_ref().join(name), body.as_bytes()).unwrap();
    }
    let pages = |folder| {
        let built = preview::build(folder, site.catalog()).unwrap();
        let files = built
            .files
            .into_iter()
            .map(|(name, file)| (name, fingerprint(&file.body)));
        let mut files: BTreeMap<_, _> = files.collect();
        // It has the times of the last checks, which aren't backed up.
        files.remove("/last-fetched.json").unwrap();
        files
    };
    assert_eq!(pages(&site.folder), pages(&restored));
}

#[test]
fn a_commit_is_made_only_when_a_record_changed() {
    let site = load();
    let github = FakeGitHub::start();
    assert!(github.is_due(&site, "2027-01-01T00:00:00Z"));
    let first = github.back_up(&site, "2027-01-01T00:00:00Z").unwrap();
    assert_eq!(first.commit.as_deref(), Some("c1"));
    let names: Vec<_> = github.files(1).into_keys().collect();
    // What was checked when, and what was rejected, are left out.
    let kept = [
        "2016/regular-season.json",
        "2016/regular-season.shots.json",
        "README.md",
        "teams.json",
    ];
    assert_eq!(names, kept);
    assert_eq!(first.files, 3);

    assert!(!github.is_due(&site, "2027-01-07T23:59:59Z"));
    assert!(github.is_due(&site, "2027-01-08T00:00:00Z"));
    let second = github.back_up(&site, "2027-01-08T00:00:00Z").unwrap();
    assert_eq!(second.commit, None);
    assert!(!github.is_due(&site, "2027-01-08T00:05:00Z"));

    change_a_score(&site);
    let third = github.back_up(&site, "2027-01-15T00:00:00Z").unwrap();
    assert_eq!(third.commit.as_deref(), Some("c2"));
    // The earlier score is still in the commit before.
    let matches = "2016/regular-season.json";
    assert!(github.files(2)[matches].contains("\"score\": [9, 0]"));
    assert!(!github.files(1)[matches].contains("\"score\": [9, 0]"));
}

#[test]
fn a_file_lost_here_stays_in_the_backup() {
    let site = load();
    let github = FakeGitHub::start();
    github.back_up(&site, "2027-01-01T00:00:00Z").unwrap();
    let season = site.folder.as_ref().join("2016");
    std::fs::remove_dir_all(season).unwrap();
    let copied = github.back_up(&site, "2027-01-08T00:00:00Z").unwrap();
    assert_eq!(
        copied,
        Copied {
            files: 1,
            commit: None
        }
    );
    assert!(github.files(1).contains_key("2016/regular-season.json"));
}

#[test]
fn a_failure_is_tried_again_hourly_and_reported_after_three_days() {
    let site = load();
    let github = FakeGitHub::start();
    github.state.lock().unwrap().down = Some(401);
    let error = github.back_up(&site, "2027-01-01T00:00:00Z").unwrap_err();
    assert_eq!(
        error,
        "GET owner/records: GitHub answered HTTP 401, Bad credentials"
    );
    assert!(!github.is_due(&site, "2027-01-01T00:55:00Z"));
    assert!(github.is_due(&site, "2027-01-01T01:00:00Z"));
    github.back_up(&site, "2027-01-03T23:30:00Z").unwrap_err();
    assert_eq!(github.problem(&site, "2027-01-03T23:55:00Z"), None);
    // Every pass says so from then on, not only those that try.
    assert!(!github.is_due(&site, "2027-01-04T00:00:00Z"));
    assert_eq!(
        github.problem(&site, "2027-01-04T00:00:00Z").unwrap(),
        "the records haven't been backed up: it has failed since 2027-01-01T00:00:00Z"
    );

    github.state.lock().unwrap().down = None;
    github.back_up(&site, "2027-01-04T01:00:00Z").unwrap();
    assert_eq!(github.problem(&site, "2027-01-04T01:00:00Z"), None);
    assert!(!github.is_due(&site, "2027-01-04T02:00:00Z"));
}

#[test]
fn nothing_goes_to_a_public_repository() {
    let site = load();
    let github = FakeGitHub::start();
    github.state.lock().unwrap().private = false;
    let error = github.back_up(&site, "2027-01-01T00:00:00Z").unwrap_err();
    assert_eq!(error, "owner/records isn't private");
    assert_eq!(github.state.lock().unwrap().trees.len(), 1);
}
