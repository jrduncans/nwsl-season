//! Team-seasons: every team's season ranked against every other's, by goals
//! scored, goals allowed, goal differential, and points, each by actual, expected,
//! and the gap between them, and by points won from behind and dropped from ahead,
//! which have no expected value.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::Serialize;

use super::archive::{Summary, TeamMatch};
use crate::build::stage::logo;

/// A season in progress is ranked only once every team has played this many.
const FEWEST_MATCHES: usize = 10;

const AGAINST: usize = 1;
pub const POINTS: usize = 3;
const WON_FROM_BEHIND: usize = 4;
const DROPPED_FROM_AHEAD: usize = 5;

/// One team's season, as the common data file has it.
#[derive(Serialize, Clone)]
pub struct TeamSeason<'a> {
    pub season: &'a str,
    pub id: &'a str,
    pub name: &'a str,
    pub active: bool,
    pub played: usize,
    /// Goals scored, goals allowed, goal differential, points, points won from
    /// behind, and points dropped from ahead, a match.
    pub values: [Values; 6],
    pub logo: String,
}

#[derive(Serialize, Clone, Default)]
pub struct Values {
    pub actual: Option<f64>,
    pub expected: Option<f64>,
    /// Actual less expected.
    pub gap: Option<f64>,
    /// By actual, expected, and gap. 0 for none.
    pub ranks: [usize; 3],
    pub eligible: bool,
    pub reason: String,
}

impl Values {
    fn by(&self, by: usize) -> Option<f64> {
        [self.actual, self.expected, self.gap][by]
    }

    fn with_gap(mut self) -> Self {
        if let (Some(actual), Some(expected)) = (self.actual, self.expected) {
            self.gap = Some(actual - expected);
        }
        self
    }
}

/// Every team's season, newest first, then by name and ID. Points come from
/// `all`, and goals from `goals`, which is on either basis.
#[expect(clippy::too_many_lines, reason = "it fills one row's values")]
pub fn team_seasons<'a>(all: &[Summary<'a>], goals: &[Summary<'a>]) -> Vec<TeamSeason<'a>> {
    let mut rows = Vec::new();
    for (summary, goal_season) in all.iter().zip(goals) {
        let season = summary.season;
        let mut eligible = summary.compares_teams();
        let mut reason = String::new();
        if !eligible {
            reason = format!("Season is not eligible: {}", summary.exclusions.join(", "));
        }
        let active = summary.in_progress();
        let played: BTreeMap<_, _> = summary.teams.iter().map(|t| (t.id, t.played)).collect();
        if active && eligible {
            let short = |id: &&str| played.get(id).copied().unwrap_or(0) < FEWEST_MATCHES;
            if season.names.keys().any(short) {
                eligible = false;
                reason = format!(
                    "In progress below the {FEWEST_MATCHES}-match gate: every team must have played at least {FEWEST_MATCHES} valid matches"
                );
            }
        }
        let goal_teams: BTreeMap<_, _> = goal_season.teams.iter().map(|t| (t.id, t)).collect();
        let goals_eligible = goal_season.compares_teams();
        let ids = summary.teams.iter().map(|t| t.id);
        let unplayed = season
            .names
            .keys()
            .copied()
            .filter(|id| !played.contains_key(id));
        for id in ids.chain(unplayed) {
            let team = summary.teams.iter().find(|t| t.id == id);
            let name = season.names.get(id).copied().unwrap_or(id);
            let mut row = TeamSeason {
                season: season.year,
                id,
                name,
                active,
                played: team.map_or(0, |t| t.played),
                values: Default::default(),
                logo: logo(id),
            };
            let Some(team) = team.filter(|t| t.played > 0) else {
                let reason = if reason.is_empty() {
                    "No valid played matches for this team-season".to_owned()
                } else {
                    reason.clone()
                };
                for values in &mut row.values {
                    values.reason.clone_from(&reason);
                }
                rows.push(row);
                continue;
            };
            #[expect(clippy::cast_precision_loss, reason = "a season is short")]
            let n = team.played as f64;
            row.values[POINTS] = Values {
                actual: Some(f64::from(team.points) / n),
                expected: team.xpoints.map(|xpoints| xpoints / n),
                eligible,
                reason: reason.clone(),
                ..Values::default()
            }
            .with_gap();
            // One match without its shots leaves the total unknown.
            let leads: Option<Vec<_>> = team.matches.iter().map(TeamMatch::lead_points).collect();
            for (at, measure) in [WON_FROM_BEHIND, DROPPED_FROM_AHEAD]
                .into_iter()
                .enumerate()
            {
                let total = leads
                    .as_ref()
                    .map(|matches| matches.iter().map(|points| points[at]).sum::<u32>());
                row.values[measure] = Values {
                    actual: total.map(|total| f64::from(total) / n),
                    eligible,
                    reason: reason.clone(),
                    ..Values::default()
                };
            }
            let goal_team = goal_teams.get(id);
            let (scored, allowed) = goal_team.map_or((0, 0), |t| (t.goals_for, t.goals_against));
            let (xg_for, xg_against) = goal_team.map_or((None, None), |t| (t.xg_for, t.xg_against));
            let goals_covered = goal_team.is_some_and(|t| t.goals_covered == team.played);
            let mut goal_reason = reason.clone();
            if eligible && !goals_eligible {
                goal_reason = format!(
                    "Season is not eligible: {}",
                    goal_season.exclusions.join(", ")
                );
            }
            let difference = xg_for
                .zip(xg_against)
                .map(|(scored, allowed)| scored - allowed);
            for (measure, actual, expected) in [
                (0, scored, xg_for),
                (AGAINST, allowed, xg_against),
                (2, scored - allowed, difference),
            ] {
                #[expect(clippy::cast_precision_loss, reason = "goals are few")]
                let actual = actual as f64 / n;
                row.values[measure] = Values {
                    actual: goals_covered.then_some(actual),
                    expected: expected.map(|expected| expected / n),
                    eligible: eligible && goals_eligible,
                    reason: goal_reason.clone(),
                    ..Values::default()
                }
                .with_gap();
            }
            rows.push(row);
        }
    }
    // Ties keep this order in every ranking.
    rows.sort_by(|a, b| {
        b.season
            .cmp(a.season)
            .then(a.name.cmp(b.name))
            .then(a.id.cmp(b.id))
    });
    for measure in 0..6 {
        for by in 0..3 {
            rank(&mut rows, measure, by);
        }
    }
    rows
}

/// Ranks every eligible row with a value, as in a competition: tied values share
/// a rank, and the next one skips.
fn rank(rows: &mut [TeamSeason], measure: usize, by: usize) {
    let value = |row: &TeamSeason| {
        let values = &row.values[measure];
        values.by(by).filter(|_| values.eligible)
    };
    let mut ranked: Vec<(usize, f64)> = rows
        .iter()
        .enumerate()
        .filter_map(|(at, row)| Some((at, value(row)?)))
        .collect();
    ranked.sort_by(|(_, a), (_, b)| {
        let order = a.partial_cmp(b).unwrap_or(Ordering::Equal);
        if [AGAINST, DROPPED_FROM_AHEAD].contains(&measure) {
            order
        } else {
            order.reverse()
        }
    });
    let mut place = 0;
    let mut previous = None;
    for (index, (at, value)) in ranked.into_iter().enumerate() {
        if previous != Some(value) {
            place = index + 1;
        }
        rows[at].values[measure].ranks[by] = place;
        previous = Some(value);
    }
}
