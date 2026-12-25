//! The forecast models: how many goals each side of a match is expected to score,
//! from the season so far and the two regular seasons before.
//!
//! [`forecast`](crate::forecast) plays the season out from their answers.
//! docs/forecast-lab-guide.md explains each model. Changing what one answers needs a
//! new ID, because shared addresses name the model.
//!
//! Each `mul_add` rounds once, not twice. Writing one out changes the last digit of
//! answers, and so what the tests have recorded.

use crate::exp::exp;
use crate::schedule_load::{self, loads};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// A team's points a match so far.
    CurrentPace,
    /// The goals that teams scored and allowed.
    Results,
    /// Their xG instead.
    Xg,
    /// Their xG, with recent matches counting for more.
    RecentForm,
    /// Their xG, and how much recent matches weigh on each team.
    ScheduleLoad,
    /// The same, without teams' penalties.
    NonPenalty,
    /// Their xG and goals without penalties, starting from how they did last season.
    CarryOver,
    /// One rating for each team, from its margins in the same, that moves after every
    /// match and grows less certain between them.
    WeekToWeek,
}

impl Model {
    /// In the order that Forecast Lab lists them. [`Self::CarryOver`] and
    /// [`Self::WeekToWeek`] are only evaluated, so they aren't among them.
    pub const ALL: [Self; 6] = [
        Self::CurrentPace,
        Self::Results,
        Self::Xg,
        Self::RecentForm,
        Self::ScheduleLoad,
        Self::NonPenalty,
    ];
    /// The one that pages use unless a visitor picks another.
    pub const DEFAULT: Self = Self::ScheduleLoad;

    pub fn id(self) -> &'static str {
        match self {
            Self::CurrentPace => "current-pace-v1",
            Self::Results => "results-poisson-home-two-seasons-v1",
            Self::Xg => "xg-poisson-home-two-seasons-v1",
            Self::RecentForm => "xg-poisson-recent-form-v1",
            Self::ScheduleLoad => "xg-poisson-schedule-load-v1",
            Self::NonPenalty => "xg-poisson-npxg-strength-v1",
            Self::CarryOver => "xg-poisson-carry-over-v1",
            Self::WeekToWeek => "xg-poisson-week-to-week-v1",
        }
    }
}

/// A match of the season, finished or left to play.
#[derive(Clone, Copy, Debug)]
pub struct Match {
    /// By their places in a list. Home first, as every pair here is.
    pub teams: [usize; 2],
    /// In seconds.
    pub kickoff: i64,
    /// None if it's left to play.
    pub goals: Option<[i32; 2]>,
    /// None until it's known, which can be after the match.
    pub xg: Option<[f64; 2]>,
    /// The same without penalties. It can be missing when `xg` isn't.
    pub non_penalty_xg: Option<[f64; 2]>,
    /// Goals without penalties. It is missing whenever `non_penalty_xg` is.
    pub non_penalty_goals: Option<[f64; 2]>,
}

/// What home and away teams scored over some matches, in goals or xG.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Scored {
    pub matches: u32,
    pub total: [f64; 2],
}

/// The two regular seasons before.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Before {
    pub goals: Scored,
    pub xg: Scored,
    /// Empty unless every match with xG has it.
    pub non_penalty_xg: Scored,
    /// The same.
    pub non_penalty_goals: Scored,
    /// How each team did in the later of the two, from [`last_season`]. A team without
    /// one starts as average.
    pub last_season: Vec<Strength>,
    /// The rating that each finished it with, from [`last_ratings`]. A team without one
    /// starts as average.
    pub last_ratings: Vec<f64>,
}

/// The league's averages count as if there had been this many more matches, with
/// `TYPICAL` goals in each.
const LEAGUE_PRIOR: f64 = 20.0;
const TYPICAL: [f64; 2] = [1.5, 1.2];
/// Each team counts as having played this many more matches as an average team.
const TEAM_PRIOR: f64 = 8.0;
/// The points a match that an average team wins, and for how many matches of a team
/// that counts.
const TYPICAL_POINTS: f64 = 1.35;
const POINTS_PRIOR: f64 = 40.0;
/// A match this many hours before the last one counts for half as much.
const HALF_LIFE: f64 = 60.0 * 24.0;
/// For [`Model::CarryOver`] and [`Model::WeekToWeek`]: how much of a team's strength is
/// from its goals, and the rest from its xG.
const GOALS_SHARE: f64 = 0.2;
/// How many matches its start to the season counts for, and how many matches as an
/// average team count toward how it did last season.
const START_PRIOR: f64 = 6.0;
const LAST_SEASON_PRIOR: f64 = 4.0;
/// For [`Model::WeekToWeek`], in goals a match: how far a team's rating may be from the
/// truth when a season starts, how much further it may be a week later, and how far a
/// match's margin is from what the ratings say.
const START_DOUBT: f64 = 0.5;
const WEEKLY_DOUBT: f64 = 0.12;
const MARGIN_NOISE: f64 = 1.15;
/// How much of its rating a team keeps for the next season.
const RATING_KEPT: f64 = 0.5;
/// How much each goal between two ratings moves the log of the ratio between what the
/// two sides are expected to score.
const RATING_EDGE: f64 = 0.9;
const WEEK: f64 = 7.0 * 24.0 * 60.0 * 60.0;

const FEWEST_GOALS: f64 = 0.2;
const MOST_GOALS: f64 = 4.5;

/// A model that has learned from a season.
pub struct Fitted {
    /// What an average home team and away team score against each other.
    venue: [f64; 2],
    strengths: Strengths,
    /// On each side of each match, for the models that count it.
    loads: Option<Vec<[f64; 2]>>,
}

/// The factors behind one side's expected goals: `venue * attack * defense * load`,
/// bounded to the model's range.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Factors {
    pub venue: f64,
    pub attack: f64,
    pub defense: f64,
    pub load: f64,
    pub expected: f64,
    pub clamped: bool,
}

/// By team.
enum Strengths {
    /// Points a match, and the league's average.
    Points(Vec<f64>, f64),
    /// What each scores and allows, where 1 is average.
    Goals(Vec<Strength>),
}

/// What a team scores and allows, where 1 is average.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    attack: f64,
    defense: f64,
}

const AVERAGE: Strength = Strength {
    attack: 1.0,
    defense: 1.0,
};

/// One team's matches, as far as they count.
#[derive(Clone, Copy, Default)]
struct Totals {
    matches: f64,
    scored: f64,
    allowed: f64,
}

/// Teaches a model a season so far. The order of the matches can change only the last
/// digit of an answer.
pub fn fit(model: Model, teams: usize, matches: &[Match], before: &Before) -> Fitted {
    let goals = |m: &Match| m.goals.map(|goals| goals.map(f64::from));
    let xg = |m: &Match| m.goals.and(m.xg);
    let non_penalty_xg = |m: &Match| m.goals.and(m.non_penalty_xg);
    let evenly = |_: &Match| 1.0;
    let with_goals = |venue: [f64; 2], strengths| Fitted {
        venue,
        strengths: Strengths::Goals(strengths),
        loads: None,
    };
    match model {
        Model::CurrentPace => {
            let venue = averages(matches, goals, &Scored::default());
            let (points, average) = points_per_match(teams, matches);
            Fitted {
                venue,
                strengths: Strengths::Points(points, average),
                loads: None,
            }
        }
        Model::Results => {
            let venue = averages(matches, goals, &before.goals);
            with_goals(venue, strengths(teams, matches, goals, evenly, venue))
        }
        Model::Xg => {
            let venue = averages(matches, xg, &before.xg);
            with_goals(venue, strengths(teams, matches, xg, evenly, venue))
        }
        Model::RecentForm => {
            let venue = averages(matches, xg, &before.xg);
            let finished = matches.iter().filter(|m| m.goals.is_some());
            let last = finished.map(|m| m.kickoff).max().unwrap_or_default();
            let weight = |m: &Match| recency(last - m.kickoff);
            with_goals(venue, strengths(teams, matches, xg, weight, venue))
        }
        Model::ScheduleLoad => Fitted {
            loads: Some(match_loads(matches)),
            ..fit(Model::Xg, teams, matches, before)
        },
        Model::NonPenalty => {
            // Teams are compared without penalties, but matches still have them.
            let venue = averages(matches, xg, &before.xg);
            let compared = averages(matches, non_penalty_xg, &before.non_penalty_xg);
            let strengths = strengths(teams, matches, non_penalty_xg, evenly, compared);
            Fitted {
                loads: Some(match_loads(matches)),
                ..with_goals(venue, strengths)
            }
        }
        Model::CarryOver => {
            let average = |scored: fn(&Match) -> Option<[f64; 2]>, before| {
                let [home, away] = averages(matches, scored, before);
                f64::midpoint(home, away)
            };
            let compared = [
                average(finished_non_penalty_xg, &before.non_penalty_xg),
                average(finished_non_penalty_goals, &before.non_penalty_goals),
            ];
            let played = totals(teams, matches, |m| form(m, compared), evenly);
            // Half of last season's edge is gone by the next, so take the square root.
            let start = |team: usize| {
                let last = before.last_season.get(team).unwrap_or(&AVERAGE);
                [last.attack, last.defense].map(f64::sqrt)
            };
            let strength = |(team, played): (usize, &Totals)| {
                let [attack, defense] = start(team);
                let matches = played.matches + START_PRIOR;
                Strength {
                    attack: START_PRIOR.mul_add(attack, played.scored) / matches,
                    defense: START_PRIOR.mul_add(defense, played.allowed) / matches,
                }
            };
            Fitted {
                loads: Some(match_loads(matches)),
                ..with_goals(
                    averages(matches, xg, &before.xg),
                    played.iter().enumerate().map(strength).collect(),
                )
            }
        }
        Model::WeekToWeek => {
            let kept = |team| RATING_KEPT * before.last_ratings.get(team).unwrap_or(&0.0);
            let ratings = ratings((0..teams).map(kept).collect(), matches);
            let strength = |rating: f64| {
                let edge = RATING_EDGE * rating / 2.0;
                Strength {
                    attack: exp(edge),
                    defense: exp(-edge),
                }
            };
            Fitted {
                loads: Some(match_loads(matches)),
                ..with_goals(
                    averages(matches, xg, &before.xg),
                    ratings.into_iter().map(strength).collect(),
                )
            }
        }
    }
}

/// Each team's rating after the matches so far: how many more goals a match it is worth
/// than an average team. This is a Kalman filter.
fn ratings(mut ratings: Vec<f64>, matches: &[Match]) -> Vec<f64> {
    let teams = ratings.len();
    // How unsure each rating is, and how much each pair is wrong together.
    let mut doubt = vec![vec![0.0; teams]; teams];
    for (team, row) in doubt.iter_mut().enumerate() {
        row[team] = START_DOUBT * START_DOUBT;
    }
    let mut played: Vec<_> = matches
        .iter()
        .filter_map(|m| Some((m.kickoff, m.teams, margin(m)?)))
        .collect();
    played.sort_by_key(|&(kickoff, teams, _)| (kickoff, teams));
    let mut last = played.first().map_or(0, |(kickoff, ..)| *kickoff);
    for (kickoff, [home, away], margin) in played {
        #[expect(clippy::cast_precision_loss, reason = "a season is short")]
        let weeks = (kickoff - last) as f64 / WEEK;
        last = kickoff;
        for (team, row) in doubt.iter_mut().enumerate() {
            row[team] += WEEKLY_DOUBT * WEEKLY_DOUBT * weeks;
        }
        let shared: Vec<_> = doubt.iter().map(|row| row[home] - row[away]).collect();
        let spread = shared[home] - shared[away] + MARGIN_NOISE * MARGIN_NOISE;
        let surprise = margin - (TYPICAL[0] - TYPICAL[1]) - (ratings[home] - ratings[away]);
        for (team, row) in doubt.iter_mut().enumerate() {
            ratings[team] += shared[team] / spread * surprise;
            for (other, doubt) in row.iter_mut().enumerate() {
                *doubt -= shared[team] * shared[other] / spread;
            }
        }
    }
    ratings
}

/// The home side's margin in a finished match, in xG and goals without penalties.
fn margin(m: &Match) -> Option<f64> {
    let [home_xg, away_xg] = finished_non_penalty_xg(m)?;
    let [home_goals, away_goals] = finished_non_penalty_goals(m)?;
    Some((1.0 - GOALS_SHARE) * (home_xg - away_xg) + GOALS_SHARE * (home_goals - away_goals))
}

/// The rating that each team finished a season with, for [`Before::last_ratings`].
pub fn last_ratings(teams: usize, matches: &[Match]) -> Vec<f64> {
    ratings(vec![0.0; teams], matches)
}

fn finished_non_penalty_xg(m: &Match) -> Option<[f64; 2]> {
    m.goals.and(m.non_penalty_xg)
}

fn finished_non_penalty_goals(m: &Match) -> Option<[f64; 2]> {
    m.goals.and(m.non_penalty_goals)
}

/// What each side did in a finished match, in xG and goals without penalties, where 1 is
/// the average of `[xG, goals]`.
fn form(m: &Match, [average_xg, average_goals]: [f64; 2]) -> Option<[f64; 2]> {
    let xg = finished_non_penalty_xg(m)?;
    let goals = finished_non_penalty_goals(m)?;
    let compared = |side: usize| {
        (1.0 - GOALS_SHARE) * xg[side] / average_xg + GOALS_SHARE * goals[side] / average_goals
    };
    Some([compared(0), compared(1)])
}

/// How each team did in a season, for [`Before::last_season`].
pub fn last_season(teams: usize, matches: &[Match]) -> Vec<Strength> {
    let average = |scored: fn(&Match) -> Option<[f64; 2]>| {
        let (mut sides, mut total) = (0.0, 0.0);
        for [home, away] in matches.iter().filter_map(scored) {
            sides += 2.0;
            total += home + away;
        }
        if total > 0.0 { total / sides } else { 1.0 }
    };
    let averages = [
        average(finished_non_penalty_xg),
        average(finished_non_penalty_goals),
    ];
    let totals = totals(teams, matches, |m| form(m, averages), |_| 1.0);
    let strength = |team: &Totals| {
        let matches = team.matches + LAST_SEASON_PRIOR;
        Strength {
            attack: (team.scored + LAST_SEASON_PRIOR) / matches,
            defense: (team.allowed + LAST_SEASON_PRIOR) / matches,
        }
    };
    totals.iter().map(strength).collect()
}

/// The simplest forecast, which model evaluation measures the others against: each
/// team keeps up its points a match, and home and away teams score alike.
pub fn fit_straight_line(teams: usize, matches: &[Match]) -> Fitted {
    let goals = |m: &Match| m.goals.map(|goals| goals.map(f64::from));
    let mut played = LEAGUE_PRIOR;
    let mut scored = LEAGUE_PRIOR * (TYPICAL[0] + TYPICAL[1]);
    for [home, away] in matches.iter().filter_map(goals) {
        played += 1.0;
        scored += home + away;
    }
    let (points, average) = points_per_match(teams, matches);
    Fitted {
        venue: [scored / (2.0 * played); 2],
        strengths: Strengths::Points(points, average),
        loads: None,
    }
}

impl Fitted {
    /// The goals expected in a match, by its place in the list that the model learned
    /// from.
    pub fn expected(&self, at: usize, teams: [usize; 2]) -> [f64; 2] {
        let Some(loads) = &self.loads else {
            return self.expected_rested(teams);
        };
        let [home, away] = loads[at];
        let edge = (away - home) / 2.0;
        let [for_home, for_away] = self.unbounded(teams);
        [for_home * exp(edge), for_away * exp(-edge)].map(bounded)
    }

    /// The goals expected if these teams met, whatever their recent matches. It's for
    /// the playoffs, whose kickoffs aren't known ahead of time.
    pub fn expected_rested(&self, teams: [usize; 2]) -> [f64; 2] {
        self.unbounded(teams).map(bounded)
    }

    /// The factors behind each side's expected goals in a match, by its place in the
    /// list that the model learned from. None for [`Model::CurrentPace`], which has
    /// no attack and defense factors.
    pub fn factors(&self, at: usize, [home, away]: [usize; 2]) -> Option<[Factors; 2]> {
        let Strengths::Goals(teams) = &self.strengths else {
            return None;
        };
        let load = match &self.loads {
            Some(loads) => {
                let [home_load, away_load] = loads[at];
                let edge = (away_load - home_load) / 2.0;
                [exp(edge), exp(-edge)]
            }
            None => [1.0, 1.0],
        };
        Some([
            rate_factors(
                self.venue[0],
                teams[home].attack,
                teams[away].defense,
                load[0],
            ),
            rate_factors(
                self.venue[1],
                teams[away].attack,
                teams[home].defense,
                load[1],
            ),
        ])
    }

    /// The factors behind each side's expected goals in a playoff match, with no
    /// schedule load. A neutral match averages the two ways of choosing a home team.
    #[expect(
        clippy::manual_midpoint,
        reason = "`midpoint` gives another last digit for the tiniest numbers"
    )]
    pub fn playoff_factors(&self, [home, away]: [usize; 2], neutral: bool) -> Option<[Factors; 2]> {
        let Strengths::Goals(teams) = &self.strengths else {
            return None;
        };
        if !neutral {
            return Some([
                rate_factors(self.venue[0], teams[home].attack, teams[away].defense, 1.0),
                rate_factors(self.venue[1], teams[away].attack, teams[home].defense, 1.0),
            ]);
        }
        let venue = (self.venue[0] + self.venue[1]) / 2.0;
        let side = |attack: f64, defense: f64| {
            let as_home = self.venue[0] * attack * defense;
            let as_away = self.venue[1] * attack * defense;
            let clamped_home = bounded(as_home);
            let clamped_away = bounded(as_away);
            Factors {
                venue,
                attack,
                defense,
                load: 1.0,
                expected: (clamped_home + clamped_away) / 2.0,
                clamped: is_clamped(as_home) || is_clamped(as_away),
            }
        };
        Some([
            side(teams[home].attack, teams[away].defense),
            side(teams[away].attack, teams[home].defense),
        ])
    }

    fn unbounded(&self, [home, away]: [usize; 2]) -> [f64; 2] {
        let [at_home, on_the_road] = self.venue;
        match &self.strengths {
            Strengths::Points(teams, average) => [
                at_home * teams[home] / average,
                on_the_road * teams[away] / average,
            ],
            Strengths::Goals(teams) => [
                at_home * teams[home].attack * teams[away].defense,
                on_the_road * teams[away].attack * teams[home].defense,
            ],
        }
    }

    /// Each home team's chance to advance against each away team, as
    /// [`BracketRequest::advance`](crate::forecast::BracketRequest::advance) has it.
    pub fn advance(&self, teams: usize) -> Vec<Vec<f64>> {
        let chance = |home, away| {
            if home == away {
                return 0.0;
            }
            outcomes(self.expected_rested([home, away])).home_advances()
        };
        let row = |home| (0..teams).map(|away| chance(home, away)).collect();
        (0..teams).map(row).collect()
    }
}

/// The chance of each result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcomes {
    pub home_win: f64,
    pub draw: f64,
    pub away_win: f64,
}

/// The chance of each result when the two sides are expected to score this much.
pub fn outcomes(expected: [f64; 2]) -> Outcomes {
    outcomes_from([0, 0], expected)
}

/// The same for a match that has begun, given the score and what the two sides are
/// expected to score in the time left.
pub fn outcomes_from(score: [usize; 2], expected: [f64; 2]) -> Outcomes {
    let [home, away] = expected.map(goal_chances);
    let [mut home_win, mut draw, mut away_win] = [0.0_f64; 3];
    for (for_home, home_chance) in home.iter().enumerate() {
        for (for_away, away_chance) in away.iter().enumerate() {
            let sum = match (score[0] + for_home).cmp(&(score[1] + for_away)) {
                std::cmp::Ordering::Greater => &mut home_win,
                std::cmp::Ordering::Equal => &mut draw,
                std::cmp::Ordering::Less => &mut away_win,
            };
            *sum = home_chance.mul_add(*away_chance, *sum);
        }
    }
    // The rarest scores are left out.
    let total = home_win + draw + away_win;
    Outcomes {
        home_win: home_win / total,
        draw: draw / total,
        away_win: away_win / total,
    }
}

impl Outcomes {
    /// The home team's chance to go on from a playoff match. After a draw, that is in
    /// proportion to each team's chance to win.
    pub fn home_advances(&self) -> f64 {
        let share = self.home_win / (self.home_win + self.away_win);
        self.draw.mul_add(share, self.home_win).min(1.0)
    }
}

/// The chance of 0 goals, 1 goal, and so on, until the rest hardly matter.
fn goal_chances(expected: f64) -> Vec<f64> {
    let mut chance = exp(-expected);
    let mut sum = chance;
    let mut chances = vec![chance];
    for goals in 1..=100 {
        chance = chance * expected / f64::from(goals);
        chances.push(chance);
        sum += chance;
        if 1.0 - sum < 1e-12 {
            break;
        }
    }
    chances
}

fn bounded(goals: f64) -> f64 {
    goals.clamp(FEWEST_GOALS, MOST_GOALS)
}

fn is_clamped(goals: f64) -> bool {
    !(FEWEST_GOALS..=MOST_GOALS).contains(&goals)
}

fn rate_factors(venue: f64, attack: f64, defense: f64, load: f64) -> Factors {
    let product = venue * attack * defense * load;
    Factors {
        venue,
        attack,
        defense,
        load,
        expected: bounded(product),
        clamped: is_clamped(product),
    }
}

/// What home teams and away teams scored a match, in this season and before.
fn averages(
    matches: &[Match],
    scored: impl Fn(&Match) -> Option<[f64; 2]>,
    before: &Scored,
) -> [f64; 2] {
    let mut sum = *before;
    for [home, away] in matches.iter().filter_map(scored) {
        sum.matches += 1;
        sum.total[0] += home;
        sum.total[1] += away;
    }
    let matches = f64::from(sum.matches) + LEAGUE_PRIOR;
    [0, 1].map(|side| (sum.total[side] + LEAGUE_PRIOR * TYPICAL[side]) / matches)
}

/// How each team compares with the league's average, which comes from `averages`.
fn strengths(
    teams: usize,
    matches: &[Match],
    scored: impl Fn(&Match) -> Option<[f64; 2]>,
    weight: impl Fn(&Match) -> f64,
    averages: [f64; 2],
) -> Vec<Strength> {
    let average = f64::midpoint(averages[0], averages[1]);
    let compared = |total: f64, matches: f64| {
        TEAM_PRIOR.mul_add(average, total) / (matches + TEAM_PRIOR) / average
    };
    let strength = |team: &Totals| Strength {
        attack: compared(team.scored, team.matches),
        defense: compared(team.allowed, team.matches),
    };
    let totals = totals(teams, matches, scored, weight);
    totals.iter().map(strength).collect()
}

/// What each team scored and allowed.
fn totals(
    teams: usize,
    matches: &[Match],
    scored: impl Fn(&Match) -> Option<[f64; 2]>,
    weight: impl Fn(&Match) -> f64,
) -> Vec<Totals> {
    let mut totals = vec![Totals::default(); teams];
    for m in matches {
        let Some(scored) = scored(m) else { continue };
        let weight = weight(m);
        for side in [0, 1] {
            let team = &mut totals[m.teams[side]];
            team.matches += weight;
            team.scored = weight.mul_add(scored[side], team.scored);
            team.allowed = weight.mul_add(scored[1 - side], team.allowed);
        }
    }
    totals
}

/// Each team's points a match, and the league's average.
fn points_per_match(teams: usize, matches: &[Match]) -> (Vec<f64>, f64) {
    let mut totals = vec![(0.0, 0.0); teams];
    for m in matches {
        let Some([home, away]) = m.goals else {
            continue;
        };
        let points = match home.cmp(&away) {
            std::cmp::Ordering::Greater => [3.0, 0.0],
            std::cmp::Ordering::Equal => [1.0, 1.0],
            std::cmp::Ordering::Less => [0.0, 3.0],
        };
        for (team, points) in m.teams.into_iter().zip(points) {
            totals[team].0 += points;
            totals[team].1 += 1.0;
        }
    }
    let points: f64 = totals.iter().map(|(points, _)| points).sum();
    let played: f64 = totals.iter().map(|(_, played)| played).sum();
    let average = (points + POINTS_PRIOR * TYPICAL_POINTS) / (played + POINTS_PRIOR);
    let per_match = |(points, played): &(f64, f64)| {
        TEAM_PRIOR.mul_add(average, *points) / (played + TEAM_PRIOR)
    };
    (totals.iter().map(per_match).collect(), average)
}

/// How much a match counts toward form, when it was this many seconds before the last.
fn recency(age: i64) -> f64 {
    // A season is short, so the seconds fit.
    let hours = f64::from((age / 3600) as i32) + f64::from((age % 3600) as i32) / 3600.0;
    exp(-std::f64::consts::LN_2 * hours / HALF_LIFE)
}

fn match_loads(matches: &[Match]) -> Vec<[f64; 2]> {
    let mut order: Vec<_> = (0..matches.len()).collect();
    order.sort_by_key(|&at| matches[at].kickoff);
    let fixture = |&at: &usize| schedule_load::Fixture {
        teams: matches[at].teams,
        kickoff: matches[at].kickoff,
    };
    let sorted = loads(&order.iter().map(fixture).collect::<Vec<_>>());
    let mut each = vec![[0.0; 2]; matches.len()];
    for (at, load) in order.into_iter().zip(sorted) {
        each[at] = load;
    }
    each
}

/// What one side of a finished match faced: the factors that turn its values into
/// what they would have been against an average opponent at a neutral stadium,
/// with even rest. Divide what it scored by `scored`, and what it allowed by
/// `allowed`. `expected_points` is what an average team would expect in its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpponentFactors {
    pub scored: f64,
    pub allowed: f64,
    pub expected_points: f64,
}

/// The factors of every finished match in a season, for Explore.
#[derive(Debug, PartialEq)]
pub struct Opponents {
    /// By match, home side first. None for a match that isn't finished.
    pub factors: Vec<Option<[OpponentFactors; 2]>>,
    /// An average team's expected points in the season's average match.
    pub average_points: f64,
    /// The finished matches with xG, which alone rate the teams.
    pub xg_matches: usize,
    pub finished: usize,
}

/// How hard each opponent was: [`Model::ScheduleLoad`] applied to each
/// finished match, with an average team in place of the one being judged. Each team
/// is rated on every other finished match of the season, in hindsight, so a match
/// never sets its own baseline. The factors are then scaled so that each kind
/// averages 1 over the season, which makes the average opponent this season's.
/// None if no match has xG, or one has xG that can't be right.
pub fn opponents(teams: usize, matches: &[Match], before: &Scored) -> Option<Opponents> {
    let finished = |m: &Match| m.goals.is_some();
    let xg = |m: &Match| m.xg.filter(|_| finished(m));
    let valid = |value: f64| value.is_finite() && value >= 0.0;
    if matches
        .iter()
        .filter_map(xg)
        .flatten()
        .any(|value| !valid(value))
    {
        return None;
    }
    let mut sum = *before;
    let mut totals = vec![Totals::default(); teams];
    for m in matches {
        let Some(xg) = xg(m) else { continue };
        sum.matches += 1;
        for side in [0, 1] {
            sum.total[side] += xg[side];
            let team = &mut totals[m.teams[side]];
            team.matches += 1.0;
            team.scored += xg[side];
            team.allowed += xg[1 - side];
        }
    }
    let xg_matches = matches.iter().filter_map(xg).count();
    if xg_matches == 0 {
        return None;
    }
    let loads = match_loads(matches);
    let mut factors: Vec<_> = matches
        .iter()
        .zip(&loads)
        .map(|(m, load)| finished(m).then(|| match_opponents(m, xg(m), *load, &totals, &sum)))
        .collect();
    let (mut scored, mut allowed, mut points) = (0.0, 0.0, 0.0);
    let each = factors.iter().flatten();
    for [home, away] in each.clone() {
        scored += home.scored + away.scored;
        allowed += home.allowed + away.allowed;
        points += home.expected_points + away.expected_points;
    }
    #[expect(clippy::cast_precision_loss, reason = "a season is short")]
    let appearances = (2 * each.count()) as f64;
    let (scored, allowed) = (scored / appearances, allowed / appearances);
    for pair in factors.iter_mut().flatten() {
        for side in pair {
            side.scored /= scored;
            side.allowed /= allowed;
        }
    }
    Some(Opponents {
        factors,
        average_points: points / appearances,
        xg_matches,
        finished: matches.iter().filter(|m| finished(m)).count(),
    })
}

/// Both sides' factors in one finished match, with the match left out of the
/// ratings.
fn match_opponents(
    m: &Match,
    xg: Option<[f64; 2]>,
    [home_load, away_load]: [f64; 2],
    totals: &[Totals],
    sum: &Scored,
) -> [OpponentFactors; 2] {
    let [mut home, mut away] = m.teams.map(|team| totals[team]);
    let mut sum = *sum;
    if let Some(xg) = xg {
        for (team, side) in [(&mut home, 0), (&mut away, 1)] {
            team.matches -= 1.0;
            team.scored -= xg[side];
            team.allowed -= xg[1 - side];
        }
        sum.matches -= 1;
        sum.total[0] -= xg[0];
        sum.total[1] -= xg[1];
    }
    let matches = f64::from(sum.matches) + LEAGUE_PRIOR;
    let [home_rate, away_rate] =
        [0, 1].map(|side| (sum.total[side] + LEAGUE_PRIOR * TYPICAL[side]) / matches);
    let league = f64::midpoint(home_rate, away_rate);
    let strength = |total: f64, matches: f64| {
        TEAM_PRIOR.mul_add(league, total) / (matches + TEAM_PRIOR) / league
    };
    let [home_attack, home_defense] =
        [home.scored, home.allowed].map(|t| strength(t, home.matches));
    let [away_attack, away_defense] =
        [away.scored, away.allowed].map(|t| strength(t, away.matches));
    let shift = exp((away_load - home_load) / 2.0);
    let side = |scored: f64, allowed: f64| {
        let (scored, allowed) = (bounded(scored), bounded(allowed));
        let chances = outcomes([scored, allowed]);
        OpponentFactors {
            scored: scored / league,
            allowed: allowed / league,
            expected_points: 3.0_f64.mul_add(chances.home_win, chances.draw),
        }
    };
    [
        side(
            home_rate * away_defense * shift,
            away_rate * away_attack / shift,
        ),
        side(
            away_rate * home_defense / shift,
            home_rate * home_attack * shift,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60;

    fn left(day: i64, teams: [usize; 2]) -> Match {
        Match {
            teams,
            kickoff: day * DAY,
            goals: None,
            xg: None,
            non_penalty_xg: None,
            non_penalty_goals: None,
        }
    }

    fn played(day: i64, teams: [usize; 2], goals: [i32; 2], xg: [f64; 2]) -> Match {
        Match {
            goals: Some(goals),
            xg: Some(xg),
            non_penalty_xg: Some(xg),
            non_penalty_goals: Some(goals.map(f64::from)),
            ..left(day, teams)
        }
    }

    /// The goals expected in the last of the matches, between four teams.
    fn last(model: Model, matches: &[Match], before: &Before) -> [f64; 2] {
        let fitted = fit(model, 4, matches, before);
        fitted.expected(matches.len() - 1, matches[matches.len() - 1].teams)
    }

    fn close(found: [f64; 2], expected: [f64; 2]) {
        let apart = |side: usize| (found[side] - expected[side]).abs();
        assert!(
            apart(0) < 1e-12 && apart(1) < 1e-12,
            "{found:?}, not {expected:?}"
        );
    }

    #[test]
    fn a_match_that_has_begun_keeps_its_score() {
        let over = outcomes_from([2, 1], [0.0, 0.0]);
        assert_eq!([over.home_win, over.draw, over.away_win], [1.0, 0.0, 0.0]);
        // One goal more for the home side alone would be a draw.
        let behind = outcomes_from([0, 1], [0.5, 0.0]);
        let none = (-0.5_f64).exp();
        assert!((behind.away_win - none).abs() < 1e-9);
        assert!((behind.draw - 0.5 * none).abs() < 1e-9);
    }

    #[test]
    fn every_team_is_average_before_the_season() {
        for model in Model::ALL {
            let expected = last(model, &[left(0, [0, 1])], &Before::default());
            close(expected, TYPICAL);
        }
    }

    #[test]
    fn earlier_seasons_set_what_home_and_away_teams_score() {
        let scored = |home, away| Scored {
            matches: 20,
            total: [home, away],
        };
        let before = Before {
            goals: scored(50.0, 16.0),
            xg: scored(40.0, 20.0),
            non_penalty_xg: scored(30.0, 10.0),
            non_penalty_goals: scored(45.0, 14.0),
            ..Before::default()
        };
        let fixture = [left(0, [0, 1])];
        for (model, expected) in [
            (Model::CurrentPace, TYPICAL),
            (Model::Results, [2.0, 1.0]),
            (Model::Xg, [1.75, 1.1]),
            (Model::RecentForm, [1.75, 1.1]),
            (Model::ScheduleLoad, [1.75, 1.1]),
            // Its scores have penalties, though its teams are rated without them.
            (Model::NonPenalty, [1.75, 1.1]),
            (Model::CarryOver, [1.75, 1.1]),
            (Model::WeekToWeek, [1.75, 1.1]),
        ] {
            close(last(model, &fixture, &before), expected);
        }
    }

    #[test]
    fn a_team_is_compared_with_the_league() {
        // The home team scored 4 and the away team 0, then both play new teams.
        let matches = [
            played(0, [0, 1], [4, 0], [1.0, 1.0]),
            left(20, [0, 2]),
            left(20, [2, 1]),
        ];
        let fitted = fit(Model::Results, 4, &matches, &Before::default());
        let [home, away] = [34.0 / 21.0, 24.0 / 21.0];
        let average = f64::midpoint(home, away);
        let attack = (4.0 + 8.0 * average) / 9.0 / average;
        let defense = 8.0 / 9.0;
        close(fitted.expected(1, [0, 2]), [home * attack, away * defense]);
        close(fitted.expected(2, [2, 1]), [home * attack, away * defense]);

        let paced = fit(Model::CurrentPace, 4, &matches, &Before::default());
        let average = 57.0 / 42.0;
        let pace = (3.0 + 8.0 * average) / 9.0 / average;
        close(paced.expected(1, [0, 2]), [home * pace, away]);
    }

    #[test]
    fn xg_that_is_missing_counts_for_nothing() {
        let no_xg = Match {
            xg: None,
            non_penalty_xg: None,
            ..played(0, [0, 1], [4, 0], [0.0; 2])
        };
        let no_split = Match {
            non_penalty_xg: None,
            ..played(0, [0, 1], [4, 0], [3.0, 0.5])
        };
        let fixture = left(20, [0, 1]);
        let expected = |model, first| last(model, &[first, fixture], &Before::default());
        for model in Model::ALL {
            let is_typical = model != Model::CurrentPace && model != Model::Results;
            let apart = (expected(model, no_xg)[0] - TYPICAL[0]).abs();
            assert_eq!(apart < 1e-12, is_typical, "{model:?}");
        }
        // The league's average counts the match, but the teams stay average.
        close(
            expected(Model::NonPenalty, no_split),
            [33.0 / 21.0, 24.5 / 21.0],
        );
    }

    #[test]
    #[allow(clippy::float_cmp, reason = "it is the last match")]
    fn a_match_counts_for_half_as_much_after_sixty_days() {
        assert_eq!(recency(0), 1.0);
        for (days, weight) in [(60, 0.5), (120, 0.25)] {
            assert!((recency(days * DAY) - weight).abs() < 1e-12);
        }
        assert!((recency(90 * 60) - 0.5_f64.powf(1.5 / HALF_LIFE)).abs() < 1e-12);
    }

    #[test]
    fn recent_matches_count_against_a_team_but_not_in_the_playoffs() {
        let matches = [left(0, [0, 2]), left(3, [0, 3]), left(6, [0, 1])];
        let fitted = fit(Model::ScheduleLoad, 4, &matches, &Before::default());
        let edge = f64::midpoint(0.04, 0.075);
        let expected = [1.5 * (-edge).exp(), 1.2 * edge.exp()];
        close(fitted.expected(2, [0, 1]), expected);
        close(fitted.expected_rested([0, 1]), TYPICAL);
    }

    #[test]
    fn a_match_has_the_same_load_wherever_it_is_listed() {
        let mut matches = [left(0, [0, 2]), left(3, [0, 3]), left(6, [0, 1])];
        let expected = last(Model::ScheduleLoad, &matches, &Before::default());
        matches.swap(0, 1);
        let found = last(Model::ScheduleLoad, &matches, &Before::default());
        close(found, expected);
        assert!(expected[0] < TYPICAL[0]);
    }

    #[test]
    fn a_team_starts_from_half_of_its_edge_last_season() {
        // The home team scored 2 and 2 xG a match against 0.5 and 0.5, twice.
        let last = [
            played(0, [0, 1], [2, 0], [2.0, 0.5]),
            played(9, [0, 1], [1, 0], [2.0, 0.5]),
            left(18, [0, 1]),
        ];
        let strengths = last_season(3, &last);
        // The average is 1.25 xG and 0.75 goals.
        let good: f64 = 2.0 * (0.8 * 2.0 / 1.25) + 0.2 * 3.0 / 0.75;
        let poor: f64 = 2.0 * (0.8 * 0.5 / 1.25);
        let [good, poor] = [good, poor].map(|form| (form + 4.0) / 6.0);
        let expected = Strength {
            attack: good,
            defense: poor,
        };
        for (found, expected) in [
            (strengths[0].attack, expected.attack),
            (strengths[0].defense, expected.defense),
            (strengths[1].attack, expected.defense),
            (strengths[1].defense, expected.attack),
        ] {
            assert!((found - expected).abs() < 1e-12, "{found}, not {expected}");
        }
        assert_eq!(strengths[2], AVERAGE);

        let before = Before {
            last_season: strengths,
            ..Before::default()
        };
        close(
            last_of(&[left(0, [0, 2])], &before),
            [TYPICAL[0] * good.sqrt(), TYPICAL[1] * poor.sqrt()],
        );
        // A team that isn't listed is average.
        close(last_of(&[left(0, [2, 3])], &before), TYPICAL);
        // This season then counts for more and more.
        let strong = |matches: i64| {
            let first = (0..matches).map(|nth| played(9 * nth, [2, 3], [3, 0], [3.0, 0.0]));
            let matches: Vec<_> = first.chain([left(900, [2, 3])]).collect();
            last_of(&matches, &before)[0]
        };
        assert!(strong(1) < strong(4) && strong(4) < strong(9));
    }

    fn last_of(matches: &[Match], before: &Before) -> [f64; 2] {
        last(Model::CarryOver, matches, before)
    }

    #[test]
    fn a_rating_moves_with_each_margin() {
        // The home team is a goal better than expected, by 0.8 * 1.3 + 0.2 * 1.3.
        let first = played(0, [0, 1], [0, 0], [1.3, 0.0]);
        let first = Match {
            non_penalty_goals: Some([1.3, 0.0]),
            ..first
        };
        let found = last_ratings(3, &[first]);
        let moved = 0.25 / (0.5 + 1.15 * 1.15);
        for (found, expected) in found.iter().zip([moved, -moved, 0.0]) {
            assert!((found - expected).abs() < 1e-12, "{found}, not {expected}");
        }
        // After a long wait, the same surprise moves it further.
        let again = |days| {
            let level = played(days, [0, 2], [0, 0], [0.3, 0.0]);
            let level = Match {
                non_penalty_goals: Some([0.3, 0.0]),
                ..level
            };
            moved - last_ratings(3, &[level, first])[0]
        };
        assert!(again(70) > again(7) && again(7) > 0.0);

        // Half of it is left next season.
        let before = Before {
            last_ratings: found,
            ..Before::default()
        };
        let edge = 0.9 * 0.5 * moved / 2.0;
        let start = last(Model::WeekToWeek, &[left(0, [0, 2])], &before);
        close(start, [TYPICAL[0] * edge.exp(), TYPICAL[1] * (-edge).exp()]);
    }

    #[test]
    fn a_straight_line_ignores_who_is_at_home() {
        let matches = [
            played(0, [0, 1], [4, 0], [1.0, 1.0]),
            left(20, [0, 2]),
            left(20, [2, 0]),
        ];
        let fitted = fit_straight_line(4, &matches);
        let rate = 58.0 / 42.0;
        let average = 57.0 / 42.0;
        let pace = (3.0 + 8.0 * average) / 9.0 / average;
        close(fitted.expected(1, [0, 2]), [rate * pace, rate]);
        close(fitted.expected(2, [2, 0]), [rate, rate * pace]);
    }

    #[test]
    fn expected_goals_stay_within_bounds() {
        let rout = |nth: i32| played(i64::from(10 * nth), [0, 1], [40, 0], [40.0, 0.0]);
        let mut matches: Vec<_> = (0..10).map(rout).collect();
        matches.push(left(100, [0, 1]));
        for model in Model::ALL {
            let [home, away] = last(model, &matches, &Before::default());
            assert!(home <= MOST_GOALS && away >= FEWEST_GOALS, "{model:?}");
        }
        close(
            last(Model::Xg, &matches, &Before::default()),
            [MOST_GOALS, FEWEST_GOALS],
        );
    }

    #[test]
    fn a_draw_is_shared_by_who_is_likelier_to_win() {
        let even = outcomes([1.3, 1.3]);
        assert!((even.home_win - even.away_win).abs() < 1e-12);
        assert!((even.home_advances() - 0.5).abs() < 1e-12);

        let found = outcomes([2.0, 1.0]);
        let total = found.home_win + found.draw + found.away_win;
        assert!((total - 1.0).abs() < 1e-12);
        let advances = found.home_win / (found.home_win + found.away_win);
        assert!((found.home_advances() - advances).abs() < 1e-12);
        // 0-0, 1-1, 2-2 and so on.
        let level: f64 = (0..20)
            .scan(1.0, |chance, goals: i32| {
                let this = *chance;
                *chance *= 2.0 / f64::from((goals + 1).pow(2));
                Some(this)
            })
            .sum();
        assert!((found.draw - level * (-3.0_f64).exp()).abs() < 1e-11);
    }

    #[test]
    fn factors_explain_regular_and_playoff_expected_goals() {
        let matches = [
            played(0, [0, 2], [2, 1], [2.4, 0.8]),
            left(3, [0, 3]),
            left(6, [0, 1]),
        ];
        let paced = fit(Model::CurrentPace, 4, &matches, &Before::default());
        assert!(paced.factors(2, [0, 1]).is_none());
        assert!(paced.playoff_factors([0, 1], false).is_none());

        let fitted = fit(Model::ScheduleLoad, 4, &matches, &Before::default());
        let expected = fitted.expected(2, [0, 1]);
        let [home, away] = fitted.factors(2, [0, 1]).unwrap();
        close([home.expected, away.expected], expected);
        assert!(home.load < 1.0 && away.load > 1.0);
        assert!(!home.clamped && !away.clamped);
        close(
            [
                home.venue * home.attack * home.defense * home.load,
                away.venue * away.attack * away.defense * away.load,
            ],
            expected,
        );

        let rested = fitted.expected_rested([0, 1]);
        let [p_home, p_away] = fitted.playoff_factors([0, 1], false).unwrap();
        close([p_home.expected, p_away.expected], rested);
        assert!((p_home.load - 1.0).abs() < 1e-12 && (p_away.load - 1.0).abs() < 1e-12);

        let [n_home, n_away] = fitted.playoff_factors([0, 1], true).unwrap();
        let flipped = fitted.expected_rested([1, 0]);
        close(
            [n_home.expected, n_away.expected],
            [
                f64::midpoint(rested[0], flipped[1]),
                f64::midpoint(rested[1], flipped[0]),
            ],
        );
        assert!((n_home.venue - f64::midpoint(p_home.venue, p_away.venue)).abs() < 1e-12);
    }

    #[test]
    fn factors_mark_clamped_rates() {
        let rout = |nth: i32| played(i64::from(10 * nth), [0, 1], [40, 0], [40.0, 0.0]);
        let mut matches: Vec<_> = (0..10).map(rout).collect();
        matches.push(left(100, [0, 1]));
        let fitted = fit(Model::ScheduleLoad, 4, &matches, &Before::default());
        let [home, away] = fitted.factors(10, [0, 1]).unwrap();
        assert!(home.clamped && away.clamped);
        close([home.expected, away.expected], [MOST_GOALS, FEWEST_GOALS]);

        let [n_home, n_away] = fitted.playoff_factors([0, 1], true).unwrap();
        assert!(n_home.clamped && n_away.clamped);
        let [home_as_home, away_as_away] = fitted.expected_rested([0, 1]);
        let [away_as_home, home_as_away] = fitted.expected_rested([1, 0]);
        close(
            [n_home.expected, n_away.expected],
            [
                f64::midpoint(home_as_home, home_as_away),
                f64::midpoint(away_as_away, away_as_home),
            ],
        );
    }

    #[test]
    fn opponent_factors_average_one_over_the_season() {
        let matches = [
            played(1, [0, 1], [2, 0], [2.5, 0.5]),
            played(2, [2, 3], [1, 1], [1.0, 1.25]),
            played(3, [1, 2], [0, 1], [0.75, 1.5]),
            played(4, [3, 0], [0, 3], [0.25, 2.0]),
            left(5, [0, 2]),
        ];
        let before = Scored {
            matches: 10,
            total: [14.0, 11.0],
        };
        let found = opponents(4, &matches, &before).unwrap();
        assert_eq!((found.xg_matches, found.finished), (4, 4));
        assert!(found.factors[4].is_none());
        let each: Vec<_> = found.factors.iter().flatten().flatten().collect();
        assert_eq!(each.len(), 8);
        #[expect(clippy::cast_precision_loss, reason = "there are eight")]
        let mean = |value: fn(&OpponentFactors) -> f64| {
            each.iter().map(|side| value(side)).sum::<f64>() / each.len() as f64
        };
        assert!((mean(|side| side.scored) - 1.0).abs() < 1e-12);
        assert!((mean(|side| side.allowed) - 1.0).abs() < 1e-12);
        assert!((mean(|side| side.expected_points) - found.average_points).abs() < 1e-12);
    }

    #[test]
    fn opponent_factors_need_believable_xg() {
        let before = Scored::default();
        let unrated = [left(1, [0, 1])];
        assert!(opponents(2, &unrated, &before).is_none());
        let negative = [played(1, [0, 1], [1, 0], [-0.5, 1.0])];
        assert!(opponents(2, &negative, &before).is_none());
        let endless = [played(1, [0, 1], [1, 0], [f64::INFINITY, 1.0])];
        assert!(opponents(2, &endless, &before).is_none());
    }
}
