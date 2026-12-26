//! What the season engine's clinching team views are drawn from: a regular season's
//! teams, results, and matches left. The clinching page draws decision day from it, and
//! the team pages publish it, with the default model's forecast, as `team.json` for the
//! browser.

use std::collections::BTreeMap;

use nwsl_engine::clinching_answers::ScoreRecord;
use nwsl_engine::clinching_team::{Achievement, Data, ForecastData};
use nwsl_engine::forecast_lab::{self, Fixture};
use nwsl_engine::forecast_models::Model;

use super::Input;
use super::forecasts::{self, Season};
use super::stage::logo;
use crate::catalog::{self, Catalog, Entrant, Kind, League, Stage};
use crate::records::{self, Match, Status, Team};

/// How many times a forecast plays out the season.
pub const ITERATIONS: usize = 50_000;

/// The data of a regular season. `teams` are those that play in it, by ID.
pub fn new(
    stage: &'static Stage,
    league: &League,
    record: &records::Stage,
    teams: &BTreeMap<&String, &Team>,
    input: &Input,
) -> Result<Data, String> {
    let achievements = league
        .outcomes
        .iter()
        .map(|outcome| {
            Ok(Achievement {
                id: achievement_id(outcome)?.into(),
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
                    .ok_or_else(|| format!("match {:?} is finished but has no score", m.id))?
                    .map(u32::cast_signed),
            ),
            _ => None,
        };
        matches.push(forecast_lab::Match {
            id: m.id.clone(),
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
    Ok(Data {
        season: stage.season.into(),
        playoff_places: league.playoff_places(),
        achievements,
        seed_pairs: seed_pairs(input.catalog, stage.season),
        record: score_record(stage, record, input),
        deductions: league.deducted(teams.keys().copied()),
        complete: one_matchday_left(record),
        teams: team_list(teams),
        matches,
        fixtures,
        forecast: None,
    })
}

/// The teams, as the engine's data files have them.
pub fn team_list(teams: &BTreeMap<&String, &Team>) -> Vec<forecast_lab::Team> {
    let teams = teams.iter().map(|(id, team)| forecast_lab::Team {
        id: (*id).clone(),
        name: team.name.clone(),
        code: team.code.clone(),
        logo: logo(id),
    });
    teams.collect()
}

/// Adds the default model's forecast, for the team pages. A season
/// whose Playoffs aren't half its places in pairs of seeds has none.
pub fn with_forecast(mut data: Data, season: &Season) -> Data {
    let pairs = data.seed_pairs.len();
    if pairs == 0 || data.playoff_places != 2 * pairs {
        return data;
    }
    let forecast = season.forecast(Model::DEFAULT);
    data.forecast = Some(ForecastData {
        model_name: forecasts::DEFAULT_NAME.into(),
        iterations: ITERATIONS,
        seed: forecast.seed,
        expected: forecast.expected,
        spread: forecast.spread,
    });
    data
}

/// An outcome's name in the data.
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
fn seed_pairs(catalog: Catalog, season: &str) -> Vec<[usize; 2]> {
    let mut stages = catalog.season(season);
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

/// The record of the regular seasons before this one, and this one's results so far. A
/// season counts only if every match has a result, and its awarded matches count too.
/// Without one, the record is zero.
fn score_record(stage: &Stage, record: &records::Stage, input: &Input) -> ScoreRecord {
    let mut out = ScoreRecord::default();
    let before = input
        .stages
        .iter()
        .filter(|(other, _)| other.league.is_some() && other.season < stage.season);
    let mut counted = false;
    for (other, past) in before {
        let mut season = ScoreRecord::default();
        let finished = |m: &Match| m.status == Status::FullTime && m.score.is_some();
        if past.matches.is_empty() || !past.matches.iter().all(finished) {
            continue;
        }
        for m in &past.matches {
            add(&mut season, m.score.expect("every match has a score"));
        }
        for awarded in other.awarded() {
            add(&mut season, awarded.score);
        }
        out.margin = out.margin.max(season.margin);
        out.goals = out.goals.max(season.goals);
        counted = true;
    }
    if !counted {
        return ScoreRecord::default();
    }
    let results = record
        .matches
        .iter()
        .filter(|m| m.status == Status::FullTime);
    for score in results.filter_map(|m| m.score) {
        add(&mut out, score);
    }
    out
}

/// Raises the record to a match's score, if it's more lopsided or has more goals.
fn add(record: &mut ScoreRecord, score: [u32; 2]) {
    let [home, away] = score.map(u32::cast_signed);
    record.margin = record.margin.max((home - away).abs());
    record.goals = record.goals.max(home).max(away);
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
        let mut stages = Catalog::new(STAGES).season(season);
        stages.find(|s| s.league.is_some()).unwrap()
    }

    fn stage(scores: &[Option<[u32; 2]>]) -> records::Stage {
        records::Stage {
            changed: Timestamp::UNIX_EPOCH,
            matches: scores.iter().map(|&score| result(score)).collect(),
        }
    }

    /// Finished seasons before, with their awarded matches, and
    /// this one's results so far.
    #[test]
    fn the_score_record_counts_finished_seasons_and_this_ones_results() {
        let current = "2026";
        let input = |past: Vec<(&'static Stage, records::Stage)>| Input {
            teams: records::Teams::new(),
            catalog: Catalog::through(STAGES, current),
            stages: past,
            failed: std::collections::BTreeSet::new(),
            shots: BTreeMap::new(),
            zones: crate::build::Zones::default(),
            baselines: crate::build::Baselines::default(),
        };
        let this = stage(&[Some([2, 1]), None]);
        let record = |input: &Input| score_record(regular(current), &this, input);

        // Without a season before, it's zero, even with results this season.
        assert_eq!(record(&input(vec![])), ScoreRecord::default());

        // 2021's awarded 3–0s count with its results.
        let past = vec![(regular("2021"), stage(&[Some([1, 1])]))];
        let counted = record(&input(past));
        assert_eq!((counted.margin, counted.goals), (3, 3));

        // A season with a match left doesn't count.
        let past = vec![(regular("2019"), stage(&[Some([5, 0]), None]))];
        assert_eq!(record(&input(past)), ScoreRecord::default());

        // This season's results raise it.
        let past = vec![(regular("2019"), stage(&[Some([0, 0])]))];
        let counted = record(&input(past));
        assert_eq!((counted.margin, counted.goals), (1, 2));
    }
}
