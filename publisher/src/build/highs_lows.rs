//! What was unusual in a match for its teams: a season high or low in xG or passes, against
//! the matches that each had played before it.

use super::numbers::decimal;
use crate::records::{Match, Passing};

/// How many matches a team must have played before one can be a high or low. Among fewer,
/// most matches are one or the other.
const EARLIER: usize = 9;

/// The most lines that a match has.
const LINES: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Measure {
    Xg,
    Allowed,
    Passes,
    FinalThird,
}

impl Measure {
    const ALL: [Self; 4] = [Self::Xg, Self::Allowed, Self::Passes, Self::FinalThird];

    /// A side's part in a match, and what it's out of. None if ASA hasn't said.
    fn of(self, m: &Match, side: usize, passing: &[&Passing]) -> Option<[f64; 2]> {
        let passes = || passing.iter().find_map(|passing| passing.get(&m.id));
        let share = |tried: [u32; 2]| {
            let whole = tried[0] + tried[1];
            (whole > 0).then(|| [f64::from(tried[side]), f64::from(whole)])
        };
        match self {
            Self::Xg => Some([m.xg.as_ref()?.all[side], 1.0]),
            Self::Allowed => Some([m.xg.as_ref()?.all[1 - side], 1.0]),
            Self::Passes => share(passes()?.attempted(m)?),
            Self::FinalThird => share(passes()?.thirds(m)?.map(|thirds| thirds[2].tried)),
        }
    }

    /// What tells of the same thing for either side. One team's xG is what the other
    /// allowed, and the two shares of passes mostly go together.
    fn subject(self, side: usize) -> usize {
        match self {
            Self::Xg => side,
            Self::Allowed => 1 - side,
            Self::Passes | Self::FinalThird => 2,
        }
    }

    fn is_xg(self) -> bool {
        matches!(self, Self::Xg | Self::Allowed)
    }

    fn text(self, value: f64) -> String {
        if self.is_xg() {
            decimal(value)
        } else {
            format!("{:.1}%", 100.0 * value)
        }
    }
}

/// A match in which a team had more or less of something than in any before it.
struct Extreme {
    side: usize,
    measure: Measure,
    is_high: bool,
    value: f64,
    average: f64,
    /// How far it is from the average, in standard deviations of the matches before.
    distance: f64,
}

impl Extreme {
    fn new(
        m: &Match,
        side: usize,
        measure: Measure,
        earlier: &[&Match],
        passing: &[&Passing],
    ) -> Option<Self> {
        let team = [&m.home, &m.away][side];
        let value = |[part, whole]: [f64; 2]| part / whole;
        let now = value(measure.of(m, side, passing)?);
        // One that isn't known could have been higher or lower.
        let before: Vec<[f64; 2]> = earlier
            .iter()
            .map(|other| measure.of(other, usize::from(other.away == *team), passing))
            .collect::<Option<_>>()?;
        if before.len() < EARLIER {
            return None;
        }
        let is_high = before.iter().all(|other| now > value(*other));
        if !is_high && !before.iter().all(|other| now < value(*other)) {
            return None;
        }
        // Extra time is more time for both teams to have xG.
        if is_high && measure.is_xg() && m.extra_time == Some(true) {
            return None;
        }
        let sum = |at: usize| before.iter().map(|other| other[at]).sum::<f64>();
        let average = sum(0) / sum(1);
        let squares = before.iter().map(|other| (value(*other) - average).powi(2));
        #[expect(clippy::cast_precision_loss, reason = "a season's matches are few")]
        let deviation = (squares.sum::<f64>() / before.len() as f64).sqrt();
        Some(Self {
            side,
            measure,
            is_high,
            value: now,
            average,
            distance: (now - average).abs() / deviation,
        })
    }

    fn text(&self, names: [&str; 2], when: &str) -> String {
        let name = names[self.side];
        let what = match self.measure {
            Measure::Allowed => {
                let most = if self.is_high { "most" } else { "least" };
                format!("The {most} xG {name} allowed")
            }
            measure => {
                let highest = if self.is_high { "highest" } else { "lowest" };
                let what = match measure {
                    Measure::Passes => "share of passes",
                    Measure::FinalThird => "share of final-third passes",
                    _ => "xG",
                };
                let ending = if name.ends_with('s') { "’" } else { "’s" };
                format!("{name}{ending} {highest} {what}")
            }
        };
        let [value, average] = [self.value, self.average].map(|value| self.measure.text(value));
        format!("{what} {when}: {value}, after averaging {average}")
    }
}

/// Says what was most unusual in a finished match. `earlier` has the results that each
/// team, home first, had in the season before it, and `is_last` is whether the season
/// ended with it.
pub fn lines(
    m: &Match,
    earlier: [&[&Match]; 2],
    passing: &[&Passing],
    names: [&str; 2],
    season: &str,
    is_last: bool,
) -> Vec<String> {
    let mut extremes: Vec<Extreme> = [0, 1]
        .into_iter()
        .flat_map(|side| Measure::ALL.map(|measure| (side, measure)))
        .filter_map(|(side, measure)| Extreme::new(m, side, measure, earlier[side], passing))
        .collect();
    extremes.sort_by(|a, b| b.distance.total_cmp(&a.distance));
    let mut told = Vec::new();
    extremes.retain(|extreme| {
        let subject = extreme.measure.subject(extreme.side);
        let is_new = told.len() < LINES && !told.contains(&subject);
        if is_new {
            told.push(subject);
        }
        is_new
    });
    let when = if is_last {
        format!("in {season}")
    } else {
        format!("so far in {season}")
    };
    let lines = extremes.iter().map(|extreme| extreme.text(names, &when));
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::{EARLIER, lines};
    use crate::records::{Match, MatchPassing, Passes, Passing, Status, Xg};
    use jiff::Timestamp;

    const NONE: [&str; 0] = [];

    /// A season of one team, "a", against others, and then a match with "b".
    struct Season {
        matches: Vec<Match>,
        passing: Passing,
    }

    impl Season {
        /// `a` is at home every other time, and always has the first number of each pair.
        fn new(earlier: usize) -> Self {
            let mut season = Self {
                matches: Vec::new(),
                passing: Passing::new(),
            };
            for n in 0..earlier {
                let more = if n % 3 == 0 { 0.1 } else { 0.0 };
                let sides = if n % 2 == 0 { ["a", "x"] } else { ["x", "a"] };
                season.play(sides, [1.0 + more, 1.5 - more], [500, 500], [100, 100]);
            }
            season
        }

        fn play(&mut self, sides: [&str; 2], xg: [f64; 2], tried: [u32; 2], last: [u32; 2]) {
            let id = self.matches.len().to_string();
            let is_home = sides[0] == "a";
            let kickoff = Timestamp::from_second(i64::try_from(self.matches.len()).unwrap());
            let own = |at: usize| usize::from((at == 0) != is_home);
            let thirds = |at: usize| {
                let passes = |tried| Passes {
                    tried,
                    completed: 0,
                };
                [0, tried[own(at)] - last[own(at)], last[own(at)]].map(passes)
            };
            let xg = [0, 1].map(|at| xg[own(at)]);
            let passing = MatchPassing {
                xg,
                attempted: [0, 1].map(|at| (sides[at].into(), tried[own(at)])).into(),
                thirds: [0, 1].map(|at| (sides[at].into(), thirds(at))).into(),
            };
            self.passing.insert(id.clone(), passing);
            self.matches.push(Match {
                status: Status::FullTime,
                score: Some([0, 0]),
                xg: Some(Xg {
                    all: xg,
                    points: None,
                    penalty: None,
                }),
                ..Match::scheduled(&id, kickoff.unwrap(), sides)
            });
        }

        /// What the last match says. Only "a" has played before.
        fn lines(&self, is_last: bool) -> Vec<String> {
            let (m, earlier) = self.matches.split_last().unwrap();
            let earlier: Vec<&Match> = earlier.iter().collect();
            let sides = if m.home == "a" {
                [&earlier[..], &[]]
            } else {
                [&[], &earlier[..]]
            };
            let names = if m.home == "a" {
                ["Royals", "Other FC"]
            } else {
                ["Other FC", "Royals"]
            };
            lines(m, sides, &[&self.passing], names, "2026", is_last)
        }
    }

    #[test]
    fn a_match_like_the_others_has_no_lines() {
        let mut season = Season::new(EARLIER);
        season.play(["a", "b"], [1.05, 1.45], [500, 500], [100, 100]);
        assert_eq!(season.lines(false), NONE);
    }

    #[test]
    fn a_tie_with_an_earlier_match_is_no_high() {
        let mut season = Season::new(EARLIER);
        season.play(["a", "b"], [1.1, 1.5], [500, 500], [100, 100]);
        assert_eq!(season.lines(false), NONE);
    }

    #[test]
    fn a_high_or_low_is_for_its_own_team_at_home_or_away() {
        for sides in [["a", "b"], ["b", "a"]] {
            let mut season = Season::new(EARLIER);
            season.play(sides, [1.05, 3.0], [500, 500], [100, 100]);
            assert_eq!(
                season.lines(false),
                ["The most xG Royals allowed so far in 2026: 3.00, after averaging 1.47"]
            );
            season.matches.pop();
            season.play(sides, [0.2, 1.45], [500, 500], [100, 100]);
            assert_eq!(
                season.lines(true),
                ["Royals’ lowest xG in 2026: 0.20, after averaging 1.03"]
            );
        }
    }

    #[test]
    fn there_are_two_lines_at_most_and_one_about_passes() {
        let mut season = Season::new(EARLIER);
        season.play(["a", "b"], [1.05, 3.0], [250, 750], [20, 180]);
        let lines = season.lines(false);
        assert_eq!(lines.len(), 2);
        let passes = lines.iter().filter(|line| line.contains("passes"));
        assert_eq!(passes.count(), 1);
        season.matches.pop();
        season.play(["a", "b"], [0.1, 3.0], [250, 750], [20, 180]);
        assert_eq!(season.lines(false).len(), 2);
    }

    #[test]
    fn too_few_matches_before_it_say_nothing() {
        let mut season = Season::new(EARLIER - 1);
        season.play(["a", "b"], [5.0, 5.0], [900, 100], [190, 10]);
        assert_eq!(season.lines(false), NONE);
    }

    #[test]
    fn a_measure_that_an_earlier_match_lacks_is_left_out() {
        let mut season = Season::new(EARLIER);
        season.play(["a", "b"], [1.05, 3.0], [500, 500], [150, 50]);
        season.matches[2].xg = None;
        assert_eq!(
            season.lines(false),
            [
                "Royals’ highest share of final-third passes so far in 2026: 75.0%, \
              after averaging 50.0%"
            ]
        );
        season.passing.remove("3");
        assert_eq!(season.lines(false), NONE);
    }

    #[test]
    fn extra_time_makes_no_xg_high() {
        let mut season = Season::new(EARLIER);
        season.play(["a", "b"], [3.0, 0.1], [500, 500], [100, 100]);
        season.matches.last_mut().unwrap().extra_time = Some(true);
        assert_eq!(
            season.lines(false),
            ["The least xG Royals allowed so far in 2026: 0.10, after averaging 1.47"]
        );
    }
}
