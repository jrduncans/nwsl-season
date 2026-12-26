//! Shared league limits and match outcomes used across the engine.

use serde::{Deserialize, Serialize};

/// Room for the league to grow; it has 16 teams.
pub const MAX_TEAMS: usize = 20;
/// Keeps every points difference within the `i8` that `clinching::group` stores.
pub const MAX_MATCHES_PER_TEAM: usize = 40;
/// The widest matchday scenarios pack three bits per match into 64.
pub const MAX_MATCHDAY: usize = 20;

/// A number for each team.
pub type PerTeam = [i32; MAX_TEAMS];

pub const WIN: i32 = 3;

/// The points each result gives the home and away team: home win, draw, away win.
pub const POINTS: [(i32, i32); 3] = [(WIN, 0), (1, 1), (0, WIN)];

#[repr(u8)]
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Played {
    HomeWin = 0,
    Draw = 1,
    AwayWin = 2,
}

/// The points taken from each team, from a request's list, which is empty if the league
/// took none.
pub(crate) fn deducted(teams: usize, deductions: &[u32]) -> Result<PerTeam, String> {
    let mut each = [0; MAX_TEAMS];
    if deductions.is_empty() {
        return Ok(each);
    }
    if deductions.len() != teams || teams > MAX_TEAMS {
        return Err(format!("{} deductions for {teams} teams", deductions.len()));
    }
    for (each, &points) in each.iter_mut().zip(deductions) {
        // No team can lose more than a season's points.
        *each = i32::try_from(points)
            .ok()
            .filter(|&points| points <= WIN * MAX_MATCHES_PER_TEAM as i32)
            .ok_or_else(|| format!("a deduction of {points} points"))?;
    }
    Ok(each)
}

impl Played {
    /// Points awarded to `(home, away)` for this result.
    pub const fn points(self) -> (i32, i32) {
        POINTS[self as usize]
    }

    /// Points earned by the home (`is_home == true`) or away side.
    pub const fn points_for(self, is_home: bool) -> i32 {
        let (home, away) = self.points();
        if is_home { home } else { away }
    }

    /// Outcome from one side's perspective: `1` win, `0` draw, `-1` loss.
    pub const fn result_for(self, is_home: bool) -> i32 {
        match (self, is_home) {
            (Self::HomeWin, true) | (Self::AwayWin, false) => 1,
            (Self::Draw, _) => 0,
            (Self::HomeWin, false) | (Self::AwayWin, true) => -1,
        }
    }

    /// Stable two-bit encoding for compact packing.
    pub const fn code(self) -> u8 {
        match self {
            Self::HomeWin => 0,
            Self::Draw => 1,
            Self::AwayWin => 2,
        }
    }

    /// Decodes a value produced by [`Self::code`].
    pub const fn from_code(code: u8) -> Self {
        match code {
            0 => Self::HomeWin,
            1 => Self::Draw,
            _ => Self::AwayWin,
        }
    }
}
