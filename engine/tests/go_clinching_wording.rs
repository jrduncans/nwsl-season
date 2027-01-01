//! Clinching team-page and Decision Day HTML matches the Go wording it
//! replaced, across the 2026 season and close small leagues that reach rare
//! tiebreaks.

use std::fs;
use std::path::Path;

use nwsl_engine::clinching_team::{
    Answer, Data, DecisionsRequest, Request, TeamDecision, decisions, draw,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    seasons: Vec<Season>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Season {
    name: String,
    data: Data,
    team_cases: Vec<TeamCase>,
    #[serde(default)]
    decisions: Option<DecisionsCase>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamCase {
    name: String,
    team: String,
    #[serde(default)]
    assumed: Vec<String>,
    html: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecisionsCase {
    teams: Vec<String>,
    expected: Vec<TeamDecision>,
}

/// Normalizes leading/trailing line indentation and equivalent HTML character
/// escapes (`&#60;` vs `&lt;`, `&#62;` vs `&gt;`, `&#38;` vs `&amp;`) while
/// preserving every space inside a line (including spaces between `<span>`
/// tokens).
fn normalize_lines(html: &str) -> Vec<String> {
    html.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.replace("&#60;", "&lt;")
                .replace("&#62;", "&gt;")
                .replace("&#38;", "&amp;")
        })
        .collect()
}

/// The page without its scenario builder, which isn't wording and has changed since Go's.
fn without_builder(html: &str) -> String {
    let start = html
        .find(r#"<section id="forecast-builder""#)
        .expect("a builder");
    let end = ["clinching-assumptions", "clinching-answer-"]
        .iter()
        .filter_map(|class| html[start..].find(class))
        .min()
        .expect("answers");
    format!("{}{}", &html[..start], &html[start + end..])
}

#[test]
fn same_clinching_wording_as_go() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata/clinching-wording.json");
    let raw = fs::read_to_string(&path).expect("read recorded clinching wording");
    let recording: Recording = serde_json::from_str(&raw).expect("parse recorded wording");

    let mut checked_teams = 0usize;
    let mut checked_decisions = 0usize;
    for season in &recording.seasons {
        for case in &season.team_cases {
            let Answer::Html(got) = draw(&Request {
                data: season.data.clone(),
                team: case.team.clone(),
                assumed: case.assumed.clone(),
            })
            .expect("draw team page") else {
                panic!("{} — {}: unexpectedly refused", season.name, case.name);
            };
            let got_lines = normalize_lines(&without_builder(&got));
            let want_lines = normalize_lines(&without_builder(&case.html));
            if got_lines != want_lines {
                for (i, (g, w)) in got_lines.iter().zip(want_lines.iter()).enumerate() {
                    assert_eq!(
                        g, w,
                        "{} — {}: first diff at line {i}",
                        season.name, case.name
                    );
                }
                panic!(
                    "{} — {}: line count diff: got {} want {}",
                    season.name,
                    case.name,
                    got_lines.len(),
                    want_lines.len()
                );
            }
            checked_teams += 1;
        }
        if let Some(dec) = &season.decisions {
            let got = decisions(&DecisionsRequest {
                data: season.data.clone(),
                teams: dec.teams.clone(),
            })
            .expect("render decisions");
            assert_eq!(got.len(), dec.expected.len(), "{}", season.name);
            for (g, w) in got.iter().zip(&dec.expected) {
                assert_eq!(g.team, w.team, "{}", season.name);
                assert_eq!(g.lines.len(), w.lines.len(), "{} {}", season.name, g.team);
                for (gl, wl) in g.lines.iter().zip(&w.lines) {
                    assert_eq!(gl.phrase, wl.phrase);
                    assert_eq!(
                        normalize_lines(&gl.rows_html),
                        normalize_lines(&wl.rows_html),
                        "{} {} {}",
                        season.name,
                        g.team,
                        gl.phrase
                    );
                }
                assert_eq!(
                    normalize_lines(&g.eliminated_html),
                    normalize_lines(&w.eliminated_html),
                    "{} {} eliminated",
                    season.name,
                    g.team
                );
                checked_decisions += 1;
            }
        }
    }
    assert!(
        checked_teams >= 12,
        "only checked {checked_teams} team cases"
    );
    assert!(
        checked_decisions >= 5,
        "only checked {checked_decisions} decision teams"
    );
}
