//! `sitemap.xml`: the pages that search engines should find, and when each last
//! changed.

use std::collections::BTreeMap;
use std::fmt::Write;

use jiff::Timestamp;

use super::layout::ORIGIN;
use super::menu;
use super::stage::{self, CLINCHING, FORECAST, Phase, RACE, SCHEDULE_DIFFICULTY};
use super::{Input, Kind, Page, evaluation, home, phase, team_page, teams_in};
use crate::catalog::{Kind as StageKind, Stage};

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
        let own = own_pages(stage, phase, input).into_iter();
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
    listed.push((FORECAST.into(), latest.clone()));
    listed.extend(explore.into_iter().map(|address| (address, latest.clone())));
    // Two stages can share a page, which is as new as the newer of them.
    let mut newest: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (address, date) in &listed {
        let known = newest.entry(address.clone()).or_default();
        *known = known.clone().max(date.clone());
    }
    let listed = listed
        .into_iter()
        .filter_map(|(address, _)| newest.remove_entry(&address));
    let listed: Listed = listed.collect();
    Ok(Page {
        kind: Kind::Xml,
        ..Page::new(listed, draw)
    })
}

/// The pages that a stage has besides those of its matches and teams.
fn own_pages(stage: &Stage, phase: Phase, input: &Input) -> Vec<String> {
    let path = stage.path();
    let has_cup = menu::challenge_cup(input, stage.season).is_some();
    let mut pages = match stage.kind {
        StageKind::CupGroups | StageKind::CupKnockout | StageKind::CupFinal if has_cup => {
            return vec![stage::challenge_cup(stage.season)];
        }
        _ => vec![path.clone(), stage::matches(stage.season)],
    };
    if stage.league.is_some() {
        pages.push(format!("{path}{RACE}"));
        if phase == Phase::Underway {
            pages.push(format!("{path}{SCHEDULE_DIFFICULTY}"));
        }
        if phase != Phase::Over {
            pages.push(format!("{path}{CLINCHING}"));
        }
    }
    pages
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
