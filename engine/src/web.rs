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
    /// Missing if the source doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matchday: Option<u32>,
}

/// The scenario builder: the matches left, and the results assumed in them.
pub struct Builder<'a> {
    /// Teams by name, to filter matches by.
    pub teams: Vec<&'a Team>,
    /// In the order of their first matches.
    pub matchdays: Vec<Matchday<'a>>,
    pub limit: usize,
    /// On a clinching team page, not in the forecast.
    pub clinching: bool,
}

/// What is left of a matchday.
pub struct Matchday<'a> {
    /// `None` holds the matches that no matchday or date is known for.
    pub number: Option<u32>,
    pub matches: Vec<Choice<'a>>,
}

/// A match whose result a visitor can assume.
pub struct Choice<'a> {
    pub id: &'a str,
    pub home: &'a Team,
    pub away: &'a Team,
    /// Missing for a match that isn't among the fixtures, which a link can still name.
    pub fixture: Option<&'a Fixture>,
    /// The result that the scenario assumes, as its link spells it.
    pub assumed: Option<char>,
}

impl Choice<'_> {
    pub fn is_assumed(&self, code: char) -> bool {
        self.assumed == Some(code)
    }
}

impl<'a> Matchday<'a> {
    /// Its first and last fixtures, if they have different dates.
    pub fn dates(&self) -> Option<(&'a Fixture, Option<&'a Fixture>)> {
        let mut fixtures = self.matches.iter().filter_map(|m| m.fixture);
        let first = fixtures.next()?;
        let last = fixtures.next_back();
        Some((first, last.filter(|last| last.day() != first.day())))
    }
}

impl Fixture {
    /// The day of `kickoff`, without its time.
    pub fn day(&self) -> &str {
        self.kickoff.split(',').next().unwrap_or_default()
    }
}

impl<'a> Builder<'a> {
    pub fn new(
        teams: &'a [Team],
        matches: &'a [Match],
        fixtures: &'a [Fixture],
        assumed: &Assumed,
        clinching: bool,
    ) -> Self {
        let choice = |at: usize, fixture| {
            let m = &matches[at];
            Choice {
                id: &m.id,
                home: &teams[m.home],
                away: &teams[m.away],
                fixture,
                assumed: assumed.get(&at).copied().map(play_code),
            }
        };
        let mut matchdays: Vec<Matchday> = vec![];
        let mut add = |number, choice| match matchdays.iter_mut().find(|day| day.number == number) {
            Some(day) => day.matches.push(choice),
            None => matchdays.push(Matchday {
                number,
                matches: vec![choice],
            }),
        };
        for fixture in fixtures {
            add(fixture.matchday, choice(fixture.at, Some(fixture)));
        }
        for &at in assumed.keys() {
            if fixtures.iter().all(|f| f.at != at) {
                add(None, choice(at, None));
            }
        }
        Self {
            teams: sorted_teams(teams),
            matchdays,
            limit: MAX_ASSUMED,
            clinching,
        }
    }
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
    fn the_builder_keeps_every_match_left_under_its_matchday() {
        let team = |id: &str| Team {
            id: id.into(),
            name: id.to_uppercase(),
            code: id.into(),
            logo: String::new(),
        };
        let teams = ["b", "a"].map(team);
        let matches = ["m0", "m1", "m2", "m3"].map(|id| Match {
            id: id.into(),
            home: 0,
            away: 1,
            score: None,
        });
        let fixture = |at, kickoff: &str, matchday| Fixture {
            at,
            kickoff: kickoff.into(),
            kickoff_utc: String::new(),
            matchday: Some(matchday),
        };
        // A match of matchday 3 was moved to after matchday 9's first. m3 has no fixture.
        let fixtures = [
            fixture(1, "Fri Sep 25, 10:30 PM UTC", 9),
            fixture(0, "Sat Sep 26, 7:00 PM UTC", 3),
            fixture(2, "Sun Sep 27, 7:00 PM UTC", 9),
        ];
        let assumed = Assumed::from([(2, Played::Draw), (3, Played::AwayWin)]);
        let builder = Builder::new(&teams, &matches, &fixtures, &assumed, false);
        let days = builder.matchdays.iter().map(|day| {
            let choices = day.matches.iter().map(|m| (m.id, m.assumed));
            (day.number, choices.collect::<Vec<_>>())
        });
        assert_eq!(
            days.collect::<Vec<_>>(),
            [
                (Some(9), vec![("m1", None), ("m2", Some('d'))]),
                (Some(3), vec![("m0", None)]),
                (None, vec![("m3", Some('a'))]),
            ]
        );
        let dates = builder.matchdays.iter().map(|day| {
            day.dates()
                .map(|(first, last)| (first.day(), last.map(Fixture::day)))
        });
        assert_eq!(
            dates.collect::<Vec<_>>(),
            [
                Some(("Fri Sep 25", Some("Sun Sep 27"))),
                Some(("Sat Sep 26", None)),
                None,
            ]
        );
        assert_eq!(builder.teams[0].id, "a");
    }
}
