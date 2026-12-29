//! Sends the site to a Cloudflare Worker that has only static files: no code,
//! and rules for headers and redirects.

pub mod release;

use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use jiff::Timestamp;
use release::Release;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::build::{Kind, rules};
use crate::hash::hex;
use crate::saved::{List, Live, Retired, Saved};

pub const URL: &str = "https://api.cloudflare.com/client/v4";

/// Fixes how Cloudflare behaves. Newer behavior starts only when this changes.
const COMPATIBILITY_DATE: &str = "2026-12-01";

const TIMEOUT: Duration = Duration::from_mins(5);

/// How long new scripts and styles have to reach all of Cloudflare before the pages
/// that name them go live.
const SPREAD: Duration = Duration::from_secs(30);

/// The Worker to publish to. It must exist.
pub struct Cloudflare {
    account: String,
    worker: String,
    token: String,
    url: String,
    agent: ureq::Agent,
    /// The wait before sending a request again after each failure.
    retry_after: Vec<Duration>,
    /// The wait between the two parts of a release.
    spread: Duration,
}

/// What a publish did.
#[derive(Debug, PartialEq, Eq)]
pub struct Published {
    pub version: String,
    /// How many files Cloudflare didn't have yet.
    pub uploaded: usize,
}

/// A file as Cloudflare takes it.
struct Asset {
    content_type: &'static str,
    body: Vec<u8>,
}

#[derive(Deserialize)]
struct Upload {
    /// Allows the uploads, and after the last, making a version of them.
    #[serde(default)]
    jwt: Option<String>,
    /// The files to upload, by hash, in groups to send together.
    #[serde(default)]
    buckets: Option<Vec<Vec<String>>>,
}

impl Cloudflare {
    pub fn new(account: &str, worker: &str, token: &str) -> Self {
        Self {
            account: account.into(),
            worker: worker.into(),
            token: token.into(),
            url: URL.into(),
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(TIMEOUT))
                .http_status_as_error(false)
                // A request has a token, which must not go anywhere else.
                .max_redirects(0)
                .build()
                .into(),
            retry_after: [1, 2, 4, 8].map(Duration::from_secs).into(),
            spread: SPREAD,
        }
    }

    /// Sends requests to a stand-in, and never waits.
    #[must_use]
    pub fn at(mut self, url: impl Into<String>) -> Self {
        self.url = url.into();
        self.retry_after.fill(Duration::ZERO);
        self.spread = Duration::ZERO;
        self
    }

    pub fn worker(&self) -> &str {
        &self.worker
    }

    /// Publishes a release. If the second part fails, the first has done no harm, and
    /// the next pass does the rest.
    pub fn publish(
        &self,
        saved: &Saved,
        release: &Release,
        message: &str,
    ) -> Result<Published, String> {
        let mut uploaded = 0;
        if let Some(first) = &release.first {
            uploaded += self.publish_list(saved, first, message)?.uploaded;
            thread::sleep(self.spread);
        }
        let mut published = self.publish_list(saved, &release.site, message)?;
        // If this is lost, the next release starts the day of each file again.
        saved.set_retired(&release.retired)?;
        published.uploaded += uploaded;
        Ok(published)
    }

    /// Replaces the site with the files on a list. Visitors see no change until the
    /// last request, so a failure before that leaves the site as it was.
    fn publish_list(&self, saved: &Saved, list: &List, message: &str) -> Result<Published, String> {
        let rule = |address| {
            let name = list
                .get(address)
                .ok_or_else(|| format!("the site has no {address}"))?;
            String::from_utf8(saved.read(name)?).map_err(|error| format!("{address}: {error}"))
        };
        let (headers, redirects) = (rule(rules::HEADERS)?, rule(rules::REDIRECTS)?);

        let (manifest, assets) = assets(saved, list)?;
        let (files, uploaded) = self.upload(&manifest, &assets)?;
        let metadata = json!({
            "assets": {
                "jwt": files,
                "config": {
                    "html_handling": "drop-trailing-slash",
                    "not_found_handling": "404-page",
                    "_headers": headers,
                    "_redirects": redirects,
                },
            },
            "compatibility_date": COMPATIBILITY_DATE,
            "annotations": {"workers/message": message},
        });
        let mut form = Form::new(["metadata".into()]);
        form.add(
            "metadata",
            None,
            "application/json",
            metadata.to_string().as_bytes(),
        );
        let version: Version = self
            .post(&self.worker_path("/versions"), &self.token, &form.finish())
            .map_err(|error| format!("make a version: {error}"))?;

        let version = version.id;
        let deployment = json!({
            "strategy": "percentage",
            "versions": [{"version_id": version, "percentage": 100}],
            "annotations": {"workers/message": message},
        });
        let _: Value = self
            .post(
                &self.worker_path("/deployments"),
                &self.token,
                &Body::json(&deployment),
            )
            .map_err(|error| format!("version {version} isn't live: {error}"))?;
        saved.set_published(list)?;
        saved.set_live(&Live {
            worker: self.worker.clone(),
            version: version.clone(),
        })?;
        Ok(Published { version, uploaded })
    }

    /// Uploads the files that Cloudflare doesn't have. Returns the token to make
    /// a version of them all, and how many it uploaded.
    fn upload(
        &self,
        manifest: &Value,
        assets: &BTreeMap<String, Asset>,
    ) -> Result<(String, usize), String> {
        let listed = |error| format!("list the site's files: {error}");
        let body = Body::json(&json!({"manifest": manifest}));
        let session: Upload = self
            .post(
                &self.worker_path("/assets-upload-session"),
                &self.token,
                &body,
            )
            .map_err(listed)?;
        let token = session
            .jwt
            .ok_or_else(|| listed("Cloudflare sent no token".into()))?;
        let groups = session.buckets.unwrap_or_default();
        if groups.is_empty() {
            return Ok((token, 0));
        }
        let mut uploaded = 0;
        let mut complete = None;
        for group in groups {
            let mut form = Form::new(group.clone());
            for hash in &group {
                let asset = assets
                    .get(hash)
                    .ok_or("Cloudflare asked for a file that isn't in the site")?;
                let body = BASE64_STANDARD.encode(&asset.body);
                form.add(hash, Some(hash), asset.content_type, body.as_bytes());
            }
            let path = format!(
                "/accounts/{}/workers/assets/upload?base64=true",
                self.account
            );
            let answer: Upload = self
                .post(&path, &token, &form.finish())
                .map_err(|error| format!("upload files: {error}"))?;
            uploaded += group.len();
            complete = answer.jwt.or(complete);
        }
        let complete = complete.ok_or("upload files: Cloudflare didn't say it has them all")?;
        Ok((complete, uploaded))
    }

    fn worker_path(&self, path: &str) -> String {
        format!(
            "/accounts/{}/workers/scripts/{}{path}",
            self.account, self.worker
        )
    }

    /// Sends a request, and again after a network failure or while Cloudflare is
    /// busy. A repeat is harmless: at worst it leaves a version with no visitors.
    fn post<T: DeserializeOwned>(&self, path: &str, token: &str, body: &Body) -> Result<T, String> {
        let mut waits = self.retry_after.iter();
        loop {
            let (error, worth_retrying) = match self.post_once(path, token, body) {
                Ok(result) => return Ok(result),
                Err(failure) => failure,
            };
            match waits.next() {
                Some(&wait) if worth_retrying => thread::sleep(wait),
                _ => return Err(error),
            }
        }
    }

    fn post_once<T: DeserializeOwned>(
        &self,
        path: &str,
        token: &str,
        body: &Body,
    ) -> Result<T, (String, bool)> {
        let mut response = self
            .agent
            .post(format!("{}{path}", self.url))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", &body.content_type)
            .send(&body.bytes[..])
            .map_err(|error| (error.to_string(), true))?;
        let status = response.status();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|error| (error.to_string(), true))?;
        let answer: Option<Envelope<T>> = serde_json::from_str(&text).ok();
        if let Some(Envelope {
            success: true,
            result: Some(result),
            ..
        }) = answer
            && status.is_success()
        {
            return Ok(result);
        }
        // Anything but Cloudflare's own reasons could repeat the token.
        let reasons = serde_json::from_str::<Envelope<Value>>(&text)
            .ok()
            .and_then(|answer| answer.errors)
            .unwrap_or_default();
        let reasons: Vec<_> = reasons
            .iter()
            .map(|reason| format!("{}: {}", reason.code, reason.message))
            .collect();
        let reasons = if reasons.is_empty() {
            "no reason given".into()
        } else {
            reasons.join("; ")
        };
        Err((
            format!("Cloudflare answered HTTP {}, {reasons}", status.as_u16()),
            status.is_server_error() || status.as_u16() == 429,
        ))
    }
}

#[derive(Deserialize)]
struct Version {
    id: String,
}

#[derive(Deserialize)]
struct Envelope<T> {
    success: bool,
    result: Option<T>,
    errors: Option<Vec<Reason>>,
}

#[derive(Deserialize)]
struct Reason {
    code: i64,
    message: String,
}

/// Works out the next release from a saved site.
///
/// If what we last published may not be what is live, the day of each file that the
/// site no longer has starts again: an older version may have been back until now.
pub fn next_release(saved: &Saved, is_live: bool, now: Timestamp) -> Result<Release, String> {
    let built = saved.built()?.ok_or("the site hasn't been built")?;
    let published = saved.published()?;
    let retired = if is_live {
        saved.retired()?
    } else {
        Retired::new()
    };
    Ok(release::release(&built, published.as_ref(), &retired, now))
}

/// The list of every path with its file, and the files by hash.
fn assets(saved: &Saved, list: &List) -> Result<(Value, BTreeMap<String, Asset>), String> {
    let mut manifest = serde_json::Map::new();
    let mut assets = BTreeMap::new();
    for (address, name) in list {
        if [rules::HEADERS, rules::REDIRECTS].contains(&address.as_str()) {
            continue;
        }
        let kind = extension(name).and_then(Kind::from_extension);
        let content_type = kind
            .ok_or_else(|| format!("{address}: {name} has an unknown type"))?
            .content_type();
        let body = saved.read(name)?;
        // Cloudflare keeps the type with the file, so the hash covers both.
        let hash = Sha256::new()
            .chain_update(content_type)
            .chain_update([0])
            .chain_update(&body)
            .finalize();
        let hash = hex(&hash[..16]);
        let entry = json!({"hash": hash, "size": body.len()});
        manifest.insert(published_path(address, name), entry);
        assets.insert(hash, Asset { content_type, body });
    }
    Ok((manifest.into(), assets))
}

/// Cloudflare serves a file `/explore.html` at `/explore`, and `/index.html` at `/`.
fn published_path(address: &str, name: &str) -> String {
    if address == "/" {
        "/index.html".into()
    } else if extension(name) == Some("html") && extension(address).is_none() {
        format!("{address}.html")
    } else {
        address.to_owned()
    }
}

fn extension(path: &str) -> Option<&str> {
    path.rsplit_once('.').map(|(_, end)| end)
}

struct Body {
    content_type: String,
    bytes: Vec<u8>,
}

impl Body {
    fn json(value: &Value) -> Self {
        Self {
            content_type: "application/json".into(),
            bytes: value.to_string().into_bytes(),
        }
    }
}

/// A multipart form.
struct Form {
    boundary: String,
    bytes: Vec<u8>,
}

impl Form {
    /// The parts' names make a boundary that their contents can't have.
    fn new(names: impl IntoIterator<Item = String>) -> Self {
        let names: BTreeSet<_> = names.into_iter().collect();
        let names: Vec<_> = names.into_iter().collect();
        Self {
            boundary: format!("site-{}", hex(&Sha256::digest(names.join("\n")))),
            bytes: Vec::new(),
        }
    }

    fn add(&mut self, name: &str, filename: Option<&str>, content_type: &str, body: &[u8]) {
        let filename = filename.map_or_else(String::new, |f| format!("; filename=\"{f}\""));
        let head = format!(
            "--{}\r\nContent-Disposition: form-data; name=\"{name}\"{filename}\r\nContent-Type: {content_type}\r\n\r\n",
            self.boundary
        );
        self.bytes.extend_from_slice(head.as_bytes());
        self.bytes.extend_from_slice(body);
        self.bytes.extend_from_slice(b"\r\n");
    }

    fn finish(mut self) -> Body {
        let end = format!("--{}--\r\n", self.boundary);
        self.bytes.extend_from_slice(end.as_bytes());
        Body {
            content_type: format!("multipart/form-data; boundary={}", self.boundary),
            bytes: self.bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_published_with_an_ending() {
        assert_eq!(published_path("/", "ab.html"), "/index.html");
        assert_eq!(published_path("/explore", "ab.html"), "/explore.html");
        assert_eq!(published_path("/404.html", "ab.html"), "/404.html");
        assert_eq!(
            published_path("/last-fetched.json", "ab.json"),
            "/last-fetched.json"
        );
    }
}
