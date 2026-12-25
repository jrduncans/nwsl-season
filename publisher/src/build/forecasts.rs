//! What each forecast model expects of a season: the goals in every match left, and
//! the seed that its simulation draws random numbers from.

use std::collections::BTreeMap;

use jiff::Timestamp;
use nwsl_engine::forecast::{BracketRequest, Request};
use nwsl_engine::forecast_models::{
    self, Before, Factors, Fitted, Model, Outcomes, Scored, Settings, Strength, fit, fit_with,
    outcomes,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::clinching_data::ITERATIONS;
use super::{Input, teams_in};
use crate::catalog::Stage;
use crate::records::{self, Match, Status, Team};

/// A regular season, as the models see it.
pub struct Season<'a> {
    teams: BTreeMap<&'a String, &'a Team>,
    /// Without any that were abandoned, in order of kickoff.
    matches: Vec<&'a Match>,
    before: Before,
}

/// A model's answers. Teams are numbered in order of ID.
#[derive(Debug, PartialEq)]
pub struct Forecast {
    pub seed: u64,
    /// The goals expected in each match left, in order of ID.
    pub expected: Vec<[f64; 2]>,
    /// Each home team's chance to advance in the Playoffs against each away team.
    pub advance: Vec<Vec<f64>>,
}

impl<'a> Season<'a> {
    pub fn new(
        stage: &Stage,
        record: &'a records::Stage,
        input: &'a Input,
    ) -> Result<Self, String> {
        let matches = record.matches.iter();
        let teams = teams_in(record, &input.teams)?;
        let last = input.regular_seasons_before(stage).next();
        let last = last.iter().flat_map(|season| &season.matches);
        Ok(Self {
            before: Before {
                last_season: last_season(&teams, last),
                ..before(stage, input)
            },
            teams,
            matches: matches.filter(|m| m.status != Status::Abandoned).collect(),
        })
    }

    /// A season as it was on a past day, for [`evaluate`](crate::evaluate): the
    /// matches have only what was known then. `earlier` has the matches of each season
    /// before that counts, the latest one last.
    pub fn in_the_past(
        teams: BTreeMap<&'a String, &'a Team>,
        matches: &'a [Match],
        earlier: &[Vec<&Match>],
    ) -> Self {
        let last = earlier.last().into_iter().flatten().copied();
        let last_season = last_season(&teams, last);
        let earlier = || earlier.iter().flatten().copied();
        let before = Before {
            goals: scored(earlier(), whole_goals),
            xg: scored(earlier(), xg),
            non_penalty_xg: scored(earlier(), non_penalty_xg),
            non_penalty_goals: scored(earlier(), non_penalty_goals),
            last_season,
        };
        Self::with_before(teams, matches, before)
    }

    /// A season from its matches, given what the seasons before it add up to.
    pub fn with_before(
        teams: BTreeMap<&'a String, &'a Team>,
        matches: &'a [Match],
        before: Before,
    ) -> Self {
        let matches = matches.iter();
        Self {
            teams,
            matches: matches.filter(|m| m.status != Status::Abandoned).collect(),
            before,
        }
    }

    /// Every match that wasn't abandoned, with its teams by number, for the engine to
    /// play out. `expected` has the goals expected in one left to play, by its place.
    pub fn to_simulate(
        &self,
        expected: impl Fn(usize, [usize; 2]) -> [f64; 2],
    ) -> Vec<nwsl_engine::forecast::Match> {
        let numbered = self.models_matches(None).into_iter().enumerate();
        numbered
            .map(|(at, m)| nwsl_engine::forecast::Match {
                home: m.teams[0],
                away: m.teams[1],
                score: m.goals,
                expected: m.goals.is_none().then(|| expected(at, m.teams)),
                assumed: None,
            })
            .collect()
    }

    pub fn forecast(&self, model: Model) -> Forecast {
        self.forecast_during(model, &())
    }

    /// A forecast during the Playoffs, whose seed also has how far they are.
    pub fn forecast_during(&self, model: Model, playoffs: &impl Serialize) -> Forecast {
        let fitted = self.fit(model);
        let mut left: Vec<_> = self.matches.iter().enumerate().collect();
        left.retain(|(_, m)| m.status == Status::PreMatch);
        left.sort_by_key(|(_, m)| &m.id);
        let expected = left
            .into_iter()
            .map(|(at, m)| fitted.expected(at, self.numbers(m)));
        Forecast {
            seed: self.seed(model.id(), &fitted, playoffs),
            expected: expected.collect(),
            advance: fitted.advance(self.teams.len()),
        }
    }

    /// The chance of each result in each match left, by its ID. A match whose
    /// chances don't add up has none.
    pub fn outcomes(&self, model: Model) -> BTreeMap<&'a String, Outcomes> {
        let fitted = self.fit(model);
        let left = self.matches.iter().enumerate();
        let left = left.filter(|(_, m)| m.status == Status::PreMatch);
        left.map(|(at, m)| (&m.id, outcomes(fitted.expected(at, self.numbers(m)))))
            .filter(|(_, chances)| is_whole(chances))
            .collect()
    }

    /// The model, fitted to this regular season, for matches in its Playoffs.
    pub fn playoffs(&self, model: Model) -> Playoffs<'_, 'a> {
        Playoffs {
            season: self,
            fitted: self.fit(model),
        }
    }

    /// Fits a model using only results that kicked off before `cutoff`, or all
    /// results if `cutoff` is `None`. Later matches remain in the schedule for
    /// schedule load.
    pub fn fitted_before(&self, model: Model, cutoff: Option<Timestamp>) -> MatchModel<'_, 'a> {
        MatchModel {
            season: self,
            fitted: self.fit_before(model, cutoff),
        }
    }

    /// What the engine is asked to play out: the season with nothing assumed, and its
    /// Playoffs if `bracket` has them. Matches are in order of ID, as they are in Forecast
    /// Lab's data, so the same results give the same chances everywhere.
    pub fn question(
        &self,
        model: Model,
        playoff_places: usize,
        bracket: Option<BracketRequest>,
    ) -> Request {
        let forecast = self.forecast(model);
        let mut expected = forecast.expected.iter();
        let mut by_id = self.matches.clone();
        by_id.sort_by_key(|m| &m.id);
        let matches = by_id.into_iter().map(|m| {
            let [home, away] = self.numbers(m);
            let is_left = m.status == Status::PreMatch;
            nwsl_engine::forecast::Match {
                home,
                away,
                score: goals(m),
                expected: is_left.then(|| expected.next().copied()).flatten(),
                assumed: None,
            }
        });
        Request {
            teams: self.teams.len(),
            matches: matches.collect(),
            playoff_places,
            iterations: ITERATIONS,
            seed: forecast.seed,
            bracket: bracket.map(|bracket| BracketRequest {
                advance: forecast.advance,
                ..bracket
            }),
            seed_pairs: vec![],
        }
    }

    pub fn fit(&self, model: Model) -> Fitted {
        self.fit_before(model, None)
    }

    /// Fits a model with other settings than the site's, for evaluation.
    pub fn fit_with(&self, model: Model, settings: &Settings) -> Fitted {
        let matches = self.models_matches(None);
        fit_with(model, settings, self.teams.len(), &matches, &self.before)
    }

    /// The forecast that evaluation measures the models against.
    pub fn fit_straight_line(&self) -> Fitted {
        forecast_models::fit_straight_line(self.teams.len(), &self.models_matches(None))
    }

    fn fit_before(&self, model: Model, cutoff: Option<Timestamp>) -> Fitted {
        let matches = self.models_matches(cutoff);
        fit(model, self.teams.len(), &matches, &self.before)
    }

    /// The matches as the models see them, with only the results from before `cutoff`.
    fn models_matches(&self, cutoff: Option<Timestamp>) -> Vec<forecast_models::Match> {
        self.matches
            .iter()
            .map(|m| {
                let included = cutoff.is_none_or(|before| m.kickoff < before);
                models_match(m, self.numbers(m), included)
            })
            .collect()
    }

    fn numbers(&self, m: &Match) -> [usize; 2] {
        [&m.home, &m.away].map(|id| {
            let found = self.teams.keys().position(|other| *other == id);
            found.expect("every team in a match is listed")
        })
    }

    /// What a simulation draws its random numbers from: a hash of what it is given. The
    /// same facts always give the same forecast, and anything that changes what the
    /// model expects changes the seed.
    pub fn seed(&self, id: &str, fitted: &Fitted, playoffs: &impl Serialize) -> u64 {
        // By ID, so that moving a match changes nothing unless the model counts it.
        let matches: BTreeMap<_, _> = self
            .matches
            .iter()
            .enumerate()
            .map(|(at, m)| {
                let goals = goals(m);
                let expected = goals
                    .is_none()
                    .then(|| fitted.expected(at, self.numbers(m)));
                (&m.id, (&m.home, &m.away, goals, expected))
            })
            .collect();
        let given = (id, matches, fitted.advance(self.teams.len()), playoffs);
        let given = serde_json::to_vec(&given).expect("it's text and numbers");
        let hash = Sha256::digest(given);
        u64::from_be_bytes(hash[..8].try_into().expect("a hash has 32 bytes"))
    }
}

/// A model fitted to a regular season as of a match's kickoff.
pub struct MatchModel<'s, 'a> {
    season: &'s Season<'a>,
    fitted: Fitted,
}

impl MatchModel<'_, '_> {
    /// The chance of each result and the factors behind it for one match. None if
    /// the match isn't in the schedule, the model has no factors, or the chances
    /// don't add up.
    pub fn outlook(&self, m: &Match) -> Option<([f64; 3], [Factors; 2])> {
        let at = self
            .season
            .matches
            .iter()
            .position(|other| other.id == m.id)?;
        let factors = self.fitted.factors(at, self.season.numbers(m))?;
        let chances = outcomes([factors[0].expected, factors[1].expected]);
        is_whole(&chances).then_some(([chances.home_win, chances.draw, chances.away_win], factors))
    }
}

/// A model that knows a regular season, asked about the Playoffs after it.
pub struct Playoffs<'s, 'a> {
    season: &'s Season<'a>,
    fitted: Fitted,
}

/// A playoff match's chances, home first.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct PlayoffOdds {
    /// Of a home win, a draw after 90 minutes, and an away win.
    pub outcomes: [f64; 3],
    /// Of each side going on, whether in 90 minutes or after.
    pub advance: [f64; 2],
}

impl PlayoffOdds {
    /// The same chances, with the away side first.
    #[must_use]
    pub fn reversed(self) -> Self {
        let [home, draw, away] = self.outcomes;
        let [goes_on, other] = self.advance;
        Self {
            outcomes: [away, draw, home],
            advance: [other, goes_on],
        }
    }
}

impl Playoffs<'_, '_> {
    /// The chances in a match between these teams. A neutral match averages the two
    /// ways of choosing a home team. None if a team didn't play the regular season, or
    /// the chances don't add up.
    #[expect(
        clippy::manual_midpoint,
        reason = "`midpoint` gives another last digit for the tiniest numbers"
    )]
    pub fn odds(&self, home: &str, away: &str, neutral: bool) -> Option<PlayoffOdds> {
        let teams = self.season.teams.keys();
        let number = |id: &str| teams.clone().position(|team| team.as_str() == id);
        let teams = [number(home)?, number(away)?];
        let one_way = |teams: [usize; 2]| {
            let chances = outcomes(self.fitted.expected_rested(teams));
            (chances, home_advances(&chances))
        };
        let (mut chances, mut advance) = one_way(teams);
        if neutral {
            let (other, other_advance) = one_way([teams[1], teams[0]]);
            chances = Outcomes {
                home_win: (chances.home_win + other.away_win) / 2.0,
                draw: (chances.draw + other.draw) / 2.0,
                away_win: (chances.away_win + other.home_win) / 2.0,
            };
            advance = (advance + 1.0 - other_advance) / 2.0;
        }
        is_whole(&chances).then_some(PlayoffOdds {
            outcomes: [chances.home_win, chances.draw, chances.away_win],
            advance: [advance, 1.0 - advance],
        })
    }

    /// The chances and factors for a playoff match. None if either team didn't play the
    /// regular season, the model has no factors, or the chances don't add up.
    pub fn outlook(
        &self,
        home: &str,
        away: &str,
        neutral: bool,
    ) -> Option<(PlayoffOdds, [Factors; 2])> {
        let odds = self.odds(home, away, neutral)?;
        let teams = self.season.teams.keys();
        let number = |id: &str| teams.clone().position(|team| team.as_str() == id);
        let teams = [number(home)?, number(away)?];
        let factors = self.fitted.playoff_factors(teams, neutral)?;
        Some((odds, factors))
    }
}

/// The home team's chance to go on. After a draw, that is in proportion to each
/// team's chance to win. Unlike the engine's, it isn't capped at 1.
fn home_advances(chances: &Outcomes) -> f64 {
    let decisive = chances.home_win + chances.away_win;
    let share = if decisive > 0.0 {
        chances.home_win / decisive
    } else {
        0.5
    };
    chances.draw.mul_add(share, chances.home_win)
}

/// The name of [`Model::DEFAULT`] in Forecast Lab.
pub const DEFAULT_NAME: &str = "xG Poisson (schedule load)";

/// Whether each chance is one, and they add up to 1.
fn is_whole(chances: &Outcomes) -> bool {
    let each = [chances.home_win, chances.draw, chances.away_win];
    let total: f64 = each.iter().sum();
    each.iter().all(|chance| (0.0..=1.0).contains(chance)) && (total - 1.0).abs() < 1e-9
}

fn goals(m: &Match) -> Option<[i32; 2]> {
    let score = m.score.filter(|_| m.status == Status::FullTime)?;
    Some(score.map(u32::cast_signed))
}

fn whole_goals(m: &Match) -> Option<[f64; 2]> {
    Some(goals(m)?.map(f64::from))
}

fn xg(m: &Match) -> Option<[f64; 2]> {
    let xg = m.xg.as_ref().filter(|_| m.status == Status::FullTime)?;
    Some(xg.all)
}

fn non_penalty_xg(m: &Match) -> Option<[f64; 2]> {
    let all = xg(m)?;
    let penalty = m.xg.as_ref()?.penalty.as_ref()?;
    Some([0, 1].map(|side| (all[side] - penalty.xg[side]).max(0.0)))
}

/// The goals that weren't penalties, for a match with [`non_penalty_xg`].
fn non_penalty_goals(m: &Match) -> Option<[f64; 2]> {
    let all = whole_goals(m)?;
    let penalty = m.xg.as_ref()?.penalty.as_ref()?;
    Some([0, 1].map(|side| (all[side] - f64::from(penalty.goals[side])).max(0.0)))
}

/// A match as the models see it, with its result only if that is `included`.
fn models_match(m: &Match, teams: [usize; 2], included: bool) -> forecast_models::Match {
    forecast_models::Match {
        teams,
        kickoff: m.kickoff.as_second(),
        goals: included.then(|| goals(m)).flatten(),
        xg: included.then(|| xg(m)).flatten(),
        non_penalty_xg: included.then(|| non_penalty_xg(m)).flatten(),
        non_penalty_goals: included.then(|| non_penalty_goals(m)).flatten(),
    }
}

/// How this season's teams did in the last one, given its matches.
fn last_season<'a>(
    teams: &BTreeMap<&'a String, &'a Team>,
    matches: impl Iterator<Item = &'a Match>,
) -> Vec<Strength> {
    let mut numbers: BTreeMap<&String, usize> = teams.keys().copied().zip(0..).collect();
    let matches: Vec<_> = matches
        .filter(|m| m.status != Status::Abandoned)
        .map(|m| {
            // Teams that have left the league come after the ones still in it.
            let numbered = [&m.home, &m.away].map(|id| {
                let next = numbers.len();
                *numbers.entry(id).or_insert(next)
            });
            models_match(m, numbered, true)
        })
        .collect();
    let mut strengths = forecast_models::last_season(numbers.len(), &matches);
    strengths.truncate(teams.len());
    strengths
}

/// What home and away teams scored in the two regular seasons before, without how each
/// team did. One season alone doesn't count.
pub(super) fn before(stage: &Stage, input: &Input) -> Before {
    let seasons: Vec<_> = input.regular_seasons_before(stage).collect();
    if seasons.len() < 2 {
        return Before::default();
    }
    let matches = || seasons.iter().flat_map(|season| &season.matches);
    // Totals of different matches couldn't be compared.
    let is_split = |m: &Match| xg(m).is_some() == non_penalty_xg(m).is_some();
    let all_split = matches().all(is_split);
    let if_split = |of| {
        if all_split {
            scored(matches(), of)
        } else {
            Scored::default()
        }
    };
    Before {
        goals: scored(matches(), whole_goals),
        xg: scored(matches(), xg),
        non_penalty_xg: if_split(non_penalty_xg),
        non_penalty_goals: if_split(non_penalty_goals),
        last_season: vec![],
    }
}

/// What home and away teams scored in the matches that have it.
fn scored<'a>(
    matches: impl Iterator<Item = &'a Match>,
    of: fn(&Match) -> Option<[f64; 2]>,
) -> Scored {
    let mut sum = Scored::default();
    for [home, away] in matches.filter_map(of) {
        sum.matches += 1;
        sum.total[0] += home;
        sum.total[1] += away;
    }
    sum
}
