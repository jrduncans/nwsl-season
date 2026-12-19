//! A visitor's scenario: a model to compare with, and assumed results.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::clinching::Played;

use super::Request;
use super::lab::{Lab, Match, Model};

/// Keeps a scenario readable.
pub const MAX_ASSUMED: usize = 12;

pub const OUT_OF_DATE: &str = "This scenario is out of date: a result it assumes no longer matches the remaining matches. Clear the assumptions to start again from the latest data.";

/// Assumed results, by the number of the match.
pub type Assumed = BTreeMap<usize, Played>;

pub struct Scenario<'a> {
    lab: &'a Lab,
    pub model: &'a Model,
    pub comparison: Option<&'a Model>,
    pub assumed: Assumed,
}

impl<'a> Scenario<'a> {
    /// Reads a request's scenario. The inner error is for the visitor.
    pub fn read(request: &'a Request) -> Result<Result<Self, String>, String> {
        let lab = &request.lab;
        let model = lab
            .model(&request.model)
            .ok_or_else(|| format!("no model {:?}", request.model))?;
        Ok(Self::choices(request, model))
    }

    fn choices(request: &'a Request, model: &'a Model) -> Result<Self, String> {
        let lab = &request.lab;
        let comparison = match request.comparison.as_str() {
            "" => None,
            id => Some(
                lab.model(id)
                    .filter(|m| m.id != model.id)
                    .ok_or_else(|| format!("invalid comparison forecast model {id:?}"))?,
            ),
        };
        let assumed = parse_assumed(&lab.matches, &request.assumed)?;
        Ok(Self {
            lab,
            model,
            comparison,
            assumed,
        })
    }

    /// The page's model, then the one it is compared with.
    pub fn models(&self) -> Vec<&'a Model> {
        [Some(self.model), self.comparison]
            .into_iter()
            .flatten()
            .collect()
    }

    /// What follows `#` in a link to this scenario with other assumed results,
    /// spelled as `forecaststate.State.Query` does.
    pub fn link(&self, assumed: &Assumed) -> String {
        link_assumed(
            &self.lab.matches,
            self.comparison.map(|m| m.id.as_str()),
            assumed,
        )
    }
}

/// Parses `p=` assumed-result choices against `matches`.
pub(crate) fn parse_assumed(matches: &[Match], choices: &[String]) -> Result<Assumed, String> {
    if choices.len() > MAX_ASSUMED {
        return Err(format!("at most {MAX_ASSUMED} fixed results are allowed"));
    }
    let mut assumed = Assumed::new();
    for choice in choices {
        let (id, result) = choice
            .split_once(':')
            .and_then(|(id, code)| Some((id, result(code)?)))
            .ok_or_else(|| format!("invalid forecast selection {choice:?}"))?;
        let at = matches
            .iter()
            .position(|m| m.id == id && m.score.is_none())
            .ok_or(OUT_OF_DATE)?;
        if assumed.insert(at, result).is_some() {
            return Err(format!("duplicate forecast selection for game {id:?}"));
        }
    }
    Ok(assumed)
}

/// Encodes a scenario link for `comparison` and `assumed`.
pub(crate) fn link_assumed(
    matches: &[Match],
    comparison: Option<&str>,
    assumed: &Assumed,
) -> String {
    let mut choices: Vec<_> = assumed
        .iter()
        .map(|(&at, &result)| (&matches[at].id, code(result)))
        .collect();
    choices.sort_unstable();
    encode_query(
        comparison,
        choices.into_iter().map(|(id, code)| format!("{id}:{code}")),
    )
}

pub(crate) fn without_assumed(
    matches: &[Match],
    comparison: Option<&str>,
    assumed: &Assumed,
    at: usize,
) -> String {
    let mut rest = assumed.clone();
    rest.remove(&at);
    link_assumed(matches, comparison, &rest)
}

fn result(code: &str) -> Option<Played> {
    match code {
        "h" => Some(Played::HomeWin),
        "d" => Some(Played::Draw),
        "a" => Some(Played::AwayWin),
        _ => None,
    }
}

fn code(result: Played) -> char {
    match result {
        Played::HomeWin => 'h',
        Played::Draw => 'd',
        Played::AwayWin => 'a',
    }
}

/// Encodes an optional comparison (`c=`) and pre-sorted `p=` values as
/// Go's `url.Values.Encode` does.
pub fn encode_query(comparison: Option<&str>, choices: impl IntoIterator<Item = String>) -> String {
    let comparison = comparison.map(|id| format!("c={}", escape(id)));
    let choices = choices.into_iter().map(|v| format!("p={}", escape(&v)));
    comparison
        .into_iter()
        .chain(choices)
        .collect::<Vec<_>>()
        .join("&")
}

/// Escapes a query value as Go's `url.QueryEscape` does.
fn escape(value: &str) -> String {
    value.bytes().fold(String::new(), |mut out, byte| {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte.into());
            }
            b' ' => out.push('+'),
            _ => write!(out, "%{byte:02X}").expect("a string takes anything"),
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_spelled_as_go_spells_them() {
        assert_eq!(escape("a-b_c.d~1:h é"), "a-b_c.d~1%3Ah+%C3%A9");
    }
}
