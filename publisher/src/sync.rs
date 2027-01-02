//! Asks ASA for what is due and takes in the answers.

mod accept;
mod due;
pub mod next_season;

use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::asa::{self, Client, StadiumRow, THIRDS};
use crate::catalog::{Catalog, Kind, Size, Stage};
use crate::records::{
    self, Folder, Match, Passing, Rejected, Shots, Stadium, StageChecks, Status, Team, Teams,
};
use crate::venues;

use accept::Refusal;
use due::{
    Check, IN_PROGRESS, Progress, Subject, Urgency, describe, due, failing, is_over,
    passing_interval, shots_interval,
};

/// The most checks in one pass.
const MAX_CHECKS: usize = 3;

/// What a pass did.
#[derive(Debug)]
pub struct Report {
    /// One line for each check that ASA answered well.
    pub done: Vec<String>,
    /// What went wrong. Whatever was asked for is still due, at once if ASA
    /// didn't answer, or in an hour if we couldn't use an answer about a whole
    /// stage. It also has what keeps going wrong in the current season, even while
    /// that waits, so that no pass in between counts as a good one.
    pub problems: Vec<String>,
    /// What came of asking where some stadiums are, if any were new. The site guesses
    /// without an answer, so this isn't one of the problems.
    pub stadiums: Option<Result<String, String>>,
    /// How each check went, in turn.
    pub checks: Vec<Checked>,
    pub loading: Loading,
}

impl Report {
    /// Writes what the pass did to the log.
    pub fn log(&self) {
        for line in &self.done {
            println!("sync: {line}");
        }
        for problem in &self.problems {
            eprintln!("sync: {problem}");
        }
        match &self.stadiums {
            Some(Ok(found)) => println!("sync: {found}"),
            Some(Err(problem)) => eprintln!("sync: {problem}"),
            None => {}
        }
        if self.done.is_empty() && self.problems.is_empty() {
            println!("sync: nothing is due");
        }
    }
}

/// How a check went.
#[derive(Debug)]
pub struct Checked {
    pub stage: &'static Stage,
    /// `matches`, `xg`, `shots`, or `passing`.
    pub subject: &'static str,
    /// How many matches it named, or 0 if it asked for the whole stage.
    pub asked: usize,
    /// Whether ASA answered at all.
    pub answered: bool,
    /// How many matches changed, if we could use the answer.
    pub changed: Option<usize>,
    pub problems: Vec<String>,
    pub started: Instant,
    pub took: Duration,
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

/// Makes the checks that are due, one at a time. What's due is worked out again
/// after each, so a new stage's xG follows its matches in the same pass.
pub fn run(
    folder: &Folder,
    asa: &Client,
    catalog: Catalog,
    now: Timestamp,
) -> Result<Report, String> {
    pass(folder, asa, catalog, now, false)
}

/// Makes a pass, and then more that only load stages, until all are loaded or
/// the rest have to wait. `each` gets every pass's report.
pub fn run_until_loaded(
    folder: &Folder,
    asa: &Client,
    catalog: Catalog,
    pause: Duration,
    mut clock: impl FnMut() -> Result<Timestamp, String>,
    mut each: impl FnMut(&Report),
) -> Result<Loading, String> {
    let mut report = run(folder, asa, catalog, clock()?)?;
    loop {
        each(&report);
        if report.loading != Loading::More {
            return Ok(report.loading);
        }
        thread::sleep(pause);
        report = pass(folder, asa, catalog, clock()?, true)?;
    }
}

fn pass(
    folder: &Folder,
    asa: &Client,
    catalog: Catalog,
    now: Timestamp,
    only_load: bool,
) -> Result<Report, String> {
    let mut done = Vec::new();
    let mut problems = Vec::new();
    let mut checks = Vec::new();
    let mut answering = true;
    // The subjects that only add to the rest, and that ASA didn't answer about.
    let mut unanswered = Vec::new();
    let mut routine_past = false;
    let mut tried = Vec::new();
    let mut stages_now = progress(folder, catalog)?;
    for _ in 0..MAX_CHECKS {
        let next = due(&stages_now, now)
            .into_iter()
            .filter(|check| check.loads || !only_load)
            .filter(|check| !unanswered.contains(&check.subject))
            .filter(|check| check.urgency != Urgency::RoutinePast || !routine_past)
            // Named matches stay due after a bad answer, but for the next pass.
            .find(|check| !tried.contains(check));
        let Some(check) = next else { break };
        routine_past |= check.urgency == Urgency::RoutinePast;
        tried.push(check.clone());
        let (started, earlier) = (Instant::now(), problems.len());
        let ours = stages_now.iter().find(|p| p.stage == check.stage);
        let ours = ours.map_or(&[][..], |p| &p.matches);
        let made = make(&check, ours, folder, asa, now, &mut problems);
        let any_changed = matches!(made, Ok(1..));
        let mut checked = Checked {
            stage: check.stage,
            subject: match check.subject {
                Subject::Matches => "matches",
                Subject::Xg => "xg",
                Subject::Shots => "shots",
                Subject::Passing => "passing",
            },
            asked: check.matches.len(),
            answered: !matches!(made, Err(Failure::Unanswered(_))),
            changed: made.as_ref().ok().copied(),
            problems: Vec::new(),
            started,
            took: started.elapsed(),
        };
        match made {
            Ok(changed) => {
                done.push(format!("{}: {changed} changed", describe(&check)));
            }
            Err(Failure::Unanswered(problem)) => {
                problems.push(problem);
                // Anything else would fail the same way. But trouble with only the
                // shots or passes mustn't hold up the rest.
                match check.subject {
                    Subject::Shots | Subject::Passing => unanswered.push(check.subject),
                    Subject::Matches | Subject::Xg => answering = false,
                }
            }
            Err(Failure::Rejected { reason, answer }) => {
                problems.push(format!("{}: rejected, {reason}", describe(&check)));
                let rejected = Rejected {
                    at: now,
                    reason,
                    answer,
                };
                folder.save_rejected(check.stage, &rejected)?;
                let only_named = matches!(check.subject, Subject::Shots | Subject::Passing);
                if check.matches.is_empty() || only_named {
                    update_checks(folder, &check, |times| times.failed(check.subject, now))?;
                }
            }
            Err(Failure::Records(problem)) => return Err(problem),
        }
        checked.problems = problems[earlier..].to_vec();
        checks.push(checked);
        // Only the stage that was checked can have changed.
        let same = stages_now
            .into_iter()
            .filter(|p| !any_changed || p.stage != check.stage)
            .map(|p| (p.stage.key(), (p.matches, p.shots, p.passing)))
            .collect();
        stages_now = progress_with(folder, catalog, same)?;
        if !answering {
            break;
        }
    }
    let stadiums = if answering {
        find_stadiums(folder, asa, &stages_now, now)?
    } else {
        None
    };
    problems.extend(failing(&stages_now, &tried, now));
    let can_load = |check: &Check| check.loads && !unanswered.contains(&check.subject);
    let loading = if stages_now.iter().all(Progress::is_loaded) {
        Loading::Done
    } else if answering && due(&stages_now, now).iter().any(can_load) {
        Loading::More
    } else {
        Loading::Stuck
    };
    Ok(Report {
        done,
        problems,
        stadiums,
        checks,
        loading,
    })
}

fn progress(folder: &Folder, catalog: Catalog) -> Result<Vec<Progress>, String> {
    progress_with(folder, catalog, BTreeMap::new())
}

/// The same, with the matches, shots, and passes of some stages known already, by the
/// stages' keys.
fn progress_with(
    folder: &Folder,
    catalog: Catalog,
    mut known: BTreeMap<String, (Vec<Match>, Shots, Passing)>,
) -> Result<Vec<Progress>, String> {
    let mut checks = folder.checks()?;
    let mut all = Vec::new();
    for stage in catalog.stages() {
        let (matches, shots, passing) = match known.remove(&stage.key()) {
            Some(known) => known,
            None => (
                folder.stage(stage)?.map_or_else(Vec::new, |s| s.matches),
                folder.shots(stage)?,
                folder.passing(stage)?,
            ),
        };
        let all_listed = match stage.size {
            Size::Filling(places) => matches.len() >= places,
            Size::Even { .. } | Size::Matches(_) => !matches.is_empty(),
        };
        all.push(Progress {
            stage,
            current: catalog.is_current(stage),
            last: checks.remove(&stage.key()).unwrap_or_default(),
            any_played: matches.iter().any(|m| m.status == Status::FullTime),
            finished: all_listed && matches.iter().all(Match::is_final),
            filling: false,
            matches,
            shots,
            passing,
        });
    }
    // Teams qualify when the regular season ends.
    let ended: Vec<_> = all
        .iter()
        .filter(|p| p.stage.kind == Kind::RegularSeason && p.finished)
        .map(|p| p.stage.season)
        .collect();
    for progress in &mut all {
        progress.filling = matches!(progress.stage.size, Size::Filling(_))
            && !progress.finished
            && ended.contains(&progress.stage.season);
    }
    Ok(all)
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

/// Asks for one check and records the answer. `ours` are the stage's matches in the
/// records. Returns how many of them changed.
fn make(
    check: &Check,
    ours: &[Match],
    folder: &Folder,
    asa: &Client,
    now: Timestamp,
    problems: &mut Vec<String>,
) -> Result<usize, Failure> {
    let stage = check.stage;
    let save = |matches: &[Match]| {
        let changed = count_changed(ours, matches);
        if changed > 0 {
            let record = records::Stage {
                changed: now,
                matches: matches.to_vec(),
            };
            folder.save_stage(stage, &record)?;
        }
        Ok(changed)
    };
    match check.subject {
        Subject::Matches => {
            let taken = fetch_matches(check, ours, folder, asa, now)?;
            let changed = save(&taken.matches).map_err(Failure::Records)?;
            update_checks(folder, check, |times| {
                times.succeeded(check, &taken.matches, now);
                times.missing = taken.missing;
            })
            .map_err(Failure::Records)?;
            Ok(changed)
        }
        Subject::Xg => {
            let (matches, complete) = fetch_xg(check, ours, asa, problems)?;
            let changed = save(&matches).map_err(Failure::Records)?;
            update_checks(folder, check, |times| {
                if complete {
                    times.succeeded(check, &matches, now);
                } else if check.matches.is_empty() {
                    times.failed(Subject::Xg, now);
                } else {
                    // They are still due.
                    times.match_xg.retain(|id, _| !check.matches.contains(id));
                }
            })
            .map_err(Failure::Records)?;
            Ok(changed)
        }
        Subject::Shots => fetch_shots(check, ours, folder, asa, now, problems),
        Subject::Passing => fetch_passing(check, ours, folder, asa, now, problems),
    }
}

/// Asks for some matches' shots and records them. Those that ASA leaves out, or that
/// don't add up, stay as they are.
fn fetch_shots(
    check: &Check,
    ours: &[Match],
    folder: &Folder,
    asa: &Client,
    now: Timestamp,
    problems: &mut Vec<String>,
) -> Result<usize, Failure> {
    let asked = &check.matches;
    let answer = asa.shots(asked).map_err(Failure::Unanswered)?;
    let taken = match accept::shots(ours, asked, &answer) {
        Ok(taken) => taken,
        Err(reason) => return Err(Failure::Rejected { reason, answer }),
    };
    if let Some(first) = taken.wrong.first() {
        problems.push(format!(
            "{}: {} matches' shots don't add up, such as {first}",
            describe(check),
            taken.wrong.len()
        ));
    }
    let mut kept = folder.shots(check.stage).map_err(Failure::Records)?;
    let mut changed = 0;
    for (id, shots) in taken.shots {
        if kept.get(&id) != Some(&shots) {
            changed += 1;
            kept.insert(id, shots);
        }
    }
    if changed > 0 {
        // A match can be dropped from the Playoffs.
        kept.retain(|id, _| ours.iter().any(|m| m.id == *id));
        let saved = folder.save_shots(check.stage, &kept);
        saved.map_err(Failure::Records)?;
    }
    update_checks(folder, check, |times| {
        times.shots_failed = None;
        times.wrong_shots.retain(|id| !asked.contains(id));
        times.wrong_shots.extend(taken.wrong);
        let asked = asked.iter().map(|id| (id.clone(), now));
        times.match_shots.extend(asked);
        // Only those that may be asked for again.
        times.match_shots.retain(|id, _| {
            let m = ours.iter().find(|m| m.id == *id);
            m.is_some_and(|m| {
                let wrong = times.wrong_shots.contains(id);
                shots_interval(m, kept.get(id), wrong, check.current, now).is_some()
            })
        });
    })
    .map_err(Failure::Records)?;
    Ok(changed)
}

/// The same for some matches' passes, in a request for each third of the field.
fn fetch_passing(
    check: &Check,
    ours: &[Match],
    folder: &Folder,
    asa: &Client,
    now: Timestamp,
    problems: &mut Vec<String>,
) -> Result<usize, Failure> {
    let asked = &check.matches;
    // A check names matches that we have, so there are dates.
    let Some(dates) = dates(ours, asked) else {
        return Ok(0);
    };
    let ask = |third| {
        let answer = asa.passing(check.stage, dates, third);
        let answer = answer.map_err(Failure::Unanswered)?;
        accept::passing_rows(&answer).map_err(|reason| Failure::Rejected { reason, answer })
    };
    let [own, middle, last] = THIRDS;
    let answers = [ask(own)?, ask(middle)?, ask(last)?];
    let taken = accept::passing(ours, asked, &answers);
    if let Some(first) = taken.wrong.first() {
        problems.push(format!(
            "{}: {} matches' passes don't add up, such as {first}",
            describe(check),
            taken.wrong.len()
        ));
    }
    let mut kept = folder.passing(check.stage).map_err(Failure::Records)?;
    let mut changed = 0;
    for (id, passing) in taken.passing {
        if kept.get(&id) != Some(&passing) {
            changed += 1;
            kept.insert(id, passing);
        }
    }
    if changed > 0 {
        let saved = folder.save_passing(check.stage, &kept);
        saved.map_err(Failure::Records)?;
    }
    update_checks(folder, check, |times| {
        times.passing_failed = None;
        let asked = asked.iter().map(|id| (id.clone(), now));
        times.match_passing.extend(asked);
        // Only those that may be asked for again.
        times.match_passing.retain(|id, _| {
            let m = ours.iter().find(|m| m.id == *id);
            m.is_some_and(|m| passing_interval(m, kept.get(id), check.current, now).is_some())
        });
    })
    .map_err(Failure::Records)?;
    Ok(changed)
}

fn fetch_matches(
    check: &Check,
    ours: &[Match],
    folder: &Folder,
    asa: &Client,
    now: Timestamp,
) -> Result<accept::Taken, Failure> {
    let Check {
        stage,
        current,
        matches: asked,
        ..
    } = check;
    let answer = asa.matches(stage, asked).map_err(Failure::Unanswered)?;
    let teams = folder.teams().map_err(Failure::Records)?;
    let checks = folder.checks().map_err(Failure::Records)?;
    let missing = checks.get(&stage.key()).map(|times| times.missing.clone());
    let missing = missing.unwrap_or_default();
    let take = |teams: &Teams| {
        if asked.is_empty() {
            return accept::matches(stage, *current, ours, &missing, teams, &answer, now);
        }
        let matches = accept::named_matches(ours, asked, teams, &answer)?;
        // Being left out of this says nothing.
        let missing = missing.clone();
        Ok(accept::Taken { matches, missing })
    };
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
    check: &Check,
    ours: &[Match],
    asa: &Client,
    problems: &mut Vec<String>,
) -> Result<(Vec<Match>, bool), Failure> {
    let Check {
        stage,
        current,
        matches: asked,
        ..
    } = check;
    let answer = asa.xg(stage, asked).map_err(Failure::Unanswered)?;
    let rows = if asked.is_empty() {
        accept::xg_rows(*current, ours, &answer)
    } else {
        accept::named_xg_rows(ours, asked, &answer)
    };
    let xg = match rows {
        Ok(rows) => rows,
        Err(reason) => return Err(Failure::Rejected { reason, answer }),
    };
    let mut matches = accept::xg(ours, &xg);
    if xg.is_empty() {
        return Ok((matches, true));
    }
    let name = describe(check);
    let dates = if asked.is_empty() {
        None
    } else {
        let ids: Vec<_> = xg.iter().map(|row| row.id.clone()).collect();
        dates(ours, &ids)
    };
    let split = asa.penalties(stage, dates);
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

/// The dates that the matches with these IDs were played on. We don't know which time
/// zone ASA's dates are in, so there's a day more on each side.
fn dates(ours: &[Match], ids: &[String]) -> Option<[Date; 2]> {
    let kickoffs = || {
        let played = ours.iter().filter(|m| ids.contains(&m.id));
        played.map(|m| TimeZone::UTC.to_datetime(m.kickoff).date())
    };
    let first = kickoffs().min()?.yesterday().ok()?;
    let last = kickoffs().max()?.tomorrow().ok()?;
    Some([first, last])
}

fn update_checks(
    folder: &Folder,
    check: &Check,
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

/// Asks where the stadiums are that matches name and the program doesn't list. It's once
/// for each, and then once a week while ASA doesn't say.
fn find_stadiums(
    folder: &Folder,
    asa: &Client,
    stages: &[Progress],
    now: Timestamp,
) -> Result<Option<Result<String, String>>, String> {
    let mut kept = folder.stadiums()?;
    let named = stages.iter().flat_map(|progress| &progress.matches);
    let named: BTreeSet<_> = named.filter_map(|m| m.stadium.as_ref()).collect();
    let is_due = |id: &str| {
        !venues::is_listed(id)
            && kept.get(id).is_none_or(|stadium| {
                stadium.state.is_empty() && is_over(stadium.asked, IN_PROGRESS, now)
            })
    };
    let due: Vec<_> = named.into_iter().filter(|id| is_due(id)).collect();
    if due.is_empty() {
        return Ok(None);
    }
    let answer = asa.stadiums();
    let rows = answer.and_then(|answer| {
        let rows = asa::rows::<StadiumRow>(&answer);
        rows.map_err(|reason| format!("the stadium list: rejected, {reason}"))
    });
    let mut rows = match rows {
        Ok(rows) => rows,
        Err(problem) => return Ok(Some(Err(problem))),
    };
    for &id in &due {
        let at = rows.iter().position(|row| row.id == *id);
        let row = at.map(|at| rows.swap_remove(at));
        let (name, state) = row.map_or_else(Default::default, |row| (row.name, row.state));
        let stadium = Stadium {
            name,
            state,
            asked: now,
        };
        kept.insert(id.clone(), stadium);
    }
    folder.save_stadiums(&kept)?;
    let located = due.iter().filter(|id| !kept[**id].state.is_empty()).count();
    let found = format!("stadiums: found where {located} of {} are", due.len());
    Ok(Some(Ok(found)))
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
