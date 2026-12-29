//! How hard each team's remaining matches are, such as
//! `/seasons/2026/regular-season/schedule-difficulty`.

use std::cmp::Ordering;

use askama::Template;
use nwsl_engine::schedule_difficulty::{
    Difficulty, Fixture, Measures, Opponent, Venue, difficulty,
};
use nwsl_engine::schedule_load::{self, loads};
use nwsl_engine::standings::{Game, Record, records};
use serde::Serialize;

use super::layout::Layout;
use super::menu::{self, Menu, Section, Tab};
use super::numbers::{decimal, signed};
use super::postponed;
use super::race::History;
use super::stage::{self, Phase, SCHEDULE_DIFFICULTY, TeamText};
use super::timing::Timing;
use super::{Input, Page as Planned, teams_in};
use crate::catalog::Stage;
use crate::records::{self, Match, Status, Team};

/// Teams this far from the average are harder or easier, not near it.
const NEAR: f64 = 0.10;

/// A measure that the page can show.
struct Measure {
    key: &'static str,
    label: &'static str,
    average: &'static str,
    note: &'static str,
    of: fn(&Measures) -> f64,
}

/// The page opens on the first. The others need an average to compare with.
const MEASURES: [Measure; 3] = [
    Measure {
        key: "adjusted",
        label: "Venue and load",
        average: "League baseline",
        note: "Each team’s remaining opponents’ points per game, adjusted for home or away and for both teams’ recent schedule load.",
        of: |measures| measures.venue_and_load,
    },
    Measure {
        key: "venue",
        label: "Venue only",
        average: "League average",
        note: "Each team’s remaining opponents’ points per game, adjusted for home or away only.",
        of: |measures| measures.venue,
    },
    Measure {
        key: "raw",
        label: "None",
        average: "League average",
        note: "Each team’s remaining opponents’ points per game, with no adjustment.",
        of: |measures| measures.raw,
    },
];

#[derive(Template)]
#[template(path = "schedule_difficulty.html")]
struct Page<'a> {
    layout: Layout,
    season: &'static str,
    timing: String,
    tabs: &'a [Tab],
    abandoned: usize,
    has_matches: bool,
    /// Whether teams can be compared with the league's average.
    compared: bool,
    options: Vec<MeasureOption>,
    rows: Vec<Row>,
    venue_matches: i32,
    home_points: String,
    away_points: String,
    venue_gap: String,
}

struct MeasureOption {
    measure: &'static Measure,
    average: String,
    position: String,
}

struct Row {
    team: TeamText,
    /// By each measure. None if its opponents haven't all played.
    places: Option<Vec<MeasurePlace>>,
    home: PerVenue,
    away: PerVenue,
    opponents: Vec<OpponentText>,
}

/// Where a team is by one measure.
struct MeasurePlace {
    key: &'static str,
    value: String,
    difference: String,
    label: &'static str,
    direction: &'static str,
    position: String,
    sort_value: f64,
}

/// A team's remaining matches at home, or away.
struct PerVenue {
    matches: usize,
    points: String,
}

struct OpponentText {
    team: TeamText,
    venue: &'static str,
    raw: String,
    at_venue: String,
    load: String,
    final_difficulty: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // Compiled in, so only a new program changes it.
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    menu: Menu,
    tabs: Vec<Tab>,
    timing: Timing,
    schedule: Schedule<'a>,
}

/// What working out schedule difficulty takes from a season that isn't over.
#[derive(Serialize)]
pub struct Schedule<'a> {
    /// By name.
    pub teams: Vec<TeamFacts<'a>>,
    /// The matches left, in order of kickoff.
    fixtures: Vec<FixtureFacts>,
    /// How many matches have neither a result nor a kickoff to come.
    pub abandoned: usize,
    venue_matches: i32,
    venue_points: [i32; 2],
}

/// A team and its record, without the scores, because they don't matter here.
#[derive(Serialize)]
pub struct TeamFacts<'a> {
    pub id: &'a String,
    pub team: &'a Team,
    wins: i32,
    draws: i32,
    losses: i32,
}

#[derive(Serialize)]
struct FixtureFacts {
    /// Places in the list of teams, home first.
    teams: [usize; 2],
    loads: [f64; 2],
}

/// Plans the page from the record of a season that isn't over.
pub fn page<'a>(
    stage: &'static Stage,
    phase: Phase,
    record: &'a records::Stage,
    history: &History,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let facts = Facts {
        stage,
        phase,
        menu: Menu::new(input, stage.season, Section::ScheduleDifficulty),
        tabs: menu::standings_tabs(stage, phase, Section::ScheduleDifficulty),
        timing: Timing::new(phase, record, history.latest(), input),
        schedule: Schedule::new(stage, record, input)?,
    };
    Ok(Planned::new(facts, draw))
}

impl<'a> Schedule<'a> {
    pub fn new(
        stage: &'static Stage,
        record: &'a records::Stage,
        input: &'a Input,
    ) -> Result<Self, String> {
        let mut teams: Vec<_> = teams_in(record, &input.teams)?.into_iter().collect();
        teams.sort_by_key(|(id, team)| (&team.name, *id));
        let number = |id: &String| {
            let found = teams.iter().position(|(other, _)| *other == id);
            found.expect("every team in a match is listed")
        };
        let mut venue = input.venue_before(stage);
        let mut games = Vec::new();
        for m in &record.matches {
            if let (Status::FullTime, Some(score)) = (m.status, m.score) {
                venue.add(score);
                games.push(Game {
                    home: number(&m.home),
                    away: number(&m.away),
                    goals: score.map(u32::cast_signed),
                });
            }
        }
        let records = records(teams.len(), &games);

        let latest = postponed::latest_result(record);
        let is_postponed =
            |m: &Match| m.status == Status::PreMatch && postponed::is_postponed(m.kickoff, latest);
        let listed: Vec<_> = record
            .matches
            .iter()
            .filter(|m| m.status != Status::Abandoned)
            .collect();
        let dated: Vec<_> = listed
            .iter()
            .enumerate()
            .filter(|(_, m)| !is_postponed(m))
            .collect();
        let schedule: Vec<_> = dated
            .iter()
            .map(|(_, m)| schedule_load::Fixture {
                teams: [number(&m.home), number(&m.away)],
                kickoff: m.kickoff.as_second(),
            })
            .collect();
        let mut match_loads = vec![[0.0; 2]; listed.len()];
        for ((at, _), load) in dated.into_iter().zip(loads(&schedule)) {
            match_loads[at] = load;
        }
        let fixtures = listed
            .iter()
            .zip(match_loads)
            .filter(|(m, _)| m.status == Status::PreMatch)
            .map(|(m, loads)| FixtureFacts {
                teams: [number(&m.home), number(&m.away)],
                loads,
            });
        Ok(Self {
            fixtures: fixtures.collect(),
            abandoned: record.matches.len() - listed.len(),
            venue_matches: venue.matches,
            venue_points: venue.points,
            teams: teams
                .iter()
                .zip(&records)
                .map(|((id, team), record)| TeamFacts {
                    id,
                    team,
                    wins: record.wins,
                    draws: record.draws,
                    losses: record.losses,
                })
                .collect(),
        })
    }

    fn venue(&self) -> Venue {
        Venue {
            matches: self.venue_matches,
            points: self.venue_points,
        }
    }

    /// Each team's difficulty, in the order of `teams`.
    pub fn difficulty(&self) -> Difficulty {
        let records = self.teams.iter().map(|team| Record {
            played: team.wins + team.draws + team.losses,
            wins: team.wins,
            draws: team.draws,
            losses: team.losses,
            ..Record::default()
        });
        let fixtures = self.fixtures.iter().map(|fixture| Fixture {
            teams: fixture.teams,
            loads: fixture.loads,
        });
        let records: Vec<_> = records.collect();
        let fixtures: Vec<_> = fixtures.collect();
        difficulty(&records, &fixtures, &self.venue())
    }
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let schedule = &facts.schedule;
    let venue = schedule.venue();
    let difficulty = schedule.difficulty();

    let layout = Layout::new(
        &format!("{}{SCHEDULE_DIFFICULTY}", stage.path()),
        format!("{} schedule difficulty", stage::title(stage)),
        format!(
            "How hard each team's remaining {} schedule is, by opponent points per game, venue, and schedule load.",
            stage::adjective(stage)
        ),
        facts.menu.clone(),
    )
    .with_stage(stage.key(), facts.phase);
    let (options, rows) = rows(schedule, &difficulty);
    let [home_points, away_points] = venue.per_match().map(decimal);
    let page = Page {
        layout,
        season: stage.season,
        timing: facts.timing.text(),
        tabs: &facts.tabs,
        abandoned: schedule.abandoned,
        has_matches: !schedule.fixtures.is_empty(),
        compared: difficulty.average.is_some(),
        options,
        rows,
        venue_matches: venue.matches,
        home_points,
        away_points,
        venue_gap: signed(&decimal(venue.gap())),
    };
    page.render().map_err(|error| error.to_string())
}

/// The measures, and the teams with the hardest schedule first. Teams without a
/// measured one are last.
fn rows(facts: &Schedule, difficulty: &Difficulty) -> (Vec<MeasureOption>, Vec<Row>) {
    let measured = || difficulty.teams.iter().filter_map(|team| team.difficulty);
    let shown = if difficulty.average.is_some() {
        MEASURES.len()
    } else {
        1
    };
    let scales = MEASURES[..shown].iter().map(|measure| {
        let scale = Scale::of(measured().map(|measures| (measure.of)(&measures)));
        (measure, scale)
    });
    let scales: Vec<_> = scales.collect();
    let options = scales.iter().map(|(measure, scale)| {
        let average = difficulty.average.as_ref().map_or(0.0, measure.of);
        MeasureOption {
            measure,
            average: decimal(average),
            position: scale.position(average),
        }
    });

    let mut order: Vec<_> = (0..facts.teams.len()).collect();
    // Teams that are level stay in order of name.
    order.sort_by(|&a, &b| {
        let [a, b] = [a, b].map(|team| difficulty.teams[team].difficulty);
        hardest_first(a, b)
    });
    let rows = order.into_iter().map(|at| {
        let TeamFacts { id, team, .. } = facts.teams[at];
        let found = &difficulty.teams[at];
        let place = |measures: Measures| {
            let places = scales.iter().map(|(measure, scale)| {
                let value = (measure.of)(&measures);
                let average = difficulty.average.as_ref().map(measure.of);
                place(measure.key, value, average, scale)
            });
            places.collect()
        };
        Row {
            team: TeamText::new(id, team),
            places: found.difficulty.map(place),
            home: per_venue(&found.opponents, true),
            away: per_venue(&found.opponents, false),
            opponents: found
                .opponents
                .iter()
                .map(|opponent| opponent_text(facts, opponent))
                .collect(),
        }
    });
    (options.collect(), rows.collect())
}

fn hardest_first(a: Option<Measures>, b: Option<Measures>) -> Ordering {
    let (Some(a), Some(b)) = (a, b) else {
        return b.is_some().cmp(&a.is_some());
    };
    let each = MEASURES.iter().map(|measure| measure.of);
    each.map(|of| of(&b).total_cmp(&of(&a)))
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

fn place(key: &'static str, value: f64, average: Option<f64>, scale: &Scale) -> MeasurePlace {
    let difference = average.map(|average| shown(value - average));
    let (label, direction) = difference.map_or(("Not comparable", "average"), judge);
    MeasurePlace {
        key,
        value: decimal(value),
        difference: difference.map_or_else(unknown, |difference| signed(&decimal(difference))),
        label,
        direction,
        position: scale.position(value),
        sort_value: value,
    }
}

/// A difference from the average, as the page shows it. It is judged as it is
/// shown, so that "+0.10" always has the same label.
pub fn shown(difference: f64) -> f64 {
    (difference * 100.0).round() / 100.0
}

/// The label and the style of a shown difference.
pub fn judge(difference: f64) -> (&'static str, &'static str) {
    if difference > NEAR {
        ("Harder", "harder")
    } else if difference < -NEAR {
        ("Easier", "easier")
    } else {
        ("Near average", "average")
    }
}

/// The lowest and highest of some values, if there are any.
struct Scale(Option<[f64; 2]>);

impl Scale {
    fn of(values: impl Iterator<Item = f64>) -> Self {
        Self(values.fold(None, |range, value| {
            let [low, high] = range.unwrap_or([value; 2]);
            Some([value.min(low), value.max(high)])
        }))
    }

    /// How far along it a value is, in percent. A mark isn't put at the very end.
    fn position(&self, value: f64) -> String {
        let position = match self.0 {
            Some([low, high]) if low < high => (value - low) / (high - low) * 100.0,
            _ => 50.0,
        };
        format!("{:.1}", position.clamp(5.0, 95.0))
    }
}

fn per_venue(opponents: &[Opponent], at_home: bool) -> PerVenue {
    let there = opponents.iter().filter(|o| o.at_home == at_home);
    let there: Vec<_> = there.collect();
    let points = there.iter().filter_map(|o| Some(o.difficulty?.raw));
    let matches = there.len();
    PerVenue {
        points: if matches == 0 {
            unknown()
        } else {
            #[allow(clippy::cast_precision_loss, reason = "a team has few matches")]
            decimal(points.sum::<f64>() / matches as f64)
        },
        matches,
    }
}

fn opponent_text(facts: &Schedule, opponent: &Opponent) -> OpponentText {
    let TeamFacts { id, team, .. } = facts.teams[opponent.team];
    let number = |of: fn(&Measures) -> f64| {
        let measures = opponent.difficulty.as_ref();
        measures.map_or_else(unknown, |measures| decimal(of(measures)))
    };
    OpponentText {
        team: TeamText::new(id, team),
        venue: if opponent.at_home { "Home" } else { "Away" },
        raw: number(|measures| measures.raw),
        at_venue: number(|measures| measures.venue),
        load: match opponent.difficulty {
            Some(_) => load_text(opponent.load_factor),
            None => unknown(),
        },
        final_difficulty: number(|measures| measures.venue_and_load),
    }
}

/// What the two teams' loads do to the difficulty of a match.
fn load_text(factor: f64) -> String {
    let percent = (factor - 1.0) * 100.0;
    if percent.abs() < 0.05 {
        return "No relative load effect".into();
    }
    let loaded = if percent > 0.0 { "Team" } else { "Opponent" };
    format!(
        "{loaded} more loaded ({}%)",
        signed(&format!("{percent:.1}"))
    )
}

fn unknown() -> String {
    "—".into()
}
