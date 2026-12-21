//! Text that names what is counted, on each basis. Explore's pages have both, and
//! `site.css` shows the one that `data-basis` names, so the switch needs no
//! other page.

use std::fmt::Write;

use askama::filters::Escaper;
use serde::Serialize;

use super::archive::Basis;
use crate::build::html::GoHtml;

/// Beside anything on the non-penalty basis that has points.
pub const POINTS_NOTE: &str = "Points include penalties; ASA publishes no non-penalty xPoints.";

/// What each phrase becomes. An earlier one is tried first.
const PHRASES: [(&str, &str); 8] = [
    ("Expected goals", "Non-penalty expected goals"),
    ("expected goals", "non-penalty expected goals"),
    ("xGD", "npxGD"),
    ("xG", "npxG"),
    ("Goal differential", "Non-penalty goal differential"),
    ("Goal margin", "Non-penalty goal margin"),
    ("Total goals", "Total non-penalty goals"),
    ("Goals", "Non-penalty goals"),
];

/// A label on a basis: Go's `basisText`, which `explore.js` has too.
pub fn on(basis: Basis, text: &str) -> String {
    match basis {
        Basis::All => text.to_owned(),
        Basis::NonPenalty => non_penalty(text),
    }
}

/// A label without penalties.
pub fn non_penalty(text: &str) -> String {
    // It names the basis already.
    if text.contains("npxG") || text.contains("on-penalty") {
        return text.to_owned();
    }
    let mut changed = String::new();
    let mut rest = text;
    let mut in_word = false;
    while let Some(first) = rest.chars().next() {
        if !in_word && let Some((length, replacement)) = replace(rest) {
            changed.push_str(&replacement);
            rest = &rest[length..];
            in_word = true;
            continue;
        }
        changed.push(first);
        rest = &rest[first.len_utf8()..];
        in_word = is_word(first);
    }
    changed
}

/// If the text starts with a phrase that changes, its length and what it becomes.
fn replace(text: &str) -> Option<(usize, String)> {
    let ends = |length: usize| !text[length..].starts_with(is_word);
    // A count of goals, such as "4+ goals".
    if text.starts_with(|c: char| c.is_ascii_digit()) {
        let count = if text[1..].starts_with('+') { 2 } else { 1 };
        let word = ["goals", "goal"].into_iter().find(|word| {
            let after = text[count..].strip_prefix(' ');
            after.is_some_and(|after| after.starts_with(word)) && ends(count + 1 + word.len())
        })?;
        let changed = format!("{} non-penalty {word}", &text[..count]);
        return Some((count + 1 + word.len(), changed));
    }
    let mut phrases = PHRASES.iter();
    let (phrase, changed) =
        phrases.find(|(phrase, _)| text.starts_with(phrase) && ends(phrase.len()))?;
    Some((phrase.len(), (*changed).to_owned()))
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A text on each basis.
#[derive(Serialize)]
pub struct Pair {
    pub all: String,
    pub non_penalty: String,
}

impl Pair {
    /// The HTML of both, or of one if they are the same.
    pub fn html(&self) -> String {
        self.within("span", "", self.all == self.non_penalty)
    }

    /// The HTML of a note, which a basis without one leaves out.
    pub fn note(&self) -> String {
        if self.all == self.non_penalty {
            if self.all.is_empty() {
                return String::new();
            }
            return format!("<p class=\"note\">{}</p>", escaped(&self.all));
        }
        self.within("p", " class=\"note\"", false)
    }

    fn within(&self, tag: &str, attributes: &str, same: bool) -> String {
        if same {
            return escaped(&self.all);
        }
        let mut html = String::new();
        for (basis, text) in [
            (Basis::All, &self.all),
            (Basis::NonPenalty, &self.non_penalty),
        ] {
            if !text.is_empty() {
                let (key, text) = (key(basis), escaped(text));
                let _ = write!(
                    html,
                    "<{tag}{attributes} data-basis-only=\"{key}\">{text}</{tag}>"
                );
            }
        }
        html
    }
}

/// The HTML of a label on both bases.
pub fn both(text: &str) -> String {
    let pair = Pair {
        all: text.to_owned(),
        non_penalty: non_penalty(text),
    };
    pair.html()
}

/// What `data-basis` and `data-basis-only` call a basis.
pub fn key(basis: Basis) -> &'static str {
    match basis {
        Basis::All => "all",
        Basis::NonPenalty => "non-penalty",
    }
}

/// The name of a table that has every season, match, or meeting.
pub fn table_label(rows: usize, noun: &str) -> String {
    if rows == 1 {
        format!("Table: 1 {noun}")
    } else {
        format!("Table: all {rows} {}", plural(noun))
    }
}

pub fn plural(noun: &str) -> String {
    let ending = if noun.ends_with("ch") { "es" } else { "s" };
    format!("{noun}{ending}")
}

/// Such as "1 match" or "3 matches".
pub fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {}", plural(noun))
    }
}

fn escaped(text: &str) -> String {
    let mut html = String::new();
    let _ = GoHtml.write_escaped_str(&mut html, text);
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_name_the_basis_once() {
        for (text, changed) in [
            ("Goals", "Non-penalty goals"),
            ("Goals and xG", "Non-penalty goals and npxG"),
            ("Expected goals (xG)", "Non-penalty expected goals (npxG)"),
            ("xGD per match", "npxGD per match"),
            ("Total goals", "Total non-penalty goals"),
            (
                "Goal differential: Gap",
                "Non-penalty goal differential: Gap",
            ),
            ("4+ goals", "4+ non-penalty goals"),
            (
                "share of matches with 1 goal",
                "share of matches with 1 non-penalty goal",
            ),
            // These name no basis, or are part of another word.
            ("goals", "goals"),
            ("10 goals", "10 goals"),
            ("Goalscorers", "Goalscorers"),
            ("Points", "Points"),
            // These name it already.
            ("npxG and Goals", "npxG and Goals"),
            ("Non-penalty Goals", "Non-penalty Goals"),
        ] {
            assert_eq!(non_penalty(text), changed);
            assert_eq!(on(Basis::NonPenalty, text), changed);
            assert_eq!(on(Basis::All, text), text);
        }
    }

    #[test]
    fn a_page_has_a_text_once_if_both_bases_share_it() {
        assert_eq!(both("Points & more"), "Points &amp; more");
        assert_eq!(
            both("xG"),
            "<span data-basis-only=\"all\">xG</span>\
             <span data-basis-only=\"non-penalty\">npxG</span>"
        );
        let note = |all: &str, non_penalty: &str| {
            let (all, non_penalty) = (all.to_owned(), non_penalty.to_owned());
            Pair { all, non_penalty }.note()
        };
        assert_eq!(note("", ""), "");
        assert_eq!(note("Same", "Same"), "<p class=\"note\">Same</p>");
        assert_eq!(
            note("", "Only"),
            "<p class=\"note\" data-basis-only=\"non-penalty\">Only</p>"
        );
    }

    #[test]
    fn a_table_of_one_season_says_so() {
        assert_eq!(table_label(1, "season"), "Table: 1 season");
        assert_eq!(table_label(10, "season"), "Table: all 10 seasons");
        assert_eq!(table_label(0, "match"), "Table: all 0 matches");
    }
}
