//! How a finished match went, from its shots: the score, the xG, and each side's chance
//! of winning, minute by minute.

use std::fmt::Write;

use nwsl_engine::forecast_models::outcomes_from;
use serde::Serialize;

use super::numbers::decimal;
use super::stage;
use crate::goals::From;
use crate::records::{Match, MatchShots, Shot};

/// The minute that each period is due to end at, on the match clock.
const ENDS: [u32; 4] = [45, 90, 105, 120];

/// The share of a match's goals that are still to come at some minutes of the clock. The
/// second 45 is the start of the second half. From the 3,411 goals from shots in the
/// regular seasons from 2016 to 2026.
const LEFT: [(f64, f64); 8] = [
    (0.0, 1.0),
    (15.0, 0.86),
    (30.0, 0.70),
    (45.0, 0.57),
    (45.0, 0.54),
    (60.0, 0.36),
    (75.0, 0.21),
    (90.0, 0.06),
];

/// How much of a match extra time is.
const EXTRA_TIME: f64 = 1.0 / 3.0;

/// The minutes between two points of the lines of chances, where nothing happens.
const STEP: f64 = 2.0;

/// Times, and the value at each.
type Line = Vec<(f64, f64)>;

/// What a match's page needs of its shots. Times are minutes played, with stoppage time.
#[derive(Serialize)]
pub struct Timeline {
    score: [u32; 2],
    /// When each period began, which is when the last one ended.
    starts: Vec<f64>,
    end: f64,
    shots: Vec<Chance>,
    goals: Vec<Goal>,
}

#[derive(Serialize)]
struct Chance {
    side: usize,
    at: f64,
    xg: f64,
}

#[derive(Serialize)]
struct Goal {
    side: usize,
    /// The score after it.
    score: [u32; 2],
    /// When it was scored. An own goal's time is known only to be between these.
    from: f64,
    to: f64,
    /// The same, in minutes of the match clock.
    time: String,
    /// None for an own goal, which isn't a shot.
    xg: Option<f64>,
    penalty: bool,
}

impl Goal {
    fn margin(&self) -> f64 {
        f64::from(self.score[0]) - f64::from(self.score[1])
    }

    /// The score before it.
    fn before(&self) -> [u32; 2] {
        let mut score = self.score;
        score[self.side] -= 1;
        score
    }

    fn middle(&self) -> f64 {
        f64::midpoint(self.from, self.to)
    }
}

/// What the model gave a match before kickoff, home first.
pub struct Kickoff {
    /// The goals that each side was expected to score.
    pub expected: [f64; 2],
    /// Of a home win, a draw after 90 minutes, and an away win.
    pub chances: [f64; 3],
    /// Of the home side going on, in the Playoffs.
    pub advance: Option<f64>,
}

/// What the page shows. Places are percentages of the plot, from its left and top.
pub struct View {
    /// How a side came back, or who won the shootout.
    pub story: String,
    pub ticks: Vec<Tick>,
    /// Where half-time and the end of 90 minutes are.
    pub breaks: Vec<String>,
    pub goals: Vec<GoalView>,
    pub margin: MarginView,
    pub xg: XgView,
    pub chances: Option<ChancesView>,
    pub shootout: Option<ShootoutView>,
}

impl View {
    pub fn has_own_goal(&self) -> bool {
        self.goals.iter().any(|goal| goal.own)
    }
}

pub struct Tick {
    pub x: String,
    pub label: String,
}

pub struct GoalView {
    /// Home is 0, away is 1.
    pub side: usize,
    pub time: String,
    pub score: String,
    pub own: bool,
    pub penalty: bool,
    pub xg: Option<String>,
    /// Each result's chance after it.
    pub chances: Vec<String>,
    pub x: String,
    /// Where it is on the chart of the score, and on the chart of xG.
    pub margin_y: String,
    pub xg_y: String,
}

pub struct ShootoutView {
    pub score: String,
    pub chances: Vec<String>,
}

pub struct MarginView {
    /// Shapes under the line where the home side was ahead, and where the away side was.
    pub ahead: [String; 2],
    pub line: String,
    pub zero: String,
    pub levels: Vec<Tick>,
}

pub struct XgView {
    pub lines: [String; 2],
    pub totals: [String; 2],
    pub levels: Vec<Tick>,
}

pub struct ChancesView {
    /// Whether they are chances to go on from a playoff match.
    pub advance: bool,
    pub kickoff: Vec<String>,
    /// The home side's shape, then the draw's if there can be one. What is left is the
    /// away side's.
    pub shapes: Vec<String>,
}

impl Timeline {
    /// None if the shots no longer fit the match.
    pub fn new(m: &Match, shots: &MatchShots) -> Option<Self> {
        let score = m.score?;
        let goals = shots.goals(m)?;
        let shots = &shots.shots;
        let last = shots.iter().map(|shot| shot.period).max().unwrap_or(0);
        let periods = if m.extra_time == Some(true) || last > 2 {
            4
        } else {
            2
        };
        let (starts, end) = periods_of(shots, periods, m.minutes);
        let at = |shot: &Shot| f64::from(shot.expanded);
        // How many own goals share a gap between two shots, and which of them each is.
        let shared = |place: usize| {
            let same = |other: &&crate::goals::Goal| other.from == goals[place].from;
            let of = goals.iter().filter(same).count();
            (goals[..place].iter().filter(same).count(), of)
        };
        let mut so_far = [0, 0];
        let goals = goals.iter().enumerate().map(|(place, goal)| {
            so_far[goal.side] += 1;
            let known = |shot: &Shot| Goal {
                side: goal.side,
                score: so_far,
                from: at(shot),
                to: at(shot),
                time: minute(shot),
                xg: Some(shot.xg),
                penalty: shot.penalty,
            };
            let own = |before: Option<&Shot>, after: Option<&Shot>| {
                let from = before.map_or(0.0, at);
                let to = after.map_or(end, at);
                let (nth, of) = shared(place);
                #[expect(clippy::cast_precision_loss, reason = "own goals are few")]
                let part = |nth: usize| (to - from).mul_add(nth as f64 / of as f64, from);
                Goal {
                    side: goal.side,
                    score: so_far,
                    from: part(nth),
                    to: part(nth + 1),
                    time: match (before.map(minute), after.map(minute)) {
                        (Some(before), Some(after)) if before == after => after,
                        (Some(before), Some(after)) => format!("{before} to {after}"),
                        (Some(before), None) => format!("After {before}"),
                        (None, Some(after)) => format!("By {after}"),
                        (None, None) => "Unknown".into(),
                    },
                    xg: None,
                    penalty: false,
                }
            };
            match goal.from {
                From::Shot(place) => known(&shots[place]),
                From::OwnGoalBefore(place) => own(
                    place.checked_sub(1).map(|before| &shots[before]),
                    Some(&shots[place]),
                ),
                From::OwnGoalAtEnd => own(shots.last(), None),
            }
        });
        let goals = goals.collect();
        let shots = shots.iter().map(|shot| Chance {
            side: usize::from(shot.team != m.home),
            at: at(shot),
            xg: shot.xg,
        });
        Some(Self {
            score,
            starts,
            end,
            shots: shots.collect(),
            goals,
        })
    }

    pub fn view(
        &self,
        names: [&str; 2],
        shootout: Option<[u32; 2]>,
        kickoff: Option<Kickoff>,
    ) -> View {
        let model = kickoff.map(|kickoff| Chances::new(self, &kickoff, shootout));
        // The biggest lead that each side had, or a goal where it had none.
        let [home_lead, away_lead] = [1.0, -1.0].map(|side| {
            let leads = self.goals.iter().map(|goal| goal.margin() * side);
            leads.fold(1.0, f64::max)
        });
        // Room beyond them, for the scores beside the line.
        let room = 0.75;
        let margin_y = |margin: f64| {
            place(
                home_lead + room - margin,
                2.0f64.mul_add(room, home_lead + away_lead),
            )
        };
        let (xg_lines, xg_after, totals) = self.xg();
        let top = (totals[0].max(totals[1]) * 2.0).ceil().max(2.0) / 2.0;
        let xg_y = |xg: f64| place(1.0 - xg / (top * 1.08), 1.0);
        let path = |points: &[(f64, f64)], y: &dyn Fn(f64) -> String| {
            let mut path = String::new();
            for (at, value) in points {
                let _ = write!(path, "{},{} ", self.x(*at), y(*value));
            }
            path.trim_end().to_owned()
        };
        let line = self.margins();
        let ahead = [f64::max as fn(f64, f64) -> f64, f64::min].map(|side| {
            let mut shape: Vec<_> = line.iter().map(|(at, m)| (*at, side(*m, 0.0))).collect();
            shape.push((self.end, 0.0));
            path(&shape, &margin_y)
        });
        let goals = self.goals.iter().zip(xg_after).map(|(goal, xg)| GoalView {
            side: goal.side,
            time: goal.time.clone(),
            score: format!("{}–{}", goal.score[0], goal.score[1]),
            own: goal.xg.is_none(),
            penalty: goal.penalty,
            xg: goal.xg.map(decimal),
            chances: model.as_ref().map_or(vec![], |model| {
                model.texts(model.at(goal.middle(), goal.score))
            }),
            x: self.x(goal.middle()),
            margin_y: margin_y(if goal.xg.is_some() {
                goal.margin()
            } else {
                // Halfway up the slope that stands for its unknown time.
                let [home, away] = goal.before().map(f64::from);
                f64::midpoint(goal.margin(), home - away)
            }),
            xg_y: xg_y(xg),
        });
        #[expect(clippy::cast_possible_truncation, reason = "a lead is small")]
        let leads = [away_lead, home_lead].map(|lead| lead as i32);
        View {
            story: self.story(names, shootout),
            ticks: self.ticks(),
            breaks: self.starts[1..].iter().map(|at| self.x(*at)).collect(),
            goals: goals.collect(),
            margin: MarginView {
                ahead,
                line: path(&line, &margin_y),
                zero: margin_y(0.0),
                levels: (-leads[0]..=leads[1])
                    .map(|level| Tick {
                        x: margin_y(f64::from(level)),
                        label: level.abs().to_string(),
                    })
                    .collect(),
            },
            xg: XgView {
                lines: xg_lines.map(|line| path(&line, &xg_y)),
                totals: totals.map(decimal),
                levels: levels(top)
                    .into_iter()
                    .map(|level| Tick {
                        x: xg_y(level),
                        label: format!("{level:.1}"),
                    })
                    .collect(),
            },
            shootout: shootout.map(|[home, away]| ShootoutView {
                score: format!("{home}–{away}"),
                chances: model
                    .as_ref()
                    .map_or(vec![], |model| model.texts(model.end)),
            }),
            chances: model.map(|model| self.chances(&model)),
        }
    }

    fn x(&self, at: f64) -> String {
        trimmed((at / self.end).clamp(0.0, 1.0) * 100.0)
    }

    /// The home side's lead through the match. An own goal is a slope between the
    /// earliest and the latest it can have been.
    fn margins(&self) -> Line {
        let mut line = vec![(0.0, 0.0)];
        let mut margin = 0.0;
        for goal in &self.goals {
            line.push((goal.from, margin));
            margin = goal.margin();
            line.push((goal.to, margin));
        }
        line.push((self.end, margin));
        line
    }

    /// Each side's xG so far, the scoring side's at each goal, and the totals.
    fn xg(&self) -> ([Line; 2], Vec<f64>, [f64; 2]) {
        let mut totals = [0.0; 2];
        let lines = [0, 1].map(|side| {
            let mut line = vec![(0.0, 0.0)];
            for shot in self.shots.iter().filter(|shot| shot.side == side) {
                line.push((shot.at, totals[side]));
                totals[side] += shot.xg;
                line.push((shot.at, totals[side]));
            }
            line.push((self.end, totals[side]));
            line
        });
        let after = self.goals.iter().map(|goal| {
            let shots = self.shots.iter().filter(|shot| shot.side == goal.side);
            shots
                .filter(|shot| shot.at <= goal.middle())
                .map(|shot| shot.xg)
                .sum()
        });
        (lines, after.collect(), totals)
    }

    fn chances(&self, model: &Chances) -> ChancesView {
        // Each change in the home side's chance and the draw's.
        let mut points: Vec<(f64, [f64; 3])> = Vec::new();
        let mut from = 0.0;
        let mut score = [0, 0];
        let quiet = |points: &mut Vec<_>, from: f64, to: f64, score| {
            points.push((from, model.at(from, score)));
            let mut at = (from / STEP).floor().mul_add(STEP, STEP);
            while at < to {
                points.push((at, model.at(at, score)));
                at += STEP;
            }
            points.push((to, model.at(to, score)));
        };
        for goal in &self.goals {
            quiet(&mut points, from, goal.from, score);
            (from, score) = (goal.to, goal.score);
        }
        quiet(&mut points, from, self.end, score);
        points.push((self.end, model.end));
        let shape = |of: &dyn Fn(&[f64; 3]) -> f64, under: &dyn Fn(&[f64; 3]) -> f64| {
            let mut shape = String::new();
            let point =
                |at: f64, value: f64| format!("{},{} ", self.x(at), place(1.0 - value, 1.0));
            for (at, chances) in &points {
                shape.push_str(&point(*at, of(chances)));
            }
            for (at, chances) in points.iter().rev() {
                shape.push_str(&point(*at, under(chances)));
            }
            shape.trim_end().to_owned()
        };
        let mut shapes = vec![shape(&|chances| chances[0], &|_| 0.0)];
        if !model.advance {
            shapes.push(shape(&|chances| chances[0] + chances[1], &|chances| {
                chances[0]
            }));
        }
        ChancesView {
            advance: model.advance,
            kickoff: model.texts(model.kickoff),
            shapes,
        }
    }

    fn ticks(&self) -> Vec<Tick> {
        let mut ticks = Vec::new();
        let mut tick = |at: f64, label: String| {
            ticks.push(Tick {
                x: self.x(at),
                label,
            });
        };
        let extra = self.starts.len() > 2;
        for minute in [0, 15, 30, 60, 75] {
            // Extra time leaves less room.
            if extra && minute % 30 != 0 {
                continue;
            }
            let half = if minute < 45 {
                0.0
            } else {
                self.starts[1] - 45.0
            };
            tick(f64::from(minute) + half, format!("{minute}′"));
        }
        tick(self.starts[1], "HT".into());
        tick(self.starts[1] + 45.0, "90′".into());
        if extra {
            tick(self.starts[3], "105′".into());
            tick(self.starts[3] + 15.0, "120′".into());
        }
        ticks
    }

    fn story(&self, names: [&str; 2], shootout: Option<[u32; 2]>) -> String {
        // The most that a side was behind by before it was last level.
        let recovered = |side: usize| {
            let behind = |score: [u32; 2]| score[1 - side].saturating_sub(score[side]);
            let level = self.goals.iter().rposition(|goal| goal.margin() == 0.0);
            let until = &self.goals[..level.unwrap_or(0)];
            until
                .iter()
                .map(|goal| behind(goal.score))
                .max()
                .unwrap_or(0)
        };
        let from = |goals: u32| match goals {
            1 => "from behind".to_owned(),
            goals => format!("from {goals} goals down"),
        };
        let mut story = match stage::winner(self.score, None) {
            Some(winner) if recovered(winner) > 0 => {
                format!("{} came {} to win.", names[winner], from(recovered(winner)))
            }
            // A side that was well behind, and lost after all.
            Some(winner) if recovered(1 - winner) > 1 => format!(
                "{} came {} to level, but lost.",
                names[1 - winner],
                from(recovered(1 - winner)),
            ),
            None if recovered(0) > 0 && recovered(1) > 0 => {
                "Both teams led, and both came back to level.".into()
            }
            None if recovered(0) > 0 || recovered(1) > 0 => {
                let side = usize::from(recovered(1) > 0);
                let level = if shootout.is_some() { " level" } else { "" };
                format!(
                    "{} came {} to draw{level}.",
                    names[side],
                    from(recovered(side))
                )
            }
            _ => String::new(),
        };
        if let (None, Some(winner)) = (
            stage::winner(self.score, None),
            stage::winner(self.score, shootout),
        ) {
            if !story.is_empty() {
                story.push(' ');
            }
            let _ = write!(story, "{} won on penalties.", names[winner]);
        }
        story
    }
}

/// The chance of each result at any time in a match.
struct Chances {
    expected: [f64; 2],
    kickoff: [f64; 3],
    end: [f64; 3],
    /// Whether they are chances to go on, where a draw isn't a result.
    advance: bool,
    /// The home side's chance to go on once 90 minutes, or extra time, end level.
    after_draw: [f64; 2],
    starts: Vec<f64>,
    full_time: f64,
}

impl Chances {
    fn new(timeline: &Timeline, kickoff: &Kickoff, shootout: Option<[u32; 2]>) -> Self {
        let Kickoff {
            expected,
            chances,
            advance,
        } = *kickoff;
        // The chance after a draw that gives the chance to go on that the page shows. So
        // the chart starts where the outlook is.
        let share = |goes_on: f64, home: f64, draw: f64| {
            let share = if draw > 0.0 {
                (goes_on - home) / draw
            } else {
                0.5
            };
            share.clamp(0.0, 1.0)
        };
        let start = outcomes_from([0, 0], expected);
        let extra = outcomes_from([0, 0], expected.map(|goals| goals * EXTRA_TIME));
        let level = advance.map_or(0.5, |advance| share(advance, start.home_win, start.draw));
        let end = match stage::winner(timeline.score, shootout) {
            Some(0) => [1.0, 0.0, 0.0],
            Some(_) => [0.0, 0.0, 1.0],
            None => [0.0, 1.0, 0.0],
        };
        Self {
            expected,
            kickoff: advance.map_or(chances, |home| [home, 0.0, 1.0 - home]),
            end,
            advance: advance.is_some(),
            after_draw: [level, share(level, extra.home_win, extra.draw)],
            starts: timeline.starts.clone(),
            full_time: timeline.end,
        }
    }

    /// The chances at a time, with a score.
    fn at(&self, at: f64, score: [u32; 2]) -> [f64; 3] {
        let (left, after_draw) = self.left(at);
        let chances = outcomes_from(
            score.map(|goals| goals as usize),
            self.expected.map(|goals| goals * left),
        );
        if !self.advance {
            return [chances.home_win, chances.draw, chances.away_win];
        }
        let home = chances.draw.mul_add(after_draw, chances.home_win);
        [home, 0.0, 1.0 - home]
    }

    /// How much of a match's goals are still to come in 90 minutes or in extra time, and
    /// the home side's chance to go on if it ends level.
    fn left(&self, at: f64) -> (f64, f64) {
        if let Some(start) = self.starts.get(2).filter(|start| at > **start) {
            let left = (self.full_time - at) / (self.full_time - start);
            return (left.max(0.0) * EXTRA_TIME, self.after_draw[1]);
        }
        let end = self.starts.get(2).copied().unwrap_or(self.full_time);
        let stoppage = self.starts[1] - 45.0;
        let known = LEFT.iter().enumerate().map(|(place, (minute, left))| {
            let half = if place < 4 { 0.0 } else { stoppage };
            (minute + half, *left)
        });
        let mut last = (0.0, 1.0);
        let known = known.take_while(|(at, _)| *at < end);
        for next in known.chain([(end, 0.0)]) {
            if at <= next.0 {
                let width = next.0 - last.0;
                let part = if width > 0.0 {
                    (at - last.0) / width
                } else {
                    1.0
                };
                return (part.mul_add(next.1 - last.1, last.1), self.after_draw[0]);
            }
            last = next;
        }
        (0.0, self.after_draw[0])
    }

    fn texts(&self, chances: [f64; 3]) -> Vec<String> {
        let shown = chances.into_iter().enumerate();
        shown
            .filter(|(result, _)| !self.advance || *result != 1)
            .map(|(_, chance)| whole_percent(chance))
            .collect()
    }
}

/// When each period began, in minutes played, and when the last one ended. ASA gives the
/// minutes of the whole match, but not of each period. Each period's shots have the match clock too, which starts where the
/// period was due to.
fn periods_of(shots: &[Shot], periods: usize, minutes: Option<u32>) -> (Vec<f64>, f64) {
    let mut starts = vec![0.0];
    // How far the minutes played are ahead of the match clock, and the latest shot.
    let (mut ahead, mut latest) = (0, 0);
    for (place, period) in (1..=4).take(periods).enumerate() {
        let of = shots.iter().filter(|shot| shot.period == period);
        if place > 0 {
            // The two clocks can differ by a minute more or less through a period.
            let least = of
                .clone()
                .map(|shot| shot.expanded.saturating_sub(shot.minute));
            ahead = least.min().unwrap_or(ahead);
            let start = (ENDS[place - 1] + ahead).max(latest);
            ahead = start - ENDS[place - 1];
            starts.push(f64::from(start));
        }
        latest = of.map(|shot| shot.expanded).max().unwrap_or(0).max(latest);
    }
    let end = minutes
        .unwrap_or(0)
        .max(ENDS[periods - 1] + ahead)
        .max(latest);
    (starts, f64::from(end))
}

/// The minute of a shot, as matches are reported: the first minute is 1, and stoppage
/// time counts from the end of the half.
fn minute(shot: &Shot) -> String {
    let end = ENDS[(shot.period.clamp(1, 4) - 1) as usize];
    if shot.minute < end {
        format!("{}′", shot.minute + 1)
    } else {
        format!("{end}+{}′", shot.minute - end + 1)
    }
}

/// The xG to mark: every half up to 2, and every whole one above.
fn levels(top: f64) -> Vec<f64> {
    let step = if top > 2.0 { 1.0 } else { 0.5 };
    let mut levels = vec![0.0];
    while let Some(last) = levels.last().filter(|last| **last + step <= top) {
        levels.push(last + step);
    }
    levels
}

/// A share of the height from the top, where `of` is the most it can be.
fn place(share: f64, of: f64) -> String {
    trimmed(share / of * 100.0)
}

/// These chances are rougher than the outlook's, so they have no decimals.
fn whole_percent(chance: f64) -> String {
    match chance * 100.0 {
        percent if percent > 0.0 && percent < 1.0 => "<1%".into(),
        percent if percent > 99.0 && percent < 100.0 => ">99%".into(),
        percent => format!("{percent:.0}%"),
    }
}

fn trimmed(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NAMES: [&str; 2] = ["Home", "Away"];

    /// A shot's team, when it was, and whether it went in.
    type Taken = (usize, u32, u32, u32, bool);

    /// A match's timeline, from its score, its minutes, and its shots. A shot before an
    /// own goal has the score that it left.
    fn timeline(score: [u32; 2], minutes: u32, taken: &[(Taken, [u32; 2])]) -> Timeline {
        let of = |side: usize| ["home", "away"][side];
        let m: Match = serde_json::from_value(json!({
            "id": "m", "kickoff": "2026-05-01T00:00:00Z", "matchday": 1, "home": "home",
            "away": "away", "status": "FullTime", "score": score, "minutes": minutes,
        }))
        .unwrap();
        let shots = taken.iter().enumerate();
        let shots: Vec<_> = shots
            .map(
                |(order, ((side, period, minute, expanded, goal), before))| {
                    json!({
                        "period": period, "minute": minute, "expanded": expanded, "order": order,
                        "team": of(*side), "goal": goal, "penalty": false, "xg": 0.25,
                        "before": before,
                    })
                },
            )
            .collect();
        let shots = json!({ "score": score, "xg": null, "shots": shots });
        Timeline::new(&m, &serde_json::from_value(shots).unwrap()).unwrap()
    }

    fn even(advance: Option<f64>) -> Kickoff {
        let expected = [1.3, 1.3];
        let start = outcomes_from([0, 0], expected);
        Kickoff {
            expected,
            chances: [start.home_win, start.draw, start.away_win],
            advance,
        }
    }

    fn times(view: &View) -> Vec<&str> {
        view.goals.iter().map(|goal| goal.time.as_str()).collect()
    }

    /// Three minutes of stoppage time before half-time, and five after 90 minutes.
    #[test]
    fn stoppage_time_is_part_of_the_match() {
        let timeline = timeline(
            [2, 1],
            98,
            &[
                ((1, 1, 46, 46, true), [0, 0]),
                ((0, 2, 45, 48, true), [0, 1]),
                ((0, 2, 93, 96, true), [1, 1]),
            ],
        );
        assert_eq!(timeline.starts, [0.0, 48.0]);
        assert_eq!(timeline.end, 98.0);
        let view = timeline.view(NAMES, None, None);
        assert_eq!(times(&view), ["45+2′", "46′", "90+4′"]);
        assert_eq!(view.story, "Home came from behind to win.");
        let scores: Vec<_> = view.goals.iter().map(|goal| goal.score.as_str()).collect();
        assert_eq!(scores, ["0–1", "1–1", "2–1"]);
        assert_eq!(view.xg.totals, ["0.50", "0.25"]);
        assert!(view.chances.is_none());
    }

    #[test]
    fn an_own_goal_is_between_two_shots() {
        let timeline = timeline(
            [1, 2],
            95,
            &[
                ((0, 1, 9, 9, false), [0, 0]),
                ((0, 1, 29, 29, false), [0, 1]),
                ((0, 2, 59, 59, true), [0, 1]),
            ],
        );
        let view = timeline.view(NAMES, None, None);
        assert_eq!(times(&view), ["10′ to 30′", "60′", "After 60′"]);
        assert!(view.has_own_goal());
        assert_eq!(view.goals[0].side, 1);
        assert_eq!((timeline.goals[0].from, timeline.goals[0].to), (9.0, 29.0));
        assert_eq!((timeline.goals[2].from, timeline.goals[2].to), (59.0, 95.0));
        // It isn't a shot, so it has no xG.
        assert_eq!(view.goals[0].xg, None);
        assert_eq!(view.xg.totals, ["0.75", "0.00"]);
    }

    #[test]
    fn comebacks_have_a_story() {
        let story = |sides: &[usize], shootout| {
            let mut score = [0, 0];
            let taken: Vec<_> = (1..)
                .zip(sides)
                .map(|(minute, &side)| {
                    let before = score;
                    score[side] += 1;
                    ((side, 1, minute, minute, true), before)
                })
                .collect();
            timeline(score, 95, &taken)
                .view(NAMES, shootout, None)
                .story
        };
        assert_eq!(story(&[0, 1, 0], None), "");
        assert_eq!(story(&[1, 0], None), "Home came from behind to draw.");
        let from_two = "Away came from 2 goals down to win.";
        assert_eq!(story(&[0, 0, 1, 1, 1], None), from_two);
        // Going behind again doesn't count a deficit that was never made up.
        assert_eq!(story(&[1, 0, 1], None), "");
        let lost = "Home came from 2 goals down to level, but lost.";
        assert_eq!(story(&[1, 1, 0, 0, 1], None), lost);
        let both = "Both teams led, and both came back to level.";
        assert_eq!(story(&[1, 0, 0, 1], None), both);
        let level = "Home came from behind to draw level. Away won on penalties.";
        assert_eq!(story(&[1, 0], Some([2, 4])), level);
        assert_eq!(story(&[], Some([4, 2])), "Home won on penalties.");
    }

    #[test]
    fn chances_follow_the_score_and_the_time() {
        let shot = ((0, 2, 74, 74, true), [0, 0]);
        let timeline = timeline([1, 0], 95, &[shot]);
        let model = Chances::new(&timeline, &even(None), None);
        let [home, draw, away] = model.at(0.0, [0, 0]);
        assert!((home - away).abs() < 1e-9 && draw < home);
        assert!((home + draw + away - 1.0).abs() < 1e-9);
        // A draw is likelier the longer there is no goal, and a lead is worth more.
        assert!(model.at(74.0, [0, 0])[1] > model.at(30.0, [0, 0])[1]);
        assert!(model.at(74.0, [1, 0])[0] > model.at(30.0, [1, 0])[0]);
        // Nothing is left to happen at the end.
        assert_eq!(model.at(95.0, [1, 0]), [1.0, 0.0, 0.0]);
        let view = timeline.view(NAMES, None, Some(even(None)));
        let chances = view.chances.unwrap();
        assert!(!chances.advance);
        assert_eq!((chances.kickoff.len(), chances.shapes.len()), (3, 2));
    }

    #[test]
    fn playoff_chances_are_of_going_on() {
        let shots = [
            ((0, 2, 74, 76, true), [0, 0]),
            ((1, 2, 89, 91, true), [1, 0]),
            ((1, 4, 119, 127, false), [1, 1]),
        ];
        let timeline = timeline([1, 1], 129, &shots);
        assert_eq!(timeline.starts.len(), 4);
        let model = Chances::new(&timeline, &even(Some(0.52)), Some([1, 3]));
        // They start where the outlook is, and a draw isn't an end.
        assert!((model.at(0.0, [0, 0])[0] - 0.52).abs() < 1e-9);
        for (at, score) in [(0.0, [0, 0]), (91.0, [1, 1]), (120.0, [1, 1])] {
            let [home, draw, away] = model.at(at, score);
            assert_eq!(draw, 0.0);
            assert!((home + away - 1.0).abs() < 1e-9);
        }
        // The end of 90 minutes and the start of extra time agree.
        let extra = timeline.starts[2];
        let [before, after] = [extra, extra + 0.001].map(|at| model.at(at, [1, 1])[0]);
        assert!((before - after).abs() < 0.001, "{before}, then {after}");
        assert_eq!(model.end, [0.0, 0.0, 1.0]);
        let view = timeline.view(NAMES, Some([1, 3]), Some(even(Some(0.52))));
        let shootout = view.shootout.unwrap();
        assert_eq!(shootout.score, "1–3");
        assert_eq!(shootout.chances, ["0%", "100%"]);
        assert_eq!(view.chances.unwrap().kickoff, ["52%", "48%"]);
    }
}
