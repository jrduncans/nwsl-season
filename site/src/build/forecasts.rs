//! What each forecast model expects of a season: the goals in every match left, and
//! the seed that its simulation draws random numbers from.

use std::collections::BTreeMap;

use jiff::Timestamp;
use nwsl_engine::forecast_models::{
    self, Before, Factors, Fitted, Model, Outcomes, Scored, fit, outcomes,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{Input, teams_in};
use crate::catalog::Stage;
use crate::records::{self, Match, Status, Team};

/// A regular season, as the models see it.
pub struct Season<'a> {
    teams: BTreeMap<&'a String, &'a Team>,
    /// Without any that were abandoned, in order of kickoff.
    matches: Vec<&'a Match>,
    /// With any that were.
    all_matches: &'a [Match],
    before: Before,
    /// The matches that `before` adds up, by season and ID, if the seed has them one
    /// by one. Go's does in a back-test.
    pooled: Vec<(String, &'a Match)>,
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
        Ok(Self {
            teams: teams_in(record, &input.teams)?,
            matches: matches.filter(|m| m.status != Status::Abandoned).collect(),
            all_matches: &record.matches,
            before: before(stage, input),
            pooled: Vec::new(),
        })
    }

    /// A season as it was on a past day, for [`evaluate`](crate::evaluate): the
    /// matches have only what was known then. They are in order of ID, and each
    /// earlier season's in order of kickoff, because Go adds them up in that order.
    pub fn in_the_past(
        teams: BTreeMap<&'a String, &'a Team>,
        matches: &'a [Match],
        earlier: &[(&str, Vec<&'a Match>)],
    ) -> Self {
        let each = || earlier.iter().flat_map(|(_, matches)| matches);
        let scored = |of: fn(&Match) -> Option<[f64; 2]>| {
            let mut sum = Scored::default();
            for [home, away] in each().filter_map(|m| of(m)) {
                sum.matches += 1;
                sum.total[0] += home;
                sum.total[1] += away;
            }
            sum
        };
        let named = |(season, matches): &(&str, Vec<&'a Match>)| {
            let name = |m: &&'a Match| (format!("{season}/{}", m.id), *m);
            matches.iter().map(name).collect::<Vec<_>>()
        };
        Self {
            teams,
            matches: matches
                .iter()
                .filter(|m| m.status != Status::Abandoned)
                .collect(),
            all_matches: matches,
            before: Before {
                goals: scored(|m| goals(m).map(|goals| goals.map(f64::from))),
                xg: scored(xg),
                non_penalty_xg: scored(non_penalty_xg),
            },
            pooled: earlier.iter().flat_map(named).collect(),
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
        self.forecast_during(model, &[])
    }

    /// A forecast during the Playoffs, whose seed also has how far they are: Go's
    /// `Postseason.Material`.
    pub fn forecast_during(&self, model: Model, playoffs: &[u8]) -> Forecast {
        let fitted = self.fit(model);
        let mut left: Vec<_> = self.matches.iter().enumerate().collect();
        left.retain(|(_, m)| m.status == Status::PreMatch);
        left.sort_by_key(|(_, m)| &m.id);
        let expected = left
            .into_iter()
            .map(|(at, m)| fitted.expected(at, self.numbers(m)));
        Forecast {
            seed: self.seed(model, playoffs),
            expected: expected.collect(),
            advance: fitted.advance(self.teams.len()),
        }
    }

    /// The chance of each result in each match left, by its ID. A match whose
    /// chances don't add up has none, as in Go.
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
    /// schedule load, as in Go's `matchTrainingGames`.
    pub fn fitted_before(&self, model: Model, cutoff: Option<Timestamp>) -> MatchModel<'_, 'a> {
        MatchModel {
            season: self,
            fitted: self.fit_before(model, cutoff),
        }
    }

    pub fn fit(&self, model: Model) -> Fitted {
        self.fit_before(model, None)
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
                forecast_models::Match {
                    teams: self.numbers(m),
                    kickoff: m.kickoff.as_second(),
                    goals: included.then(|| goals(m)).flatten(),
                    xg: included.then(|| xg(m)).flatten(),
                    non_penalty_xg: included.then(|| non_penalty_xg(m)).flatten(),
                }
            })
            .collect()
    }

    fn numbers(&self, m: &Match) -> [usize; 2] {
        [&m.home, &m.away].map(|id| {
            let found = self.teams.keys().position(|other| *other == id);
            found.expect("every team in a match is listed")
        })
    }

    /// A hash of what the model was given, so that the same facts always give the same
    /// forecast. It has to equal Go's, or every chance on the page would change. After
    /// the switch it can be a hash of anything.
    pub fn seed(&self, model: Model, playoffs: &[u8]) -> u64 {
        let mut given = self.given(model);
        given.0.extend(playoffs);
        self.seed_for(model.id(), &given)
    }

    /// The seed of a forecast from the scores alone.
    pub fn seed_from_scores(&self, id: &str) -> u64 {
        self.seed_for(id, &Bytes::default())
    }

    fn seed_for(&self, id: &str, given: &Bytes) -> u64 {
        let mut hashed = Bytes::default();
        hashed.text(id);
        hashed.count(self.teams.len());
        for id in self.teams.keys() {
            hashed.text(id);
        }
        let matches = by_id(self.all_matches.iter());
        hashed.count(matches.len());
        for m in matches {
            hashed.match_names(m);
            for side in [0, 1] {
                match m.score {
                    Some(score) => {
                        hashed.0.push(1);
                        hashed.number(score[side].into());
                    }
                    None => hashed.0.push(0),
                }
            }
        }
        hashed.count(given.0.len());
        hashed.0.extend(&given.0);
        let hash = Sha256::digest(&hashed.0);
        u64::from_be_bytes(hash[..8].try_into().expect("a hash has 32 bytes"))
    }

    /// What the model was given besides the scores.
    fn given(&self, model: Model) -> Bytes {
        let mut given = Bytes::default();
        match model {
            Model::CurrentPace | Model::Results => {}
            Model::Xg => self.add_xg(&mut given),
            Model::RecentForm => {
                self.add_xg(&mut given);
                given.0.extend(b"recent-form-xg-v1");
                let finished = self.matches.iter().filter(|m| goals(m).is_some());
                given.number(match finished.map(|m| m.kickoff).max() {
                    Some(last) => nanoseconds(last),
                    // What Go has for no time at all.
                    None => (-6_795_364_578_871_345_152_i64).cast_unsigned(),
                });
                for m in by_id(self.matches.iter().copied()) {
                    if let Some(xg) = xg(m) {
                        given.text(&m.id);
                        given.number(nanoseconds(m.kickoff));
                        given.pair(xg);
                    }
                }
            }
            Model::ScheduleLoad => {
                self.add_xg(&mut given);
                self.add_schedule(&mut given);
            }
            Model::NonPenalty => {
                given.0.extend(b"npxg-strength-v1");
                self.add_xg(&mut given);
                self.add_each(&mut given, non_penalty_xg, &self.before.non_penalty_xg);
                self.add_schedule(&mut given);
            }
        }
        given
    }

    fn add_xg(&self, given: &mut Bytes) {
        self.add_each(given, xg, &self.before.xg);
    }

    fn add_each(&self, given: &mut Bytes, xg: fn(&Match) -> Option<[f64; 2]>, before: &Scored) {
        let pooled = self.pooled.iter().map(|(id, m)| (id, *m));
        let mut each: Vec<_> = pooled
            .chain(self.matches.iter().map(|m| (&m.id, *m)))
            .collect();
        each.sort_by_key(|(id, _)| *id);
        for (id, m) in each {
            if let Some(xg) = xg(m) {
                given.text(id);
                given.pair(xg);
            }
        }
        if self.pooled.is_empty() && before.matches > 0 {
            given.number(before.matches.into());
            given.pair(before.total);
        }
    }

    fn add_schedule(&self, given: &mut Bytes) {
        given.0.extend(b"schedule-load-xg-v1");
        for m in by_id(self.matches.iter().copied()) {
            given.match_names(m);
            given.number(nanoseconds(m.kickoff));
        }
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
    /// The chances in a match between these teams, as Go's `PlayoffMatchOutlook`
    /// has them. A neutral match averages the two ways of choosing a home team. None
    /// if a team didn't play the regular season, or the chances don't add up.
    #[expect(
        clippy::manual_midpoint,
        reason = "Go's arithmetic, which `midpoint` changes for the tiniest numbers"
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

    /// The chances and factors for a playoff match, as Go's `matchPrediction` has
    /// them. None if either team didn't play the regular season, the model has no
    /// factors, or the chances don't add up.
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
/// team's chance to win. Unlike the engine's, it isn't capped at 1, as in Go.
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

/// What a hash is taken of, spelled as Go does.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn number(&mut self, number: u64) {
        self.0.extend(number.to_be_bytes());
    }

    fn count(&mut self, count: usize) {
        self.number(count as u64);
    }

    fn text(&mut self, text: &str) {
        self.count(text.len());
        self.0.extend(text.as_bytes());
    }

    fn pair(&mut self, pair: [f64; 2]) {
        for number in pair {
            self.number(number.to_bits());
        }
    }

    fn match_names(&mut self, m: &Match) {
        let status = match m.status {
            Status::PreMatch => "PreMatch",
            Status::FullTime => "FullTime",
            Status::Abandoned => "Abandoned",
        };
        for text in [&m.id, status, &m.home, &m.away] {
            self.text(text);
        }
    }
}

fn nanoseconds(time: Timestamp) -> u64 {
    let nanoseconds = i64::try_from(time.as_nanosecond()).expect("it's before 2262");
    nanoseconds.cast_unsigned()
}

fn by_id<'a>(matches: impl Iterator<Item = &'a Match>) -> Vec<&'a Match> {
    let mut matches: Vec<_> = matches.collect();
    matches.sort_by_key(|m| &m.id);
    matches
}

fn goals(m: &Match) -> Option<[i32; 2]> {
    let score = m.score.filter(|_| m.status == Status::FullTime)?;
    Some(score.map(u32::cast_signed))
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

/// What home and away teams scored in the two regular seasons before. Go counts
/// neither if it has only one.
pub(super) fn before(stage: &Stage, input: &Input) -> Before {
    let seasons: Vec<_> = input.regular_seasons_before(stage).collect();
    if seasons.len() < 2 {
        return Before::default();
    }
    let scored = |of: fn(&Match) -> Option<[f64; 2]>| {
        let mut sum = Scored::default();
        for season in &seasons {
            let each: Vec<_> = season.matches.iter().filter_map(of).collect();
            sum.matches += u32::try_from(each.len()).expect("a season is short");
            for side in [0, 1] {
                sum.total[side] += total(each.iter().map(|pair| pair[side]));
            }
        }
        sum
    };
    let goals = scored(|m| goals(m).map(|goals| goals.map(f64::from)));
    let with_penalties = scored(xg);
    // Totals of different matches couldn't be compared.
    let is_split = |m: &Match| xg(m).is_some() == non_penalty_xg(m).is_some();
    let all_split = seasons.iter().all(|s| s.matches.iter().all(is_split));
    Before {
        goals,
        xg: with_penalties,
        non_penalty_xg: if all_split {
            scored(non_penalty_xg)
        } else {
            Scored::default()
        },
    }
}

/// Adds numbers as `SQLite` does: it keeps what each step rounds off, and adds that at
/// the end (Neumaier's method). Adding them plainly gives another last digit, and so
/// another seed.
fn total(numbers: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut lost) = (0.0_f64, 0.0);
    for number in numbers {
        let next = sum + number;
        lost += if sum.abs() > number.abs() {
            (sum - next) + number
        } else {
            (number - next) + sum
        };
        sum = next;
    }
    sum + lost
}

#[cfg(test)]
mod tests {
    use super::total;

    #[test]
    #[allow(clippy::float_cmp, reason = "the last digit is the point")]
    fn totals_keep_what_each_step_rounds_off() {
        let tenths = [0.1; 10];
        assert_ne!(tenths.iter().sum::<f64>(), 1.0);
        assert_eq!(total(tenths.into_iter()), 1.0);
        assert_eq!(total([1.0, 1e100, 1.0, -1e100].into_iter()), 2.0);
        assert_eq!(total([].into_iter()), 0.0);
    }
}
