//! Which of the seasons in the catalog have arrived. A season arrives when its regular
//! season has a record, which [`sync`](crate::sync) saves once ASA has the whole
//! schedule. Nothing else decides which seasons a site has.

use crate::catalog::{Catalog, Kind, League, Size, Stage};
use crate::records::Folder;

/// The seasons that a site built from these records has. It leaves out the newest that
/// is `listed` until it has arrived, and adds those after it that have arrived though
/// nobody listed them.
pub fn read(folder: &Folder, listed: &'static [Stage]) -> Result<Catalog, String> {
    let mut stages = Vec::new();
    let mut arrived = Vec::new();
    let mut seasons = listed.chunk_by(|a, b| a.season == b.season);
    if let Some(newest) = seasons.next() {
        let has_arrived = has_arrived(folder, newest)?;
        // A site needs a season, so the only one doesn't wait.
        if has_arrived || newest.len() == listed.len() {
            arrived.push(newest.to_vec());
        }
        if has_arrived {
            let mut last = newest.to_vec();
            while let Some(next) = unlisted(folder, &last)? {
                arrived.push(next.clone());
                last = next;
            }
        }
    }
    stages.extend(arrived.into_iter().rev().flatten());
    stages.extend(seasons.flatten().copied());

    let current = stages.first().map(|stage| stage.season);
    let mut kept = Vec::new();
    for mut stage in stages {
        if Some(stage.season) != current {
            // Every match of a past season is listed.
            if let Size::Filling(matches) = stage.size {
                stage.size = Size::Matches(matches);
            }
            if never_happened(folder, &stage)? {
                continue;
            }
        }
        kept.push(stage);
    }
    Ok(Catalog::new(kept.leak()))
}

fn has_arrived(folder: &Folder, season: &[Stage]) -> Result<bool, String> {
    let regular = season
        .iter()
        .find(|stage| stage.kind == Kind::RegularSeason);
    Ok(match regular {
        Some(regular) => folder.stage(regular)?.is_some(),
        None => true,
    })
}

/// Whether the season went by without a stage's matches. A pass saves an empty record
/// of such a stage when the next season arrives. One without a record may only not have
/// been loaded.
fn never_happened(folder: &Folder, stage: &Stage) -> Result<bool, String> {
    let is_cup = matches!(
        stage.kind,
        Kind::CupGroups | Kind::CupKnockout | Kind::CupFinal
    );
    let record = if is_cup { folder.stage(stage)? } else { None };
    Ok(record.is_some_and(|record| record.matches.is_empty()))
}

/// The season after one, worked out from its record, if it has one.
fn unlisted(folder: &Folder, before: &[Stage]) -> Result<Option<Vec<Stage>>, String> {
    let Some(regular) = following(before) else {
        return Ok(None);
    };
    let Some(record) = folder.stage(&regular)? else {
        return Ok(None);
    };
    let mut teams: Vec<_> = record
        .matches
        .iter()
        .flat_map(|m| [&m.home, &m.away])
        .collect();
    teams.sort_unstable();
    teams.dedup();
    Ok(Some(like(before, regular.season, teams.len())))
}

/// The regular season after a season, without knowing its size. There is none if the
/// season before has none, because then nothing says how it works.
fn following(before: &[Stage]) -> Option<Stage> {
    let mut stages = before.iter();
    let regular = stages.find(|stage| stage.kind == Kind::RegularSeason)?;
    let year: u32 = regular.season.parse().ok()?;
    let season = (year + 1).to_string().leak();
    Some(Stage { season, ..*regular })
}

/// A season of so many teams, where each hosts every other once. Its Playoffs and its
/// Challenge Cup are those of the season before, though their format may have changed.
pub fn like(before: &[Stage], season: &'static str, teams: usize) -> Vec<Stage> {
    let stages = before.iter().map(|stage| {
        let size = match stage.size {
            Size::Even { .. } => Size::Even {
                teams,
                matches_each: 2 * teams.saturating_sub(1),
                awarded: &[],
            },
            Size::Matches(matches) if stage.kind == Kind::Playoffs => Size::Filling(matches),
            size => size,
        };
        Stage {
            season,
            size,
            league: stage.league.map(|league| League {
                deductions: &[],
                ..league
            }),
            ..*stage
        }
    });
    stages.collect()
}

/// The season to look for next.
pub enum Next {
    /// The catalog lists it, and it hasn't arrived.
    Listed(&'static [Stage]),
    /// Nobody has listed it. `before` is the season before.
    Unlisted {
        season: &'static str,
        before: Vec<Stage>,
    },
}

/// The season after the current one, given what is `listed`.
pub fn next(listed: &'static [Stage], catalog: Catalog) -> Option<Next> {
    let current = catalog.current()?;
    let newest = listed.chunk_by(|a, b| a.season == b.season).next()?;
    if newest[0].season > current {
        return Some(Next::Listed(newest));
    }
    let before = catalog.season(current).copied().collect::<Vec<_>>();
    let season = following(&before)?.season;
    Some(Next::Unlisted { season, before })
}
