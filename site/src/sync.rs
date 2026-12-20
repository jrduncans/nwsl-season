//! Asks ASA for what is due and takes in the answers.

mod accept;

use std::collections::BTreeMap;
use std::thread;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use crate::asa::{self, Client};
use crate::catalog::{Kind, Size, Stage};
use crate::records::{self, Folder, Match, Rejected, StageChecks, Status, Team, Teams};

use accept::Refusal;

/// The most checks in one pass.
const MAX_CHECKS: usize = 3;

/// How often a whole stage is checked again while ASA's list of it is likely to
/// change, while it has matches to play, and after that.
const CHANGING: SignedDuration = SignedDuration::from_hours(1);
const IN_PROGRESS: SignedDuration = SignedDuration::from_hours(7 * 24);
const FINISHED: SignedDuration = SignedDuration::from_hours(30 * 24);

/// How long to wait after an answer we couldn't use. Asking again at once would
/// most likely get the same one.
const AFTER_FAILURE: SignedDuration = SignedDuration::from_hours(1);

/// What a pass did.
#[derive(Debug)]
pub struct Report {
    /// One line for each check that ASA answered well.
    pub done: Vec<String>,
    /// What went wrong. Whatever was asked for is still due, at once if ASA
    /// didn't answer, or in an hour if we couldn't use the answer.
    pub problems: Vec<String>,
    pub loading: Loading,
}

/// Whether every stage has been loaded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Loading {
    Done,
    /// Another pass can load more now.
    More,
    /// The rest have to wait, because of what went wrong.
    Stuck,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Subject {
    Matches,
    Xg,
}

/// A request for everything in a stage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Check {
    stage: &'static Stage,
    subject: Subject,
    urgency: Urgency,
}

/// The order checks are made in. The current season comes first, so a past one
/// that keeps failing can't hold it up.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Urgency {
    /// The current season has a stage that was never loaded.
    Load,
    /// ASA's list is likely to change.
    Changing,
    Routine,
    LoadPast,
    /// Only one of these is made in a pass.
    RoutinePast,
}

impl Urgency {
    fn loads(self) -> bool {
        matches!(self, Self::Load | Self::LoadPast)
    }
}

/// What decides whether a stage is due.
struct Progress {
    stage: &'static Stage,
    last: StageChecks,
    any_played: bool,
    /// Nothing is left to play or to publish.
    finished: bool,
    /// Teams have qualified for places that ASA hasn't listed.
    places_to_fill: bool,
}

impl Progress {
    fn is_loaded(&self) -> bool {
        self.last.matches.is_some() && (self.last.xg.is_some() || !self.any_played)
    }
}

/// Makes the checks that are due, one at a time. What's due is worked out again
/// after each, so a new stage's xG follows its matches in the same pass.
pub fn run(
    folder: &Folder,
    asa: &Client,
    stages: &'static [Stage],
    now: Timestamp,
) -> Result<Report, String> {
    pass(folder, asa, stages, now, false)
}

/// Makes a pass, and then more that only load stages, until all are loaded or
/// the rest have to wait. `each` gets every pass's report.
pub fn run_until_loaded(
    folder: &Folder,
    asa: &Client,
    stages: &'static [Stage],
    pause: Duration,
    mut clock: impl FnMut() -> Result<Timestamp, String>,
    mut each: impl FnMut(&Report),
) -> Result<Loading, String> {
    let mut report = run(folder, asa, stages, clock()?)?;
    loop {
        each(&report);
        if report.loading != Loading::More {
            return Ok(report.loading);
        }
        thread::sleep(pause);
        report = pass(folder, asa, stages, clock()?, true)?;
    }
}

fn pass(
    folder: &Folder,
    asa: &Client,
    stages: &'static [Stage],
    now: Timestamp,
    only_load: bool,
) -> Result<Report, String> {
    let mut done = Vec::new();
    let mut problems = Vec::new();
    let mut answering = true;
    let mut routine_past = false;
    for _ in 0..MAX_CHECKS {
        let next = due(&progress(folder, stages)?, now)
            .into_iter()
            .filter(|check| check.urgency.loads() || !only_load)
            .find(|check| check.urgency != Urgency::RoutinePast || !routine_past);
        let Some(check) = next else { break };
        routine_past |= check.urgency == Urgency::RoutinePast;
        let failed = match make(check, folder, asa, now, &mut problems) {
            Ok(changed) => {
                done.push(format!("{}: {changed} changed", describe(check)));
                continue;
            }
            Err(failed) => failed,
        };
        match failed {
            Failure::Unanswered(problem) => {
                // Anything else would fail the same way.
                problems.push(problem);
                answering = false;
                break;
            }
            Failure::Rejected { reason, answer } => {
                problems.push(format!("{}: rejected, {reason}", describe(check)));
                let rejected = Rejected {
                    at: now,
                    reason,
                    answer,
                };
                folder.save_rejected(check.stage, &rejected)?;
                update_checks(folder, check, |times| times.failed(check.subject, now))?;
            }
            Failure::Records(problem) => return Err(problem),
        }
    }
    let progress = progress(folder, stages)?;
    let loading = if progress.iter().all(Progress::is_loaded) {
        Loading::Done
    } else if answering && due(&progress, now).iter().any(|c| c.urgency.loads()) {
        Loading::More
    } else {
        Loading::Stuck
    };
    Ok(Report {
        done,
        problems,
        loading,
    })
}

fn progress(folder: &Folder, stages: &'static [Stage]) -> Result<Vec<Progress>, String> {
    let mut checks = folder.checks()?;
    let mut all = Vec::new();
    for stage in stages {
        let matches = folder.stage(stage)?.map_or_else(Vec::new, |s| s.matches);
        let all_listed = match stage.size {
            Size::Filling(places) => matches.len() >= places,
            Size::Even { .. } | Size::Matches(_) => !matches.is_empty(),
        };
        all.push(Progress {
            stage,
            last: checks.remove(&stage.key()).unwrap_or_default(),
            any_played: matches.iter().any(|m| m.status == Status::FullTime),
            finished: all_listed && matches.iter().all(Match::is_final),
            places_to_fill: !all_listed && matches!(stage.size, Size::Filling(_)),
        });
    }
    // Teams qualify when the regular season ends.
    let ended: Vec<_> = all
        .iter()
        .filter(|p| p.stage.kind == Kind::RegularSeason && p.finished)
        .map(|p| p.stage.season)
        .collect();
    for progress in &mut all {
        progress.places_to_fill &= ended.contains(&progress.stage.season);
    }
    Ok(all)
}

/// The checks that are due, most urgent first, and the newest season first among
/// equals.
fn due(stages: &[Progress], now: Timestamp) -> Vec<Check> {
    let mut checks = Vec::new();
    for progress in stages {
        let Progress { stage, last, .. } = progress;
        let current = stage.is_current();
        let routine = if progress.finished {
            FINISHED
        } else {
            IN_PROGRESS
        };
        let changing = progress.places_to_fill || !last.missing.is_empty();
        let mut consider =
            |subject, done: Option<Timestamp>, failed: Option<Timestamp>, changing| {
                let since = |then| now.duration_since(then);
                if failed.is_some_and(|failed| since(failed) < AFTER_FAILURE) {
                    return;
                }
                let urgency = match (done, current) {
                    (None, true) => Urgency::Load,
                    (None, false) => Urgency::LoadPast,
                    (Some(done), true) if changing && since(done) >= CHANGING => Urgency::Changing,
                    (Some(done), true) if since(done) >= routine => Urgency::Routine,
                    (Some(done), false) if since(done) >= routine => Urgency::RoutinePast,
                    _ => return,
                };
                checks.push(Check {
                    stage,
                    subject,
                    urgency,
                });
            };
        consider(
            Subject::Matches,
            last.matches,
            last.matches_failed,
            changing,
        );
        // There is none to ask for until a match has been played.
        if progress.any_played {
            consider(Subject::Xg, last.xg, last.xg_failed, false);
        }
    }
    checks.sort_by_key(|check| check.urgency);
    checks
}

enum Failure {
    /// ASA couldn't be reached, or didn't answer.
    Unanswered(String),
    Rejected {
        reason: String,
        answer: String,
    },
    /// The records couldn't be read or written.
    Records(String),
}

/// Asks for one check and records the answer. Returns how many matches changed.
fn make(
    check: Check,
    folder: &Folder,
    asa: &Client,
    now: Timestamp,
    problems: &mut Vec<String>,
) -> Result<usize, Failure> {
    let stage = check.stage;
    let record = folder.stage(stage).map_err(Failure::Records)?;
    let ours = record.map_or_else(Vec::new, |record| record.matches);
    let save = |matches: Vec<Match>| {
        let changed = count_changed(&ours, &matches);
        if changed > 0 {
            let record = records::Stage {
                changed: now,
                matches,
            };
            folder.save_stage(stage, &record)?;
        }
        Ok(changed)
    };
    match check.subject {
        Subject::Matches => {
            let taken = fetch_matches(stage, &ours, folder, asa, now)?;
            let changed = save(taken.matches).map_err(Failure::Records)?;
            update_checks(folder, check, |times| {
                times.succeeded(Subject::Matches, now);
                times.missing = taken.missing;
            })
            .map_err(Failure::Records)?;
            Ok(changed)
        }
        Subject::Xg => {
            let (matches, complete) = fetch_xg(check, &ours, asa, problems)?;
            let changed = save(matches).map_err(Failure::Records)?;
            update_checks(folder, check, |times| {
                if complete {
                    times.succeeded(Subject::Xg, now);
                } else {
                    times.failed(Subject::Xg, now);
                }
            })
            .map_err(Failure::Records)?;
            Ok(changed)
        }
    }
}

fn fetch_matches(
    stage: &Stage,
    ours: &[Match],
    folder: &Folder,
    asa: &Client,
    now: Timestamp,
) -> Result<accept::Taken, Failure> {
    let answer = asa.matches(stage).map_err(Failure::Unanswered)?;
    let teams = folder.teams().map_err(Failure::Records)?;
    let checks = folder.checks().map_err(Failure::Records)?;
    let missing = checks.get(&stage.key()).map(|times| times.missing.clone());
    let missing = missing.unwrap_or_default();
    let take = |teams: &Teams| accept::matches(stage, ours, &missing, teams, &answer, now);
    let taken = match take(&teams) {
        Err(Refusal::UnknownTeams(_)) => take(&fetch_teams(folder, asa, &teams)?),
        taken => taken,
    };
    taken.map_err(|refusal| Failure::Rejected {
        reason: refusal.to_string(),
        answer: answer.clone(),
    })
}

/// Our matches with ASA's xG, and whether the penalties came too. The match xG
/// stands without them, but both have to be asked for again.
fn fetch_xg(
    check: Check,
    ours: &[Match],
    asa: &Client,
    problems: &mut Vec<String>,
) -> Result<(Vec<Match>, bool), Failure> {
    let answer = asa.xg(check.stage).map_err(Failure::Unanswered)?;
    let xg = match accept::xg_rows(check.stage, ours, &answer) {
        Ok(rows) => rows,
        Err(reason) => return Err(Failure::Rejected { reason, answer }),
    };
    let mut matches = accept::xg(ours, &xg);
    if xg.is_empty() {
        return Ok((matches, true));
    }
    let name = describe(check);
    let split = asa.penalties(check.stage);
    match split.and_then(|answer| asa::rows(&answer)) {
        Ok(rows) => {
            if let Some(problem) = accept::penalties(&mut matches, &xg, &rows) {
                problems.push(format!("{name}: {problem}"));
            }
            Ok((matches, true))
        }
        Err(problem) => {
            problems.push(format!("{name}: no penalties, {problem}"));
            Ok((matches, false))
        }
    }
}

impl StageChecks {
    fn succeeded(&mut self, subject: Subject, now: Timestamp) {
        match subject {
            Subject::Matches => (self.matches, self.matches_failed) = (Some(now), None),
            Subject::Xg => (self.xg, self.xg_failed) = (Some(now), None),
        }
    }

    fn failed(&mut self, subject: Subject, now: Timestamp) {
        match subject {
            Subject::Matches => self.matches_failed = Some(now),
            Subject::Xg => self.xg_failed = Some(now),
        }
    }
}

fn update_checks(
    folder: &Folder,
    check: Check,
    update: impl FnOnce(&mut StageChecks),
) -> Result<(), String> {
    let mut checks = folder.checks()?;
    update(checks.entry(check.stage.key()).or_default());
    folder.save_checks(&checks)
}

/// Gets the team list, because a match named a team that `ours` lacks.
fn fetch_teams(folder: &Folder, asa: &Client, ours: &Teams) -> Result<Teams, Failure> {
    let answer = asa.teams().map_err(Failure::Unanswered)?;
    let rows = accept::teams(&answer).map_err(|reason| Failure::Rejected {
        reason: format!("the team list: {reason}"),
        answer,
    })?;
    let mut teams = ours.clone();
    teams.extend(rows.into_iter().map(|row| {
        let team = Team {
            name: row.name,
            short_name: row.short_name,
            code: row.code,
        };
        (row.id, team)
    }));
    if teams != *ours {
        folder.save_teams(&teams).map_err(Failure::Records)?;
    }
    Ok(teams)
}

/// How many matches are new, different or gone.
fn count_changed(old: &[Match], new: &[Match]) -> usize {
    let mut before: BTreeMap<_, _> = old.iter().map(|m| (&m.id, m)).collect();
    let different = new
        .iter()
        .filter(|m| before.remove(&m.id) != Some(m))
        .count();
    different + before.len()
}

fn describe(check: Check) -> String {
    let subject = match check.subject {
        Subject::Matches => "matches",
        Subject::Xg => "xG",
    };
    format!("{} {subject}", check.stage.key())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::STAGES;

    fn now() -> Timestamp {
        "2026-12-19T12:00:00Z".parse().unwrap()
    }

    fn ago(hours: i64) -> Timestamp {
        now() - SignedDuration::from_hours(hours)
    }

    /// A finished stage, last checked some hours ago.
    fn finished(key: &str, hours: i64) -> Progress {
        Progress {
            stage: STAGES.iter().find(|stage| stage.key() == key).unwrap(),
            last: StageChecks {
                matches: Some(ago(hours)),
                xg: Some(ago(hours)),
                ..StageChecks::default()
            },
            any_played: true,
            finished: true,
            places_to_fill: false,
        }
    }

    fn names(stages: &[Progress]) -> Vec<String> {
        due(stages, now()).into_iter().map(describe).collect()
    }

    const DAY: i64 = 24;

    #[test]
    fn a_new_stage_needs_matches_and_then_xg() {
        let mut stage = finished("2016/regular-season", 0);
        stage.last = StageChecks::default();
        stage.any_played = false;
        // No xG to ask for until a match has been played.
        assert_eq!(names(&[stage]), ["2016/regular-season matches"]);

        let mut stage = finished("2016/regular-season", 0);
        stage.last.xg = None;
        assert_eq!(names(&[stage]), ["2016/regular-season xG"]);
    }

    #[test]
    fn a_finished_stage_waits_thirty_days_and_others_seven() {
        let both = ["2026/regular-season matches", "2026/regular-season xG"];
        let key = "2026/regular-season";
        assert_eq!(names(&[finished(key, 30 * DAY - 1)]), [""; 0]);
        assert_eq!(names(&[finished(key, 30 * DAY)]), both);
        let playing = |hours| Progress {
            finished: false,
            ..finished(key, hours)
        };
        assert_eq!(names(&[playing(7 * DAY - 1)]), [""; 0]);
        assert_eq!(names(&[playing(7 * DAY)]), both);
    }

    #[test]
    fn a_list_that_is_likely_to_change_waits_an_hour() {
        let filling = |hours| Progress {
            finished: false,
            places_to_fill: true,
            ..finished("2026/playoffs", hours)
        };
        assert_eq!(names(&[filling(0)]), [""; 0]);
        assert_eq!(names(&[filling(1)]), ["2026/playoffs matches"]);
        let mut missing = finished("2026/playoffs", 1);
        missing.last.missing.insert("match".into(), now());
        assert_eq!(names(&[missing]), ["2026/playoffs matches"]);
    }

    #[test]
    fn an_answer_we_could_not_use_holds_up_only_its_own_subject() {
        let mut stage = finished("2016/regular-season", 0);
        stage.last = StageChecks {
            xg_failed: Some(ago(0)),
            ..StageChecks::default()
        };
        assert_eq!(names(&[stage]), ["2016/regular-season matches"]);
        let mut stage = finished("2016/regular-season", 30 * DAY);
        stage.last.matches_failed = Some(ago(0));
        assert_eq!(names(&[stage]), ["2016/regular-season xG"]);
        let mut stage = finished("2016/regular-season", 30 * DAY);
        stage.last.matches_failed = Some(ago(1));
        assert_eq!(names(&[stage]).len(), 2);
    }

    #[test]
    fn the_current_season_comes_first() {
        let unloaded = |key| Progress {
            last: StageChecks::default(),
            any_played: false,
            ..finished(key, 0)
        };
        let mut missing = finished("2026/playoffs", 1);
        missing.last.missing.insert("match".into(), now());
        let mut routine = finished("2026/regular-season", 30 * DAY);
        routine.last.xg = Some(ago(0));
        let mut past = finished("2025/regular-season", 30 * DAY);
        past.last.xg = Some(ago(0));
        let stages = [
            routine,
            missing,
            unloaded("2026/challenge-cup-final"),
            past,
            unloaded("2025/playoffs"),
            unloaded("2016/playoffs"),
        ];
        assert_eq!(
            names(&stages),
            [
                "2026/challenge-cup-final matches",
                "2026/playoffs matches",
                "2026/regular-season matches",
                "2025/playoffs matches",
                "2016/playoffs matches",
                "2025/regular-season matches",
            ]
        );
    }
}
