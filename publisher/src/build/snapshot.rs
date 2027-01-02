//! Takes the current season back to an earlier point, to look at pages that today's
//! records don't have. It only changes what was read, never the records.

use std::str::FromStr;

use jiff::Timestamp;

use super::Input;
use crate::catalog::{Kind, Stage};
use crate::records::{Match, Status};

/// How much of the current season has been played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snapshot {
    /// Every match through a matchday. The Playoffs' matchdays follow the regular
    /// season's. None have been played through matchday 0.
    Matchday(u32),
    /// The whole regular season, and nothing after it.
    Playoffs,
}

impl FromStr for Snapshot {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        let matchday = || name.strip_prefix("md")?.parse().ok();
        match name {
            "playoffs" => Ok(Self::Playoffs),
            _ => matchday().map(Self::Matchday).ok_or_else(|| {
                format!("{name:?} isn't a snapshot; use one like md25, or playoffs")
            }),
        }
    }
}

impl Snapshot {
    fn includes(self, stage: &Stage, m: &Match) -> bool {
        match (self, stage.kind) {
            (Self::Matchday(last), Kind::RegularSeason | Kind::Playoffs) => {
                m.matchday.is_some_and(|matchday| matchday <= last)
            }
            (Self::Playoffs, kind) => kind == Kind::RegularSeason,
            (Self::Matchday(_), _) => false,
        }
    }
}

impl Input {
    /// Takes back every result of the current season after a snapshot's last kickoff.
    /// It fails if the season hasn't got that far. The schedule is today's, not the one
    /// that ASA had then.
    pub fn rewind(&mut self, snapshot: Snapshot) -> Result<(), String> {
        let catalog = self.catalog;
        let mut current: Vec<_> = self
            .stages
            .iter_mut()
            .filter(|(stage, _)| catalog.is_current(stage))
            .collect();
        let played: Vec<_> = current
            .iter()
            .flat_map(|(stage, record)| record.matches.iter().map(move |m| (*stage, m)))
            .filter(|(stage, m)| snapshot.includes(stage, m))
            .map(|(_, m)| m)
            .collect();
        let reached = match snapshot {
            Snapshot::Matchday(0) => true,
            Snapshot::Matchday(last) => played.iter().any(|m| m.matchday == Some(last)),
            Snapshot::Playoffs => !played.is_empty(),
        };
        if !reached || !played.iter().all(|m| m.is_final()) {
            return Err(match snapshot {
                Snapshot::Matchday(last) => {
                    format!("the current season hasn't finished matchday {last}")
                }
                Snapshot::Playoffs => "the current regular season isn't over".into(),
            });
        }
        let end = played.iter().map(|m| m.kickoff).max();
        let is_after = |m: &Match| end.is_none_or(|end| m.kickoff > end);

        // The matches that decide who is in later ones.
        let undecided: Vec<(Kind, Timestamp, [String; 2])> = current
            .iter()
            .flat_map(|(stage, record)| record.matches.iter().map(move |m| (stage.kind, m)))
            .filter(|(_, m)| is_after(m))
            .map(|(kind, m)| (kind, m.kickoff, [m.home.clone(), m.away.clone()]))
            .collect();
        for (stage, record) in &mut current {
            // ASA lists a playoff match once both of its teams are known.
            if stage.kind == Kind::Playoffs {
                record.matches.retain(|m| {
                    !undecided.iter().any(|(kind, kickoff, teams)| match kind {
                        Kind::RegularSeason => true,
                        Kind::Playoffs => {
                            *kickoff < m.kickoff
                                && (teams.contains(&m.home) || teams.contains(&m.away))
                        }
                        _ => false,
                    })
                });
            }
            for m in record.matches.iter_mut().filter(|m| is_after(m)) {
                *m = unplayed(m);
            }
            let played = |id: &String| {
                let mut matches = record.matches.iter();
                matches.any(|m| m.id == *id && m.is_final())
            };
            if let Some(shots) = self.shots.get_mut(&stage.key()) {
                shots.retain(|id, _| played(id));
            }
            if let Some(passing) = self.passing.get_mut(&stage.key()) {
                passing.retain(|id, _| played(id));
            }
        }
        Ok(())
    }
}

/// A match as it was before kickoff.
pub(super) fn unplayed(m: &Match) -> Match {
    Match {
        id: m.id.clone(),
        kickoff: m.kickoff,
        matchday: m.matchday,
        home: m.home.clone(),
        away: m.away.clone(),
        stadium: m.stadium.clone(),
        status: Status::PreMatch,
        knockout: m.knockout,
        score: None,
        minutes: None,
        extra_time: None,
        penalties: None,
        shootout: None,
        asa_updated: None,
        xg: None,
    }
}
