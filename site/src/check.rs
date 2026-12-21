//! Lists how the site differs from another copy of it, one that the Go
//! `site save` command wrote.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::build::redirects::Redirect;
use crate::build::{File, LAST_FETCHED, NOT_FOUND, Site, rules};
use crate::disk;

/// Go saves the page for unknown addresses under this name.
const GO_NOT_FOUND: &str = "/no-such-page";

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
    /// A line for each address that differs, or that only this site has.
    pub different: Vec<String>,
    /// The addresses that only the other copy has.
    pub missing: Vec<String>,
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
        let difference = match copied.remove(there) {
            None => Some("only here".into()),
            Some(other) if other.status != status => {
                Some(format!("status {status}, and {} there", other.status))
            }
            Some(other) => headers_difference(file, &other.headers).or(
                // Its times are when each was last checked.
                if address == LAST_FETCHED {
                    None
                } else {
                    body_difference(file, copy, &other.sha256)?
                },
            ),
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
    comparison.missing = copied.into_keys().collect();
    Ok(comparison)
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

fn body_difference(file: &File, copy: &Path, sha256: &str) -> Result<Option<String>, String> {
    let path = copy.join("bodies").join(sha256);
    let other = disk::read(&path)?.ok_or_else(|| format!("{} isn't there", path.display()))?;
    if other == file.body {
        return Ok(None);
    }
    let text = String::from_utf8_lossy;
    let (ours, other) = (text(&file.body), text(&other));
    let ours = without_notice(&ours);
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
    use super::without_notice;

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
