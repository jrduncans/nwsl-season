//! What each forecast model expects of a season: the goals in every match left, and
//! the seed that its simulation draws random numbers from.

use std::collections::BTreeMap;

use jiff::Timestamp;
use nwsl_engine::forecast_models::{self, Before, Fitted, Model, Outcomes, Scored, fit, outcomes};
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
        })
    }

    pub fn forecast(&self, model: Model) -> Forecast {
        let fitted = self.fit(model);
        let mut left: Vec<_> = self.matches.iter().enumerate().collect();
        left.retain(|(_, m)| m.status == Status::PreMatch);
        left.sort_by_key(|(_, m)| &m.id);
        let expected = left
            .into_iter()
            .map(|(at, m)| fitted.expected(at, self.numbers(m)));
        Forecast {
            seed: self.seed(model),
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

    fn fit(&self, model: Model) -> Fitted {
        let matches: Vec<_> = self
            .matches
            .iter()
            .map(|m| forecast_models::Match {
                teams: self.numbers(m),
                kickoff: m.kickoff.as_second(),
                goals: goals(m),
                xg: xg(m),
                non_penalty_xg: non_penalty_xg(m),
            })
            .collect();
        fit(model, self.teams.len(), &matches, &self.before)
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
    fn seed(&self, model: Model) -> u64 {
        let mut hashed = Bytes::default();
        hashed.text(model.id());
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
        let given = self.given(model);
        hashed.count(given.0.len());
        hashed.0.extend(given.0);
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
        for m in by_id(self.matches.iter().copied()) {
            if let Some(xg) = xg(m) {
                given.text(&m.id);
                given.pair(xg);
            }
        }
        if before.matches > 0 {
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
fn before(stage: &Stage, input: &Input) -> Before {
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
