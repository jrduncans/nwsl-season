//! Shared data-file types, scenario links, and HTML formatting helpers for
//! The two forecasts and the clinching team pages.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::forecast;
use crate::league::Played;
use crate::small_sort::SmallSort;

/// Keeps a scenario readable.
pub const MAX_ASSUMED: usize = 12;

pub const OUT_OF_DATE: &str = "This scenario is out of date: a result it assumes no longer matches the remaining matches. Clear the assumptions to start again from the latest data.";

/// Assumed results, by the number of the match.
pub type Assumed = BTreeMap<usize, Played>;

/// Separates invalid caller requests from visitor-facing scenario refusals.
pub enum ScenarioError {
    Invalid(String),
    Refused(String),
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The contents of the page's scenario root.
    Html(String),
    /// Why the scenario can't be shown, in words for the visitor.
    Refused(String),
}

/// Whether a data file can leave a value out, because reading it gives the same.
pub fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub code: String,
    /// Empty for none.
    pub logo: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub id: String,
    pub home: usize,
    pub away: usize,
    /// Missing for a match still to play.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<[i32; 2]>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    #[serde(rename = "match")]
    pub at: usize,
    /// For a browser without the page's script, which shows local times.
    pub kickoff: String,
    pub kickoff_utc: String,
}

pub struct Open<'a> {
    pub id: &'a str,
    pub fixture: &'a Fixture,
    pub home: &'a Team,
    pub away: &'a Team,
}

pub struct Assumption<'a> {
    pub result: String,
    pub kickoff: &'a str,
    pub kickoff_utc: &'a str,
    pub teams: String,
    pub remove: String,
}

/// Checks that every fixture references a distinct, unplayed match in bounds.
pub fn check_fixtures(matches: &[Match], fixtures: &[Fixture]) -> Result<(), String> {
    let mut seen = vec![false; matches.len()];
    for f in fixtures {
        if f.at >= matches.len() {
            return Err("a fixture has an unknown match".into());
        }
        if matches[f.at].score.is_some() {
            return Err("a fixture points to a completed match".into());
        }
        if std::mem::replace(&mut seen[f.at], true) {
            return Err("a fixture is listed twice".into());
        }
    }
    Ok(())
}

/// Converts data-file matches, model expected goals, and assumed results into
/// forecast matches.
pub fn play_matches(
    matches: &[Match],
    expected: &[[f64; 2]],
    assumed: &Assumed,
) -> Vec<forecast::Match> {
    let mut expected = expected.iter();
    matches
        .iter()
        .enumerate()
        .map(|(at, m)| {
            let pending = m.score.is_none();
            forecast::Match {
                home: m.home,
                away: m.away,
                score: m.score,
                expected: pending.then(|| expected.next().copied()).flatten(),
                assumed: assumed.get(&at).copied(),
            }
        })
        .collect()
}

/// Parses `p=` assumed-result choices against `matches`.
/// Syntax and duplicate checks run before checking staleness against `matches`.
pub fn parse_assumed(matches: &[Match], choices: &[String]) -> Result<Assumed, String> {
    if choices.len() > MAX_ASSUMED {
        return Err(format!("at most {MAX_ASSUMED} fixed results are allowed"));
    }
    let mut parsed = Vec::with_capacity(choices.len());
    for choice in choices {
        let (id, res) = choice
            .split_once(':')
            .filter(|(id, _)| !id.is_empty())
            .and_then(|(id, code)| Some((id, result_code(code)?)))
            .ok_or_else(|| format!("invalid forecast selection {choice:?}"))?;
        if parsed.iter().any(|&(seen, _)| seen == id) {
            return Err(format!("duplicate forecast selection for game {id:?}"));
        }
        parsed.push((id, res));
    }
    let mut assumed = Assumed::new();
    for (id, res) in parsed {
        let at = matches
            .iter()
            .position(|m| m.id == id && m.score.is_none())
            .ok_or(OUT_OF_DATE)?;
        if assumed.insert(at, res).is_some() {
            return Err(format!("duplicate forecast selection for game {id:?}"));
        }
    }
    Ok(assumed)
}

/// Encodes a scenario link for `comparison` and `assumed`.
pub fn link_assumed(matches: &[Match], comparison: Option<&str>, assumed: &Assumed) -> String {
    link_assumed_skip(matches, comparison, assumed, None)
}

/// Encodes a scenario link for `comparison` and `assumed`, omitting `skip`.
pub fn without_assumed(
    matches: &[Match],
    comparison: Option<&str>,
    assumed: &Assumed,
    skip: usize,
) -> String {
    link_assumed_skip(matches, comparison, assumed, Some(skip))
}

fn link_assumed_skip(
    matches: &[Match],
    comparison: Option<&str>,
    assumed: &Assumed,
    skip: Option<usize>,
) -> String {
    let mut choices: Vec<_> = assumed
        .iter()
        .filter(|&(&at, _)| Some(at) != skip)
        .map(|(&at, &res)| (matches[at].id.as_str(), play_code(res)))
        .collect();
    choices.small_sort_by(Ord::cmp);
    encode_query(
        comparison,
        choices
            .into_iter()
            .map(|(id, code)| Cow::Owned(format!("{id}:{code}"))),
    )
}

fn result_code(code: &str) -> Option<Played> {
    match code {
        "h" => Some(Played::HomeWin),
        "d" => Some(Played::Draw),
        "a" => Some(Played::AwayWin),
        _ => None,
    }
}

fn play_code(result: Played) -> char {
    match result {
        Played::HomeWin => 'h',
        Played::Draw => 'd',
        Played::AwayWin => 'a',
    }
}

/// A query of an optional comparison (`c=`) and `p=` values, which are sorted already.
pub fn encode_query<'a>(
    comparison: Option<&str>,
    choices: impl IntoIterator<Item = Cow<'a, str>>,
) -> String {
    let mut out = String::new();
    if let Some(id) = comparison {
        out.push_str("c=");
        escape_into(&mut out, id);
    }
    for value in choices {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str("p=");
        escape_into(&mut out, &value);
    }
    out
}

/// Escapes a query value into `out`, with `+` for a space. `canonicalScenario` in
/// `standings.js` spells links the same way.
pub fn escape_into(out: &mut String, value: &str) {
    for byte in value.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte.into());
            }
            b' ' => out.push('+'),
            _ => write!(out, "%{byte:02X}").expect("a string takes anything"),
        }
    }
}

/// Where a model's forecast page is, from the current model's page.
pub fn model_path(current_default: bool, target_default: bool, target_id: &str) -> Cow<'_, str> {
    match (current_default, target_default) {
        (true, true) => Cow::Borrowed("forecast"),
        (true, false) => Cow::Owned(format!("forecast/{target_id}")),
        (false, true) => Cow::Borrowed("../forecast"),
        (false, false) => Cow::Borrowed(target_id),
    }
}

/// A simulated chance. Only a proven one is exactly 100% or 0%.
pub fn chance(value: f64, certain: bool, never: bool) -> Cow<'static, str> {
    if certain {
        Cow::Borrowed("100%")
    } else if never {
        Cow::Borrowed("0%")
    } else {
        bounded(value)
    }
}

/// Keeps rounding from making a rare finish look impossible, or an open one
/// settled.
pub fn bounded(value: f64) -> Cow<'static, str> {
    if value >= 0.9995 {
        Cow::Borrowed(">99.9%")
    } else if value < 0.0005 {
        Cow::Borrowed("<0.1%")
    } else {
        Cow::Owned(percent(value))
    }
}

pub fn percent(value: f64) -> String {
    format!("{:.1}%", value * 100.0)
}

pub fn thousands(value: usize) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + (len.saturating_sub(1)) / 3);
    for (i, ch) in digits.bytes().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(char::from(ch));
    }
    out
}

pub fn sorted_teams(teams: &[Team]) -> Vec<&Team> {
    let mut out: Vec<_> = teams.iter().collect();
    out.small_sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    out
}

pub fn open_fixtures<'a>(
    teams: &'a [Team],
    matches: &'a [Match],
    fixtures: &'a [Fixture],
    assumed: &Assumed,
) -> Vec<Open<'a>> {
    fixtures
        .iter()
        .filter(|f| !assumed.contains_key(&f.at))
        .map(|fixture| {
            let m = &matches[fixture.at];
            Open {
                id: &m.id,
                fixture,
                home: &teams[m.home],
                away: &teams[m.away],
            }
        })
        .collect()
}

pub fn assumed_views<'a>(
    teams: &'a [Team],
    matches: &'a [Match],
    fixtures: &'a [Fixture],
    assumed: &Assumed,
    comparison: Option<&str>,
) -> Vec<Assumption<'a>> {
    let mut assumptions: Vec<_> = assumed
        .iter()
        .map(|(&at, &res)| {
            let m = &matches[at];
            let fixture = fixtures.iter().find(|f| f.at == at);
            Assumption {
                result: described(teams, m, res),
                kickoff: fixture.map_or("", |f| &f.kickoff),
                kickoff_utc: fixture.map_or("", |f| &f.kickoff_utc),
                teams: format!("{} vs {}", teams[m.home].name, teams[m.away].name),
                remove: without_assumed(matches, comparison, assumed, at),
            }
        })
        .collect();
    assumptions.small_sort_by(|a, b| a.teams.cmp(&b.teams));
    assumptions
}

fn described(teams: &[Team], m: &Match, result: Played) -> String {
    let winner = match result {
        Played::HomeWin => m.home,
        Played::AwayWin => m.away,
        Played::Draw => return "Draw".into(),
    };
    format!("{} win", teams[winner].name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_have_one_spelling() {
        let mut out = String::new();
        escape_into(&mut out, "a-b_c.d~1:h é");
        assert_eq!(out, "a-b_c.d~1%3Ah+%C3%A9");
    }

    #[test]
    fn chances_are_exact_only_when_proven() {
        for (value, certain, never, want) in [
            (1.0, false, false, ">99.9%"),
            (0.9994, false, false, "99.9%"),
            (0.0004, false, false, "<0.1%"),
            (0.0005, false, false, "0.1%"),
            (1.0, true, false, "100%"),
            (0.0, false, true, "0%"),
        ] {
            assert_eq!(chance(value, certain, never), want);
        }
    }

    #[test]
    fn large_numbers_have_commas() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(20), "20");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(50_000), "50,000");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn model_paths_cover_all_combinations() {
        assert_eq!(model_path(true, true, "std"), "forecast");
        assert_eq!(model_path(true, false, "xg"), "forecast/xg");
        assert_eq!(model_path(false, true, "std"), "../forecast");
        assert_eq!(model_path(false, false, "xg"), "xg");
    }

    #[test]
    fn parse_assumed_validates_syntax_and_duplicates_before_staleness() {
        let matches = vec![
            Match {
                id: "m1".into(),
                home: 0,
                away: 1,
                score: Some([1, 0]),
            },
            Match {
                id: "m2".into(),
                home: 0,
                away: 1,
                score: None,
            },
        ];
        // Bad syntax after a stale match should report invalid selection, not OUT_OF_DATE.
        let err = parse_assumed(&matches, &["m1:h".into(), "bad".into()]).unwrap_err();
        assert!(err.contains("invalid forecast selection"), "got {err}");
        // Empty ID is invalid syntax, not OUT_OF_DATE.
        let err = parse_assumed(&matches, &[":h".into()]).unwrap_err();
        assert!(err.contains("invalid forecast selection"), "got {err}");
        // Duplicate ID reports duplicate before staleness.
        let err = parse_assumed(&matches, &["m1:h".into(), "m1:a".into()]).unwrap_err();
        assert!(err.contains("duplicate forecast selection"), "got {err}");
        // Completed match reports OUT_OF_DATE.
        assert_eq!(
            parse_assumed(&matches, &["m1:h".into()]).unwrap_err(),
            OUT_OF_DATE
        );
        // Too many choices.
        let too_many = vec!["m2:h".into(); MAX_ASSUMED + 1];
        assert!(
            parse_assumed(&matches, &too_many)
                .unwrap_err()
                .contains("at most")
        );
        // Valid choice.
        let ok = parse_assumed(&matches, &["m2:d".into()]).unwrap();
        assert_eq!(ok.get(&1), Some(&Played::Draw));
    }

    #[test]
    fn link_and_without_assumed_encode_sorted_query() {
        let matches = vec![
            Match {
                id: "b".into(),
                home: 0,
                away: 1,
                score: None,
            },
            Match {
                id: "a".into(),
                home: 0,
                away: 1,
                score: None,
            },
        ];
        let mut assumed = Assumed::new();
        assumed.insert(0, Played::HomeWin);
        assumed.insert(1, Played::AwayWin);
        assert_eq!(
            link_assumed(&matches, Some("xg"), &assumed),
            "c=xg&p=a%3Aa&p=b%3Ah"
        );
        assert_eq!(
            without_assumed(&matches, Some("xg"), &assumed, 1),
            "c=xg&p=b%3Ah"
        );
        assert_eq!(without_assumed(&matches, None, &assumed, 0), "p=a%3Aa");
    }
}
