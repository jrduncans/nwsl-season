//! Decides what to believe. A whole answer is checked before any of it is used.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jiff::{SignedDuration, Timestamp};

use crate::asa::{self, MatchRow, PassingRow, PenaltyRow, ShotRow, TeamRow, XgRow};
use crate::catalog::{Awarded, Size, Stage};
use crate::goals::{Wrong, goals};
use crate::records::{
    Match, MatchPassing, MatchShots, MatchTimes, Passes, Passing, Penalty, Shot, Shots, Status,
    Teams, Xg,
};

/// How long a match must be missing from ASA's list before we remove it, in a
/// stage where a short list may be right. ASA has left out matches and then
/// listed them again.
const MISSING: SignedDuration = SignedDuration::from_hours(1);

/// The same for a match with a result. It was played, so the list is probably wrong.
const PLAYED_MISSING: SignedDuration = SignedDuration::from_hours(24);

/// Why an answer can't be used.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It may be fine, once we know about these teams.
    UnknownTeams(BTreeSet<String>),
    Invalid(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTeams(ids) => {
                let ids: Vec<_> = ids.iter().map(String::as_str).collect();
                write!(f, "it has unknown teams: {}", ids.join(", "))
            }
            Self::Invalid(reason) => f.write_str(reason),
        }
    }
}

/// What a stage looks like after taking in a list of all its matches.
#[derive(Debug)]
pub struct Taken {
    pub matches: Vec<Match>,
    /// The matches that are still here but weren't on the list.
    pub missing: MatchTimes,
}

/// Takes in a list of all of a stage's matches. `missing` has those that earlier
/// lists left out.
pub fn matches(
    stage: &Stage,
    is_current: bool,
    ours: &[Match],
    missing: &MatchTimes,
    teams: &Teams,
    answer: &str,
    now: Timestamp,
) -> Result<Taken, Refusal> {
    let incoming = read_list(teams, answer)?;
    // A current stage may not be published yet, but one we have was.
    let unpublished = incoming.is_empty() && ours.is_empty() && is_current;
    if !unpublished {
        check_size(&stage.size, incoming.values()).map_err(Refusal::Invalid)?;
    }

    let mut ours: BTreeMap<_, _> = ours.iter().map(|m| (&m.id, m)).collect();
    let mut taken: Vec<_> = incoming
        .into_values()
        .map(|new| match ours.remove(&new.id) {
            Some(old) => merge(old, new),
            None => new,
        })
        .collect();
    // A list that adds up has every match, so one of ours that it leaves out is
    // gone. Otherwise it has to stay away for a while first.
    let mut still_missing = MatchTimes::new();
    if matches!(stage.size, Size::Filling(_)) {
        for (id, old) in ours {
            let since = missing.get(id).copied().unwrap_or(now).min(now);
            let wait = if old.is_final() {
                PLAYED_MISSING
            } else {
                MISSING
            };
            if now.duration_since(since) < wait {
                still_missing.insert(id.clone(), since);
                taken.push(old.clone());
            }
        }
    }
    sort(&mut taken);
    Ok(Taken {
        matches: taken,
        missing: still_missing,
    })
}

/// Takes in an answer about the matches in `asked`. One that it leaves out stays
/// as it is: ASA often does that.
pub fn named_matches(
    ours: &[Match],
    asked: &[String],
    teams: &Teams,
    answer: &str,
) -> Result<Vec<Match>, Refusal> {
    let mut incoming = read_list(teams, answer)?;
    if let Some(id) = incoming.keys().find(|id| !asked.contains(id)) {
        let reason = format!("match {id:?} wasn't asked about");
        return Err(Refusal::Invalid(reason));
    }
    let mut taken: Vec<_> = ours
        .iter()
        .map(|old| match incoming.remove(&old.id) {
            Some(new) => merge(old, new),
            None => old.clone(),
        })
        .collect();
    sort(&mut taken);
    Ok(taken)
}

/// In order of kickoff.
fn sort(matches: &mut [Match]) {
    matches.sort_by(|a, b| (a.kickoff, &a.id).cmp(&(b.kickoff, &b.id)));
}

/// The matches in an answer, by ID, if all of it makes sense.
fn read_list(teams: &Teams, answer: &str) -> Result<BTreeMap<String, Match>, Refusal> {
    let mut incoming = BTreeMap::new();
    for row in asa::rows::<MatchRow>(answer).map_err(Refusal::Invalid)? {
        if is_undecided(&row) {
            continue;
        }
        let id = row.id.clone();
        let new =
            read_match(row).map_err(|reason| Refusal::Invalid(format!("match {id:?} {reason}")))?;
        if incoming.insert(id.clone(), new).is_some() {
            return Err(Refusal::Invalid(format!("match {id:?} is listed twice")));
        }
    }
    let unknown: BTreeSet<_> = incoming
        .values()
        .flat_map(|m| [&m.home, &m.away])
        .filter(|id| !teams.contains_key(*id))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(Refusal::UnknownTeams(unknown));
    }
    Ok(incoming)
}

/// ASA lists a match whose teams aren't decided yet with blank or identical
/// ones.
fn is_undecided(row: &MatchRow) -> bool {
    let [home, away] = [row.home.trim(), row.away.trim()];
    row.status == "PreMatch"
        && row.home_score.is_none()
        && row.away_score.is_none()
        && (home.is_empty() || away.is_empty() || home == away)
}

fn read_match(row: MatchRow) -> Result<Match, String> {
    for id in [&row.id, &row.home, &row.away] {
        if id.is_empty() || id.trim() != id {
            return Err(format!("has the ID {id:?}"));
        }
    }
    if row.home == row.away {
        return Err("has the same team twice".into());
    }
    let status = match row.status.as_str() {
        "PreMatch" => Status::PreMatch,
        "FullTime" => Status::FullTime,
        "Abandoned" => Status::Abandoned,
        other => return Err(format!("has the status {other:?}")),
    };
    let score = pair(row.home_score, row.away_score).ok_or("has one score")?;
    if status == Status::FullTime && score.is_none() {
        return Err("is finished without a score".into());
    }
    let mut shootout =
        pair(row.home_penalties, row.away_penalties).ok_or("has one shootout score")?;
    if row.penalties == Some(true) {
        if shootout.is_none() {
            return Err("had a shootout without a score".into());
        }
    } else if shootout == Some([0, 0]) {
        // ASA's way of saying there was none.
        shootout = None;
    } else if shootout.is_some() {
        return Err("has a shootout score without a shootout".into());
    }
    Ok(Match {
        id: row.id,
        kickoff: row.kickoff.ok_or("has no kickoff")?,
        matchday: row.matchday,
        home: row.home,
        away: row.away,
        stadium: row.stadium_id.filter(|id| !id.is_empty()),
        status,
        score,
        minutes: row.expanded_minutes,
        knockout: row.knockout_game,
        extra_time: row.extra_time,
        penalties: row.penalties,
        shootout,
        asa_updated: row.last_updated_utc,
        xg: None,
    })
}

/// Both or neither. One alone is `None`.
#[allow(clippy::option_option)]
fn pair<T>(home: Option<T>, away: Option<T>) -> Option<Option<[T; 2]>> {
    match (home, away) {
        (Some(home), Some(away)) => Some(Some([home, away])),
        (None, None) => Some(None),
        _ => None,
    }
}

fn check_size<'a>(
    size: &Size,
    matches: impl ExactSizeIterator<Item = &'a Match>,
) -> Result<(), String> {
    let count = matches.len();
    let expect = |want| {
        if count == want {
            Ok(())
        } else {
            Err(format!("it has {count} matches, not {want}"))
        }
    };
    let (teams, matches_each, awarded) = match *size {
        Size::Filling(_) if count == 0 => return Err("it has no matches".into()),
        Size::Filling(_) => return Ok(()),
        Size::Matches(want) => return expect(want),
        Size::Even {
            teams,
            matches_each,
            awarded,
        } => (teams, matches_each, awarded),
    };
    let mut each = BTreeMap::new();
    for id in matches.flat_map(|m| [&m.home, &m.away]) {
        *each.entry(id).or_insert(0) += 1;
    }
    // Count the awarded matches that it left out, as ASA does today.
    let mut unlisted = 0;
    for Awarded { home, away, .. } in awarded {
        let short = |team: &str| each.iter().any(|(id, n)| *id == team && *n < matches_each);
        if short(home) && short(away) {
            unlisted += 1;
            for (id, n) in &mut each {
                if id == home || id == away {
                    *n += 1;
                }
            }
        }
    }
    expect(teams * matches_each / 2 - unlisted)?;
    if each.len() != teams {
        return Err(format!("it has {} teams, not {teams}", each.len()));
    }
    match each.iter().find(|(_, n)| **n != matches_each) {
        Some((id, n)) => Err(format!("team {id:?} has {n} matches, not {matches_each}")),
        None => Ok(()),
    }
}

/// Chooses between our copy of a match and ASA's.
fn merge(ours: &Match, mut new: Match) -> Match {
    if new.status == Status::FullTime && (&ours.home, &ours.away) == (&new.home, &new.away) {
        // Otherwise the xG was for other teams, or for a match that doesn't count.
        new.xg.clone_from(&ours.xg);
    }
    let same = Match {
        asa_updated: ours.asa_updated,
        ..new.clone()
    } == *ours;
    let take = match (ours.is_final(), new.is_final()) {
        _ if same => false,
        // It may be resumed or replayed under the same ID.
        (true, _) if ours.status == Status::Abandoned => {
            new.asa_updated.is_none() || updated(&new) >= updated(ours)
        }
        (true, true) => updated(&new) > updated(ours),
        (true, false) => false,
        // ASA can leave out the update time before kickoff.
        (false, _) => true,
    };
    if take {
        return new;
    }
    // Our copy may be from before we kept stadiums, and ASA doesn't call that a
    // change.
    Match {
        stadium: ours.stadium.clone().or(new.stadium),
        ..ours.clone()
    }
}

fn updated(m: &Match) -> jiff::Timestamp {
    m.asa_updated.unwrap_or(m.kickoff)
}

pub fn teams(answer: &str) -> Result<Vec<TeamRow>, String> {
    let rows: Vec<TeamRow> = asa::rows(answer)?;
    let mut seen = BTreeSet::new();
    for TeamRow { id, .. } in &rows {
        if id.is_empty() || id.trim() != id {
            return Err(format!("a team has the ID {id:?}"));
        }
        if !seen.insert(id) {
            return Err(format!("team {id:?} is listed twice"));
        }
    }
    Ok(rows)
}

/// The rows of an xG answer about a whole stage, if all of them fit our matches.
/// There may be none yet in the current season, until we have some.
pub fn xg_rows(is_current: bool, ours: &[Match], answer: &str) -> Result<Vec<XgRow>, String> {
    let rows = read_xg(ours, answer)?;
    if rows.is_empty() && (!is_current || ours.iter().any(|m| m.xg.is_some())) {
        return Err("it has no xG".into());
    }
    Ok(rows)
}

/// The same for an answer about the matches in `asked`, which may have none.
pub fn named_xg_rows(ours: &[Match], asked: &[String], answer: &str) -> Result<Vec<XgRow>, String> {
    let rows = read_xg(ours, answer)?;
    match rows.iter().find(|row| !asked.contains(&row.id)) {
        Some(row) => Err(format!("the xG of match {:?} wasn't asked for", row.id)),
        None => Ok(rows),
    }
}

/// The rows that are for finished matches. xG for another waits until we have its
/// result, and an abandoned match gets none.
fn read_xg(ours: &[Match], answer: &str) -> Result<Vec<XgRow>, String> {
    let mut rows: Vec<XgRow> = asa::rows(answer)?;
    let mut seen = BTreeSet::new();
    for row in &rows {
        let invalid = |reason: &str| Err(format!("the xG of match {:?} {reason}", row.id));
        if !seen.insert(&row.id) {
            return invalid("is listed twice");
        }
        let Some(m) = ours.iter().find(|m| m.id == row.id) else {
            return invalid("is for a match we don't have");
        };
        if (&row.home, &row.away) != (&m.home, &m.away) {
            return invalid("is for other teams");
        }
        if row.home_team_xgoals < 0.0 || row.away_team_xgoals < 0.0 {
            return invalid("is below zero");
        }
        // A match is worth at most three points.
        let possible = |points: f64| (0.0..=3.0).contains(&points);
        match pair(row.home_xpoints, row.away_xpoints) {
            None => return invalid("has one team's expected points"),
            Some(Some(points)) if !points.into_iter().all(possible) => {
                return invalid("has impossible expected points");
            }
            Some(_) => {}
        }
    }
    let finished = |row: &XgRow| {
        let m = ours.iter().find(|m| m.id == row.id);
        m.is_some_and(|m| m.status == Status::FullTime)
    };
    rows.retain(finished);
    Ok(rows)
}

/// Our matches with their xG from checked rows. A match without a row keeps what
/// it has, and every match keeps its penalties.
pub fn xg(ours: &[Match], rows: &[XgRow]) -> Vec<Match> {
    let rows: BTreeMap<_, _> = rows.iter().map(|row| (&row.id, row)).collect();
    let mut matches = ours.to_vec();
    for m in &mut matches {
        if let Some(row) = rows.get(&m.id) {
            m.xg = Some(Xg {
                all: [row.home_team_xgoals, row.away_team_xgoals],
                points: pair(row.home_xpoints, row.away_xpoints).flatten(),
                penalty: m.xg.take().and_then(|xg| xg.penalty),
            });
        }
    }
    matches
}

/// Adds the penalties of the matches in an xG answer. Says so if any don't add
/// up; those matches keep what they have.
pub fn penalties(matches: &mut [Match], xg: &[XgRow], rows: &[PenaltyRow]) -> Option<String> {
    let mut by_match: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for row in rows {
        by_match.entry(&row.id).or_default().push(row);
    }
    let asked: BTreeSet<_> = xg.iter().map(|row| &row.id).collect();
    let mut wrong = Vec::new();
    for m in matches.iter_mut().filter(|m| asked.contains(&m.id)) {
        let rows = by_match.get(&m.id).map_or(&[][..], Vec::as_slice);
        let Some(xg) = &mut m.xg else { continue };
        match penalty([&m.home, &m.away], xg.all, rows) {
            Some(penalty) => xg.penalty = Some(penalty),
            None => wrong.push(m.id.as_str()),
        }
    }
    let first = wrong.first()?;
    Some(format!(
        "{} matches' penalties don't add up, such as {first}",
        wrong.len()
    ))
}

/// One match's penalties, if both teams' rows agree with each other and fit the
/// match's xG.
fn penalty(teams: [&String; 2], all: [f64; 2], rows: &[&PenaltyRow]) -> Option<Penalty> {
    // ASA rounds to four decimals.
    const ROUNDING: f64 = 0.0001 + 1e-9;
    let [a, b] = rows else { return None };
    let [home, away] = if [&a.team, &b.team] == teams {
        [a, b]
    } else if [&b.team, &a.team] == teams {
        [b, a]
    } else {
        return None;
    };
    let mirrored = |a: &PenaltyRow, b: &PenaltyRow| {
        (a.xgoals_for - b.xgoals_against).abs() <= ROUNDING
            && a.goals_for == b.goals_against
            && a.shots_for == b.shots_against
    };
    let fits = |row: &PenaltyRow, all: f64| (0.0..=all + ROUNDING).contains(&row.xgoals_for);
    (mirrored(home, away) && mirrored(away, home) && fits(home, all[0]) && fits(away, all[1]))
        .then_some(Penalty {
            xg: [home.xgoals_for, away.xgoals_for],
            goals: [home.goals_for, away.goals_for],
        })
}

/// What an answer about shots has.
#[derive(Debug)]
pub struct TakenShots {
    /// Those of the matches whose shots give their score.
    pub shots: Shots,
    /// The matches whose shots don't.
    pub wrong: BTreeSet<String>,
}

/// Takes in an answer about the shots of the matches in `asked`, which may leave some
/// out.
pub fn shots(ours: &[Match], asked: &[String], answer: &str) -> Result<TakenShots, String> {
    let mut by_match: BTreeMap<String, Vec<ShotRow>> = BTreeMap::new();
    for row in asa::rows::<ShotRow>(answer)? {
        by_match.entry(row.id.clone()).or_default().push(row);
    }
    let mut taken = TakenShots {
        shots: Shots::new(),
        wrong: BTreeSet::new(),
    };
    for (id, mut rows) in by_match {
        let invalid = |reason: &str| Err(format!("the shots of match {id:?} {reason}"));
        let ours = ours.iter().find(|m| m.id == id && asked.contains(&id));
        let Some(m) = ours else {
            return invalid("weren't asked for");
        };
        rows.sort_by_key(|row| (row.period_id, row.expanded_minute, row.shot_order));
        let shots: Result<Vec<_>, _> = rows
            .into_iter()
            .filter(|row| row.period_id != SHOOTOUT)
            .map(read_shot)
            .collect();
        let shots = match shots {
            Ok(shots) => shots,
            Err(reason) => return invalid(reason),
        };
        match goals(m, &shots) {
            Ok(_) => {}
            Err(Wrong::OtherTeam) => return invalid("are by another team"),
            Err(Wrong::GoesDown) => return invalid("have a score that goes down"),
            Err(Wrong::DoesNotAddUp) => {
                taken.wrong.insert(id);
                continue;
            }
        }
        // It is finished, because no other is asked about.
        let Some(score) = m.score else { continue };
        let xg = m.xg.as_ref().map(|xg| xg.all);
        taken.shots.insert(id, MatchShots { score, xg, shots });
    }
    Ok(taken)
}

/// ASA's number for a shootout, after the halves of the match and of extra time.
const SHOOTOUT: u32 = 5;

fn read_shot(row: ShotRow) -> Result<Shot, &'static str> {
    if !(1..SHOOTOUT).contains(&row.period_id) {
        return Err("have an unknown period");
    }
    if row.goal > 1 {
        return Err("have one that is more than a goal");
    }
    if row.shot_xg < 0.0 || row.shot_psxg.is_some_and(|xg| xg < 0.0) {
        return Err("have xG below zero");
    }
    let goal = row.goal == 1;
    // A shot that isn't a goal has no use for names.
    let name = |name: Option<String>| {
        let name = name.filter(|_| goal)?.trim().to_owned();
        (!name.is_empty() && name != "0").then_some(name)
    };
    let (scorer, assist) = (name(row.shooter_player_name), name(row.assist_player_name));
    Ok(Shot {
        period: row.period_id,
        minute: row.game_minute,
        expanded: row.expanded_minute,
        order: row.shot_order,
        team: row.team,
        goal,
        penalty: row.pattern_of_play.as_deref() == Some("Penalty"),
        xg: row.shot_xg,
        psxg: row.shot_psxg,
        before: [row.home_score, row.away_score],
        scorer: goal.then(|| scorer.unwrap_or_default()),
        assist,
    })
}

/// What the answers about passes have.
#[derive(Debug)]
pub struct TakenPassing {
    /// Those of the matches whose two teams agree on them.
    pub passing: Passing,
    /// The matches whose teams don't.
    pub wrong: BTreeSet<String>,
}

/// What an answer about the passes from one third of the field says, by match.
pub type PassingRows = BTreeMap<String, Vec<PassingRow>>;

pub fn passing_rows(answer: &str) -> Result<PassingRows, String> {
    let mut by_match = PassingRows::new();
    for row in asa::rows::<PassingRow>(answer)? {
        let rows = by_match.entry(row.id.clone()).or_default();
        if rows.iter().any(|other| other.team == row.team) {
            return Err(format!(
                "the passes of team {:?} in match {:?} are listed twice",
                row.team, row.id
            ));
        }
        rows.push(row);
    }
    Ok(by_match)
}

/// Takes in the answers about each third of the field, for the matches in `asked`. They can
/// leave some out, and have others that were played on the same dates, which are ignored.
pub fn passing(ours: &[Match], asked: &[String], answers: &[PassingRows; 3]) -> TakenPassing {
    let mut taken = TakenPassing {
        passing: Passing::new(),
        wrong: BTreeSet::new(),
    };
    for m in ours.iter().filter(|m| asked.contains(&m.id)) {
        let Some(xg) = &m.xg else { continue };
        if answers.iter().all(|rows| !rows.contains_key(&m.id)) {
            continue;
        }
        let Some([own, middle, last]) = all_thirds(m, answers) else {
            taken.wrong.insert(m.id.clone());
            continue;
        };
        let sides = [(&m.home, 0), (&m.away, 1)];
        let thirds = sides.map(|(team, side)| (team, [own[side], middle[side], last[side]]));
        let tried = thirds.map(|(team, thirds)| {
            let all: Passes = thirds.into_iter().sum();
            (team.clone(), all.tried)
        });
        if tried.iter().any(|(_, tried)| *tried == 0) {
            taken.wrong.insert(m.id.clone());
            continue;
        }
        let passing = MatchPassing {
            xg: xg.all,
            attempted: tried.into(),
            thirds: thirds.map(|(team, thirds)| (team.clone(), thirds)).into(),
        };
        taken.passing.insert(m.id.clone(), passing);
    }
    taken
}

/// Each side's passes from each third, home first, if both teams' rows are there and agree.
fn all_thirds(m: &Match, answers: &[PassingRows; 3]) -> Option<[[Passes; 2]; 3]> {
    let of = |answer: &PassingRows| {
        let rows = answer.get(&m.id).filter(|rows| rows.len() == 2)?;
        let row = |team: &str| rows.iter().find(|row| row.team == team);
        let (home, away) = (row(&m.home)?, row(&m.away)?);
        let agree =
            |a: &PassingRow, b: &PassingRow| a.attempted_passes_for == b.attempted_passes_against;
        (agree(home, away) && agree(away, home)).then_some(())?;
        Some([passes(home)?, passes(away)?])
    };
    let [own, middle, last] = answers;
    Some([of(own)?, of(middle)?, of(last)?])
}

/// ASA gives the passes that were completed only as a share of those tried. None if that
/// isn't a whole number of them.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is between zero and the passes tried"
)]
fn passes(row: &PassingRow) -> Option<Passes> {
    let tried = row.attempted_passes_for;
    if tried == 0 {
        return Some(Passes::default());
    }
    let share = row.pass_completion_percentage_for?;
    if !(0.0..=1.0).contains(&share) {
        return None;
    }
    let completed = share * f64::from(tried);
    // The share has four decimal places.
    let close = (completed - completed.round()).abs() <= 0.000_1 * f64::from(tried);
    close.then_some(Passes {
        tried,
        completed: completed.round() as u32,
    })
}
