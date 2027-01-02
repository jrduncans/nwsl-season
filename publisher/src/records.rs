//! What we know about every match, as files: one for each stage, one for its shots, one
//! for its passes, one for the teams, and one for when ASA was last asked.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::disk;
use crate::goals::{Goal, goals};

/// A match. A field ASA left out stays out, which is different from false or
/// zero.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Match {
    pub id: String,
    pub kickoff: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matchday: Option<u32>,
    pub home: String,
    pub away: String,
    /// ASA's ID of the stadium.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stadium: Option<String>,
    pub status: Status,
    /// Goals, home first, as every pair here is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub knockout: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_time: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub penalties: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shootout: Option<[u32; 2]>,
    /// When ASA last changed it. ASA can leave this out before kickoff.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asa_updated: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xg: Option<Xg>,
}

#[cfg(test)]
impl Match {
    /// A match that hasn't been played, with nothing that ASA can leave out. A test says
    /// what else its match has with `Match { score, ..Match::scheduled(…) }`.
    pub fn scheduled(id: &str, kickoff: Timestamp, [home, away]: [&str; 2]) -> Self {
        Self {
            id: id.into(),
            kickoff,
            matchday: None,
            home: home.into(),
            away: away.into(),
            stadium: None,
            status: Status::PreMatch,
            score: None,
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    PreMatch,
    FullTime,
    Abandoned,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Xg {
    pub all: [f64; 2],
    /// Expected points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<[f64; 2]>,
    /// The part of the xG and goals that came from penalty kicks. Left out
    /// until ASA gives a split that adds up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub penalty: Option<Penalty>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Penalty {
    pub xg: [f64; 2],
    pub goals: [u32; 2],
}

impl Match {
    /// Whether its result is settled, apart from corrections.
    pub fn is_final(&self) -> bool {
        match self.status {
            Status::Abandoned => true,
            Status::FullTime => self.score.is_some(),
            Status::PreMatch => false,
        }
    }
}

/// One stage's file.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Stage {
    /// When a match in it last changed, not when it was last checked.
    pub changed: Timestamp,
    /// In order of kickoff.
    pub matches: Vec<Match>,
}

impl Stage {
    /// Whether every match has been played or abandoned. It needs a whole list,
    /// which sync makes sure of for every stage but the current Playoffs.
    pub fn is_decided(&self) -> bool {
        !self.matches.is_empty() && self.matches.iter().all(Match::is_final)
    }

    /// Whether a regular season's table is the last word on it. An abandoned match
    /// leaves that open.
    pub fn has_final_table(&self) -> bool {
        self.is_decided() && self.matches.iter().all(|m| m.status == Status::FullTime)
    }

    /// The file's contents, with a match on each line.
    fn to_json(&self) -> String {
        let lines: Vec<_> = self
            .matches
            .iter()
            .map(|m| format!("  {}", spaced_json(m)))
            .collect();
        format!(
            "{{\"changed\": {},\n \"matches\": [\n{}\n ]}}\n",
            spaced_json(&self.changed),
            lines.join(",\n")
        )
    }
}

/// The shots of a stage's matches, by the match's ID. They have a file of their own
/// because the time in the stage's file dates its pages, and shots only add to a match's.
pub type Shots = BTreeMap<String, MatchShots>;

/// A match's shots, and what we had about the match when ASA gave them. They are asked
/// for again once that changes.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct MatchShots {
    pub score: [u32; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xg: Option<[f64; 2]>,
    /// In the order they were taken, without those of a shootout.
    pub shots: Vec<Shot>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Shot {
    /// 1 and 2 for the halves, then 3 and 4 for those of extra time.
    pub period: u32,
    /// Minutes gone on the match clock, which starts each period where the last one was
    /// due to end.
    pub minute: u32,
    /// The same, but each period starts where the last one really ended.
    pub expanded: u32,
    /// ASA's order of everything that happened in the match.
    pub order: u32,
    pub team: String,
    pub goal: bool,
    pub penalty: bool,
    pub xg: f64,
    /// How likely it was to go in, given where it was placed. 0 if it was off target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub psxg: Option<f64>,
    /// The score before it.
    pub before: [u32; 2],
    /// Who scored, if it was a goal. It is empty if ASA doesn't say, and None if the shot
    /// was kept before we had names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scorer: Option<String>,
    /// Who set up the goal, if anybody did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assist: Option<String>,
}

impl MatchShots {
    /// Whether nothing that they were checked against has changed.
    pub fn are_current(&self, m: &Match) -> bool {
        m.score == Some(self.score)
            && m.xg.as_ref().map(|xg| xg.all) == self.xg
            && self.goals(m).is_some()
    }

    /// Whether each goal's scorer was asked about.
    pub fn have_scorers(&self) -> bool {
        let mut goals = self.shots.iter().filter(|shot| shot.goal);
        goals.all(|goal| goal.scorer.is_some())
    }

    /// The match's goals, in order, unless its score or teams have changed since.
    pub fn goals(&self, m: &Match) -> Option<Vec<Goal>> {
        goals(m, &self.shots).ok()
    }
}

/// The passes in a stage's matches, by the match's ID. They have a file of their own for
/// the same reason as the shots.
pub type Passing = BTreeMap<String, MatchPassing>;

/// How many passes each team tried in a match, and the match's xG when ASA said so. They
/// are asked for again once that changes.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct MatchPassing {
    pub xg: [f64; 2],
    /// By the team's ID, whether or not the passes were completed.
    pub attempted: BTreeMap<String, u32>,
    /// The same passes by where they started. Empty if they were kept before we asked.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub thirds: BTreeMap<String, Thirds>,
}

/// A team's passes that started in its own third of the field, the middle, and the final
/// third, which is the one it attacks.
pub type Thirds = [Passes; 3];

#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Passes {
    pub tried: u32,
    pub completed: u32,
}

impl std::ops::Add for Passes {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            tried: self.tried + other.tried,
            completed: self.completed + other.completed,
        }
    }
}

impl std::iter::Sum for Passes {
    fn sum<I: Iterator<Item = Self>>(passes: I) -> Self {
        passes.fold(Self::default(), std::ops::Add::add)
    }
}

impl MatchPassing {
    /// Whether nothing that they were asked for with has changed.
    pub fn are_current(&self, m: &Match) -> bool {
        m.xg.as_ref().map(|xg| xg.all) == Some(self.xg)
            && self.attempted(m).is_some()
            && self.thirds(m).is_some()
    }

    /// The passes that each team tried, home first, unless the match's teams have changed
    /// since.
    pub fn attempted(&self, m: &Match) -> Option<[u32; 2]> {
        let of = |team: &str| self.attempted.get(team).copied();
        Some([of(&m.home)?, of(&m.away)?])
    }

    /// The same passes by third, if they were kept.
    pub fn thirds(&self, m: &Match) -> Option<[Thirds; 2]> {
        let of = |team: &str| self.thirds.get(team).copied();
        Some([of(&m.home)?, of(&m.away)?])
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Team {
    pub name: String,
    pub short_name: String,
    pub code: String,
}

/// Every team ASA lists, by its ID.
pub type Teams = BTreeMap<String, Team>;

/// Where a stadium is, as far as ASA says. It leaves some out.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Stadium {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub state: String,
    /// When ASA last answered.
    pub asked: Timestamp,
}

/// The stadiums whose time zone the program doesn't list, by ASA's ID.
pub type Stadiums = BTreeMap<String, Stadium>;

/// When ASA last gave an answer we accepted, by [`catalog::Stage::key`]. Losing
/// this only means checking everything again.
pub type Checks = BTreeMap<String, StageChecks>;

/// A time for each of some matches, by its ID.
pub type MatchTimes = BTreeMap<String, Timestamp>;

/// The times of a stage's last checks.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq, Debug)]
pub struct StageChecks {
    /// When ASA last answered about the whole stage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xg: Option<Timestamp>,
    /// When ASA last gave an answer about the whole stage that we couldn't use, if
    /// it hasn't given a good one since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches_failed: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xg_failed: Option<Timestamp>,
    /// When the first of those was, if there have been several in a row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches_failing_since: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xg_failing_since: Option<Timestamp>,
    /// When each match was first missing from ASA's list.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub missing: MatchTimes,
    /// When each match's result and xG were last asked about by its ID. Only
    /// matches that may be asked about again are here, and only if that was after
    /// the last check of the whole stage.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub match_results: MatchTimes,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub match_xg: MatchTimes,
    /// When ASA last gave an answer about shots that we couldn't use, if it hasn't
    /// given a good one since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shots_failed: Option<Timestamp>,
    /// When each match's shots were last asked for, if they may be again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub match_shots: MatchTimes,
    /// The matches whose shots didn't add up to their scores then.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub wrong_shots: BTreeSet<String>,
    /// The same two times for passes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passing_failed: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub match_passing: MatchTimes,
}

impl StageChecks {
    /// When ASA last answered about the matches or their xG, for the pages, which
    /// aren't dated by the shots or passes.
    pub fn latest(&self) -> Option<Timestamp> {
        let each = self.match_results.values().chain(self.match_xg.values());
        self.matches.max(self.xg).max(each.max().copied())
    }
}

/// What came of asking ASA for the season after the current one. Losing this only means
/// asking again.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq, Debug)]
pub struct NextSeason {
    pub season: String,
    /// When ASA last answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered: Option<Timestamp>,
    /// When it last didn't, or made no sense, if it hasn't answered since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<Timestamp>,
    /// How many matches the last answer had.
    pub matches: usize,
    /// Since when it has had matches that don't add up to a schedule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete_since: Option<Timestamp>,
}

/// The latest answer about a stage that we rejected, to show what was wrong.
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub struct Rejected {
    pub at: Timestamp,
    pub reason: String,
    /// ASA's answer, as it sent it.
    pub answer: String,
}

/// The folder that holds the records.
#[derive(Clone, Debug)]
pub struct Folder(PathBuf);

/// Held by a pass, so a second one can't start. Dropping it lets go.
pub struct Lock(#[allow(dead_code)] File);

impl Folder {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Takes the folder for one pass, or says that another has it.
    pub fn lock(&self) -> Result<Lock, String> {
        let path = self.0.join("lock");
        let open = || -> io::Result<File> {
            fs::create_dir_all(&self.0)?;
            File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
        };
        let file = open().map_err(|error| format!("open {}: {error}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock(file)),
            Err(TryLockError::WouldBlock) => Err("another pass is running".into()),
            Err(TryLockError::Error(error)) => Err(format!("lock {}: {error}", path.display())),
        }
    }

    pub fn stage(&self, stage: &catalog::Stage) -> Result<Option<Stage>, String> {
        disk::read_json(&self.stage_path(stage))
    }

    pub fn save_stage(&self, stage: &catalog::Stage, record: &Stage) -> Result<(), String> {
        disk::replace(&self.stage_path(stage), record.to_json().as_bytes())
    }

    /// The shots of a stage's matches, or none if it has no file of them.
    pub fn shots(&self, stage: &catalog::Stage) -> Result<Shots, String> {
        Ok(disk::read_json(&self.shots_path(stage))?.unwrap_or_default())
    }

    pub fn save_shots(&self, stage: &catalog::Stage, shots: &Shots) -> Result<(), String> {
        disk::replace(&self.shots_path(stage), lines_json(shots).as_bytes())
    }

    /// The passes in a stage's matches, or none if it has no file of them.
    pub fn passing(&self, stage: &catalog::Stage) -> Result<Passing, String> {
        Ok(disk::read_json(&self.passing_path(stage))?.unwrap_or_default())
    }

    pub fn save_passing(&self, stage: &catalog::Stage, passing: &Passing) -> Result<(), String> {
        disk::replace(&self.passing_path(stage), lines_json(passing).as_bytes())
    }

    pub fn teams(&self) -> Result<Teams, String> {
        Ok(disk::read_json(&self.path("teams.json"))?.unwrap_or_default())
    }

    pub fn save_teams(&self, teams: &Teams) -> Result<(), String> {
        disk::replace(&self.path("teams.json"), lines_json(teams).as_bytes())
    }

    pub fn stadiums(&self) -> Result<Stadiums, String> {
        Ok(disk::read_json(&self.path("stadiums.json"))?.unwrap_or_default())
    }

    pub fn save_stadiums(&self, stadiums: &Stadiums) -> Result<(), String> {
        disk::replace(&self.path("stadiums.json"), lines_json(stadiums).as_bytes())
    }

    pub fn checks(&self) -> Result<Checks, String> {
        Ok(disk::read_json(&self.path("checks.json"))?.unwrap_or_default())
    }

    pub fn save_checks(&self, checks: &Checks) -> Result<(), String> {
        disk::replace_json(&self.path("checks.json"), checks)
    }

    pub fn next_season(&self) -> Result<Option<NextSeason>, String> {
        disk::read_json(&self.path("next-season.json"))
    }

    pub fn save_next_season(&self, next: &NextSeason) -> Result<(), String> {
        disk::replace_json(&self.path("next-season.json"), next)
    }

    /// When the local preview last asked ASA for what was due. Only it uses this.
    pub fn preview_synced(&self) -> Result<Option<Timestamp>, String> {
        disk::read_json(&self.path("preview-synced.json"))
    }

    pub fn save_preview_synced(&self, at: Timestamp) -> Result<(), String> {
        disk::replace_json(&self.path("preview-synced.json"), &at)
    }

    pub fn save_rejected(&self, stage: &catalog::Stage, rejected: &Rejected) -> Result<(), String> {
        let path = self.path(&format!("{}.rejected.json", stage.key()));
        disk::replace_json(&path, rejected)
    }

    fn stage_path(&self, stage: &catalog::Stage) -> PathBuf {
        self.path(&format!("{}.json", stage.key()))
    }

    fn shots_path(&self, stage: &catalog::Stage) -> PathBuf {
        self.path(&format!("{}.shots.json", stage.key()))
    }

    fn passing_path(&self, stage: &catalog::Stage) -> PathBuf {
        self.path(&format!("{}.passing.json", stage.key()))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl AsRef<Path> for Folder {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

/// A JSON object with each of its values on a line.
fn lines_json(values: &BTreeMap<String, impl Serialize>) -> String {
    let lines: Vec<_> = values
        .iter()
        .map(|(id, value)| format!(" {}: {}", spaced_json(id), spaced_json(value)))
        .collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

/// JSON on one line, with a space after each comma and colon.
fn spaced_json(value: &impl Serialize) -> String {
    let mut body = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut body, Spaced);
    value
        .serialize(&mut serializer)
        .expect("records are plain data");
    String::from_utf8(body).expect("JSON is UTF-8")
}

struct Spaced;

impl serde_json::ser::Formatter for Spaced {
    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }

    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        w.write_all(b": ")
    }
}
