//! Asks ASA for the season after the current one, and takes it in once ASA has its
//! whole schedule. Saving that record is what makes the season arrive
//! ([`seasons`](crate::seasons)).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};

use super::accept::{self, Refusal};
use super::due::{AFTER_FAILURE, is_over};
use super::{Failure, fetch_teams, progress};
use crate::asa::{self, Client, MatchRow};
use crate::catalog::{Catalog, Kind, Size, Stage};
use crate::records::{self, Folder, Match, MatchTimes, NextSeason, Rejected, StageChecks};
use crate::seasons::{self, Next};

/// How often to ask.
const DAILY: SignedDuration = SignedDuration::from_hours(24);

/// How long a list may fail to add up before a person should look at it.
const STUCK: SignedDuration = SignedDuration::from_hours(3 * 24);

/// How asking went.
#[derive(Debug)]
pub struct Asked {
    pub season: &'static str,
    /// What ASA had, or why there is no answer to go by. That is no worse than not
    /// having asked, so it doesn't fail the pass.
    pub found: Result<Found, String>,
    /// Whether ASA answered at all.
    pub answered: bool,
    pub started: Instant,
    pub took: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    /// How many matches ASA listed.
    pub matches: usize,
    pub outcome: Outcome,
    /// Why the list doesn't add up, if it doesn't.
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// ASA has no matches.
    None,
    /// It has some, but they don't add up.
    Incomplete,
    /// They haven't for three days. It is said once.
    Stuck,
    /// The season is in.
    Added,
}

impl Outcome {
    /// Its name in the telemetry registry.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Incomplete => "incomplete",
            Self::Stuck => "stuck",
            Self::Added => "added",
        }
    }
}

impl Asked {
    /// Writes how it went to the log.
    pub fn log(&self) {
        let season = self.season;
        match &self.found {
            Err(problem) => eprintln!("next season: {season}: {problem}"),
            Ok(Found {
                matches,
                outcome,
                reason,
            }) => {
                let reason = reason.as_ref().map(|reason| format!(", because {reason}"));
                let reason = reason.unwrap_or_default();
                let outcome = outcome.name();
                println!("next season: {season}: ASA has {matches} matches: {outcome}{reason}");
            }
        }
    }
}

/// Asks for the next season, if the current one is over and it is time to. `listed` is
/// every season in the program's list, which may have the next one's facts.
pub fn ask(
    folder: &Folder,
    asa: &Client,
    listed: &'static [Stage],
    now: Timestamp,
) -> Result<Option<Asked>, String> {
    let catalog = seasons::read(folder, listed)?;
    let Some(next) = seasons::next(listed, catalog) else {
        return Ok(None);
    };
    let season = match &next {
        Next::Listed(stages) => stages[0].season,
        Next::Unlisted { season, .. } => season,
    };
    let before = folder.next_season()?.filter(|last| last.season == season);
    let mut state = before.unwrap_or_else(|| NextSeason {
        season: season.into(),
        ..NextSeason::default()
    });
    let waiting =
        |since: Option<Timestamp>, wait| since.is_some_and(|since| !is_over(since, wait, now));
    if waiting(state.answered, DAILY) || waiting(state.failed, AFTER_FAILURE) {
        return Ok(None);
    }
    if !is_season_over(folder, catalog)? {
        return Ok(None);
    }

    let started = Instant::now();
    let looked = look(folder, asa, &next, now);
    let took = started.elapsed();
    let mut answered = true;
    let found = match looked {
        Ok(list) => {
            let found = Found {
                matches: list.count,
                outcome: outcome(&list, &state, now),
                reason: list.taken.as_ref().err().cloned(),
            };
            state.incomplete_since = list
                .taken
                .is_err()
                .then(|| state.incomplete_since.map_or(now, |since| since.min(now)));
            (state.answered, state.failed) = (Some(now), None);
            state.matches = list.count;
            if let (Outcome::Added, Ok(matches)) = (found.outcome, list.taken) {
                arrive(folder, catalog, list.stage, matches, now)?;
            }
            Ok(found)
        }
        Err(Failure::Records(problem)) => return Err(problem),
        Err(Failure::Unanswered(problem)) => {
            answered = false;
            state.failed = Some(now);
            Err(problem)
        }
        Err(Failure::Rejected { reason, .. }) => {
            state.failed = Some(now);
            Err(reason)
        }
    };
    folder.save_next_season(&state)?;
    Ok(Some(Asked {
        season,
        found,
        answered,
        started,
        took,
    }))
}

/// Whether nothing is left of the current season. A Challenge Cup without matches
/// doesn't count: it may not have been played.
fn is_season_over(folder: &Folder, catalog: Catalog) -> Result<bool, String> {
    let mut regular_finished = false;
    let mut playoffs_finished = false;
    for stage in catalog.stages().iter().filter(|s| catalog.is_current(s)) {
        let matches = folder.stage(stage)?.map_or_else(Vec::new, |s| s.matches);
        if !matches.iter().all(Match::is_final) {
            return Ok(false);
        }
        let all_listed = match stage.size {
            Size::Filling(places) => matches.len() >= places,
            Size::Even { .. } | Size::Matches(_) => !matches.is_empty(),
        };
        if all_listed {
            match stage.kind {
                Kind::RegularSeason => regular_finished = true,
                Kind::Playoffs => playoffs_finished = true,
                _ => {}
            }
        }
    }
    Ok(regular_finished && playoffs_finished)
}

/// What ASA has of a season.
struct List {
    stage: Stage,
    count: usize,
    /// The matches, or why they don't add up.
    taken: Result<Vec<Match>, String>,
}

fn look(folder: &Folder, asa: &Client, next: &Next, now: Timestamp) -> Result<List, Failure> {
    let regular = |stages: &[Stage]| {
        let mut stages = stages.iter();
        let found = stages.find(|stage| stage.kind == Kind::RegularSeason);
        let missing = || Failure::Records("the next season has no regular season".into());
        found.copied().ok_or_else(missing)
    };
    let mut stage = match next {
        Next::Listed(stages) => regular(stages)?,
        Next::Unlisted { season, before } => regular(&seasons::like(before, season, 0))?,
    };
    let answer = asa.matches(&stage, &[]).map_err(Failure::Unanswered)?;
    let rows: Vec<MatchRow> = match asa::rows(&answer) {
        Ok(rows) => rows,
        Err(reason) => return Err(Failure::Rejected { reason, answer }),
    };
    if let Next::Unlisted { season, before } = next {
        let teams = rows.iter().flat_map(|row| [&row.home, &row.away]);
        let teams: BTreeSet<_> = teams.filter(|id| !id.trim().is_empty()).collect();
        stage = regular(&seasons::like(before, season, teams.len()))?;
    }

    let teams = folder.teams().map_err(Failure::Records)?;
    let take = |teams| accept::matches(&stage, true, &[], &MatchTimes::new(), teams, &answer, now);
    let taken = match take(&teams) {
        Err(Refusal::UnknownTeams(_)) => take(&fetch_teams(folder, asa, &teams)?),
        taken => taken,
    };
    let taken = taken.map(|taken| taken.matches);
    let taken = taken.map_err(|refusal| refusal.to_string());
    let taken = match next {
        Next::Listed(_) => taken,
        Next::Unlisted { .. } => taken.and_then(|matches| {
            check_everyone_hosts_everyone(&stage, &matches)?;
            Ok(matches)
        }),
    };
    if let Err(reason) = &taken {
        // It helps a person who has to look at it.
        let rejected = Rejected {
            at: now,
            reason: reason.clone(),
            answer,
        };
        let saved = folder.save_rejected(&stage, &rejected);
        saved.map_err(Failure::Records)?;
    }
    Ok(List {
        stage,
        count: rows.len(),
        taken,
    })
}

/// How to tell a whole schedule when nobody has said how large it is. It was so in
/// every season from 2022 to 2026, and in none before.
fn check_everyone_hosts_everyone(stage: &Stage, matches: &[Match]) -> Result<(), String> {
    if matches.is_empty() {
        return Ok(());
    }
    let pairs: BTreeSet<_> = matches.iter().map(|m| (&m.home, &m.away)).collect();
    let teams: BTreeSet<_> = matches.iter().flat_map(|m| [&m.home, &m.away]).collect();
    if pairs.len() != matches.len() || pairs.len() != teams.len() * (teams.len() - 1) {
        return Err("not every team hosts every other once".into());
    }
    // Fewer couldn't be a season: it would send everyone to the Playoffs.
    let places = stage.league.map_or(0, |league| league.playoff_places());
    if teams.len() <= places {
        return Err(format!("it has only {} teams", teams.len()));
    }
    Ok(())
}

/// `state` is from before this answer.
fn outcome(list: &List, state: &NextSeason, now: Timestamp) -> Outcome {
    match &list.taken {
        Ok(matches) if matches.is_empty() => return Outcome::None,
        Ok(_) => return Outcome::Added,
        Err(_) => {}
    }
    let is_stuck = |at: Timestamp| {
        let since = state.incomplete_since;
        since.is_some_and(|since| at.duration_since(since) >= STUCK)
    };
    if is_stuck(now) && !state.answered.is_some_and(is_stuck) {
        Outcome::Stuck
    } else {
        Outcome::Incomplete
    }
}

/// Saves the season's matches. That comes last, because it makes the season arrive.
fn arrive(
    folder: &Folder,
    catalog: Catalog,
    stage: Stage,
    matches: Vec<Match>,
    now: Timestamp,
) -> Result<(), String> {
    // The season before becomes a past one, whose stages all need matches. An empty
    // record says that a stage of it never had any.
    for progress in progress(folder, catalog)? {
        if progress.current && progress.matches.is_empty() {
            let record = records::Stage {
                changed: now,
                matches: Vec::new(),
            };
            folder.save_stage(progress.stage, &record)?;
        }
    }
    let mut checks = folder.checks()?;
    let check = StageChecks {
        matches: Some(now),
        ..StageChecks::default()
    };
    checks.insert(stage.key(), check);
    folder.save_checks(&checks)?;
    let changed = now;
    folder.save_stage(&stage, &records::Stage { changed, matches })
}
