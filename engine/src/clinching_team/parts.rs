//! Building blocks for clinching wording: team tokens, fixture lists,
//! outcome phrases, ordinals and likelihoods.

use crate::clinching::Played;
use crate::forecast_lab::{Assumed, Fixture, Match, Team};

/// One piece of a worded requirement: either a team token (crest + code) or
/// plain text, optionally attached without a leading space (punctuation).
#[derive(Clone, Debug)]
pub struct Part<'a> {
    pub team: Option<&'a Team>,
    pub text: String,
    pub no_space_before: bool,
}

impl<'a> Part<'a> {
    pub fn team(team: &'a Team) -> Self {
        Self {
            team: Some(team),
            text: String::new(),
            no_space_before: false,
        }
    }

    pub fn text(text: impl Into<String>) -> Self {
        Self {
            team: None,
            text: text.into(),
            no_space_before: false,
        }
    }

    pub fn attached(text: impl Into<String>) -> Self {
        Self {
            team: None,
            text: text.into(),
            no_space_before: true,
        }
    }
}

pub fn parts_text(parts: &[Part<'_>]) -> String {
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 && !p.no_space_before {
            out.push(' ');
        }
        if let Some(team) = p.team {
            out.push_str(&team.code);
        } else {
            out.push_str(&p.text);
        }
    }
    out
}

pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = first.to_uppercase().to_string();
    out.push_str(chars.as_str());
    out
}

pub fn ordinal_rank(rank: usize) -> String {
    let suffix = if (11..=13).contains(&(rank % 100)) {
        "th"
    } else {
        match rank % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{rank}{suffix}")
}

pub fn points_text(points: i32) -> String {
    if points == 1 {
        "1 point".into()
    } else {
        format!("{points} points")
    }
}

pub fn all_matches(n: usize) -> String {
    if n == 2 {
        "both matches".into()
    } else {
        format!("all {n} matches")
    }
}

pub fn achievement_title(id: &str) -> String {
    match id {
        "shield" => "Shield".into(),
        "playoff_bye" => "Playoff bye".into(),
        "home_playoff" => "Home playoff game".into(),
        "playoffs" => "Playoffs".into(),
        _ => capitalize(id),
    }
}

pub fn achievement_phrase(id: &str) -> String {
    match id {
        "shield" => "the Shield".into(),
        "playoff_bye" => "a playoff bye".into(),
        "home_playoff" => "a home playoff game".into(),
        "playoffs" => "a playoff spot".into(),
        _ => format!("the {}", id.to_lowercase()),
    }
}

pub fn elimination_phrase(id: &str) -> String {
    if id == "playoffs" {
        "the playoffs".into()
    } else {
        achievement_phrase(id)
    }
}

/// Rounds a simulated share for a finish the exact search says is possible.
pub fn likelihood_text(p: f64, only: bool) -> String {
    if p <= 0.0 {
        "possible; odds unavailable".into()
    } else if only {
        "100%".into()
    } else if p < 0.005 {
        "<1%".into()
    } else if p >= 0.995 {
        ">99%".into()
    } else {
        format!("{:.0}%", p * 100.0)
    }
}

/// A chance for something the exact answer says is possible but not certain,
/// empty without a forecast.
pub fn chance_text(chance: Option<f64>) -> String {
    let Some(value) = chance else {
        return String::new();
    };
    likelihood_text(value.max(1e-9), false)
}

pub fn finish_matchup(seed: usize, opponent_seed: usize) -> String {
    if seed == 0 {
        String::new()
    } else if seed < opponent_seed {
        format!("hosts {}", ordinal_rank(opponent_seed))
    } else {
        format!("at {}", ordinal_rank(opponent_seed))
    }
}

/// Points a team earns from `outcome` in `m`.
pub fn match_points(m: &Match, outcome: Played, team: usize) -> i32 {
    match outcome {
        Played::Draw => 1,
        Played::HomeWin if m.home == team => 3,
        Played::AwayWin if m.away == team => 3,
        Played::HomeWin | Played::AwayWin => 0,
    }
}

/// Lists fixtures from `rival`'s perspective: `vs A` or `(vs A, at B)`.
/// `game_indices` are indices into `matches`, already in kickoff order.
pub fn rival_fixture_parts<'a>(
    game_indices: &[usize],
    rival: usize,
    teams: &'a [Team],
    matches: &[Match],
) -> Vec<Part<'a>> {
    let mut parts = Vec::new();
    for &idx in game_indices {
        let Some(m) = matches.get(idx) else {
            continue;
        };
        let (opponent, venue) = if m.home == rival {
            (m.away, "vs")
        } else if m.away == rival {
            (m.home, "at")
        } else {
            continue;
        };
        parts.push(Part::text(venue));
        parts.push(Part::team(&teams[opponent]));
    }
    let count = parts.len() / 2;
    for i in 0..count {
        if i == 0 && game_indices.len() > 1 {
            parts[0].text = format!("({}", parts[0].text);
        } else if i > 0 {
            parts[i * 2].text = format!(", {}", parts[i * 2].text);
            parts[i * 2].no_space_before = true;
        }
    }
    if count > 0 && game_indices.len() > 1 {
        parts.push(Part::attached(")"));
    }
    parts
}

/// Mask bits: 1 = home win, 2 = draw, 4 = away win.
pub const MASK_HOME: u8 = 1;
pub const MASK_DRAW: u8 = 2;
pub const MASK_AWAY: u8 = 4;

pub fn outcome_bit(outcome: Played) -> u8 {
    match outcome {
        Played::HomeWin => MASK_HOME,
        Played::Draw => MASK_DRAW,
        Played::AwayWin => MASK_AWAY,
    }
}

/// Words one match's allowed outcomes (`mask` of `MASK_HOME | MASK_DRAW |
/// MASK_AWAY`), optionally from `perspective`'s side.
pub fn single_match_requirement_parts<'a>(
    m: &Match,
    mask: u8,
    perspective: Option<usize>,
    teams: &'a [Team],
) -> Vec<Part<'a>> {
    if let Some(p) = perspective {
        let (opponent, win_bit, venue) = if m.away == p {
            (m.home, MASK_AWAY, "at")
        } else {
            (m.away, MASK_HOME, "vs")
        };
        let loss_bit = (MASK_HOME | MASK_AWAY) ^ win_bit;
        let verb = if mask == win_bit {
            "wins"
        } else if mask == MASK_DRAW {
            "draws"
        } else if mask == (win_bit | MASK_DRAW) {
            "wins or draws"
        } else if mask == (MASK_HOME | MASK_DRAW | MASK_AWAY) {
            "has any result"
        } else if mask == (MASK_HOME | MASK_AWAY) {
            "does not draw"
        } else if mask == (MASK_DRAW | loss_bit) {
            "draws or loses"
        } else {
            "loses"
        };
        return vec![
            Part::team(&teams[p]),
            Part::text(verb),
            Part::text(venue),
            Part::team(&teams[opponent]),
        ];
    }
    let home = Part::team(&teams[m.home]);
    let away = Part::team(&teams[m.away]);
    if mask == (MASK_HOME | MASK_DRAW) {
        vec![home, Part::text("wins or draws vs"), away]
    } else if mask == (MASK_DRAW | MASK_AWAY) {
        vec![away, Part::text("wins or draws at"), home]
    } else if mask == (MASK_HOME | MASK_AWAY) {
        vec![home, Part::text("does not draw vs"), away]
    } else if mask & MASK_HOME != 0 {
        vec![home, Part::text("wins vs"), away]
    } else if mask & MASK_AWAY != 0 {
        vec![away, Part::text("wins at"), home]
    } else {
        vec![home, Part::text("draws vs"), away]
    }
}

/// Restates assumed results in kickoff order (`fixtures` order), from `team`'s
/// side in its own matches.
pub fn assumption_parts<'a>(
    assumed: &Assumed,
    team: usize,
    teams: &'a [Team],
    matches: &[Match],
    fixtures: &[Fixture],
) -> Vec<Vec<Part<'a>>> {
    let mut out = Vec::new();
    for f in fixtures {
        let Some(&outcome) = assumed.get(&f.at) else {
            continue;
        };
        let m = &matches[f.at];
        let perspective = (m.home == team || m.away == team).then_some(team);
        out.push(single_match_requirement_parts(
            m,
            outcome_bit(outcome),
            perspective,
            teams,
        ));
    }
    out
}
