//! Copies the records to a private GitHub repository once a week, as a commit. So an
//! earlier version of a match is still there after ASA corrects or removes it.

use std::collections::BTreeMap;
use std::thread;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::records::{Backup, Folder};

pub const URL: &str = "https://api.github.com";

const WEEKLY: SignedDuration = SignedDuration::from_hours(7 * 24);

const AFTER_FAILURE: SignedDuration = SignedDuration::from_hours(1);

/// How long copies may fail before a person should know.
const STUCK: SignedDuration = SignedDuration::from_hours(3 * 24);

/// How much of the records to send at once, in bytes, unless one file is larger.
const BATCH: usize = 1_000_000;

const TIMEOUT: Duration = Duration::from_mins(1);

/// The repository to copy to. It must exist, be private, and have a commit.
pub struct GitHub {
    /// Such as `owner/name`.
    repository: String,
    token: String,
    url: String,
    agent: ureq::Agent,
    /// The wait before sending a request again after each failure.
    retry_after: Vec<Duration>,
}

/// What a copy did.
#[derive(Debug, PartialEq, Eq)]
pub struct Copied {
    pub files: usize,
    /// The new commit, or none if nothing had changed since the last one.
    pub commit: Option<String>,
}

/// Whether it is time for a copy.
pub fn is_due(folder: &Folder, github: &GitHub, now: Timestamp) -> Result<bool, String> {
    let last = state(folder, github)?;
    // A time in the future is from a clock that was wrong.
    let is_over = |since: Option<Timestamp>, wait| {
        since.is_none_or(|since| since > now || now.duration_since(since) >= wait)
    };
    Ok(match last.failed {
        Some(_) => is_over(last.failed, AFTER_FAILURE),
        None => is_over(last.at, WEEKLY),
    })
}

/// Makes a copy, and notes how it went.
pub fn back_up(folder: &Folder, github: &GitHub, now: Timestamp) -> Result<Copied, String> {
    let mut last = state(folder, github)?;
    let copied = folder
        .to_back_up()
        .and_then(|files| github.commit(&files, now));
    if copied.is_ok() {
        last.at = Some(now);
        (last.failed, last.failing_since) = (None, None);
    } else {
        last.failed = Some(now);
        last.failing_since.get_or_insert(now);
    }
    folder.save_backup(&last)?;
    copied
}

/// What to tell a person, once copies have failed for days.
pub fn problem(folder: &Folder, github: &GitHub, now: Timestamp) -> Result<Option<String>, String> {
    let since = state(folder, github)?.failing_since;
    let since = since.filter(|&since| now.duration_since(since) >= STUCK);
    Ok(since
        .map(|since| format!("the records haven't been backed up: it has failed since {since}")))
}

/// The last copies to this repository.
fn state(folder: &Folder, github: &GitHub) -> Result<Backup, String> {
    let last = folder.backup()?;
    let last = last.filter(|last| last.repository == github.repository);
    Ok(last.unwrap_or_else(|| Backup {
        repository: github.repository.clone(),
        ..Backup::default()
    }))
}

impl GitHub {
    pub fn new(repository: &str, token: &str) -> Self {
        Self {
            repository: repository.into(),
            token: token.into(),
            url: URL.into(),
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(TIMEOUT))
                .http_status_as_error(false)
                // A request has a token, which must not go anywhere else.
                .max_redirects(0)
                .build()
                .into(),
            retry_after: [1, 2, 4].map(Duration::from_secs).into(),
        }
    }

    /// Sends requests to a stand-in, and never waits.
    #[must_use]
    pub fn at(mut self, url: impl Into<String>) -> Self {
        self.url = url.into();
        self.retry_after.fill(Duration::ZERO);
        self
    }

    /// Commits the files, if any differs from the repository's. A file that is only
    /// there stays: losing one here must not take it out of the copy.
    fn commit(&self, files: &BTreeMap<String, String>, now: Timestamp) -> Result<Copied, String> {
        if files.is_empty() {
            return Err("there are no records to back up".into());
        }
        let repository: Repository = self.send("GET", "", None)?;
        if !repository.private {
            return Err(format!("{} isn't private", self.repository));
        }
        let branch = format!("heads/{}", repository.default_branch);
        let head: Reference = self.send("GET", &format!("/git/ref/{branch}"), None)?;
        let parent = head.object.sha;
        let before: Commit = self.send("GET", &format!("/git/commits/{parent}"), None)?;

        // Git names a tree by its contents, so it comes back the same if nothing changed.
        let mut tree = before.tree.sha.clone();
        for batch in batches(files) {
            let body = json!({"base_tree": tree, "tree": batch});
            tree = self.send::<Object>("POST", "/git/trees", Some(&body))?.sha;
        }
        let mut commit = None;
        if tree != before.tree.sha {
            let body = json!({
                "message": format!("Records at {now}"),
                "tree": tree,
                "parents": [parent],
            });
            let made: Object = self.send("POST", "/git/commits", Some(&body))?;
            let body = json!({"sha": made.sha, "force": false});
            let _: Reference = self.send("PATCH", &format!("/git/refs/{branch}"), Some(&body))?;
            commit = Some(made.sha);
        }
        Ok(Copied {
            files: files.len(),
            commit,
        })
    }

    /// Sends a request, and again after a network failure or while GitHub is busy. A
    /// repeat is harmless: at worst it leaves a commit that nothing leads to.
    fn send<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, String> {
        let mut waits = self.retry_after.iter();
        loop {
            let (error, worth_retrying) = match self.send_once(method, path, body) {
                Ok(answer) => return Ok(answer),
                Err(failure) => failure,
            };
            match waits.next() {
                Some(&wait) if worth_retrying => thread::sleep(wait),
                _ => return Err(format!("{method} {}{path}: {error}", self.repository)),
            }
        }
    }

    fn send_once<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, (String, bool)> {
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}/repos/{}{path}", self.url, self.repository))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("Content-Type", "application/json")
            .body(body.map_or_default(Value::to_string))
            .map_err(|error| (error.to_string(), false))?;
        let unanswered = |error: ureq::Error| (error.to_string(), true);
        let mut response = self.agent.run(request).map_err(unanswered)?;
        let status = response.status();
        let text = response.body_mut().read_to_string().map_err(unanswered)?;
        if status.is_success() {
            return serde_json::from_str(&text)
                .map_err(|error| (format!("GitHub's answer makes no sense: {error}"), false));
        }
        // Anything but GitHub's own reason could repeat the token.
        let reason = serde_json::from_str::<Reason>(&text)
            .map_or_else(|_| "no reason given".into(), |reason| reason.message);
        Err((
            format!("GitHub answered HTTP {}, {reason}", status.as_u16()),
            status.is_server_error() || status.as_u16() == 429,
        ))
    }
}

/// The files as GitHub takes them, in groups to send together.
fn batches(files: &BTreeMap<String, String>) -> Vec<Vec<Value>> {
    let mut batches = Vec::new();
    let mut size = usize::MAX;
    for (path, content) in files {
        if size.saturating_add(content.len()) > BATCH {
            batches.push(Vec::new());
            size = 0;
        }
        size += content.len();
        let entry = json!({"path": path, "mode": "100644", "type": "blob", "content": content});
        batches.last_mut().expect("one was just added").push(entry);
    }
    batches
}

#[derive(Deserialize)]
struct Repository {
    private: bool,
    default_branch: String,
}

#[derive(Deserialize)]
struct Reference {
    object: Object,
}

#[derive(Deserialize)]
struct Commit {
    tree: Object,
}

#[derive(Deserialize)]
struct Object {
    sha: String,
}

#[derive(Deserialize)]
struct Reason {
    message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_files_go_in_requests_of_their_own() {
        let file = |name: &str, size| (name.to_owned(), "x".repeat(size));
        let files = [
            file("a", BATCH / 2),
            file("b", BATCH / 2),
            file("c", 1),
            file("d", BATCH + 1),
            file("e", 1),
        ];
        let paths = |batch: Vec<Value>| -> Vec<String> {
            let paths = batch
                .iter()
                .map(|file| file["path"].as_str().unwrap().into());
            paths.collect()
        };
        let sent: Vec<_> = batches(&files.into()).into_iter().map(paths).collect();
        assert_eq!(sent, [vec!["a", "b"], vec!["c"], vec!["d"], vec!["e"]]);
    }
}
