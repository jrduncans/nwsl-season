//! Shield and playoff thresholds: the points a match of the last team in, and the
//! first team out, of each outcome in each finished regular season. Go's
//! `history.Thresholds`.
//!
//! Go also uses the Playoffs to place teams that the rules couldn't separate,
//! and records exceptions for ties that the rules leave to a coin toss. No season
//! has such a tie at a cutoff, so here one only withholds that outcome.

use std::collections::BTreeMap;

use nwsl_engine::standings::{self, Game, Order, rank};
use serde::Serialize;

use super::archive::Summary;
use super::context::PlayoffLine;
use crate::build::standings::rules;
use crate::catalog::{self, Kind, Round};

const NOT_APPLICABLE: &str = "Not applicable";
const AMBIGUOUS: &str =
    "Tied finishing order remains ambiguous; a source-backed exception is needed";

#[derive(Serialize)]
pub struct Record<'a> {
    pub season: &'a str,
    pub playoffs: usize,
    pub home: usize,
    pub bye: usize,
    /// The Playoffs' first round, such as "Semifinal".
    pub round: &'static str,
    /// The Shield, a home playoff game, a playoff bye, and the playoffs.
    pub values: Vec<Threshold<'a>>,
    /// What the official points of the teams at its thresholds include. The page
    /// has it.
    #[serde(skip)]
    pub note: String,
}

#[derive(Serialize, Clone)]
pub struct Threshold<'a> {
    pub label: &'static str,
    /// The last team to earn it.
    pub cutoff: Finish<'a>,
    /// The first team not to.
    pub next: Finish<'a>,
    pub ppg: Option<f64>,
    #[serde(rename = "nextPPG")]
    pub next_ppg: Option<f64>,
    pub reason: String,
    pub applicable: bool,
    /// Whether the two finished level on points.
    pub tied: bool,
}

/// A team's finish. The official record adds awarded matches, and takes away
/// deducted points.
#[derive(Serialize, Clone, Copy, Default)]
#[serde(rename_all = "camelCase")]
pub struct Finish<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub place: usize,
    pub played: usize,
    pub earned: u32,
    pub official_played: usize,
    pub official_points: u32,
}

/// Each regular season that is finished and has Playoffs, oldest first.
pub fn records<'a>(summaries: &[Summary<'a>]) -> Vec<Record<'a>> {
    summaries.iter().filter_map(record).collect()
}

/// The playoff line of each of those seasons that has one, by year.
pub fn playoff_lines<'a>(records: &[Record<'a>]) -> BTreeMap<&'a str, PlayoffLine> {
    let lines = records.iter().filter_map(|record| {
        let playoffs = record.values.last().filter(|value| value.ppg.is_some())?;
        let line = PlayoffLine {
            places: record.playoffs,
            last_in: playoffs.cutoff.id.to_owned(),
            first_out: playoffs.next.id.to_owned(),
        };
        Some((record.season, line))
    });
    lines.collect()
}

/// The newest season.
pub fn default_season<'a>(records: &[Record<'a>]) -> &'a str {
    records.last().map_or("", |record| record.season)
}

fn record<'a>(summary: &Summary<'a>) -> Option<Record<'a>> {
    let season = summary.season;
    let mut stages = catalog::season(season.year);
    let regular = stages.find(|stage| stage.kind == Kind::RegularSeason)?;
    let league = regular.league.as_ref()?;
    let mut stages = catalog::season(season.year);
    let playoffs = stages.find(|stage| stage.kind == Kind::Playoffs)?;
    let first = playoffs.bracket()?.first()?;
    if season.current && !summary.has_final_results() {
        return None;
    }
    let mut record = Record {
        season: season.year,
        playoffs: league.playoff_places(),
        home: league.places("Home playoff game"),
        bye: league.places("Playoff bye"),
        round: match first.round {
            Round::Quarterfinals => "Quarterfinal",
            Round::Semifinals => "Semifinal",
            Round::Final => "Final",
        },
        values: Vec::new(),
        note: String::new(),
    };
    let finishes = finishes(summary, regular, league, record.playoffs);
    for (label, place) in [
        ("Shield", 1),
        ("Home playoff game", record.home),
        ("Playoff bye", record.bye),
        ("Playoffs", record.playoffs),
    ] {
        let mut value = Threshold {
            label,
            cutoff: Finish::default(),
            next: Finish::default(),
            ppg: None,
            next_ppg: None,
            reason: String::new(),
            applicable: place > 0,
            tied: false,
        };
        match &finishes {
            _ if place == 0 => value.reason = NOT_APPLICABLE.into(),
            Err(reason) => value.reason = (*reason).into(),
            Ok(finishes) => match (finishes.get(&place), finishes.get(&(place + 1))) {
                (Some(cutoff), Some(next)) => {
                    let ppg = |finish: &Finish| {
                        #[expect(clippy::cast_precision_loss, reason = "a season is short")]
                        let played = finish.official_played as f64;
                        f64::from(finish.official_points) / played
                    };
                    value.ppg = Some(ppg(cutoff));
                    value.next_ppg = Some(ppg(next));
                    value.tied = cutoff.official_points == next.official_points;
                    (value.cutoff, value.next) = (*cutoff, *next);
                }
                _ => value.reason = AMBIGUOUS.into(),
            },
        }
        record.values.push(value);
    }
    record.note = note(&record, regular, league);
    Some(record)
}

impl<'a> Record<'a> {
    /// The teams at its thresholds.
    pub fn shown(&self) -> impl Iterator<Item = &Finish<'a>> {
        let settled = self.values.iter().filter(|value| value.ppg.is_some());
        settled.flat_map(|value| [&value.cutoff, &value.next])
    }
}

fn note(record: &Record, regular: &catalog::Stage, league: &catalog::League) -> String {
    let shown = |id: &str| record.shown().find(|finish| finish.id == id);
    let mut notes = Vec::new();
    let mut awards = regular.awarded().iter();
    if awards.any(|award| shown(award.home).or(shown(award.away)).is_some()) {
        notes.push("Official points and games include awarded forfeits.".to_owned());
    }
    for deduction in league.deductions {
        if let Some(team) = shown(deduction.team) {
            notes.push(format!(
                "{}: {}-point disciplinary deduction included in official points.",
                team.name, deduction.points
            ));
        }
    }
    notes.join(" ")
}

/// The finish of each team that the rules place, by place.
fn finishes<'a>(
    summary: &Summary<'a>,
    regular: &catalog::Stage,
    league: &catalog::League,
    playoffs: usize,
) -> Result<BTreeMap<usize, Finish<'a>>, &'static str> {
    if summary.teams.len() <= playoffs {
        return Err("Regular-season records not loaded");
    }
    if !summary.has_final_results() {
        return Err("Regular-season results are incomplete or invalid");
    }
    let names = &summary.season.names;
    let mut finishes: Vec<Finish> = summary
        .teams
        .iter()
        .map(|team| Finish {
            id: team.id,
            name: names.get(team.id).copied().unwrap_or(team.id),
            place: 0,
            played: team.played,
            earned: team.points,
            official_played: team.played,
            official_points: team.points,
        })
        .collect();
    let ids: Vec<&str> = finishes.iter().map(|finish| finish.id).collect();
    let number = |id: &str| ids.iter().position(|other| *other == id);
    let expected = finishes
        .iter()
        .map(|finish| finish.played)
        .max()
        .unwrap_or(0);
    let mut games = Vec::new();
    for m in &summary.season.matches {
        let (Some(home), Some(away), Some(score)) = (number(m.home), number(m.away), m.score)
        else {
            continue;
        };
        games.push(Game {
            home,
            away,
            goals: score.map(u32::cast_signed),
        });
    }
    for award in regular.awarded() {
        let (Some(home), Some(away)) = (number(award.home), number(award.away)) else {
            return Err("Awarded-match exception does not match cached participants");
        };
        let winner = if award.score[0] > award.score[1] {
            home
        } else {
            away
        };
        if finishes[winner].official_played == expected {
            continue;
        }
        for team in [home, away] {
            finishes[team].official_played += 1;
        }
        finishes[winner].official_points += 3;
        games.push(Game {
            home,
            away,
            goals: award.score.map(u32::cast_signed),
        });
    }
    if finishes
        .iter()
        .any(|f| f.official_played == 0 || f.official_played != expected)
    {
        return Err("Regular-season game counts do not reconcile after awarded matches");
    }
    let mut table = standings::records(finishes.len(), &games);
    for deduction in league.deductions {
        let Some(team) =
            number(deduction.team).filter(|&t| finishes[t].official_points >= deduction.points)
        else {
            return Err("Point-deduction exception does not match cached records");
        };
        finishes[team].official_points -= deduction.points;
        table[team].deducted += deduction.points.cast_signed();
    }
    let ranked = rank(rules(summary.season.year), Order::Total, &table, &games);
    Ok(ranked
        .iter()
        .enumerate()
        .filter(|(_, place)| !place.level)
        .map(|(at, place)| {
            let finish = Finish {
                place: at + 1,
                ..finishes[place.team]
            };
            (at + 1, finish)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use jiff::Timestamp;

    use super::super::archive::{Basis, Played, Season, summaries};
    use super::*;
    use crate::records::Status;

    const TEAMS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

    /// Each team plays each other once: a beats everyone, b everyone else, and
    /// the rest draw, so they finish level.
    fn season() -> Season<'static> {
        let mut matches = Vec::new();
        for (at, home) in TEAMS.iter().enumerate() {
            for away in &TEAMS[at + 1..] {
                let score = if at < 2 { [1, 0] } else { [0, 0] };
                matches.push(Played {
                    id: "match",
                    kickoff: Timestamp::UNIX_EPOCH,
                    home,
                    away,
                    stadium: None,
                    status: Status::FullTime,
                    score: Some(score),
                    xg: None,
                });
            }
        }
        Season {
            year: "2016",
            current: false,
            size: matches.len(),
            names: TEAMS
                .iter()
                .map(|id| (*id, *id))
                .collect::<BTreeMap<_, _>>(),
            matches,
            before: (0, [0.0; 2]),
        }
    }

    #[test]
    fn a_tie_at_a_cutoff_withholds_only_that_outcome() {
        let seasons = [season()];
        let summaries = summaries(&seasons, Basis::All);
        let [record] = &records(&summaries)[..] else {
            panic!("one season");
        };
        let shield = &record.values[0];
        assert_eq!((shield.cutoff.id, shield.next.id), ("a", "b"));
        assert_eq!((shield.ppg, shield.next_ppg), (Some(3.0), Some(2.4)));
        assert!(!shield.tied && shield.reason.is_empty());
        let playoffs = &record.values[3];
        assert_eq!(playoffs.label, "Playoffs");
        assert_eq!((playoffs.reason.as_str(), playoffs.ppg), (AMBIGUOUS, None));
    }

    #[test]
    fn an_unfinished_season_has_no_thresholds() {
        let mut season = season();
        season.matches[0].status = Status::PreMatch;
        season.matches[0].score = None;
        let seasons = [season];
        let summaries = summaries(&seasons, Basis::All);
        let records = records(&summaries);
        let reasons: Vec<_> = records[0]
            .values
            .iter()
            .map(|value| &value.reason)
            .collect();
        let incomplete = "Regular-season results are incomplete or invalid";
        assert!(
            reasons
                .iter()
                .all(|reason| *reason == incomplete || *reason == NOT_APPLICABLE)
        );
    }
}
