//! Asks ASA for what is due and takes in the answers.

mod accept;

use std::collections::BTreeMap;

use jiff::{SignedDuration, Timestamp};

use crate::asa::{self, Client};
use crate::catalog::{self, League, Stage};
use crate::records::{Checks, Folder, Match, Rejected, Status, Team, Teams};

use accept::Refusal;

/// The most checks in one pass.
const MAX_CHECKS: usize = 3;

/// How often a whole stage is checked again while it has matches to play, and
/// after that.
const IN_PROGRESS: SignedDuration = SignedDuration::from_hours(7 * 24);
const FINISHED: SignedDuration = SignedDuration::from_hours(30 * 24);

/// What a pass did.
#[derive(Default, Debug)]
pub struct Report {
    /// One line for each check that ASA answered well.
    pub done: Vec<String>,
    /// What went wrong. Whatever was asked for is still due, so the next pass
    /// tries again.
    pub problems: Vec<String>,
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
    league: &'static League,
    subject: Subject,
    /// It has been loaded before, so this is a look for corrections.
    routine: bool,
}

/// What decides whether a stage is due.
struct Progress {
    stage: &'static Stage,
    league: &'static League,
    any_played: bool,
    all_final: bool,
}

/// Makes the checks that are due, one at a time. What's due is worked out again
/// after each, so a new stage's xG follows its matches in the same pass.
pub fn run(folder: &Folder, asa: &Client, now: Timestamp) -> Result<Report, String> {
    let mut report = Report::default();
    let mut tried = Vec::new();
    while tried.len() < MAX_CHECKS {
        let mut stages = Vec::new();
        for (stage, league) in catalog::handled() {
            let matches = folder.stage(stage)?.map_or_else(Vec::new, |s| s.matches);
            stages.push(Progress {
                stage,
                league,
                any_played: matches.iter().any(|m| m.status == Status::FullTime),
                all_final: !matches.is_empty() && matches.iter().all(Match::is_final),
            });
        }
        let Some(check) = next_due(&stages, &folder.checks()?, &tried, now) else {
            break;
        };
        tried.push(check);
        match make(check, folder, asa, now, &mut report) {
            Ok(()) => {}
            Err(Failure::Unanswered(problem)) => {
                // Anything else would fail the same way.
                report.problems.push(problem);
                break;
            }
            Err(Failure::Rejected { reason, answer }) => {
                let name = describe(check);
                report.problems.push(format!("{name}: rejected, {reason}"));
                let rejected = Rejected {
                    at: now,
                    reason,
                    answer,
                };
                folder.save_rejected(check.stage, &rejected)?;
            }
            Err(Failure::Records(problem)) => return Err(problem),
        }
    }
    Ok(report)
}

/// The next check to make: first whatever has never been loaded, newest season
/// first, and then at most one routine check.
fn next_due(
    stages: &[Progress],
    checks: &Checks,
    tried: &[Check],
    now: Timestamp,
) -> Option<Check> {
    let mut routine = None;
    for progress in stages {
        let last = checks
            .get(&progress.stage.key())
            .copied()
            .unwrap_or_default();
        let every = if progress.all_final {
            FINISHED
        } else {
            IN_PROGRESS
        };
        let mut subjects = vec![(Subject::Matches, last.matches)];
        if progress.any_played {
            subjects.push((Subject::Xg, last.xg));
        }
        for (subject, last) in subjects {
            let check = Check {
                stage: progress.stage,
                league: progress.league,
                subject,
                routine: last.is_some(),
            };
            let already = tried
                .iter()
                .any(|t| t.stage == check.stage && t.subject == subject);
            match last {
                _ if already => {}
                None => return Some(check),
                Some(last) if now.duration_since(last) >= every => {
                    routine = routine.or(Some(check));
                }
                Some(_) => {}
            }
        }
    }
    routine.filter(|_| !tried.iter().any(|t| t.routine))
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

/// Asks for one check and records the answer.
fn make(
    check: Check,
    folder: &Folder,
    asa: &Client,
    now: Timestamp,
    report: &mut Report,
) -> Result<(), Failure> {
    let Check {
        stage,
        league,
        subject,
        ..
    } = check;
    let old = folder.stage(stage).map_err(Failure::Records)?;
    let ours = old.as_ref().map_or(&[][..], |s| &s.matches);
    let mut complete = true;
    let matches = match subject {
        Subject::Matches => {
            let answer = asa.matches(stage).map_err(Failure::Unanswered)?;
            let teams = folder.teams().map_err(Failure::Records)?;
            let taken = match accept::matches(league, ours, &teams, &answer) {
                Err(Refusal::UnknownTeams(_)) => {
                    let teams = fetch_teams(folder, asa, &teams)?;
                    accept::matches(league, ours, &teams, &answer)
                }
                taken => taken,
            };
            taken.map_err(|refusal| Failure::Rejected {
                reason: refusal.to_string(),
                answer,
            })?
        }
        Subject::Xg => {
            let answer = asa.xg(stage).map_err(Failure::Unanswered)?;
            let rejected = |reason| Failure::Rejected {
                reason,
                answer: answer.clone(),
            };
            let xg = accept::xg_rows(ours, &answer).map_err(rejected)?;
            let mut matches = accept::xg(ours, &xg);
            // The match xG stands without the split. If the split couldn't be
            // had, the check stays due and the next pass asks for both again.
            if !xg.is_empty() {
                let name = describe(check);
                let split = asa.penalties(stage).and_then(|answer| asa::rows(&answer));
                match split {
                    Ok(rows) => {
                        if let Some(problem) = accept::penalties(&mut matches, &xg, &rows) {
                            report.problems.push(format!("{name}: {problem}"));
                        }
                    }
                    Err(problem) => {
                        complete = false;
                        report
                            .problems
                            .push(format!("{name}: no penalties, {problem}"));
                    }
                }
            }
            matches
        }
    };

    let changed = count_changed(ours, &matches);
    if changed > 0 {
        let record = crate::records::Stage {
            changed: now,
            matches,
        };
        folder
            .save_stage(stage, &record)
            .map_err(Failure::Records)?;
    }
    if complete {
        let mut checks = folder.checks().map_err(Failure::Records)?;
        let times = checks.entry(stage.key()).or_default();
        match subject {
            Subject::Matches => times.matches = Some(now),
            Subject::Xg => times.xg = Some(now),
        }
        folder.save_checks(&checks).map_err(Failure::Records)?;
    }
    report
        .done
        .push(format!("{}: {changed} changed", describe(check)));
    Ok(())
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
    use crate::records::StageChecks;

    fn progress(any_played: bool, all_final: bool) -> Vec<Progress> {
        catalog::handled()
            .map(|(stage, league)| Progress {
                stage,
                league,
                any_played,
                all_final,
            })
            .collect()
    }

    fn due(
        stages: &[Progress],
        matches: Option<i64>,
        xg: Option<i64>,
        tried: &[Check],
    ) -> Option<(Subject, bool)> {
        let now: Timestamp = "2026-12-19T12:00:00Z".parse().unwrap();
        let ago = |days: Option<i64>| days.map(|d| now - SignedDuration::from_hours(24 * d));
        let times = StageChecks {
            matches: ago(matches),
            xg: ago(xg),
        };
        let checks = Checks::from([("2016/regular-season".into(), times)]);
        next_due(stages, &checks, tried, now).map(|check| (check.subject, check.routine))
    }

    #[test]
    fn a_new_stage_needs_matches_and_then_xg() {
        let nothing = progress(false, false);
        assert_eq!(
            due(&nothing, None, None, &[]),
            Some((Subject::Matches, false))
        );
        // No xG to ask for until a match has been played.
        assert_eq!(due(&nothing, Some(0), None, &[]), None);
        let finished = progress(true, true);
        assert_eq!(
            due(&finished, Some(0), None, &[]),
            Some((Subject::Xg, false))
        );
        assert_eq!(due(&finished, Some(0), Some(0), &[]), None);
        // Losing checks.json means checking everything again.
        assert_eq!(
            due(&finished, None, None, &[]),
            Some((Subject::Matches, false))
        );
    }

    #[test]
    fn a_finished_stage_waits_thirty_days_and_others_seven() {
        let finished = progress(true, true);
        assert_eq!(due(&finished, Some(29), Some(29), &[]), None);
        let matches = Some((Subject::Matches, true));
        assert_eq!(due(&finished, Some(30), Some(29), &[]), matches);
        let playing = progress(true, false);
        assert_eq!(due(&playing, Some(6), Some(6), &[]), None);
        assert_eq!(due(&playing, Some(7), Some(6), &[]), matches);
    }

    #[test]
    fn a_pass_tries_a_check_once_and_makes_one_routine_check() {
        let finished = progress(true, true);
        let (stage, league) = catalog::handled().next().unwrap();
        let tried = |routine| Check {
            stage,
            league,
            subject: Subject::Matches,
            routine,
        };
        // It failed, so it is still due, but for the next pass.
        assert_eq!(due(&finished, None, Some(0), &[tried(false)]), None);
        assert_eq!(due(&finished, Some(0), Some(30), &[tried(true)]), None);
        assert_eq!(
            due(&finished, Some(0), None, &[tried(true)]),
            Some((Subject::Xg, false))
        );
    }
}
