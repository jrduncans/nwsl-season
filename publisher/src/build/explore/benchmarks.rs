//! What Match by match can compare a team with: the league's average, the average of
//! the teams in the playoffs, of those with a home playoff game, of the Shield
//! winner, and the best team's. While a season is underway, the default model's
//! forecast says who those teams are.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use nwsl_engine::forecast::Forecast;
use nwsl_engine::standings::{Game, Order, Place, Record, rank, records};
use serde::Serialize;

use super::archive::{self, Summary};
use super::comparison::{ALLOWED, MEASURES, Team, match_values};
use super::context::PlayoffLine;
use super::nil_if_empty;
use crate::build::baseline::Baseline;
use crate::build::forecasts::DEFAULT_NAME;
use crate::build::table::rules;
use crate::catalog::League;
use crate::records::Status;

#[derive(Serialize)]
pub struct Benchmark<'s> {
    key: &'static str,
    label: &'static str,
    /// Whose average it is, or why there is none.
    note: String,
    /// For each measure, its goals or points, then its xG or xPoints.
    means: [[Mean<'s>; 2]; MEASURES],
}

/// An average over every match of some teams.
#[derive(Serialize, Clone, Default)]
struct Mean<'s> {
    value: Option<f64>,
    /// The matches with a value.
    count: usize,
    total: usize,
    #[serde(serialize_with = "nil_if_empty")]
    names: Vec<&'s str>,
}

/// The default model's forecast of the season in progress.
#[derive(Serialize, Clone)]
pub struct Projection {
    pub season: &'static str,
    pub baseline: Baseline,
    /// What the forecast lacks, for the notes.
    pub coverage: String,
}

/// A season's standings from its results alone. A finished season's official record
/// can also have awarded matches and deducted points.
pub struct Table<'s> {
    league: Option<&'static League>,
    ids: Vec<&'s str>,
    records: Vec<Record>,
    places: Vec<Place>,
    /// Why nobody's finish is known.
    unavailable: bool,
    current: bool,
}

/// The groups of teams that have a benchmark, by key.
type Groups<'t, 's> = BTreeMap<&'static str, Vec<&'t Team<'s>>>;

/// Two that every season has, with their labels.
const LEAGUE: (&str, &str) = ("league", "League average");
const BEST: (&str, &str) = ("best", "Best team average");

const PLAYOFFS: &str = "playoff";
/// From when four teams had one.
const HOME: &str = "top-four";
const SHIELD: &str = "shield";

impl<'s> Table<'s> {
    pub fn new(summary: &Summary<'s>) -> Self {
        let season: &archive::Season = summary.season;
        let ids: Vec<&str> = season.names.keys().copied().collect();
        let number = |id: &str| ids.iter().position(|other| *other == id);
        let finished = season
            .matches
            .iter()
            .filter(|m| m.status == Status::FullTime);
        let games: Vec<Game> = finished
            .filter_map(|m| {
                Some(Game {
                    home: number(m.home)?,
                    away: number(m.away)?,
                    goals: m.score?.map(u32::cast_signed),
                })
            })
            .collect();
        let records = records(ids.len(), &games);
        Self {
            league: season.regular.league.as_ref(),
            places: rank(rules(season.year), Order::Total, &records, &games),
            ids,
            records,
            unavailable: !summary.in_progress() && summary.pending > 0,
            current: season.current,
        }
    }

    /// Whether the first so many teams are certain to be the ones that finished
    /// there, not level with the next.
    fn is_settled(&self, size: usize) -> bool {
        let (Some(last), Some(next)) = (self.places.get(size - 1), self.places.get(size)) else {
            return size == self.places.len();
        };
        let level = self.records[last.team].points() == self.records[next.team].points();
        // An award or a deduction could have settled a past season's tie.
        !level || (self.current && !(last.level && last.first == next.first))
    }

    /// The playoff line as it stands in the season in progress.
    pub fn current_playoff_line(&self, summary: &Summary) -> Option<PlayoffLine> {
        let places = self.league?.playoff_places();
        if !summary.in_progress() || places == 0 || places >= self.places.len() {
            return None;
        }
        let team = |at: usize| self.ids[self.places[at].team].to_owned();
        self.is_settled(places).then(|| PlayoffLine {
            places,
            last_in: team(places - 1),
            first_out: team(places),
        })
    }

    /// The teams that finished in each group.
    fn groups<'t>(&self, teams: &'t [Team<'s>]) -> Groups<'t, 's> {
        let mut groups = Groups::new();
        if self.unavailable {
            return groups;
        }
        for (key, size) in sizes(self.league) {
            if size == 0 || size > self.places.len() || !self.is_settled(size) {
                continue;
            }
            let first = self.places[..size].iter();
            let members: Option<Vec<_>> = first
                .map(|place| find(teams, self.ids[place.team]))
                .collect();
            groups.extend(members.map(|members| (key, members)));
        }
        groups
    }

    /// The teams that a forecast puts in each group, in the order that the forecast
    /// lists them. The Shield's are the favorites.
    fn projected<'t>(
        &self,
        forecast: &Forecast,
        names: &BTreeMap<&str, &str>,
        teams: &'t [Team<'s>],
    ) -> Groups<'t, 's> {
        let mut rows: Vec<_> = self.ids.iter().copied().zip(&forecast.teams).collect();
        // Teams are in order of ID, and the sort keeps that for ties.
        rows.sort_by(|(a_id, a), (b_id, b)| {
            let most = |a: f64, b: f64| b.partial_cmp(&a).unwrap_or(Ordering::Equal);
            most(a.expected_points, b.expected_points)
                .then(most(a.playoffs, b.playoffs))
                .then(most(a.top_four, b.top_four))
                .then(names.get(a_id).cmp(&names.get(b_id)))
        });
        let mut groups = Groups::new();
        let mut add = |key, ids: Vec<&str>| {
            let members: Option<Vec<_>> = ids.into_iter().map(|id| find(teams, id)).collect();
            groups.extend(members.map(|members| (key, members)));
        };
        for (key, size) in sizes(self.league) {
            if key != SHIELD && size <= rows.len() {
                add(key, rows[..size].iter().map(|(id, _)| *id).collect());
            }
        }
        let best = rows.iter().map(|(_, row)| row.shield).fold(0.0, f64::max);
        if best > 0.0 {
            #[expect(clippy::float_cmp, reason = "it's one of them")]
            let favorites = rows.iter().filter(|(_, row)| row.shield == best);
            add(SHIELD, favorites.map(|(id, _)| *id).collect());
        }
        groups
    }
}

fn find<'t, 's>(teams: &'t [Team<'s>], id: &str) -> Option<&'t Team<'s>> {
    teams.iter().find(|team| team.id == id)
}

/// How many teams are in each group. None are in one the season didn't have.
fn sizes(league: Option<&League>) -> [(&'static str, usize); 3] {
    [
        (PLAYOFFS, league.map_or(0, League::playoff_places)),
        (HOME, league.map_or(0, |l| l.places("Home playoff game"))),
        (SHIELD, 1),
    ]
}

/// A season's benchmarks. `teams` are its teams, if they can be compared.
pub fn benchmarks<'s>(
    summary: &Summary<'s>,
    table: &Table<'s>,
    teams: &[Team<'s>],
    projection: Option<&Projection>,
) -> Vec<Benchmark<'s>> {
    let active = summary.in_progress();
    // Without a team to show, nobody asks for the forecast.
    let projection = projection.filter(|_| active && !teams.is_empty());
    let forecast = projection.and_then(|p| Some((p.baseline.answer()?, &p.coverage)));
    let groups = match forecast {
        Some((forecast, _)) => table.projected(forecast, &summary.season.names, teams),
        None if active => Groups::new(),
        None => table.groups(teams),
    };
    let coverage = forecast.map(|(_, coverage)| coverage.as_str());
    let group = |key| {
        let members = groups.get(key).map_or(&[][..], Vec::as_slice);
        let note = if members.is_empty() {
            missing_note(active, table.unavailable).to_owned()
        } else {
            group_note(key, active, forecast.is_some())
        };
        let note = match coverage {
            Some(coverage) => format!("{note} {coverage}"),
            None => note,
        };
        Benchmark {
            key,
            label: label(key, active),
            note,
            means: means(|_, _| members.to_vec()),
        }
    };
    let every: Vec<&Team> = teams.iter().collect();
    let mut league = Benchmark {
        key: LEAGUE.0,
        label: LEAGUE.1,
        note: "All teams, weighted by recorded match appearances. Expected means use available observations.".into(),
        means: means(|_, _| every.clone()),
    };
    // What the league scores, it allows, to the last digit.
    let [scored, allowed, ..] = &mut league.means;
    allowed.clone_from(scored);
    let best = Benchmark {
        key: BEST.0,
        label: BEST.1,
        note: "Best season average for each metric; lower is better for Allowed. Expected comparisons require complete coverage for every team. Tied holders are all listed.".into(),
        means: means(|measure, expected| {
            if teams.len() == summary.season.names.len() {
                best(teams, measure, expected)
            } else {
                vec![]
            }
        }),
    };
    vec![league, group(PLAYOFFS), group(HOME), group(SHIELD), best]
}

/// Every benchmark's key and label, in order.
pub fn labels(active: bool) -> [(&'static str, &'static str); 5] {
    let group = |key| (key, label(key, active));
    [LEAGUE, group(PLAYOFFS), group(HOME), group(SHIELD), BEST]
}

fn label(key: &str, active: bool) -> &'static str {
    match (key, active) {
        (PLAYOFFS, false) => "Playoff-team average",
        (PLAYOFFS, true) => "Projected playoff-team average",
        (HOME, false) => "Home playoff average",
        (HOME, true) => "Projected home playoff average",
        (_, false) => "Shield winner",
        (_, true) => "Shield favorite",
    }
}

fn group_note(key: &str, active: bool, forecast: bool) -> String {
    let note = match (key, active) {
        (SHIELD, true) => {
            "Shield favorite has the highest Shield probability in the forecast's default model. Equal favorites include every tied team. Reference values use recorded matches so far."
        }
        (_, true) => {
            "Membership uses the default forecast model's projected final standings. Reference values use recorded matches so far."
        }
        (_, false) => {
            "Membership follows the total-points standings. Includes this team when it belongs to the group."
        }
    };
    if forecast {
        format!("{note} Model: {DEFAULT_NAME}.")
    } else {
        note.to_owned()
    }
}

/// Why a group has no teams.
fn missing_note(active: bool, unavailable: bool) -> &'static str {
    if unavailable {
        "Final standings are unavailable while matches remain unplayed."
    } else if active {
        "The default forecast projection is unavailable for this season. Reference values require every selected team to have recorded matches."
    } else {
        "Membership unavailable: insufficient teams or a standings tie at the cut line without verified tiebreak resolution."
    }
}

fn means<'t, 's: 't>(
    members: impl Fn(usize, bool) -> Vec<&'t Team<'s>>,
) -> [[Mean<'s>; 2]; MEASURES] {
    std::array::from_fn(|measure| {
        [false, true].map(|expected| mean(&members(measure, expected), measure, expected))
    })
}

fn mean<'s>(teams: &[&Team<'s>], measure: usize, expected: bool) -> Mean<'s> {
    let mut mean = Mean::default();
    let mut total = 0.0;
    for team in teams {
        mean.names.push(team.name);
        for m in team.matches {
            mean.total += 1;
            if let Some(value) = match_values(m)[measure].get(expected) {
                mean.count += 1;
                total += value;
            }
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "a season is short")]
    let count = mean.count as f64;
    mean.value = (mean.count > 0).then_some(total / count);
    mean
}

/// The team with the best average, or every one that's level. None unless every
/// match of every team has a value.
#[expect(clippy::float_cmp, reason = "a tie is exact")]
fn best<'t, 's>(teams: &'t [Team<'s>], measure: usize, expected: bool) -> Vec<&'t Team<'s>> {
    let mut best: Option<(f64, Vec<&Team>)> = None;
    for team in teams {
        let mean = mean(&[team], measure, expected);
        let Some(value) = mean.value.filter(|_| mean.count == mean.total) else {
            return vec![];
        };
        match &mut best {
            Some((best, holders)) if *best == value => holders.push(team),
            Some((best, _)) if (measure == ALLOWED) != (value < *best) => {}
            _ => best = Some((value, vec![team])),
        }
    }
    best.map_or(vec![], |(_, holders)| holders)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use jiff::Timestamp;

    use super::super::archive::{Basis, Played, Season, summaries};
    use super::super::comparison;
    use super::*;
    use crate::catalog::{Catalog, STAGES};

    const TEAMS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

    /// Each team plays each other once: a beats everyone, b everyone else, and the
    /// rest draw, so they finish level.
    fn season(year: &'static str, current: bool) -> Season<'static> {
        let mut matches = Vec::new();
        for (at, home) in TEAMS.iter().enumerate() {
            for away in &TEAMS[at + 1..] {
                matches.push(Played {
                    id: "match",
                    kickoff: Timestamp::UNIX_EPOCH,
                    home,
                    away,
                    zone: None,
                    status: Status::FullTime,
                    score: Some(if at < 2 { [1, 0] } else { [0, 0] }),
                    xg: None,
                    led: None,
                    passes: None,
                    thirds: None,
                });
            }
        }
        Season {
            year,
            regular: Catalog::new(STAGES).season(year).next().unwrap(),
            playoffs: None,
            current,
            size: matches.len(),
            names: TEAMS.iter().map(|id| (*id, *id)).collect(),
            matches,
            before: (0, [0.0; 2]),
        }
    }

    /// Checks each benchmark's teams, by goals scored, and its note.
    fn check(season: Season, expected: [(&str, &[&str], &str); 5]) {
        let seasons = [season];
        let summaries = summaries(&seasons, Basis::All);
        let none = BTreeMap::new();
        let compared = comparison::seasons(Basis::All, &summaries, &none, &BTreeMap::new(), None);
        let benchmarks = &compared[0].benchmarks;
        assert_eq!(benchmarks.len(), expected.len());
        for (benchmark, (key, names, note)) in benchmarks.iter().zip(expected) {
            assert_eq!(benchmark.key, key);
            assert_eq!(benchmark.means[0][0].names, names, "{key}");
            assert!(
                benchmark.note.starts_with(note),
                "{key}: {}",
                benchmark.note
            );
            // No match has xG.
            assert_eq!(benchmark.means[0][1].value, None, "{key}");
        }
    }

    #[test]
    fn a_tie_at_the_last_place_leaves_a_group_out() {
        let tie = "Membership unavailable";
        check(
            season("2016", false),
            [
                ("league", &TEAMS, "All teams"),
                // Four teams made the playoffs in 2016, and two were at home.
                (PLAYOFFS, &[], tie),
                (HOME, &["a", "b"], "Membership follows"),
                (SHIELD, &["a"], "Membership follows"),
                ("best", &["a"], "Best season average"),
            ],
        );
    }

    #[test]
    fn a_past_season_with_a_match_left_has_no_benchmarks() {
        let mut season = season("2016", false);
        season.matches[0].status = Status::PreMatch;
        season.matches[0].score = None;
        let unplayed = "Final standings are unavailable";
        check(
            season,
            [
                ("league", &[], "All teams"),
                (PLAYOFFS, &[], unplayed),
                (HOME, &[], unplayed),
                (SHIELD, &[], unplayed),
                ("best", &[], "Best season average"),
            ],
        );
    }

    #[test]
    fn a_season_in_progress_needs_the_forecast() {
        let mut season = season("2026", true);
        let first = season.matches.remove(0);
        season.matches.push(Played {
            status: Status::PreMatch,
            score: None,
            ..first
        });
        let unavailable = "The default forecast projection is unavailable";
        check(
            season,
            [
                ("league", &TEAMS, "All teams"),
                (PLAYOFFS, &[], unavailable),
                (HOME, &[], unavailable),
                (SHIELD, &[], unavailable),
                ("best", &["a", "b"], "Best season average"),
            ],
        );
    }

    #[test]
    fn a_playoff_line_needs_a_settled_place_in_a_season_in_progress() {
        let mut season = season("2026", true);
        season.matches[0].status = Status::PreMatch;
        season.matches[0].score = None;
        let seasons = [season];
        let summary = &summaries(&seasons, Basis::All)[0];
        let mut table = Table::new(summary);
        // Eight teams make it, and only six are here.
        assert_eq!(table.current_playoff_line(summary), None);
        let four = Catalog::new(STAGES)
            .season("2016")
            .find(|stage| stage.league.is_some());
        table.league = four.unwrap().league.as_ref();
        // Fourth and fifth are level on everything.
        assert_eq!(table.current_playoff_line(summary), None);
        for place in &mut table.places {
            place.level = false;
        }
        let line = table.current_playoff_line(summary).unwrap();
        assert_eq!(
            (line.places, &*line.last_in, &*line.first_out),
            (4, "d", "e")
        );
    }
}
