//! Head to head's totals: over every meeting, then those at home, and away. A total
//! that lacks a meeting's xG or xPoints says so instead of leaving it out.

use serde::Serialize;

use super::super::archive::TeamMatch;
use super::super::text::count;
use super::rate;

const UNIT: &str = "meeting";

#[derive(Serialize)]
pub struct MarginTile {
    pub label: &'static str,
    /// Wins, draws, and losses.
    pub record: String,
    pub record_label: String,
    pub rate: String,
    pub goals: String,
    pub xg: String,
    pub xg_coverage: String,
    pub meetings: String,
}

#[derive(Serialize, Default)]
pub struct PointsTile {
    pub label: &'static str,
    pub actual: String,
    pub expected: String,
    pub gap: String,
    pub coverage: String,
}

#[derive(Serialize)]
pub struct GapTile {
    pub label: &'static str,
    /// What it says without a meeting.
    pub empty: String,
    pub sides: Vec<Side>,
    pub coverage: String,
}

#[derive(Serialize)]
pub struct Side {
    pub heading: &'static str,
    pub value: String,
    pub gap: String,
}

/// The meetings that each tile counts.
fn split<'m>(meetings: &[&'m TeamMatch<'m>]) -> [(&'static str, Vec<&'m TeamMatch<'m>>); 3] {
    let at = |home| {
        let meetings = meetings.iter().copied();
        meetings.filter(|m| m.home == home).collect()
    };
    [
        ("All", meetings.to_vec()),
        ("Home", at(true)),
        ("Away", at(false)),
    ]
}

fn goals(meetings: &[&TeamMatch]) -> [i64; 2] {
    [0, 1].map(|side| meetings.iter().map(|m| m.goals[side]).sum())
}

/// How many meetings have xG, and its total from each side.
fn xg(meetings: &[&TeamMatch]) -> (usize, [f64; 2]) {
    let xg: Vec<_> = meetings.iter().filter_map(|m| m.xg).collect();
    let total = |side: usize| xg.iter().fold(0.0, |total, xg| total + xg[side]);
    (xg.len(), [total(0), total(1)])
}

#[expect(clippy::cast_precision_loss, reason = "teams meet a few times")]
pub fn margins(meetings: &[&TeamMatch]) -> Vec<MarginTile> {
    let tiles = split(meetings).map(|(label, meetings)| {
        let played = meetings.len();
        let with = |points| meetings.iter().filter(|m| m.points == points).count();
        let [wins, draws, losses] = [with(3), with(1), with(0)];
        let points: u32 = meetings.iter().map(|m| m.points).sum();
        let [scored, allowed] = goals(&meetings);
        let (covered, xg) = xg(&meetings);
        let complete = played > 0 && covered == played;
        MarginTile {
            label,
            record: format!("{wins}–{draws}–{losses}"),
            record_label: format!("{wins} wins, {draws} draws, {losses} losses"),
            rate: if played == 0 {
                "— pts/match".into()
            } else {
                format!("{} pts/match", rate(f64::from(points) / played as f64))
            },
            goals: format!("{scored}–{allowed} goals"),
            xg: if complete {
                format!("{}–{} xG", rate(xg[0]), rate(xg[1]))
            } else if played == 0 {
                "No meetings".into()
            } else {
                "xG incomplete".into()
            },
            xg_coverage: if complete {
                String::new()
            } else {
                format!("xG {covered}/{played} meetings")
            },
            meetings: count(played, UNIT),
        }
    });
    tiles.into()
}

pub fn points(meetings: &[&TeamMatch]) -> Vec<PointsTile> {
    let tiles = split(meetings).map(|(label, meetings)| {
        if meetings.is_empty() {
            return PointsTile {
                label,
                actual: "No meetings".into(),
                ..PointsTile::default()
            };
        }
        let actual: u32 = meetings.iter().map(|m| m.points).sum();
        let expected: Vec<_> = meetings.iter().filter_map(|m| m.xpoints).collect();
        let (played, covered) = (meetings.len(), expected.len());
        let expected = expected.iter().fold(0.0, |total, value| total + value);
        let incomplete = || "xPoints incomplete".to_owned();
        let gap = f64::from(actual) - expected;
        let direction = if gap < 0.0 { "below" } else { "above" };
        let is_complete = covered == played;
        PointsTile {
            label,
            actual: actual.to_string(),
            expected: if is_complete {
                format!("{} xPoints", rate(expected))
            } else {
                incomplete()
            },
            gap: if is_complete {
                format!("{} {direction} expected", rate(gap.abs()))
            } else {
                incomplete()
            },
            coverage: if is_complete {
                String::new()
            } else {
                format!("{covered} of {played} meetings")
            },
        }
    });
    tiles.into()
}

#[expect(clippy::cast_precision_loss, reason = "goals are few")]
pub fn gaps(meetings: &[&TeamMatch]) -> Vec<GapTile> {
    let tiles = split(meetings).map(|(label, meetings)| {
        let played = meetings.len();
        if played == 0 {
            return GapTile {
                label,
                empty: "No meetings".into(),
                sides: vec![],
                coverage: String::new(),
            };
        }
        let goals = goals(&meetings);
        let (covered, xg) = xg(&meetings);
        let sides = [("Scored", 0), ("Allowed", 1)].map(|(heading, side)| {
            let (goals, xg) = (goals[side], xg[side]);
            if covered < played {
                return Side {
                    heading,
                    value: goals.to_string(),
                    gap: "xG incomplete".into(),
                };
            }
            let gap = goals as f64 - xg;
            let direction = if gap < 0.0 { "below" } else { "above" };
            Side {
                heading,
                value: format!("{goals} vs {} xG", rate(xg)),
                gap: if gap.abs() < 0.005 {
                    "matched expected".into()
                } else {
                    format!("{} {direction}", rate(gap.abs()))
                },
            }
        });
        GapTile {
            label,
            empty: String::new(),
            sides: sides.into(),
            coverage: if covered < played {
                format!("{covered} of {played} meetings with xG")
            } else {
                String::new()
            },
        }
    });
    tiles.into()
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;

    fn meeting(home: bool, goals: [i64; 2], xg: Option<[f64; 2]>) -> TeamMatch<'static> {
        TeamMatch {
            id: "m",
            kickoff: Timestamp::UNIX_EPOCH,
            opponent: "b",
            zone: None,
            home,
            goals_covered: true,
            goals,
            score: goals,
            xg,
            points: match goals[0].cmp(&goals[1]) {
                std::cmp::Ordering::Greater => 3,
                std::cmp::Ordering::Equal => 1,
                std::cmp::Ordering::Less => 0,
            },
            xpoints: xg.map(|_| 1.25),
            led: None,
            passes: None,
            thirds: None,
        }
    }

    #[test]
    fn a_total_that_lacks_a_meeting_says_so() {
        let meetings = [
            meeting(true, [2, 0], Some([1.5, 0.5])),
            meeting(true, [1, 1], Some([1.5, 0.25])),
            meeting(false, [0, 1], None),
        ];
        let meetings: Vec<_> = meetings.iter().collect();
        let [all, home, away] = margins(&meetings).try_into().ok().unwrap();
        assert_eq!((&*all.record, &*all.goals), ("1–1–1", "3–2 goals"));
        assert_eq!(
            (&*all.xg, &*all.xg_coverage),
            ("xG incomplete", "xG 2/3 meetings")
        );
        assert_eq!((&*home.rate, &*home.xg), ("2.00 pts/match", "3.00–0.75 xG"));
        assert_eq!((&*home.xg_coverage, &*away.meetings), ("", "1 meeting"));
        let [all, home, _] = points(&meetings).try_into().ok().unwrap();
        assert_eq!(
            (&*all.gap, &*all.coverage),
            ("xPoints incomplete", "2 of 3 meetings")
        );
        assert_eq!(
            (&*home.expected, &*home.gap),
            ("2.50 xPoints", "1.50 above expected")
        );
        let [all, home, _] = gaps(&meetings).try_into().ok().unwrap();
        assert_eq!(
            (&*all.sides[0].value, &*all.sides[0].gap),
            ("3", "xG incomplete")
        );
        assert_eq!(home.sides[0].gap, "matched expected");
        assert_eq!(home.sides[1].gap, "0.25 above");
    }

    #[test]
    fn a_venue_without_a_meeting_has_no_totals() {
        let home = meeting(true, [2, 0], None);
        let meetings = [&home];
        assert_eq!(margins(&meetings)[2].rate, "— pts/match");
        assert_eq!(margins(&meetings)[2].xg, "No meetings");
        assert_eq!(points(&meetings)[2].actual, "No meetings");
        assert_eq!(gaps(&meetings)[2].empty, "No meetings");
    }
}
