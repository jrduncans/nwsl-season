//! Lists how the site differs from another copy of it, one that the Go
//! `site save` command wrote.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::build::redirects::Redirect;
use crate::build::{File, LAST_FETCHED, NOT_FOUND, Site, rules, sitemap};
use crate::disk;

/// Go saves the page for unknown addresses under this name.
const GO_NOT_FOUND: &str = "/no-such-page";

/// The data files of a stage's clinching pages and Forecast Lab, below its address,
/// and their names. Go puts a fingerprint in each name, so the file's address and
/// cache header, and the pages that name it, differ.
const DATA_FILES: [(&str, &str); 2] = [("/clinching/data/", "team"), ("/forecast/data/", "lab")];

#[derive(Deserialize)]
struct Saved {
    status: u16,
    #[serde(default)]
    location: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    sha256: String,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// How many addresses answer the same in both.
    pub same: usize,
    /// A line for each address that differs, or that only one of them has.
    pub different: Vec<String>,
}

/// Compares a site with a saved copy in a folder.
pub fn compare(site: &Site, copy: &Path) -> Result<Comparison, String> {
    let list = copy.join("site.json");
    let mut copied: BTreeMap<String, Saved> = disk::read_json(&list)?
        .ok_or_else(|| format!("{} isn't there; is it a saved site?", list.display()))?;
    let mut comparison = Comparison::default();
    let mut note = |address: &str, difference: Option<String>| match difference {
        None => comparison.same += 1,
        Some(text) => comparison.different.push(format!("{address}: {text}")),
    };
    for (address, file) in &site.files {
        let (there, status) = if address == NOT_FOUND {
            (GO_NOT_FOUND, 404)
        } else {
            (address.as_str(), 200)
        };
        let go_name = DATA_FILES.iter().find_map(|(folder, name)| {
            let stage = address.strip_suffix(&format!("{folder}{name}.json"))?;
            go_data(&copied, &format!("{stage}{folder}"), name)
        });
        let difference = match go_name.as_ref().and_then(|name| copied.remove(name)) {
            // Its cache header differs, because its name has no fingerprint.
            Some(other) => body_difference(address, file, copy, &other.sha256)?,
            None => match copied.remove(there) {
                // Go serves every script, style, and image, but saves only those
                // that a page links to, such as the engine once a page runs it.
                None if address.starts_with("/static/") => continue,
                None => Some("only here".into()),
                Some(other) if other.status != status => {
                    Some(format!("status {status}, and {} there", other.status))
                }
                Some(other) => headers_difference(file, &other.headers).or(
                    // Its times are when each was last checked.
                    if address == LAST_FETCHED {
                        None
                    } else {
                        body_difference(address, file, copy, &other.sha256)?
                    },
                ),
            },
        };
        note(address, difference);
    }
    for (address, Redirect { to, status }) in &site.redirects {
        let status = status.code();
        let difference = match copied.remove(address) {
            None => Some("only here".into()),
            Some(other) if (other.status, &other.location) == (status, to) => None,
            Some(other) => Some(format!(
                "{status} to {to}, and {} to {:?} there",
                other.status, other.location
            )),
        };
        note(address, difference);
    }
    let missing = copied.into_keys();
    let missing = missing.map(|address| format!("{address}: only there"));
    comparison.different.extend(missing);
    Ok(comparison)
}

/// The address of a data file in a folder of Go's copy, if it has one.
fn go_data(copied: &BTreeMap<String, Saved>, folder: &str, name: &str) -> Option<String> {
    let mut addresses = copied.keys();
    let found = addresses.find(|a| a.strip_prefix(folder).is_some_and(|f| is_go_data(f, name)));
    found.cloned()
}

/// Whether a file name is Go's for a data file, with a 12-digit fingerprint.
fn is_go_data(file: &str, name: &str) -> bool {
    let fingerprint = file
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('.'))
        .and_then(|rest| rest.strip_suffix(".json"));
    fingerprint.is_some_and(|f| f.len() == 12 && f.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A page of Go's, naming the data files as the static site does.
fn without_fingerprints(page: &str) -> String {
    DATA_FILES.iter().fold(page.to_owned(), |page, (_, name)| {
        let start = format!("data/{name}.");
        let mut out = String::with_capacity(page.len());
        let mut rest = page.as_str();
        while let Some(at) = rest.find(&start) {
            let (before, after) = rest.split_at(at + "data/".len());
            out.push_str(before);
            let name_end = after.find('"').unwrap_or(after.len());
            if is_go_data(&after[..name_end], name) {
                out.push_str(name);
                out.push_str(".json");
                rest = &after[name_end..];
            } else {
                out.push_str(name);
                rest = &after[name.len()..];
            }
        }
        out.push_str(rest);
        out
    })
}

fn headers_difference(file: &File, other: &BTreeMap<String, String>) -> Option<String> {
    let mut ours: BTreeMap<_, _> = rules::headers(file).into_iter().collect();
    ours.insert("Content-Type", file.kind.content_type());
    let other: BTreeMap<_, _> = other
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let name = ours
        .keys()
        .chain(other.keys())
        .find(|name| ours.get(*name) != other.get(*name))?;
    let value = |headers: &BTreeMap<&str, &str>| {
        headers
            .get(name)
            .map_or("nothing".into(), |v| format!("{v:?}"))
    };
    Some(format!(
        "{name} is {}, and {} there",
        value(&ours),
        value(&other)
    ))
}

fn body_difference(
    address: &str,
    file: &File,
    copy: &Path,
    sha256: &str,
) -> Result<Option<String>, String> {
    let path = copy.join("bodies").join(sha256);
    let other = disk::read(&path)?.ok_or_else(|| format!("{} isn't there", path.display()))?;
    if other == file.body {
        return Ok(None);
    }
    let text = String::from_utf8_lossy;
    let (ours, other) = (text(&file.body), text(&other));
    let (ours, other) = if address == sitemap::ADDRESS {
        (without_times(&ours), without_times(&other))
    } else {
        (without_notice(&ours), without_fingerprints(&other))
    };
    if ours == other {
        return Ok(None);
    }
    let mut lines = ours.lines().zip(other.lines()).enumerate();
    Ok(Some(match lines.find(|(_, (a, b))| a != b) {
        Some((at, (a, b))) => {
            let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
            let near = |line: &str| -> String {
                line.chars()
                    .skip(same.saturating_sub(20))
                    .take(80)
                    .collect()
            };
            format!("line {} has {:?}, and {:?} there", at + 1, near(a), near(b))
        }
        None => format!("{} bytes, and {} there", ours.len(), other.len()),
    }))
}

/// A sitemap without the times in it, which are when the current season's records
/// last changed. Go's are when it last stored a change. A past season has a date
/// with no time, which stays.
fn without_times(sitemap: &str) -> String {
    let mut parts = sitemap.split("<lastmod>");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |text, part| {
        let (date, rest) = part.split_once("</lastmod>").unwrap_or((part, ""));
        let date = if date.contains('T') { "a time" } else { date };
        format!("{text}<lastmod>{date}</lastmod>{rest}")
    })
}

/// A page without its late-results notice. Go writes one only if a match should
/// have finished, which no saved copy of Go's has, because they were saved long
/// after the kickoffs. The static site has one on every page of a stage with
/// matches left, and the browser decides whether to show it.
fn without_notice(page: &str) -> String {
    const START: &str = "\n    <p class=\"data-warning\" data-results-due-in=";
    let Some(start) = page.find(START) else {
        return page.to_owned();
    };
    let end = page[start..]
        .find("</p>")
        .map_or(page.len(), |end| start + end + 4);
    format!("{}{}", &page[..start], &page[end..])
}

#[cfg(test)]
mod tests {
    use super::{without_fingerprints, without_notice, without_times};

    #[test]
    fn only_the_times_in_a_sitemap_are_left_out() {
        let sitemap = "<url><loc>/a</loc><lastmod>2016-10-09</lastmod></url><url><loc>/b</loc></url><url><loc>/c</loc><lastmod>2026-07-09T19:00:00Z</lastmod></url>";
        assert_eq!(
            without_times(sitemap),
            sitemap.replace("2026-07-09T19:00:00Z", "a time")
        );
    }

    #[test]
    fn go_names_the_data_files_as_the_static_site_does() {
        let page = r#"<div data-scenario-data="data/team.5add89c72c57.json" data-x="data/team.json"></div>"#;
        assert_eq!(
            without_fingerprints(page),
            r#"<div data-scenario-data="data/team.json" data-x="data/team.json"></div>"#
        );
        let lab = r#"<div data-scenario-data="forecast/data/lab.676c2626665c.json">"#;
        assert_eq!(
            without_fingerprints(lab),
            r#"<div data-scenario-data="forecast/data/lab.json">"#
        );
        let other = r#"<a href="data/team.notes.json">"#;
        assert_eq!(without_fingerprints(other), other);
    }

    #[test]
    fn the_notice_is_left_out() {
        let page = "<main class=\"page\">\n    <p class=\"data-warning\" data-results-due-in=\"2026/regular-season\" hidden><strong>Late:</strong> maybe.</p>\n<h1>Standings</h1>";
        assert_eq!(
            without_notice(page),
            "<main class=\"page\">\n<h1>Standings</h1>"
        );
        assert_eq!(without_notice("<h1>Standings</h1>"), "<h1>Standings</h1>");
    }
}
