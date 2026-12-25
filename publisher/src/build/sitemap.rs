//! `sitemap.xml`: the pages that search engines should find, and when each last
//! changed.

use std::collections::BTreeSet;
use std::fmt::Write;

use jiff::Timestamp;

use super::layout::ORIGIN;
use super::{Input, Kind, Page, evaluation, home, phase, stage, team_page, teams_in};

pub const ADDRESS: &str = "/sitemap.xml";

/// Each address, with when its page last changed, if that is known.
type Listed = Vec<(String, Option<String>)>;

/// `explore` has the addresses of Explore's pages. Any result can change those, so
/// they have the latest date of all, as the home page does.
pub fn page<'a>(input: &Input, explore: Vec<String>) -> Result<Page<'a>, String> {
    let mut listed = Listed::new();
    let mut latest = None;
    for (stage, record) in &input.stages {
        // One without a match, such as the Playoffs before ASA lists any, isn't
        // worth finding yet.
        let phase = phase(stage, record, input).filter(|_| !record.matches.is_empty());
        let Some(phase) = phase else { continue };
        // A past season is as old as its last match, whenever it was loaded.
        let last_kickoff = record.matches.iter().map(|m| m.kickoff).max();
        let (changed, date) = if input.catalog.is_current(stage) {
            (Some(record.changed), Some(record.changed.to_string()))
        } else {
            (last_kickoff, last_kickoff.map(day))
        };
        latest = latest.max(changed);
        let links = stage::navigation(stage, "", phase).into_iter();
        let links = links.map(|link| link.path);
        let own = links.filter(|path| path.starts_with(&stage.path()));
        let matches = record.matches.iter();
        let matches = matches.filter_map(|m| stage::match_path(stage, &m.id));
        listed.extend(own.chain(matches).map(|address| (address, date.clone())));
        if stage.league.is_some() {
            let teams = team_page::addresses(stage, &teams_in(record, &input.teams)?);
            listed.extend(teams.into_values().map(|address| (address, date.clone())));
        }
    }
    // It changes with the program, not with the records.
    listed.push((evaluation::ADDRESS.into(), None));
    let latest = latest.map(|time| time.to_string());
    listed.push((home::ADDRESS.into(), latest.clone()));
    listed.extend(explore.into_iter().map(|address| (address, latest.clone())));
    let mut seen = BTreeSet::new();
    listed.retain(|(address, _)| seen.insert(address.clone()));
    Ok(Page {
        kind: Kind::Xml,
        ..Page::new(listed, draw)
    })
}

fn day(time: Timestamp) -> String {
    time.strftime("%Y-%m-%d").to_string()
}

/// Addresses have only letters, digits, hyphens, and slashes, so nothing needs
/// escaping.
#[expect(clippy::unnecessary_wraps, reason = "a page's drawing can fail")]
fn draw(listed: &Listed) -> Result<String, String> {
    let mut xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#
        .to_owned();
    for (address, date) in listed {
        let _ = write!(xml, "<url><loc>{ORIGIN}{address}</loc>");
        if let Some(date) = date {
            let _ = write!(xml, "<lastmod>{date}</lastmod>");
        }
        xml.push_str("</url>");
    }
    xml.push_str("</urlset>");
    Ok(xml)
}
