//! Which checks are due, from the records alone. It asks nothing and saves nothing.

use jiff::{SignedDuration, Timestamp};

use crate::catalog::{Kind, Stage};
use crate::records::{
    Match, MatchPassing, MatchShots, MatchTimes, Passing, Shots, StageChecks, Status,
};

/// How often a whole stage is checked again while ASA's list of it is likely to
/// change, while it has matches to play, and after that.
const CHANGING: SignedDuration = SignedDuration::from_hours(1);
pub const IN_PROGRESS: SignedDuration = SignedDuration::from_hours(7 * 24);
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

/// How long to wait after an answer about a whole stage, or about shots or passes, that we
/// couldn't use. Asking again at once would most likely get the same one.
pub const AFTER_FAILURE: SignedDuration = SignedDuration::from_hours(1);

/// The most matches to ask for the shots of at once. A whole season's are close to the
/// largest answer that [`crate::asa`] reads.
const MAX_SHOT_MATCHES: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Subject {
    Matches,
    Xg,
    Shots,
    /// The passes that each team tried.
    Passing,
}

/// A request for everything in a stage, or only for some of its matches.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Check {
    pub stage: &'static Stage,
    /// Whether it is in the current season.
    pub current: bool,
    pub subject: Subject,
    pub urgency: Urgency,
    /// The IDs of the matches to ask about. Empty for the whole stage.
    pub matches: Vec<String>,
    /// Whether it gets something that was never asked for.
    pub loads: bool,
}

/// The order checks are made in. The current season comes first, starting with
/// matches that were just played, so a past one that keeps failing can't hold it
/// up.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Urgency {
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
    /// The same for their passes.
    MatchPassing,
    LoadPast,
    /// Only one of these is made in a pass.
    RoutinePast,
    PastShots,
    PastPassing,
}

impl Urgency {
    fn loads(self) -> bool {
        matches!(self, Self::Load | Self::LoadPast)
    }
}

/// What decides whether a stage is due.
#[expect(clippy::struct_excessive_bools, reason = "they are separate facts")]
pub struct Progress {
    pub stage: &'static Stage,
    /// Whether it is in the current season.
    pub current: bool,
    pub last: StageChecks,
    pub matches: Vec<Match>,
    pub shots: Shots,
    pub passing: Passing,
    pub any_played: bool,
    /// Nothing is left to play or to publish.
    pub finished: bool,
    /// The Playoffs' teams are known, and it has matches left. ASA may still list more
    /// of them, or drop one, however many it lists now.
    pub filling: bool,
}

impl Progress {
    pub fn is_loaded(&self) -> bool {
        self.last.matches.is_some()
            && (self.last.xg.is_some() || !self.any_played)
            && self.wanting_shots().all(|m| self.asked_for_shots(&m.id))
            && self
                .wanting_passing()
                .all(|m| self.asked_for_passing(&m.id))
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

    /// The matches that have passes to ask for: those with a page and xG, which ASA works
    /// out from the same events.
    fn wanting_passing(&self) -> impl Iterator<Item = &Match> {
        let has_pages = self.stage.has_match_pages();
        let matches = self.matches.iter();
        matches.filter(move |m| has_pages && m.status == Status::FullTime && m.xg.is_some())
    }

    fn asked_for_passing(&self, id: &str) -> bool {
        self.passing.contains_key(id) || self.last.match_passing.contains_key(id)
    }

    /// The check of the passes that are due, if any are. Three answers have a whole season's.
    fn due_passing(&self, now: Timestamp) -> Option<Check> {
        let interval =
            |m: &Match, now| passing_interval(m, self.passing.get(&m.id), self.current, now);
        let wanting = self.wanting_passing();
        let matches = due_matches(wanting, now, None, &self.last.match_passing, interval);
        (!matches.is_empty()).then(|| Check {
            stage: self.stage,
            current: self.current,
            subject: Subject::Passing,
            urgency: if self.current {
                Urgency::MatchPassing
            } else {
                Urgency::PastPassing
            },
            loads: !matches.iter().all(|id| self.asked_for_passing(id)),
            matches,
        })
    }
}

/// The checks that are due, most urgent first, and the newest season first among
/// equals.
pub fn due(stages: &[Progress], now: Timestamp) -> Vec<Check> {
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
        if !waiting(last.passing_failed) {
            checks.extend(progress.due_passing(now));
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

/// The checks of the current season's whole stages that have failed for an hour or
/// more, and so more than once. Leaves out those just `tried`, which have said why.
/// A past season's say so only when they are tried: nothing new depends on them.
pub fn failing(stages: &[Progress], tried: &[Check], now: Timestamp) -> Vec<String> {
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
pub fn is_over(since: Timestamp, wait: SignedDuration, now: Timestamp) -> bool {
    since > now || now.duration_since(since) >= wait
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
pub fn shots_interval(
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

/// How often to look for a match's passes, if at all, given the ones we have. It is as
/// often as for its shots, but an hour passes before asking again for those that ASA
/// didn't have: nothing that changes minute by minute shows them.
pub fn passing_interval(
    m: &Match,
    kept: Option<&MatchPassing>,
    current: bool,
    now: Timestamp,
) -> Option<SignedDuration> {
    let settled = kept.is_some_and(|kept| kept.are_current(m));
    let recent = current && now.duration_since(m.kickoff) <= XG_WINDOW;
    match (settled, recent) {
        (true, recent) => recent.then_some(CORRECTION),
        (false, true) => Some(AFTER_FAILURE),
        (false, false) => Some(if current { CORRECTION } else { FINISHED }),
    }
}

impl StageChecks {
    /// Sets the time for everything that was asked about, whether or not it was
    /// in the answer.
    pub(super) fn succeeded(&mut self, check: &Check, matches: &[Match], now: Timestamp) {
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
                // `fetch_shots` and `fetch_passing` set their own, which are never about a
                // whole stage.
                Subject::Shots | Subject::Passing => return,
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

    pub(super) fn failed(&mut self, subject: Subject, now: Timestamp) {
        let (last, since) = match subject {
            Subject::Matches => (&mut self.matches_failed, &mut self.matches_failing_since),
            Subject::Xg => (&mut self.xg_failed, &mut self.xg_failing_since),
            Subject::Shots => {
                self.shots_failed = Some(now);
                return;
            }
            Subject::Passing => {
                self.passing_failed = Some(now);
                return;
            }
        };
        *last = Some(now);
        *since = Some(since.map_or(now, |since| since.min(now)));
    }
}

pub fn describe(check: &Check) -> String {
    let stage = check.stage.key();
    match (check.subject, check.matches.len()) {
        (Subject::Matches, 0) => format!("{stage} matches"),
        (Subject::Xg, 0) => format!("{stage} xG"),
        (Subject::Matches, some) => format!("{stage} results of {some}"),
        (Subject::Xg, some) => format!("{stage} xG of {some}"),
        (Subject::Shots, some) => format!("{stage} shots of {some}"),
        (Subject::Passing, some) => format!("{stage} passes of {some}"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::catalog::STAGES;
    use crate::records::{self, Passes};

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
            passing: Passing::new(),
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
            status,
            score: (status == Status::FullTime).then_some([1, 0]),
            xg,
            ..Match::scheduled("match", ago(hours), ["home", "away"])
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

    fn some_xg(all: [f64; 2]) -> records::Xg {
        records::Xg {
            all,
            points: None,
            penalty: None,
        }
    }

    #[test]
    fn passes_are_looked_for_once_a_match_with_a_page_has_xg() {
        let played = |key, xg| {
            let mut stage = finished(key, 0);
            stage.matches = vec![kicked_off(3, Status::FullTime, xg)];
            let mut names = names(&[stage]);
            names.retain(|name| name.contains("passes"));
            names
        };
        assert_eq!(played("2026/regular-season", None), [""; 0]);
        let xg = Some(some_xg([1.0, 1.0]));
        for season in [
            "2026/regular-season",
            "2026/playoffs",
            "2016/regular-season",
        ] {
            assert_eq!(
                played(season, xg.clone()),
                [format!("{season} passes of 1")]
            );
        }
        assert_eq!(played("2026/challenge-cup-final", xg), [""; 0]);
    }

    #[test]
    fn passes_are_looked_for_less_often_than_xg_until_they_come() {
        let thirds = [Passes::default(); 3];
        let kept = MatchPassing {
            xg: [1.0, 1.0],
            attempted: [("home".into(), 300), ("away".into(), 200)].into(),
            thirds: [("home".into(), thirds), ("away".into(), thirds)].into(),
        };
        let without_thirds = MatchPassing {
            thirds: BTreeMap::new(),
            ..kept.clone()
        };
        let every = |hours, xg, kept: Option<&MatchPassing>, current| {
            let m = kicked_off(hours, Status::FullTime, Some(some_xg(xg)));
            let interval = passing_interval(&m, kept, current, now());
            interval.map(|every| every.as_hours())
        };
        let (same, other) = ([1.0, 1.0], [1.5, 1.0]);
        assert_eq!(every(3, same, None, true), Some(1));
        assert_eq!(every(3, same, Some(&kept), true), Some(6));
        assert_eq!(every(3, other, Some(&kept), true), Some(1));
        assert_eq!(every(5 * DAY + 1, same, None, true), Some(6));
        assert_eq!(every(5 * DAY + 1, same, Some(&kept), true), None);
        assert_eq!(every(5 * DAY + 1, other, Some(&kept), true), Some(6));
        assert_eq!(every(90 * DAY, same, None, false), Some(30 * DAY));
        assert_eq!(every(3, same, Some(&kept), false), None);
        // They were kept before we asked by third.
        assert_eq!(
            every(90 * DAY, same, Some(&without_thirds), false),
            Some(30 * DAY)
        );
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
