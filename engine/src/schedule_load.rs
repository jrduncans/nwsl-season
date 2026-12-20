//! How much recent matches weigh on each team in a match, for the forecasts and for
//! schedule difficulty.

/// A match, with its teams named by their places in a list.
#[derive(Clone, Copy, Debug)]
pub struct Fixture {
    /// Home first.
    pub teams: [usize; 2],
    /// In seconds.
    pub kickoff: i64,
}

const DAY: i64 = 24 * 60 * 60;
/// A team with this long since its last match has recovered.
const RECOVERED: i64 = 6 * DAY;
/// Any less than this is no worse.
const UNRECOVERED: i64 = 5 * DAY;
/// A third match within this long weighs more.
const WINDOW: i64 = 9 * DAY;

// Each is a quarter of what past seasons suggested, because their results were
// noisy. docs/forecast-lab-guide.md has more.
const RECOVERY_WEIGHT: f64 = 0.04;
const THIRD_MATCH_WEIGHT: f64 = 0.075;

/// Each match's load on its home team and its away team. It is the part of their
/// strength that they lose, as a logarithm. The matches have to be in order of
/// kickoff.
pub fn loads(fixtures: &[Fixture]) -> Vec<[f64; 2]> {
    debug_assert!(fixtures.is_sorted_by_key(|fixture| fixture.kickoff));
    let load = |at: usize, team: usize| {
        let earlier = fixtures[..at].iter().rev();
        let mut rests = earlier
            .filter(|other| other.teams.contains(&team))
            .map(|other| fixtures[at].kickoff - other.kickoff);
        let recovery = rests.next().map_or(0.0, recovery_needed);
        if rests.next().is_some_and(|since| since <= WINDOW) {
            // Go rounds once here, not twice.
            RECOVERY_WEIGHT.mul_add(recovery, THIRD_MATCH_WEIGHT)
        } else {
            RECOVERY_WEIGHT * recovery
        }
    };
    let each = fixtures.iter().enumerate();
    each.map(|(at, fixture)| fixture.teams.map(|team| load(at, team)))
        .collect()
}

/// From 0 after six days to 1 after five.
fn recovery_needed(rest: i64) -> f64 {
    let short = (RECOVERED - rest).clamp(0, RECOVERED - UNRECOVERED);
    f64::from(short as i32) / f64::from((RECOVERED - UNRECOVERED) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60;

    /// The load on team 0 in the last of its matches, which are this many hours
    /// after the first.
    #[allow(clippy::float_cmp, reason = "they are the same steps")]
    fn check(hours: &[i64], expected: f64) {
        let fixture = |(opponent, &hours): (usize, &i64)| Fixture {
            teams: [opponent + 1, 0],
            kickoff: hours * HOUR,
        };
        let fixtures: Vec<_> = hours.iter().enumerate().map(fixture).collect();
        let [opponent, team] = *loads(&fixtures).last().unwrap();
        assert_eq!((opponent, team), (0.0, expected), "{hours:?}");
    }

    #[test]
    fn recovery_takes_from_five_days_to_six() {
        check(&[0], 0.0);
        check(&[0, 7 * 24], 0.0);
        check(&[0, 6 * 24], 0.0);
        check(&[0, 5 * 24 + 12], 0.02);
        check(&[0, 5 * 24], 0.04);
        check(&[0, 3 * 24], 0.04);
        // ASA could list two matches at once, before it has moved one.
        check(&[0, 0], 0.04);
    }

    #[test]
    fn a_third_match_within_nine_days_adds_to_it() {
        check(&[0, 3 * 24, 9 * 24], 0.075);
        check(&[0, 3 * 24, 9 * 24 + 1], 0.0);
        check(&[0, 3 * 24, 5 * 24 + 1], 0.04 + 0.075);
        check(&[0, 3 * 24, 6 * 24], 0.04 + 0.075);
        check(&[0, 24, 2 * 24, 14 * 24], 0.0);
    }
}
