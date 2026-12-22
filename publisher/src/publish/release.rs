//! What to publish, and in what order, so that a page never asks for a script,
//! style, or data file that isn't there.
//!
//! A new version of the site takes a few seconds to reach all of Cloudflare, and
//! pages stay open in browsers for longer. So new scripts and styles go live before
//! the pages that name them, and files that the site no longer has stay for a day.

use std::collections::BTreeMap;

use jiff::{SignedDuration, Timestamp};

use super::extension;
use crate::build::rules;
use crate::build::saved::List;

/// When each file that the site no longer has was replaced, by address.
pub type Retired = BTreeMap<String, Timestamp>;

/// How long a retired file stays, for pages that were already open.
const KEPT: SignedDuration = SignedDuration::from_hours(24);

/// The lists of files to publish, in order.
#[derive(Debug, PartialEq, Eq)]
pub struct Release {
    /// The site as it is now with the scripts and styles that the new pages need, if
    /// it lacks any.
    pub first: Option<List>,
    /// The site as built, with the retired files.
    pub site: List,
    /// The ones it has, to save once it is live.
    pub retired: Retired,
}

/// Works out a release from the site as built and as last published, and the files
/// that were retired by then.
pub fn release(
    built: &List,
    published: Option<&List>,
    retired: &Retired,
    now: Timestamp,
) -> Release {
    let nothing = List::new();
    let published = published.unwrap_or(&nothing);
    let gone = published.iter().filter(|(address, name)| {
        !built.contains_key(*address) && outlives_its_page(address, name)
    });
    let mut site = built.clone();
    let mut kept = Retired::new();
    for (address, name) in gone {
        let since = retired.get(address).copied().unwrap_or(now).min(now);
        if now.duration_since(since) < KEPT {
            site.insert(address.clone(), name.clone());
            kept.insert(address.clone(), since);
        }
    }
    let needed = built.iter().filter(|(address, _)| {
        address.starts_with("/static/") && !published.contains_key(*address)
    });
    let mut first = published.clone();
    first.extend(needed.map(|(address, name)| (address.clone(), name.clone())));
    // The first publish of all has no pages that could be ahead of their scripts.
    let is_ahead = !published.is_empty() && first.len() > published.len();
    Release {
        first: is_ahead.then_some(first),
        site,
        retired: kept,
    }
}

/// Whether an open page may still ask for a file: a script, style, image, or data
/// file, but not another page or Cloudflare's rules.
fn outlives_its_page(address: &str, name: &str) -> bool {
    let is_rule = [rules::HEADERS, rules::REDIRECTS].contains(&address);
    !is_rule && extension(name) != Some("html")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: &str = "2027-02-03T12:00:00Z";

    fn at(time: &str) -> Timestamp {
        time.parse().unwrap()
    }

    fn list(files: &[(&str, &str)]) -> List {
        let files = files.iter();
        files.map(|(a, n)| ((*a).into(), (*n).into())).collect()
    }

    fn old() -> List {
        list(&[
            ("/_headers", "1.txt"),
            ("/explore", "1.html"),
            ("/gone", "2.html"),
            ("/static/site.a.css", "a.css"),
        ])
    }

    fn new() -> List {
        list(&[
            ("/_headers", "2.txt"),
            ("/explore", "3.html"),
            ("/static/site.b.css", "b.css"),
        ])
    }

    fn with(mut site: List, address: &str, name: &str) -> List {
        site.insert(address.into(), name.into());
        site
    }

    #[test]
    fn new_styles_go_first_and_old_ones_stay_a_day() {
        let now = at(NOON);
        let first = release(&new(), Some(&old()), &Retired::new(), now);
        let both = with(new(), "/static/site.a.css", "a.css");
        let retired = Retired::from([("/static/site.a.css".into(), now)]);
        assert_eq!(
            first,
            Release {
                first: Some(with(old(), "/static/site.b.css", "b.css")),
                site: both.clone(),
                retired: retired.clone(),
            }
        );

        let later = |time| release(&new(), Some(&both), &retired, at(time));
        let same = Release {
            first: None,
            site: both.clone(),
            retired: retired.clone(),
        };
        assert_eq!(later("2027-02-04T11:59:59Z"), same);
        let without = Release {
            first: None,
            site: new(),
            retired: Retired::new(),
        };
        assert_eq!(later("2027-02-04T12:00:00Z"), without);
    }

    #[test]
    fn a_file_used_again_is_no_longer_retired() {
        let both = with(new(), "/static/site.a.css", "a.css");
        let retired = Retired::from([("/static/site.a.css".into(), at(NOON))]);
        let undone = release(&old(), Some(&both), &retired, at("2027-02-03T13:00:00Z"));
        // The old style is still there, so the pages don't wait for it.
        assert_eq!(undone.first, None);
        assert_eq!(undone.site, with(old(), "/static/site.b.css", "b.css"));
        let since = at("2027-02-03T13:00:00Z");
        assert_eq!(
            undone.retired,
            Retired::from([("/static/site.b.css".into(), since)])
        );
    }

    #[test]
    fn data_files_stay_but_need_no_publish_of_their_own() {
        let data = |version: &str| {
            let address = format!("/explore/data/all.{version}.json");
            list(&[(&address, &format!("{version}.json"))])
        };
        let mut before = data("a");
        let lab = "/seasons/2026/regular-season/forecast/data/lab.json";
        before.insert(lab.into(), "lab.json".into());
        let next = release(&data("b"), Some(&before), &Retired::new(), at(NOON));
        assert_eq!(next.first, None);
        assert_eq!(next.site.len(), 3);
        assert_eq!(next.site[lab], "lab.json");
        assert_eq!(next.retired.len(), 2);
    }

    #[test]
    fn the_first_publish_is_the_site_as_built() {
        let first = release(&new(), None, &Retired::new(), at(NOON));
        assert_eq!((first.first, first.site), (None, new()));
        assert_eq!(first.retired, Retired::new());
    }
}
