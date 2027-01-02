//! What every page is drawn from: the records, and what they say about each stage.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use jiff::Timestamp;
use nwsl_engine::schedule_difficulty::Venue;

use super::stage::Phase;
use super::table;
use super::{baseline, stage};
use crate::catalog::{self, Catalog, Kind as StageKind, Size};
use crate::records::{Folder, Match, Passing, Shots, Stage, Status as Played, Team, Teams};
use crate::venues::Zones;

#[derive(Default)]
pub(super) struct Baselines(Mutex<BTreeMap<String, baseline::Baseline>>);

impl PartialEq for Baselines {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// The records that pages are drawn from.
#[derive(PartialEq)]
pub struct Input {
    pub teams: Teams,
    pub(super) catalog: Catalog,
    /// Each stage that has been loaded, newest season first.
    pub(super) stages: Vec<(&'static catalog::Stage, Stage)>,
    /// The shots of the stages that have any, by the stage's key.
    pub(super) shots: BTreeMap<String, Shots>,
    /// The same for their passes.
    pub(super) passing: BTreeMap<String, Passing>,
    /// The stages whose last answer from ASA about their matches as a whole
    /// couldn't be used, by key.
    pub(super) failed: BTreeSet<String>,
    pub(crate) zones: Zones,
    pub(super) baselines: Baselines,
}

impl Input {
    /// Reads the records of these stages. It fails if one that has been published has
    /// none, because a site without its pages shouldn't replace one that has them. A
    /// stage of the current season that hasn't any has no matches yet.
    pub fn read(folder: &Folder, catalog: Catalog) -> Result<Self, String> {
        let mut loaded = Vec::new();
        let mut shots = BTreeMap::new();
        let mut passing = BTreeMap::new();
        for stage in catalog.stages() {
            let kept = folder.shots(stage)?;
            if !kept.is_empty() {
                shots.insert(stage.key(), kept);
            }
            let kept = folder.passing(stage)?;
            if !kept.is_empty() {
                passing.insert(stage.key(), kept);
            }
            match folder.stage(stage)? {
                Some(record) => loaded.push((stage, record)),
                None if stage.league.is_some() || !catalog.is_current(stage) => {
                    return Err(format!("{} hasn't been loaded", stage.key()));
                }
                None => loaded.push((
                    stage,
                    Stage {
                        changed: Timestamp::UNIX_EPOCH,
                        matches: Vec::new(),
                    },
                )),
            }
        }
        let checks = folder.checks()?;
        let failed = checks
            .into_iter()
            .filter(|(_, times)| times.matches_failed.is_some());
        Ok(Self {
            zones: Zones::new(&loaded, &folder.stadiums()?),
            teams: folder.teams()?,
            catalog,
            stages: loaded,
            shots,
            passing,
            failed: failed.map(|(key, _)| key).collect(),
            baselines: Baselines::default(),
        })
    }

    /// The baseline forecast for a regular season, shared across every page that needs it.
    pub(super) fn baseline(
        &self,
        stage: &'static catalog::Stage,
        league: &catalog::League,
        record: &Stage,
    ) -> Result<baseline::Baseline, String> {
        let key = stage.key();
        if let Some(found) = self
            .baselines
            .0
            .lock()
            .expect("baseline cache not poisoned")
            .get(&key)
        {
            return Ok(found.clone());
        }
        let baseline = baseline::Baseline::new(stage, league, record, self)?;
        self.baselines
            .0
            .lock()
            .expect("baseline cache not poisoned")
            .insert(key, baseline.clone());
        Ok(baseline)
    }

    /// Whether the pages of the current Playoffs warn that they may be out of
    /// date, because ASA's last answer about their matches couldn't be used. No
    /// other stage warns.
    pub(super) fn is_out_of_date(&self, stage: &catalog::Stage) -> bool {
        stage.kind == StageKind::Playoffs
            && self.catalog.is_current(stage)
            && self.failed.contains(&stage.key())
    }

    /// Whether a stage has a page of its own to visit. One of the current season may have no page
    /// yet: a knockout stage needs its first match, or for the Playoffs, a final
    /// table to fill the bracket from.
    pub(super) fn shows(&self, stage: &catalog::Stage) -> bool {
        let has_matches = || {
            let mut stages = self.stages.iter();
            stages.any(|(other, record)| *other == stage && !record.matches.is_empty())
        };
        let seeded = || {
            let regular = self.regular_season(stage.season);
            regular.is_some_and(|(_, record)| record.has_final_table())
        };
        !self.catalog.is_current(stage)
            || match stage.kind {
                StageKind::RegularSeason | StageKind::CupGroups => true,
                StageKind::CupKnockout | StageKind::CupFinal => has_matches(),
                StageKind::Playoffs => has_matches() || seeded(),
            }
    }

    pub(super) fn regular_season(&self, season: &str) -> Option<&(&'static catalog::Stage, Stage)> {
        let mut stages = self.stages.iter();
        stages.find(|(stage, _)| stage.season == season && stage.kind == StageKind::RegularSeason)
    }

    /// The record of a stage, if it has been loaded.
    pub fn stage(&self, stage: &catalog::Stage) -> Option<&Stage> {
        let mut stages = self.stages.iter();
        let found = stages.find(|(other, _)| *other == stage);
        found.map(|(_, record)| record)
    }

    /// The shots of a stage's matches, if any have been loaded.
    pub fn shots(&self, stage: &catalog::Stage) -> Option<&Shots> {
        self.shots.get(&stage.key())
    }

    /// The passes in a stage's matches, if any have been loaded.
    pub fn passing(&self, stage: &catalog::Stage) -> Option<&Passing> {
        self.passing.get(&stage.key())
    }

    /// The two regular seasons before a season, newest first, or as many as there are.
    pub(super) fn regular_seasons_before(&self, season: &str) -> impl Iterator<Item = &Stage> {
        let stages = self.stages.iter();
        stages
            .filter(move |(other, _)| other.league.is_some() && other.season < season)
            .take(2)
            .map(|(_, record)| record)
    }

    /// How home and away teams did in the two regular seasons before a stage.
    pub(super) fn venue_before(&self, stage: &catalog::Stage) -> Venue {
        let before = self.regular_seasons_before(stage.season);
        let matches = before.flat_map(|record| &record.matches);
        let mut venue = Venue::default();
        for m in matches.filter(|m| m.status == Played::FullTime) {
            if let Some(score) = m.score {
                venue.add(score);
            }
        }
        venue
    }

    /// The seeds of the teams in a stage. Only the Playoffs have them, and only once
    /// the regular season's table is final.
    pub(super) fn seeds(&self, stage: &catalog::Stage, record: &Stage) -> Seeds<'_> {
        let playing = record.matches.iter().flat_map(|m| [&m.home, &m.away]);
        let playing: BTreeSet<_> = playing.collect();
        let mut seeds = self.final_seeds(stage);
        seeds.retain(|id, _| playing.contains(id));
        seeds
    }

    /// The seed of every team in the regular season before a stage's Playoffs, once
    /// its table is final.
    pub(super) fn final_seeds(&self, stage: &catalog::Stage) -> Seeds<'_> {
        let regular = self.regular_season(stage.season);
        let (StageKind::Playoffs, Some((regular, results))) = (stage.kind, regular) else {
            return Seeds::new();
        };
        let Some(league) = &regular.league else {
            return Seeds::new();
        };
        table::places(regular, league, results)
    }
}

/// The seeds of teams in the Playoffs: their places in the regular season.
pub(super) type Seeds<'a> = BTreeMap<&'a String, usize>;

/// The teams that play in a stage.
pub(crate) fn teams_in<'a>(
    record: &'a Stage,
    teams: &'a Teams,
) -> Result<BTreeMap<&'a String, &'a Team>, String> {
    let ids = record.matches.iter().flat_map(|m| [&m.home, &m.away]);
    ids.map(|id| match teams.get(id) {
        Some(team) => Ok((id, team)),
        None => Err(format!("team {id:?} isn't in the team list")),
    })
    .collect()
}

/// Whether nothing in a stage is left to play. The current Playoffs list their
/// matches a round at a time, so they need the whole bracket, with a winner of each
/// match.
pub(super) fn is_over(stage: &catalog::Stage, record: &Stage) -> bool {
    let has_winner = |m: &Match| {
        let score = m.score.filter(|_| m.status == Played::FullTime);
        score.is_some_and(|score| stage::winner(score, m.shootout).is_some())
    };
    match stage.size {
        Size::Filling(all) => record.matches.len() == all && record.matches.iter().all(has_winner),
        Size::Even { .. } | Size::Matches(_) => record.is_decided(),
    }
}

/// How far along a stage is. One that has no matches yet hasn't a phase, unless
/// it's the Playoffs, whose bracket the seeds fill.
pub(super) fn phase(stage: &catalog::Stage, record: &Stage, input: &Input) -> Option<Phase> {
    let is_upcoming = |m: &Match| m.status == Played::PreMatch;
    if record.matches.is_empty() {
        (stage.kind == StageKind::Playoffs && input.shows(stage)).then_some(Phase::Unlisted)
    } else if is_over(stage, record) {
        Some(Phase::Over)
    } else if record.matches.iter().all(is_upcoming) {
        Some(Phase::Upcoming)
    } else {
        Some(Phase::Underway)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(status: Played) -> Match {
        Match {
            status,
            score: (status == Played::FullTime).then_some([1, 0]),
            ..Match::scheduled("match", Timestamp::UNIX_EPOCH, ["home", "away"])
        }
    }

    /// Which of the current season's stages have a page to visit, if it has a match in
    /// some of them.
    fn shown(matches: &[(StageKind, Played)]) -> Vec<StageKind> {
        let current = || Catalog::new(catalog::STAGES).season("2026");
        let stages = matches.iter().map(|(kind, status)| {
            let record = Stage {
                changed: Timestamp::UNIX_EPOCH,
                matches: vec![played(*status)],
            };
            let stage = current().find(|stage| stage.kind == *kind).unwrap();
            (stage, record)
        });
        let input = Input {
            teams: Teams::new(),
            catalog: Catalog::through(catalog::STAGES, "2026"),
            stages: stages.collect(),
            failed: BTreeSet::new(),
            shots: BTreeMap::new(),
            passing: BTreeMap::new(),
            zones: Zones::default(),
            baselines: Baselines::default(),
        };
        let shown = current().filter(|stage| input.shows(stage));
        shown.map(|stage| stage.kind).collect()
    }

    #[test]
    fn the_playoffs_show_once_the_table_is_final_or_they_have_a_match() {
        use StageKind::{CupFinal, Playoffs, RegularSeason};
        let regular = |status| (RegularSeason, status);
        assert_eq!(shown(&[regular(Played::PreMatch)]), [RegularSeason]);
        assert_eq!(shown(&[regular(Played::Abandoned)]), [RegularSeason]);
        assert_eq!(
            shown(&[regular(Played::FullTime)]),
            [RegularSeason, Playoffs]
        );
        assert_eq!(
            shown(&[regular(Played::Abandoned), (Playoffs, Played::PreMatch)]),
            [RegularSeason, Playoffs]
        );
        assert_eq!(
            shown(&[regular(Played::PreMatch), (CupFinal, Played::PreMatch)]),
            [RegularSeason, CupFinal]
        );
    }

    #[test]
    fn the_current_playoffs_are_over_once_every_match_has_a_winner() {
        let mut stages = Catalog::new(catalog::STAGES).season("2026");
        let playoffs = stages.find(|stage| stage.kind == StageKind::Playoffs);
        let playoffs = playoffs.unwrap();
        let m = played(Played::FullTime);
        let over = |matches| {
            let changed = Timestamp::UNIX_EPOCH;
            is_over(playoffs, &Stage { changed, matches })
        };
        assert!(over(vec![m.clone(); 7]));
        // ASA lists the final only after the semifinals.
        assert!(!over(vec![m.clone(); 6]));
        let last = |score, shootout| {
            let m = Match {
                score,
                shootout,
                ..m.clone()
            };
            [vec![played(Played::FullTime); 6], vec![m]].concat()
        };
        assert!(!over(last(Some([1, 1]), None)));
        assert!(over(last(Some([1, 1]), Some([3, 4]))));
        assert!(!over(last(None, None)));
    }
}
