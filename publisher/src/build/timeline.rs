//! How a finished match went, from its shots: the score, the xG, and each side's chance
//! of winning, minute by minute.

use std::fmt::Write;

use nwsl_engine::forecast_models::outcomes_from;
use serde::Serialize;

use super::numbers::decimal;
use super::stage;
use crate::goals::From;
use crate::records::{Match, MatchShots, Shot};

/// How much less xG than the loser a winner had, for the story to mention it.
const LOWER_XG: f64 = 0.25;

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
    goal: bool,
}

/// The part of a match that a goal was in, as far as the story tells it.
#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The first 90 minutes, or unknown.
    Normal,
    /// After 90 minutes.
    Stoppage,
    ExtraTime,
}

impl Part {
    fn of(shot: &Shot) -> Self {
        match shot.period {
            3.. => Self::ExtraTime,
            2 if shot.minute >= ENDS[1] => Self::Stoppage,
            _ => Self::Normal,
        }
    }

    /// For the end of a sentence.
    fn text(self) -> &'static str {
        match self {
            Self::Normal => "",
            Self::Stoppage => " in stoppage time",
            Self::ExtraTime => " in extra time",
        }
    }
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
    part: Part,
    /// None if ASA doesn't say, or hasn't been asked.
    scorer: Option<String>,
    assist: Option<String>,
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

    /// The margin that its mark is at.
    fn mark(&self) -> f64 {
        if self.xg.is_some() {
            return self.margin();
        }
        // Halfway up the slope that stands for its unknown time.
        let [home, away] = self.before().map(f64::from);
        f64::midpoint(self.margin(), home - away)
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
    /// What the score alone doesn't tell, such as a comeback. It can be empty.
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
    pub scorer: Option<String>,
    pub assist: Option<String>,
    pub xg: Option<String>,
    /// Each result's chance after it.
    pub chances: Vec<String>,
    pub x: String,
    /// Where the earliest that it can have been is, and how far the latest is from there.
    pub from: String,
    pub width: String,
    /// Where it is on the chart of the score, and on the chart of xG.
    pub margin_y: String,
    pub xg_y: String,
    /// Whether its score goes below its mark on the chart of xG, to be clear of another's.
    pub xg_below: bool,
}

impl GoalView {
    /// The side that let it in, or for an own goal, scored it.
    pub fn against(&self) -> usize {
        1 - self.side
    }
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
    /// A path with a dot for each shot that wasn't a goal.
    pub dots: [String; 2],
    pub totals: [String; 2],
    pub levels: Vec<Tick>,
}

pub struct ChancesView {
    /// Whether they are chances to go on from a playoff match.
    pub advance: bool,
    pub kickoff: Vec<String>,
    /// All that is under the top of the home side's chance, then of the draw's if there can
    /// be one. What is left is the away side's. They go past the plot's other edges, so that
    /// only their tops have a line.
    pub shapes: Vec<String>,
    /// What the key says at each time, for the page's script: its place, the time, the
    /// score, and the chances, home first. `|` is between them, and `;` between times.
    pub readings: String,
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
                part: Part::of(shot),
                scorer: shot.scorer.clone().filter(|name| !name.is_empty()),
                assist: shot.assist.clone(),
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
                    // Only what is certain: the shots around it are in the same part.
                    part: before
                        .map(Part::of)
                        .filter(|part| after.is_none_or(|after| Part::of(after) == *part))
                        .unwrap_or(Part::Normal),
                    scorer: None,
                    assist: None,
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
            goal: shot.goal,
        });
        Some(Self {
            score,
            starts,
            end,
            shots: shots.collect(),
            goals,
        })
    }

    /// `xg` is the match's, which isn't its shots' own added up.
    pub fn view(
        &self,
        names: [&str; 2],
        xg: Option<[f64; 2]>,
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
        let Added {
            lines: xg_lines,
            misses,
            after: xg_after,
            totals,
        } = self.xg();
        let top = (totals[0].max(totals[1]) * 2.0).ceil().max(2.0) / 2.0;
        // Room above the lines, for a score.
        let highest = top * 1.08;
        let xg_y = |xg: f64| place(1.0 - xg / highest, 1.0);
        let below = self.scores_below(&xg_after, highest);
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
        let dots = misses.map(|misses| {
            // A line too short to see, whose round ends make a dot.
            let dot = |(at, xg): &(f64, f64)| format!("M{},{}h.01", self.x(*at), xg_y(*xg));
            misses.iter().map(dot).collect()
        });
        let goals = self.goals.iter().zip(xg_after).zip(below);
        let goals = goals.map(|((goal, after), xg_below)| GoalView {
            side: goal.side,
            time: goal.time.clone(),
            score: format!("{}–{}", goal.score[0], goal.score[1]),
            own: goal.xg.is_none(),
            penalty: goal.penalty,
            scorer: goal.scorer.clone(),
            assist: goal.assist.clone(),
            xg: goal.xg.map(decimal),
            chances: model.as_ref().map_or(vec![], |model| {
                model.texts(model.at(goal.middle(), goal.score))
            }),
            x: self.x(goal.middle()),
            from: self.x(goal.from),
            width: self.x(goal.to - goal.from),
            margin_y: margin_y(goal.mark()),
            xg_y: xg_y(after),
            xg_below,
        });
        #[expect(clippy::cast_possible_truncation, reason = "a lead is small")]
        let leads = [away_lead, home_lead].map(|lead| lead as i32);
        View {
            story: self.story(names, xg, shootout),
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
                dots,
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
            chances: model.map(|model| self.chances(&model, shootout)),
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

    /// Each side's xG through the match.
    fn xg(&self) -> Added {
        let mut totals = [0.0; 2];
        let mut lines = [(); 2].map(|()| vec![(0.0, 0.0)]);
        let mut misses = [const { Vec::new() }; 2];
        let mut scored = Vec::new();
        for shot in &self.shots {
            let (line, total) = (&mut lines[shot.side], &mut totals[shot.side]);
            line.push((shot.at, *total));
            *total += shot.xg;
            line.push((shot.at, *total));
            if shot.goal {
                scored.push(*total);
            } else {
                misses[shot.side].push((shot.at, *total));
            }
        }
        for (line, total) in lines.iter_mut().zip(totals) {
            line.push((self.end, total));
        }
        let mut scored = scored.into_iter();
        let after = self.goals.iter().map(|goal| {
            // An own goal isn't a shot, so it is on the line where it is halfway.
            let so_far = || {
                let shots = self.shots.iter().filter(|shot| shot.side == goal.side);
                let before = shots.filter(|shot| shot.at <= goal.middle());
                before.map(|shot| shot.xg).sum()
            };
            let known = goal.xg.and_then(|_| scored.next());
            known.unwrap_or_else(so_far)
        });
        Added {
            after: after.collect(),
            lines,
            misses,
            totals,
        }
    }

    /// Which goals' scores go below their marks on the chart of xG, because an earlier
    /// one is in the way above. `after` has the xG at each goal, and `highest` the top.
    fn scores_below(&self, after: &[f64], highest: f64) -> Vec<bool> {
        // A score's size on a phone, as a share of the chart.
        let size = [0.1, 0.08];
        let mut placed: Vec<(f64, f64, bool)> = Vec::new();
        for (goal, xg) in self.goals.iter().zip(after) {
            let (x, y) = (goal.middle() / self.end, xg / highest);
            let below = placed.iter().any(|(other_x, other_y, below)| {
                !below && (x - other_x).abs() < size[0] && (y - other_y).abs() < size[1]
            });
            placed.push((x, y, below));
        }
        placed.into_iter().map(|(_, _, below)| below).collect()
    }

    fn chances(&self, model: &Chances, shootout: Option<[u32; 2]>) -> ChancesView {
        // Each change in the chances, and the score then.
        let mut points: Vec<(f64, [u32; 2], [f64; 3])> = Vec::new();
        let mut from = 0.0;
        let mut score = [0, 0];
        let quiet = |points: &mut Vec<_>, from: f64, to: f64, score| {
            points.push((from, score, model.at(from, score)));
            let mut at = (from / STEP).floor().mul_add(STEP, STEP);
            while at < to {
                points.push((at, score, model.at(at, score)));
                at += STEP;
            }
            points.push((to, score, model.at(to, score)));
        };
        for goal in &self.goals {
            quiet(&mut points, from, goal.from, score);
            (from, score) = (goal.to, goal.score);
        }
        quiet(&mut points, from, self.end, score);
        points.push((self.end, shootout.unwrap_or(score), model.end));
        let shape = |top: &dyn Fn(&[f64; 3]) -> f64| {
            let height = |chances| place(1.0 - top(chances), 1.0);
            let mut shape = format!("-2,{} ", height(&points[0].2));
            for (at, _, chances) in &points {
                let _ = write!(shape, "{},{} ", self.x(*at), height(chances));
            }
            let _ = write!(shape, "102,{} 102,102 -2,102", height(&model.end));
            shape
        };
        let mut shapes = vec![shape(&|chances| chances[0])];
        if !model.advance {
            shapes.push(shape(&|chances| chances[0] + chances[1]));
        }
        let last = points.len() - 1;
        let mut readings: Vec<(String, _, String)> = Vec::new();
        for (place, (at, score, chances)) in points.iter().enumerate() {
            let time = match place {
                0 => "Kickoff".into(),
                place if place == last && shootout.is_some() => "Penalties".into(),
                place if place == last => "Full time".into(),
                // The same time as the end.
                place if place == last - 1 => continue,
                _ => self.time(*at),
            };
            let chances = model.texts(*chances).join("|");
            let text = format!("{}|{time}|{}–{}|{chances}", self.x(*at), score[0], score[1]);
            // Each minute is read once, and a goal's as the goal left it. The minutes played
            // and the match clock can differ, so this isn't only for the same place.
            match readings.last_mut().filter(|(before, ..)| *before == time) {
                Some((_, before, _)) if *before == score => {}
                Some(same) => *same = (time, score, text),
                None => readings.push((time, score, text)),
            }
        }
        let readings: Vec<_> = readings.into_iter().map(|(.., text)| text).collect();
        ChancesView {
            advance: model.advance,
            kickoff: model.texts(model.kickoff),
            shapes,
            readings: readings.join(";"),
        }
    }

    /// A time in minutes of the match clock, as a goal's is.
    fn time(&self, at: f64) -> String {
        // An own goal's time isn't one minute.
        let mut known = self.goals.iter().filter(|goal| goal.xg.is_some());
        #[expect(clippy::float_cmp, reason = "both are the same whole minute")]
        if let Some(goal) = known.find(|goal| goal.to == at) {
            return goal.time.clone();
        }
        let period = self.starts.iter().rposition(|start| *start <= at);
        let period = period.unwrap_or(0);
        let due = if period == 0 { 0 } else { ENDS[period - 1] };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a match is short, and at is not before the period's start"
        )]
        let played = (at - self.starts[period]) as u32;
        clock(due + played, ENDS[period])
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

    fn story(&self, names: [&str; 2], xg: Option<[f64; 2]>, shootout: Option<[u32; 2]>) -> String {
        let level = self.goals.iter().rposition(|goal| goal.margin() == 0.0);
        // The most that a side was behind by before it was last level.
        let recovered = |side: usize| {
            let behind = |score: [u32; 2]| score[1 - side].saturating_sub(score[side]);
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
        let Some(winner) = stage::winner(self.score, None) else {
            let when = level.map_or("", |at| self.goals[at].part.text());
            let mut story = match (recovered(0), recovered(1)) {
                (0, 0) => String::new(),
                (1.., 1..) => format!("Both teams led, and both came back to level{when}."),
                (home, away) => {
                    let to = if shootout.is_some() {
                        "draw level"
                    } else {
                        "draw"
                    };
                    let side = usize::from(away > 0);
                    format!("{} came {} to {to}{when}.", names[side], from(home + away))
                }
            };
            if let Some(winner) = stage::winner(self.score, shootout) {
                if !story.is_empty() {
                    story.push(' ');
                }
                let _ = write!(story, "{} won on penalties.", names[winner]);
            }
            return story;
        };
        let loser = 1 - winner;
        // The goal that put the winner ahead for good is the first after they were level.
        let when = if self.starts.len() > 2 {
            Part::ExtraTime
        } else {
            let winning = self.goals.get(level.map_or(0, |at| at + 1));
            winning.map_or(Part::Normal, |goal| goal.part)
        };
        let when = when.text();
        let lower_xg = xg.is_some_and(|xg| xg[loser] - xg[winner] >= LOWER_XG);
        let with = if lower_xg { " with the lower xG" } else { "" };
        let name = names[winner];
        match (recovered(winner), recovered(loser)) {
            // A side that was well behind, and lost after all.
            (0, down @ 2..) => {
                let lost = format!(
                    "{} came {} to level, but lost{when}.",
                    names[loser],
                    from(down)
                );
                if lower_xg {
                    format!("{lost} {name} won{with}.")
                } else {
                    lost
                }
            }
            (0, _) if when.is_empty() && !lower_xg => String::new(),
            (0, _) if when.is_empty() => format!("{name} won{with}."),
            (0, _) if lower_xg => format!("{name} won{when},{with}."),
            (0, _) => format!("{name} won{when}."),
            (down, _) => {
                let comma = if lower_xg { "," } else { "" };
                format!("{name} came {} to win{when}{comma}{with}.", from(down))
            }
        }
    }
}

/// xG added up through a match, home first.
struct Added {
    lines: [Line; 2],
    /// Where the lines are at each shot that wasn't a goal.
    misses: [Line; 2],
    /// The scoring side's at each goal.
    after: Vec<f64>,
    totals: [f64; 2],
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
    clock(shot.minute, ENDS[(shot.period.clamp(1, 4) - 1) as usize])
}

fn clock(minute: u32, end: u32) -> String {
    if minute < end {
        format!("{}′", minute + 1)
    } else {
        format!("{end}+{}′", minute - end + 1)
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
        let view = timeline.view(NAMES, None, None, None);
        assert_eq!(times(&view), ["45+2′", "46′", "90+4′"]);
        assert_eq!(view.story, "Home came from behind to win in stoppage time.");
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
        let view = timeline.view(NAMES, None, None, None);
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
                .view(NAMES, None, shootout, None)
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
    fn a_late_or_unlikely_win_has_a_story() {
        // The home side's shots at these minutes of the second half, all of them goals.
        let story = |minutes: &[u32], xg| {
            let taken: Vec<_> = (0..)
                .zip(minutes)
                .map(|(goals, &at)| ((0, 2, at, at, true), [goals, 0]))
                .collect();
            let score = [u32::try_from(taken.len()).unwrap(), 0];
            timeline(score, 98, &taken)
                .view(NAMES, Some(xg), None, None)
                .story
        };
        assert_eq!(story(&[60], [1.0, 1.2]), "");
        assert_eq!(story(&[60], [1.0, 1.25]), "Home won with the lower xG.");
        assert_eq!(story(&[90], [1.0, 1.0]), "Home won in stoppage time.");
        let both = "Home won in stoppage time, with the lower xG.";
        assert_eq!(story(&[91], [1.0, 2.0]), both);
        // Only the goal that won it counts.
        assert_eq!(story(&[60, 93], [1.0, 1.0]), "");

        let taken = [
            ((1, 1, 9, 9, true), [0, 0]),
            ((0, 1, 19, 19, true), [0, 1]),
            ((0, 3, 99, 104, true), [1, 1]),
        ];
        let extra = timeline([2, 1], 130, &taken);
        let view = extra.view(NAMES, Some([1.0, 2.0]), None, None);
        let story = "Home came from behind to win in extra time, with the lower xG.";
        assert_eq!(view.story, story);
    }

    #[test]
    fn the_chart_of_xg_has_every_shot() {
        let taken = [
            ((1, 1, 9, 9, true), [0, 0]),
            // In the same minute as another, which comes after it.
            ((0, 1, 17, 17, true), [0, 1]),
            ((0, 1, 17, 17, false), [1, 1]),
            ((0, 1, 22, 22, true), [1, 1]),
        ];
        let view = timeline([2, 1], 100, &taken).view(NAMES, None, None, None);
        // 0.25, 0.25, and 0.75 of 1.08, down from the top.
        let marks: Vec<_> = view.goals.iter().map(|goal| goal.xg_y.as_str()).collect();
        assert_eq!(marks, ["76.9", "76.9", "30.6"]);
        assert_eq!(view.xg.dots, ["M17,53.7h.01", ""]);
        let below: Vec<_> = view.goals.iter().map(|goal| goal.xg_below).collect();
        assert_eq!(below, [false, true, false]);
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
        let view = timeline.view(NAMES, None, None, Some(even(None)));
        let chances = view.chances.unwrap();
        assert!(!chances.advance);
        assert_eq!((chances.kickoff.len(), chances.shapes.len()), (3, 2));
        // The goal's reading has the chances that the table gives after it.
        let readings: Vec<_> = chances.readings.split(';').collect();
        let after = view.goals[0].chances.join("|");
        let goal = format!("{}|75′|1–0|{after}", view.goals[0].x);
        assert_eq!(readings.iter().filter(|at| at.contains("|75′|")).count(), 1);
        assert!(readings.contains(&goal.as_str()), "{readings:?}");
        assert!(readings[0].starts_with("0|Kickoff|0–0|"));
        assert_eq!(readings.last(), Some(&"100|Full time|1–0|100%|0%|0%"));
    }

    #[test]
    fn each_minute_is_read_once() {
        let shots = [
            ((1, 1, 0, 0, true), [0, 0]),
            // The match clock is a minute behind the minutes played, after the shot before.
            ((0, 1, 20, 20, false), [0, 1]),
            ((0, 1, 30, 31, true), [0, 1]),
        ];
        let timeline = timeline([1, 1], 95, &shots);
        let view = timeline.view(NAMES, None, None, Some(even(None)));
        let readings = view.chances.unwrap().readings;
        let readings: Vec<Vec<_>> = readings
            .split(';')
            .map(|reading| reading.split('|').take(3).collect())
            .collect();
        // A goal in the first minute leaves the kickoff as it was.
        assert_eq!(readings[0], ["0", "Kickoff", "0–0"]);
        assert_eq!(readings[1], ["0", "1′", "0–1"]);
        let at_goal = readings.iter().filter(|reading| reading[1] == "31′");
        let scores: Vec<_> = at_goal.map(|reading| reading[2]).collect();
        assert_eq!(scores, ["1–1"]);
    }

    #[test]
    fn no_chances_are_read_while_an_own_goal_is_uncertain() {
        let shots = [
            ((0, 1, 9, 9, false), [0, 0]),
            ((0, 1, 46, 46, false), [0, 1]),
            ((0, 2, 91, 94, false), [0, 1]),
        ];
        let timeline = timeline([0, 1], 100, &shots);
        let view = timeline.view(NAMES, None, None, Some(even(None)));
        assert_eq!(
            (view.goals[0].from.as_str(), view.goals[0].width.as_str()),
            ("9", "37")
        );
        let chances = view.chances.unwrap();
        let times: Vec<_> = chances.readings.split(';').collect();
        let between = |reading: &&&str| {
            let at: f64 = reading.split('|').next().unwrap().parse().unwrap();
            at > 9.0 && at < 46.0
        };
        assert_eq!(times.iter().filter(between).count(), 0);
        // Each half's stoppage time counts from its end.
        assert!(chances.readings.contains(";46|45+2′|0–1|"));
        assert!(
            chances.readings.contains(";48|46′|0–1|"),
            "{}",
            chances.readings
        );
        assert!(chances.readings.contains("|90+2′|0–1|"));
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
        let view = timeline.view(NAMES, None, Some([1, 3]), Some(even(Some(0.52))));
        let shootout = view.shootout.unwrap();
        assert_eq!(shootout.score, "1–3");
        assert_eq!(shootout.chances, ["0%", "100%"]);
        let chances = view.chances.unwrap();
        assert_eq!(chances.kickoff, ["52%", "48%"]);
        assert!(chances.readings.ends_with(";100|Penalties|1–3|0%|100%"));
    }
}
