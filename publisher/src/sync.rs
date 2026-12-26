//! Asks ASA for what is due and takes in the answers.

mod accept;
pub mod next_season;

use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::{Duration, Instant};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::asa::{self, Client, StadiumRow, XgRow};
use crate::build::explore::venues;
use crate::catalog::{Catalog, Kind, Size, Stage};
use crate::records::{
    self, Folder, Match, MatchShots, MatchTimes, Rejected, Shots, Stadium, StageChecks, Status,
    Team, Teams,
};

use accept::Refusal;

/// The most checks in one pass.
const MAX_CHECKS: usize = 3;

/// How often a whole stage is checked again while ASA's list of it is likely to
/// change, while it has matches to play, and after that.
const CHANGING: SignedDuration = SignedDuration::from_hours(1);
const IN_PROGRESS: SignedDuration = SignedDuration::from_hours(7 * 24);
const FINISHED: SignedDuration = SignedDuration::from_hours(30 * 24);

/// The same for the current season's Challenge Cup until ASA lists its matches. It can
/// be played within days of that.
const UNLISTED_CUP: SignedDuration = SignedDuration::from_hours(24);

/// When a match may have a result, counted from its kickoff.
const PLAYED: SignedDuration = SignedDuration::from_hours(2);

/// How long after kickoff to look often for a result and corrections to it, and
/// for its xG.
const RESULT_WINDOW: SignedDuration = SignedDuration::from_hours(3 * 24);
const XG_WINDOW: SignedDuration = SignedDuration::from_hours(5 * 24);

/// How often to look for corrections in that time, and for a result or xG that is
/// still missing after it. A match that has nothing yet is checked in every pass.
const CORRECTION: SignedDuration = SignedDuration::from_hours(6);

/// How long to wait after an answer about a whole stage, or about shots, that we couldn't
/// use. Asking again at once would most likely get the same one.
const AFTER_FAILURE: SignedDuration = SignedDuration::from_hours(1);

/// The most matches to ask for the shots of at once. A whole season's are close to the
/// largest answer that [`asa`] reads.
const MAX_SHOT_MATCHES: usize = 40;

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
    /// `matches`, `xg`, or `shots`.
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Subject {
    Matches,
    Xg,
    Shots,
}

/// A request for everything in a stage, or only for some of its matches.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Check {
    stage: &'static Stage,
    /// Whether it is in the current season.
    current: bool,
    subject: Subject,
    urgency: Urgency,
    /// The IDs of the matches to ask about. Empty for the whole stage.
    matches: Vec<String>,
    /// Whether it gets something that was never asked for.
    loads: bool,
}

/// The order checks are made in. The current season comes first, starting with
/// matches that were just played, so a past one that keeps failing can't hold it
/// up.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Urgency {
    /// The current season has matches that are due for a look at their results.
    Results,
    /// The current season has matches that are due for a look at their xG.
    MatchXg,
    /// The current season has a stage that was never loaded.
    Load,
    /// ASA's list is likely to change.
    Changing,
    Routine,
    /// The current season has matches that are due for a look at their shots.
    MatchShots,
    LoadPast,
    /// Only one of these is made in a pass.
    RoutinePast,
    PastShots,
}

impl Urgency {
    fn loads(self) -> bool {
        matches!(self, Self::Load | Self::LoadPast)
    }
}

/// What decides whether a stage is due.
#[expect(clippy::struct_excessive_bools, reason = "they are separate facts")]
struct Progress {
    stage: &'static Stage,
    /// Whether it is in the current season.
    current: bool,
    last: StageChecks,
    matches: Vec<Match>,
    shots: Shots,
    any_played: bool,
    /// Nothing is left to play or to publish.
    finished: bool,
    /// The Playoffs' teams are known, and it has matches left. ASA may still list more
    /// of them, or drop one, however many it lists now.
    filling: bool,
}

impl Progress {
    fn is_loaded(&self) -> bool {
        self.last.matches.is_some()
            && (self.last.xg.is_some() || !self.any_played)
            && self.wanting_shots().all(|m| self.asked_for_shots(&m.id))
    }

    /// The matches that have shots to ask for: those with a page and a result.
    fn wanting_shots(&self) -> impl Iterator<Item = &Match> {
        let has_pages = self.stage.has_match_pages();
        let matches = self.matches.iter();
        matches.filter(move |m| has_pages && m.status == Status::FullTime)
    }

    fn asked_for_shots(&self, id: &str) -> bool {
        self.shots.contains_key(id) || self.last.match_shots.contains_key(id)
    }

    /// The check of the shots that are due, if any are.
    fn due_shots(&self, now: Timestamp) -> Option<Check> {
        let interval = |m: &Match, now| {
            let wrong = self.last.wrong_shots.contains(&m.id);
            shots_interval(m, self.shots.get(&m.id), wrong, self.current, now)
        };
        let wanting = self.wanting_shots();
        let mut matches = due_matches(wanting, now, None, &self.last.match_shots, interval);
        // Never-asked matches go first so re-due ones cannot starve initial loading.
        matches.sort_by_key(|id| self.asked_for_shots(id));
        matches.truncate(MAX_SHOT_MATCHES);
        (!matches.is_empty()).then(|| Check {
            stage: self.stage,
            current: self.current,
            subject: Subject::Shots,
            urgency: if self.current {
                Urgency::MatchShots
            } else {
                Urgency::PastShots
            },
            loads: !matches.iter().all(|id| self.asked_for_shots(id)),
            matches,
        })
    }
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
    let mut answering_shots = true;
    let mut routine_past = false;
    let mut tried = Vec::new();
    let mut stages_now = progress(folder, catalog)?;
    for _ in 0..MAX_CHECKS {
        let next = due(&stages_now, now)
            .into_iter()
            .filter(|check| check.loads || !only_load)
            .filter(|check| check.subject != Subject::Shots || answering_shots)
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
                // shots mustn't hold up the rest.
                if check.subject == Subject::Shots {
                    answering_shots = false;
                } else {
                    answering = false;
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
                if check.matches.is_empty() || check.subject == Subject::Shots {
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
            .map(|p| (p.stage.key(), (p.matches, p.shots)))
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
    let loading = if stages_now.iter().all(Progress::is_loaded) {
        Loading::Done
    } else if answering && answering_shots && due(&stages_now, now).iter().any(|c| c.loads) {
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

/// The checks of the current season's whole stages that have failed for an hour or
/// more, and so more than once. Leaves out those just `tried`, which have said why.
/// A past season's say so only when they are tried: nothing new depends on them.
fn failing(stages: &[Progress], tried: &[Check], now: Timestamp) -> Vec<String> {
    let mut problems = Vec::new();
    for Progress { stage, last, .. } in stages.iter().filter(|p| p.current) {
        for (subject, since) in [
            (Subject::Matches, last.matches_failing_since),
            (Subject::Xg, last.xg_failing_since),
        ] {
            let check = Check {
                stage,
                current: true,
                subject,
                urgency: Urgency::Routine,
                matches: Vec::new(),
                loads: false,
            };
            let just_tried = tried.iter().any(|tried| {
                (tried.stage.key(), tried.subject) == (stage.key(), subject)
                    && tried.matches.is_empty()
            });
            if let Some(since) = since
                && !just_tried
                && now.duration_since(since) >= AFTER_FAILURE
            {
                let name = describe(&check);
                problems.push(format!("{name}: no answer we could use since {since}"));
            }
        }
    }
    problems
}

/// Whether enough time has gone by. A time in the future is from when the clock was
/// wrong, and mustn't hold anything up.
fn is_over(since: Timestamp, wait: SignedDuration, now: Timestamp) -> bool {
    since > now || now.duration_since(since) >= wait
}

fn progress(folder: &Folder, catalog: Catalog) -> Result<Vec<Progress>, String> {
    progress_with(folder, catalog, BTreeMap::new())
}

/// The same, with the matches and shots of some stages known already, by the stages'
/// keys.
fn progress_with(
    folder: &Folder,
    catalog: Catalog,
    mut known: BTreeMap<String, (Vec<Match>, Shots)>,
) -> Result<Vec<Progress>, String> {
    let mut checks = folder.checks()?;
    let mut all = Vec::new();
    for stage in catalog.stages() {
        let (matches, shots) = match known.remove(&stage.key()) {
            Some(known) => known,
            None => (
                folder.stage(stage)?.map_or_else(Vec::new, |s| s.matches),
                folder.shots(stage)?,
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

/// The checks that are due, most urgent first, and the newest season first among
/// equals.
fn due(stages: &[Progress], now: Timestamp) -> Vec<Check> {
    let mut checks = Vec::new();
    for progress in stages {
        let Progress { stage, last, .. } = progress;
        let current = progress.current;
        let is_cup = matches!(
            stage.kind,
            Kind::CupGroups | Kind::CupKnockout | Kind::CupFinal
        );
        let routine = if progress.finished {
            FINISHED
        } else if is_cup && progress.matches.is_empty() {
            UNLISTED_CUP
        } else {
            IN_PROGRESS
        };
        let changing = progress.filling || !last.missing.is_empty();
        let waiting = |failed: Option<Timestamp>| {
            failed.is_some_and(|failed| !is_over(failed, AFTER_FAILURE, now))
        };
        // The league hasn't published its schedule, or ASA doesn't have it.
        let unpublished =
            stage.league.is_some() && !progress.any_played && progress.matches.is_empty();
        // One that failed is due again, however recent the last good one is.
        let mut consider = |subject,
                            done: Option<Timestamp>,
                            failed: Option<Timestamp>,
                            changing| {
            if waiting(failed) {
                return;
            }
            let urgency = match (done, current) {
                (None, true) => Urgency::Load,
                (None, false) => Urgency::LoadPast,
                (Some(done), true) if changing && is_over(done, CHANGING, now) => Urgency::Changing,
                (Some(done), true) if failed.is_some() || is_over(done, routine, now) => {
                    Urgency::Routine
                }
                (Some(done), false) if failed.is_some() || is_over(done, routine, now) => {
                    Urgency::RoutinePast
                }
                _ => return,
            };
            checks.push(Check {
                stage,
                current,
                subject,
                urgency,
                matches: Vec::new(),
                loads: urgency.loads(),
            });
        };
        consider(
            Subject::Matches,
            last.matches,
            last.matches_failed,
            changing || unpublished,
        );
        // There is none to ask for until a match has been played.
        if progress.any_played {
            consider(Subject::Xg, last.xg, last.xg_failed, false);
        }

        if !waiting(last.shots_failed) {
            checks.extend(progress.due_shots(now));
        }

        // Past seasons get only whole checks of the rest, which come after these.
        if !current {
            continue;
        }
        let results = due_matches(
            &progress.matches,
            now,
            last.matches,
            &last.match_results,
            result_interval,
        );
        // A stage's first xG comes from a check of all of it, unless that has to
        // wait.
        let xg = if last.xg.is_none() && !waiting(last.xg_failed) {
            Vec::new()
        } else {
            due_matches(&progress.matches, now, last.xg, &last.match_xg, xg_interval)
        };
        for (subject, urgency, matches) in [
            (Subject::Matches, Urgency::Results, results),
            (Subject::Xg, Urgency::MatchXg, xg),
        ] {
            if !matches.is_empty() {
                checks.push(Check {
                    stage,
                    current,
                    subject,
                    urgency,
                    matches,
                    loads: false,
                });
            }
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

/// The IDs of the matches that are due. One was last checked when it was asked
/// about, or its whole stage was, whichever is later.
fn due_matches<'a>(
    matches: impl IntoIterator<Item = &'a Match>,
    now: Timestamp,
    whole: Option<Timestamp>,
    each: &MatchTimes,
    interval: impl Fn(&Match, Timestamp) -> Option<SignedDuration>,
) -> Vec<String> {
    let is_due = |m: &&Match| {
        let times = [whole, each.get(&m.id).copied()].into_iter().flatten();
        // A later one is from when the clock was wrong.
        let last = times.filter(|last| *last <= now).max();
        interval(m, now).is_some_and(|every| {
            // Once in a pass is enough.
            last.is_none_or(|last| last < now && now.duration_since(last) >= every)
        })
    };
    let due = matches.into_iter().filter(is_due);
    due.map(|m| m.id.clone()).collect()
}

/// How often to look for a match's result, if at all.
fn result_interval(m: &Match, now: Timestamp) -> Option<SignedDuration> {
    let since = now.duration_since(m.kickoff);
    match (m.is_final(), since <= RESULT_WINDOW) {
        // It may be resumed or replayed.
        (true, _) if m.status == Status::Abandoned => Some(CORRECTION),
        (true, recent) => recent.then_some(CORRECTION),
        (false, _) if since < PLAYED => None,
        (false, true) => Some(SignedDuration::ZERO),
        // It was most likely postponed.
        (false, false) => Some(CORRECTION),
    }
}

/// How often to look for a match's xG, if at all.
fn xg_interval(m: &Match, now: Timestamp) -> Option<SignedDuration> {
    if m.status != Status::FullTime {
        return None;
    }
    let whole = m.xg.as_ref().is_some_and(|xg| xg.penalty.is_some());
    match (&m.xg, now.duration_since(m.kickoff) <= XG_WINDOW) {
        (None, true) => Some(SignedDuration::ZERO),
        (_, recent) => (recent || !whole).then_some(CORRECTION),
    }
}

/// How often to look for a match's shots, if at all, given the ones we have. `wrong` is
/// whether they didn't add up the last time. In the current season, it is as often as for
/// its xG. A past season's are loaded once, and again if the match changes. Those that we
/// kept without the scorers' names are due once more.
fn shots_interval(
    m: &Match,
    kept: Option<&MatchShots>,
    wrong: bool,
    current: bool,
    now: Timestamp,
) -> Option<SignedDuration> {
    let settled = kept.is_some_and(|kept| kept.are_current(m) && kept.have_scorers());
    let recent = current && now.duration_since(m.kickoff) <= XG_WINDOW;
    match (settled, recent) {
        (true, recent) => recent.then_some(CORRECTION),
        (false, true) if kept.is_none() && !wrong => Some(SignedDuration::ZERO),
        (false, _) => Some(if current { CORRECTION } else { FINISHED }),
    }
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
        dates(ours, &xg)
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

/// The dates that the matches with xG were played on. We don't know which time
/// zone ASA's dates are in, so there's a day more on each side.
fn dates(ours: &[Match], xg: &[XgRow]) -> Option<[Date; 2]> {
    let kickoffs = || {
        let played = ours.iter().filter(|m| xg.iter().any(|row| row.id == m.id));
        played.map(|m| TimeZone::UTC.to_datetime(m.kickoff).date())
    };
    let first = kickoffs().min()?.yesterday().ok()?;
    let last = kickoffs().max()?.tomorrow().ok()?;
    Some([first, last])
}

impl StageChecks {
    /// Sets the time for everything that was asked about, whether or not it was
    /// in the answer.
    fn succeeded(&mut self, check: &Check, matches: &[Match], now: Timestamp) {
        let (whole, failed, since, each, interval): (_, _, _, _, fn(&Match, Timestamp) -> _) =
            match check.subject {
                Subject::Matches => (
                    &mut self.matches,
                    &mut self.matches_failed,
                    &mut self.matches_failing_since,
                    &mut self.match_results,
                    result_interval,
                ),
                Subject::Xg => (
                    &mut self.xg,
                    &mut self.xg_failed,
                    &mut self.xg_failing_since,
                    &mut self.match_xg,
                    xg_interval,
                ),
                // `fetch_shots` sets its own, which are never about a whole stage.
                Subject::Shots => return,
            };
        if check.matches.is_empty() {
            (*whole, *failed, *since) = (Some(now), None, None);
            each.clear();
        } else {
            let watched = |id: &String| {
                let m = matches.iter().find(|m| m.id == *id);
                m.is_some_and(|m| interval(m, now).is_some())
            };
            each.retain(|id, _| watched(id));
            each.extend(check.matches.iter().map(|id| (id.clone(), now)));
        }
    }

    fn failed(&mut self, subject: Subject, now: Timestamp) {
        let (last, since) = match subject {
            Subject::Matches => (&mut self.matches_failed, &mut self.matches_failing_since),
            Subject::Xg => (&mut self.xg_failed, &mut self.xg_failing_since),
            Subject::Shots => {
                self.shots_failed = Some(now);
                return;
            }
        };
        *last = Some(now);
        *since = Some(since.map_or(now, |since| since.min(now)));
    }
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

fn describe(check: &Check) -> String {
    let stage = check.stage.key();
    match (check.subject, check.matches.len()) {
        (Subject::Matches, 0) => format!("{stage} matches"),
        (Subject::Xg, 0) => format!("{stage} xG"),
        (Subject::Matches, some) => format!("{stage} results of {some}"),
        (Subject::Xg, some) => format!("{stage} xG of {some}"),
        (Subject::Shots, some) => format!("{stage} shots of {some}"),
    }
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
            current: key.starts_with("2026/"),
            last: StageChecks {
                matches: Some(ago(hours)),
                xg: Some(ago(hours)),
                ..StageChecks::default()
            },
            matches: Vec::new(),
            shots: Shots::new(),
            any_played: true,
            finished: true,
            filling: false,
        }
    }

    fn names(stages: &[Progress]) -> Vec<String> {
        due(stages, now()).iter().map(describe).collect()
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
        let playoffs = |hours| Progress {
            finished: false,
            filling: true,
            ..finished("2026/playoffs", hours)
        };
        assert_eq!(names(&[playoffs(0)]), [""; 0]);
        assert_eq!(names(&[playoffs(1)]), ["2026/playoffs matches"]);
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

    /// A match that kicked off some hours ago.
    fn kicked_off(hours: i64, status: Status, xg: Option<records::Xg>) -> Match {
        Match {
            id: "match".into(),
            kickoff: ago(hours),
            matchday: None,
            home: "home".into(),
            away: "away".into(),
            stadium: None,
            status,
            score: (status == Status::FullTime).then_some([1, 0]),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg,
        }
    }

    #[test]
    fn a_result_is_looked_for_until_it_comes_and_then_for_corrections() {
        let every = |hours, status| {
            let interval = result_interval(&kicked_off(hours, status, None), now());
            interval.map(|every| every.as_hours())
        };
        assert_eq!(every(1, Status::PreMatch), None);
        assert_eq!(every(2, Status::PreMatch), Some(0));
        assert_eq!(every(3 * DAY, Status::PreMatch), Some(0));
        // Most likely it was postponed.
        assert_eq!(every(3 * DAY + 1, Status::PreMatch), Some(6));
        assert_eq!(every(90 * DAY, Status::PreMatch), Some(6));
        assert_eq!(every(2, Status::FullTime), Some(6));
        assert_eq!(every(3 * DAY, Status::FullTime), Some(6));
        assert_eq!(every(3 * DAY + 1, Status::FullTime), None);
        // It may be resumed.
        assert_eq!(every(2, Status::Abandoned), Some(6));
        assert_eq!(every(90 * DAY, Status::Abandoned), Some(6));
    }

    #[test]
    fn xg_is_looked_for_until_it_comes_and_then_for_corrections() {
        let some = records::Xg {
            all: [1.0, 1.0],
            points: None,
            penalty: Some(records::Penalty {
                xg: [0.0, 0.0],
                goals: [0, 0],
            }),
        };
        let no_split = records::Xg {
            penalty: None,
            ..some.clone()
        };
        let every = |hours, status, xg: Option<&records::Xg>| {
            let interval = xg_interval(&kicked_off(hours, status, xg.cloned()), now());
            interval.map(|every| every.as_hours())
        };
        assert_eq!(every(3, Status::FullTime, None), Some(0));
        assert_eq!(every(3, Status::FullTime, Some(&some)), Some(6));
        assert_eq!(every(5 * DAY, Status::FullTime, None), Some(0));
        assert_eq!(every(5 * DAY + 1, Status::FullTime, None), Some(6));
        assert_eq!(every(5 * DAY + 1, Status::FullTime, Some(&some)), None);
        assert_eq!(
            every(5 * DAY + 1, Status::FullTime, Some(&no_split)),
            Some(6)
        );
        assert_eq!(every(3, Status::PreMatch, None), None);
        assert_eq!(every(3, Status::Abandoned, None), None);
    }

    #[test]
    fn a_match_was_last_checked_when_it_or_its_stage_was() {
        let playing = |whole: i64, each: Option<i64>| {
            let mut stage = finished("2026/regular-season", whole);
            stage.finished = false;
            stage.matches = vec![kicked_off(3, Status::PreMatch, None)];
            let times = each.map(|hours| ("match".to_owned(), ago(hours)));
            stage.last.match_results = times.into_iter().collect();
            names(&[stage])
        };
        let due = ["2026/regular-season results of 1"];
        assert_eq!(playing(1, None), due);
        assert_eq!(playing(2, Some(1)), due);
        // Once in a pass is enough, whichever way it was.
        assert_eq!(playing(0, None), [""; 0]);
        assert_eq!(playing(1, Some(0)), [""; 0]);
    }

    #[test]
    fn a_time_in_the_future_does_not_count() {
        let matches = [kicked_off(3, Status::FullTime, None)];
        let due = |each| {
            let each = MatchTimes::from([("match".into(), ago(each))]);
            due_matches(&matches, now(), Some(ago(-48)), &each, result_interval).len()
        };
        assert_eq!((due(5), due(6), due(-24)), (0, 1, 1));
        let mut times = StageChecks {
            matches_failing_since: Some(ago(-48)),
            ..StageChecks::default()
        };
        times.failed(Subject::Matches, now());
        assert_eq!(times.matches_failing_since, Some(now()));
    }

    #[test]
    fn only_the_current_season_has_its_matches_followed() {
        let playing = |key| {
            let mut stage = finished(key, 6);
            stage.finished = false;
            stage.matches = vec![
                kicked_off(90 * DAY, Status::PreMatch, None),
                kicked_off(3, Status::FullTime, None),
            ];
            names(&[stage])
        };
        assert_eq!(
            playing("2026/playoffs"),
            [
                "2026/playoffs results of 2",
                "2026/playoffs xG of 1",
                "2026/playoffs shots of 1"
            ]
        );
        // Otherwise a match that never got a result would hold up the next one. The
        // shots are only loaded.
        assert_eq!(playing("2025/playoffs"), ["2025/playoffs shots of 1"]);
    }

    #[test]
    fn a_first_look_at_xg_takes_in_the_whole_stage() {
        let playing = |xg, xg_failed| {
            let mut stage = finished("2026/regular-season", 1);
            stage.finished = false;
            stage.matches = vec![kicked_off(3, Status::FullTime, None)];
            stage.last = StageChecks {
                matches: Some(ago(1)),
                xg,
                xg_failed,
                ..StageChecks::default()
            };
            let mut names = names(&[stage]);
            // They come after all of the xG.
            assert_eq!(names.pop().unwrap(), "2026/regular-season shots of 1");
            names
        };
        let due = ["2026/regular-season xG of 1"];
        assert_eq!(playing(None, None), ["2026/regular-season xG"]);
        assert_eq!(playing(Some(ago(1)), None), due);
        // That check has to wait, but these matches don't.
        assert_eq!(playing(None, Some(ago(0))), due);
    }
}
