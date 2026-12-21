//! What the season engine's clinching team views are drawn from: a regular season's
//! teams, results, and matches left, as Go's `clinchingTeamData` writes them. The
//! clinching page draws decision day from it, and the team pages publish it, with
//! the default model's forecast, as `team.json` for the browser.

use std::collections::BTreeMap;

use nwsl_engine::clinching_team;
use nwsl_engine::forecast_models::Model;
use serde::Serialize;

use super::Input;
use super::forecasts::{self, Season};
use super::stage::logo;
use crate::catalog::{self, Entrant, Kind, League, Stage};
use crate::records::{self, Match, Status, Team};

/// The data, with Go's names and order, so that its JSON is the same.
#[derive(Serialize)]
pub struct Data<'a> {
    season: &'static str,
    playoff_places: usize,
    achievements: Vec<Achievement>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    seed_pairs: Vec<[usize; 2]>,
    #[serde(skip_serializing_if = "Record::is_zero")]
    record: Record,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    complete: bool,
    teams: Vec<DataTeam<'a>>,
    matches: Vec<DataMatch<'a>>,
    fixtures: Vec<Fixture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    forecast: Option<Forecast>,
}

/// What the browser runs the default model's simulation from: the seed, and the
/// goals expected in each match left, in the order of `matches`.
#[derive(Serialize)]
struct Forecast {
    model_name: &'static str,
    iterations: usize,
    seed: u64,
    expected: Vec<[f64; 2]>,
}

/// Go's `defaultForecastIterations`.
pub const ITERATIONS: usize = 50_000;

#[derive(Serialize)]
struct Achievement {
    id: &'static str,
    top_k: usize,
}

/// The most lopsided result, and the most goals one team has scored in a match, in
/// the regular seasons before and this one so far. The engine won't consider a
/// result beyond them.
#[derive(Serialize, Default, Clone, Copy, PartialEq, Eq)]
struct Record {
    #[serde(skip_serializing_if = "is_zero")]
    margin: u32,
    #[serde(skip_serializing_if = "is_zero")]
    goals: u32,
}

impl Record {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes a reference"
    )]
    fn is_zero(&self) -> bool {
        *self == Self::default()
    }

    fn add(&mut self, score: [u32; 2]) {
        self.margin = self.margin.max(score[0].abs_diff(score[1]));
        self.goals = self.goals.max(score[0]).max(score[1]);
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Serialize)]
pub struct DataTeam<'a> {
    id: &'a String,
    name: &'a String,
    code: &'a String,
    logo: String,
}

#[derive(Serialize)]
pub struct DataMatch<'a> {
    id: &'a String,
    home: usize,
    away: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    score: Option<[u32; 2]>,
}

#[derive(Serialize)]
pub struct Fixture {
    /// Its place in `matches`.
    #[serde(rename = "match")]
    at: usize,
    /// For a browser without the page's script, which shows local times.
    kickoff: String,
    kickoff_utc: String,
}

impl<'a> Data<'a> {
    /// The data of a regular season. `teams` are those that play in it, by ID.
    pub fn new(
        stage: &'static Stage,
        league: &League,
        record: &'a records::Stage,
        teams: &BTreeMap<&'a String, &'a Team>,
        input: &Input,
    ) -> Result<Self, String> {
        let achievements = league
            .outcomes
            .iter()
            .map(|outcome| {
                Ok(Achievement {
                    id: achievement_id(outcome)?,
                    top_k: outcome.places,
                })
            })
            .collect::<Result<_, String>>()?;
        let numbers: BTreeMap<&String, usize> =
            teams.keys().enumerate().map(|(at, id)| (*id, at)).collect();
        let mut by_id: Vec<&Match> = record
            .matches
            .iter()
            .filter(|m| m.status != Status::Abandoned)
            .collect();
        by_id.sort_by_key(|m| &m.id);
        let mut matches = Vec::with_capacity(by_id.len());
        for m in &by_id {
            let score = match m.status {
                Status::FullTime => Some(
                    m.score
                        .ok_or_else(|| format!("match {:?} is finished but has no score", m.id))?,
                ),
                _ => None,
            };
            matches.push(DataMatch {
                id: &m.id,
                home: numbers[&m.home],
                away: numbers[&m.away],
                score,
            });
        }
        let mut left: Vec<_> = by_id
            .iter()
            .enumerate()
            .filter(|(_, m)| m.status == Status::PreMatch)
            .collect();
        left.sort_by_key(|(_, m)| (m.kickoff, &m.id));
        let fixtures = left
            .iter()
            .map(|(at, m)| {
                let kickoff = m.kickoff.to_zoned_datetime(jiff::tz::TimeZone::UTC);
                Fixture {
                    at: *at,
                    kickoff: kickoff.strftime("%a %b %-d, %-I:%M %p UTC").to_string(),
                    kickoff_utc: m.kickoff.to_string(),
                }
            })
            .collect();
        Ok(Self {
            season: stage.season,
            playoff_places: league.playoff_places(),
            achievements,
            seed_pairs: seed_pairs(stage.season),
            record: score_record(stage, record, input),
            complete: one_matchday_left(record),
            teams: teams
                .iter()
                .map(|(id, team)| DataTeam {
                    id,
                    name: &team.name,
                    code: &team.code,
                    logo: logo(id),
                })
                .collect(),
            matches,
            fixtures,
            forecast: None,
        })
    }

    /// Adds the default model's forecast, as Go does for the team pages. A season
    /// whose Playoffs aren't half its places in pairs of seeds has none.
    pub fn with_forecast(mut self, season: &Season) -> Self {
        let pairs = self.seed_pairs.len();
        if pairs == 0 || self.playoff_places != 2 * pairs {
            return self;
        }
        let forecast = season.forecast(Model::DEFAULT);
        self.forecast = Some(Forecast {
            model_name: forecasts::DEFAULT_NAME,
            iterations: ITERATIONS,
            seed: forecast.seed,
            expected: forecast.expected,
        });
        self
    }

    /// The teams, the matches, and the matches left in order of kickoff, which
    /// Forecast Lab's data file has too.
    pub fn schedule(self) -> (Vec<DataTeam<'a>>, Vec<DataMatch<'a>>, Vec<Fixture>) {
        (self.teams, self.matches, self.fixtures)
    }

    /// The data as the engine reads it.
    pub fn for_engine(&self) -> Result<clinching_team::Data, String> {
        let json = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        serde_json::from_slice(&json).map_err(|error| error.to_string())
    }
}

/// Go's name for an outcome.
fn achievement_id(outcome: &catalog::Outcome) -> Result<&'static str, String> {
    match outcome.label {
        "Shield" => Ok("shield"),
        "Playoff bye" => Ok("playoff_bye"),
        "Home playoff game" => Ok("home_playoff"),
        "Playoffs" => Ok("playoffs"),
        other => Err(format!("no outcome is called {other:?}")),
    }
}

/// The pairs of seeds that meet in the first round of the season's Playoffs, from
/// the top of the bracket.
fn seed_pairs(season: &str) -> Vec<[usize; 2]> {
    let mut stages = catalog::season(season);
    let playoffs = stages.find(|stage| stage.kind == Kind::Playoffs);
    let slots = playoffs.and_then(Stage::bracket).unwrap_or_default();
    slots
        .iter()
        .filter_map(|slot| match slot.from {
            [Entrant::Seed(a), Entrant::Seed(b)] => Some([a, b]),
            _ => None,
        })
        .collect()
}

/// Whether no team has more than one match left.
fn one_matchday_left(record: &records::Stage) -> bool {
    let mut left: BTreeMap<&String, usize> = BTreeMap::new();
    let upcoming = record
        .matches
        .iter()
        .filter(|m| m.status == Status::PreMatch);
    for m in upcoming {
        *left.entry(&m.home).or_default() += 1;
        *left.entry(&m.away).or_default() += 1;
    }
    left.values().all(|&matches| matches <= 1)
}

/// The record of the regular seasons before this one, and this one's results so far,
/// as Go's `scoreRecord`. A season counts only if every match has a result, and its
/// awarded matches count too. Without one, the record is zero.
fn score_record(stage: &Stage, record: &records::Stage, input: &Input) -> Record {
    let mut out = Record::default();
    let before = input
        .stages
        .iter()
        .filter(|(other, _)| other.league.is_some() && other.season < stage.season);
    let mut counted = false;
    for (other, past) in before {
        let mut season = Record::default();
        let finished = |m: &Match| m.status == Status::FullTime && m.score.is_some();
        if past.matches.is_empty() || !past.matches.iter().all(finished) {
            continue;
        }
        for m in &past.matches {
            season.add(m.score.expect("every match has a score"));
        }
        for awarded in other.awarded() {
            season.add(awarded.score);
        }
        out.margin = out.margin.max(season.margin);
        out.goals = out.goals.max(season.goals);
        counted = true;
    }
    if !counted {
        return Record::default();
    }
    let results = record
        .matches
        .iter()
        .filter(|m| m.status == Status::FullTime);
    for score in results.filter_map(|m| m.score) {
        out.add(score);
    }
    out
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;
    use crate::catalog::STAGES;

    fn result(score: Option<[u32; 2]>) -> Match {
        Match {
            id: "match".into(),
            kickoff: Timestamp::UNIX_EPOCH,
            matchday: None,
            home: "home".into(),
            away: "away".into(),
            stadium: None,
            status: if score.is_some() {
                Status::FullTime
            } else {
                Status::PreMatch
            },
            score,
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        }
    }

    fn regular(season: &str) -> &'static Stage {
        let mut stages = catalog::season(season);
        stages.find(|s| s.league.is_some()).unwrap()
    }

    fn stage(scores: &[Option<[u32; 2]>]) -> records::Stage {
        records::Stage {
            changed: Timestamp::UNIX_EPOCH,
            matches: scores.iter().map(|&score| result(score)).collect(),
        }
    }

    /// Go's `scoreRecord`: finished seasons before, with their awarded matches, and
    /// this one's results so far.
    #[test]
    fn the_score_record_counts_finished_seasons_and_this_ones_results() {
        let current = STAGES[0].season;
        let input = |past: Vec<(&'static Stage, records::Stage)>| Input {
            teams: records::Teams::new(),
            stages: past,
            failed: std::collections::BTreeSet::new(),
        };
        let this = stage(&[Some([2, 1]), None]);
        let record = |input: &Input| score_record(regular(current), &this, input);

        // Without a season before, it's zero, even with results this season.
        assert!(record(&input(vec![])).is_zero());

        // 2021's awarded 3–0s count with its results.
        let past = vec![(regular("2021"), stage(&[Some([1, 1])]))];
        let counted = record(&input(past));
        assert_eq!((counted.margin, counted.goals), (3, 3));

        // A season with a match left doesn't count.
        let past = vec![(regular("2019"), stage(&[Some([5, 0]), None]))];
        assert!(record(&input(past)).is_zero());

        // This season's results raise it.
        let past = vec![(regular("2019"), stage(&[Some([0, 0])]))];
        let counted = record(&input(past));
        assert_eq!((counted.margin, counted.goals), (1, 2));
    }
}
