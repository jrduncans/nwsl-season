//! How a regular season's forecast moved: each team's chances of the playoffs and the
//! Shield after every matchday, at `/seasons/2026/regular-season/race`. Once the season is
//! over, the forecast's own page has the teams that surprised it most.
//!
//! Nothing keeps old forecasts. The default model is given the results through each
//! matchday and plays out the rest, so the page shows what today's model makes of them,
//! for past seasons too.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::rc::Rc;

use askama::Template;
use jiff::Timestamp;
use nwsl_engine::chance;
use nwsl_engine::forecast::{self, BracketRequest};
use nwsl_engine::forecast_models::{Before, Model};
use serde::{Serialize, Serializer};

use super::clinching::Clinching;
use super::clinching_data::ITERATIONS;
use super::explore::venues::Zones;
use super::forecast_lab::{bracket_request, certain};
use super::forecasts::{DEFAULT_NAME, Season, before};
use super::layout::Layout;
use super::menu::{Menu, Section};
use super::numbers::ordinal;
use super::snapshot::unplayed;
use super::stage::{FORECAST, Phase, RACE, TeamText, Timing};
use super::{Input, Page as Planned, standings, teams_in};
use crate::catalog::{League, Stage};
use crate::records::{self, Match, Status, Team, Xg};

/// How many times each point but the latest plays out the season. That is within about a
/// percentage point, which a small chart can't show, and a new version of the program
/// draws every season's points again. The latest point is played out as often as the
/// forecast is, so the two agree.
const ITERATIONS_BEFORE: usize = 10_000;

#[derive(Template)]
#[template(path = "race.html")]
struct Page<'a> {
    layout: Layout,
    season: &'static str,
    timing: String,
    model: &'static str,
    /// How many times the season is played out, at the latest point and before it.
    simulations: [String; 2],
    /// The league has taken points, or awarded matches, which the chances leave out.
    decisions: bool,
    over: bool,
    forecast: &'static str,
    points: &'a [Point],
    /// Where each point is across a chart, in percent.
    across: Vec<String>,
    /// Empty if the engine can't play the season out.
    rows: Vec<Row>,
}

impl Page<'_> {
    fn latest(&self) -> Option<&Point> {
        self.points.last()
    }
}

struct Row {
    team: TeamText,
    lines: [Line; 2],
}

/// One outcome's chances for a team.
struct Line {
    /// For a `polyline`.
    path: String,
    /// The chance after each point, as text.
    chances: Vec<String>,
}

impl Line {
    fn new(across: &[String], chances: &[Chance]) -> Self {
        let mut path = String::new();
        for (x, chance) in across.iter().zip(chances) {
            let _ = write!(path, "{x},{:.2} ", (1.0 - chance.value) * 100.0);
        }
        Self {
            path: path.trim_end().into(),
            chances: chances.iter().map(|chance| chance.text.clone()).collect(),
        }
    }

    fn latest(&self) -> &str {
        self.chances.last().map_or("", String::as_str)
    }
}

#[derive(Clone)]
struct Chance {
    value: f64,
    text: String,
}

/// A time in the season that the chances are worked out for.
#[derive(Serialize, Debug, PartialEq)]
struct Point {
    matchday: u32,
    /// The last kickoff whose result counts.
    end: Timestamp,
    /// The day of the latest result by then, where it was played.
    day: String,
    /// The matchday has matches left.
    so_far: bool,
}

impl Point {
    /// As in "Matchday 12 so far, Jul 5".
    fn label(&self) -> String {
        let so_far = if self.so_far { " so far" } else { "" };
        format!("Matchday {}{so_far}, {}", self.matchday, self.day)
    }
}

#[derive(Serialize)]
struct Facts<'a> {
    phase: Phase,
    menu: Menu,
    timing: Option<Timing>,
    history: History<'a>,
}

/// A season's points, and its chances at each, worked out for the first page that needs
/// them. The home page has them too.
#[derive(Clone)]
pub struct History<'a>(Rc<Shared<'a>>);

struct Shared<'a> {
    question: Question<'a>,
    answer: OnceCell<Result<Vec<AtPoint>, String>>,
}

/// It decides the answer, so it's the only fact.
impl Serialize for History<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.question.serialize(serializer)
    }
}

#[derive(Serialize)]
struct Question<'a> {
    // These two are compiled in, so only a new program changes them.
    #[serde(skip)]
    stage: &'static Stage,
    #[serde(skip)]
    league: &'static League,
    teams: BTreeMap<&'a String, &'a Team>,
    /// With only what a forecast uses.
    matches: Vec<Match>,
    before: Before,
    bracket: Option<BracketRequest>,
    points: Vec<Point>,
}

impl Question<'_> {
    fn record(&self) -> records::Stage {
        records::Stage {
            changed: Timestamp::UNIX_EPOCH,
            matches: self.matches.clone(),
        }
    }
}

/// Plans the race of a regular season. Before the first result, it has each team's chances
/// and no lines.
pub fn page<'a>(
    stage: &'static Stage,
    phase: Phase,
    record: &records::Stage,
    history: History<'a>,
    input: &'a Input,
) -> Planned<'a> {
    let facts = Facts {
        phase,
        menu: Menu::new(input, stage.season, Section::Race),
        timing: (phase == Phase::Upcoming).then(|| Timing::new(phase, record, &history, input)),
        history,
    };
    Planned::new(facts, draw)
}

/// A team's chance of the Shield after each matchday, for a chart.
pub struct Runner {
    pub id: String,
    /// For a `polyline`.
    pub path: String,
    pub latest: String,
}

impl<'a> History<'a> {
    pub fn new(
        stage: &'static Stage,
        league: &'static League,
        record: &'a records::Stage,
        input: &'a Input,
    ) -> Result<Self, String> {
        let teams = teams_in(record, &input.teams)?;
        let question = Question {
            stage,
            league,
            before: before(stage, &teams, input),
            teams,
            matches: record.matches.iter().map(as_forecast).collect(),
            bracket: bracket_request(input.catalog, stage.season, league.playoff_places()),
            points: points(&record.matches, &input.zones),
        };
        Ok(Self(Rc::new(Shared {
            question,
            answer: OnceCell::new(),
        })))
    }

    /// The chances at each point, or before the first match if there is no result. Empty if
    /// the engine can't play the season out, or no match with a result has a matchday.
    fn answer(&self) -> Result<&[AtPoint], String> {
        let Shared { question, answer } = &*self.0;
        let answer = answer.get_or_init(|| {
            let latest = question.points.last();
            let has_result = question
                .matches
                .iter()
                .any(|m| m.status == Status::FullTime);
            if latest.is_none() && !has_result {
                return Ok(at_point(question, None, true)?.into_iter().collect());
            }
            let at_points = question
                .points
                .iter()
                .map(|point| at_point(question, Some(point), latest == Some(point)));
            let at_points: Option<Vec<AtPoint>> = at_points.collect::<Result<_, _>>()?;
            Ok(at_points.unwrap_or_default())
        });
        answer.as_deref().map_err(Clone::clone)
    }

    /// The latest matchday with a result, and whether it has matches left.
    pub fn latest(&self) -> Option<(u32, bool)> {
        let point = self.0.question.points.last()?;
        Some((point.matchday, point.so_far))
    }

    pub fn last_matchday(&self) -> u32 {
        let matchdays = self.0.question.matches.iter().filter_map(|m| m.matchday);
        matchdays.max().unwrap_or(1)
    }

    /// Where each point is across a chart of the whole season, in percent.
    fn across(&self) -> Vec<String> {
        let last = self.last_matchday();
        let points = self.0.question.points.iter().map(|point| {
            let share = f64::from(point.matchday - 1) / f64::from((last - 1).max(1));
            format!("{:.2}", share * 100.0)
        });
        points.collect()
    }

    /// The teams that ran closest for the Shield: by their latest chance, then by their
    /// chances over the whole season, which tell the others apart once it is won. None
    /// without two points to draw a line between.
    pub fn race(&self, teams: usize) -> Result<Vec<Runner>, String> {
        let at_points = self.answer()?;
        if at_points.len() < 2 {
            return Ok(Vec::new());
        }
        let across = self.across();
        let ids = self.0.question.teams.keys().enumerate();
        let mut runners: Vec<_> = ids
            .map(|(at, id)| {
                let chances = at_points.iter().map(|teams| teams[at].0[1].clone());
                let chances: Vec<_> = chances.collect();
                let latest = chances.last().map_or(0.0, |chance| chance.value);
                let total: f64 = chances.iter().map(|chance| chance.value).sum();
                let line = Line::new(&across, &chances);
                let runner = Runner {
                    id: (*id).clone(),
                    latest: line.latest().to_owned(),
                    path: line.path,
                };
                (latest, total, runner)
            })
            .collect();
        runners.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)));
        let runners = runners.into_iter().map(|(.., runner)| runner);
        Ok(runners.take(teams).collect())
    }
}

/// A match without what no forecast uses, so that a change to that draws nothing.
fn as_forecast(m: &Match) -> Match {
    Match {
        status: m.status,
        score: m.score,
        xg: m.xg.as_ref().map(|xg| Xg {
            all: xg.all,
            points: None,
            penalty: None,
        }),
        stadium: None,
        ..unplayed(m)
    }
}

/// When each matchday was over, for those with a result.
///
/// A postponed match can be played months after the rest of its matchday. It doesn't hold
/// its matchday back: it counts from when it is played. A matchday that was mostly played
/// after a later one has no point of its own.
fn points(matches: &[Match], zones: &Zones) -> Vec<Point> {
    let mut kickoffs: BTreeMap<u32, Vec<Timestamp>> = BTreeMap::new();
    let listed = matches.iter().filter(|m| m.status != Status::Abandoned);
    for m in listed.clone() {
        if let Some(matchday) = m.matchday.filter(|&n| n > 0) {
            kickoffs.entry(matchday).or_default().push(m.kickoff);
        }
    }
    // Each matchday's middle match, and those of the matchdays that come in order.
    let mut middles: Vec<(u32, Timestamp)> = vec![];
    for (matchday, kickoffs) in kickoffs.iter_mut().rev() {
        kickoffs.sort_unstable();
        let middle = kickoffs[kickoffs.len() / 2];
        if middles.last().is_none_or(|(_, later)| middle < *later) {
            middles.push((*matchday, middle));
        }
    }
    middles.reverse();

    let mut points = vec![];
    let mut start = Timestamp::MIN;
    for (at, (matchday, _)) in middles.iter().enumerate() {
        let end = match middles.get(at + 1) {
            Some((_, next)) => {
                let before = kickoffs[matchday].iter().filter(|kickoff| *kickoff < next);
                before.max().copied()
            }
            None => listed.clone().map(|m| m.kickoff).max(),
        };
        let end = end.expect("a matchday has its middle match");
        let during = listed
            .clone()
            .filter(|m| start < m.kickoff && m.kickoff <= end);
        let played = during.clone().filter(|m| m.status == Status::FullTime);
        if let Some(last) = played.max_by_key(|m| m.kickoff) {
            points.push(Point {
                matchday: *matchday,
                end,
                day: zones.day(last).strftime("%b\u{a0}%-d").to_string(),
                so_far: during.clone().any(|m| m.status == Status::PreMatch),
            });
        }
        start = end;
    }
    // Once a later matchday has begun, what is left of one was postponed.
    let earlier = points.len().saturating_sub(1);
    for point in &mut points[..earlier] {
        point.so_far = false;
    }
    points
}

/// Each team's chances of the playoffs and the Shield at a point, in order of ID, and
/// its projected points.
type AtPoint = Vec<([Chance; 2], f64)>;

fn at_point(
    facts: &Question,
    point: Option<&Point>,
    is_latest: bool,
) -> Result<Option<AtPoint>, String> {
    let then = |m: &Match| {
        if m.status == Status::FullTime && point.is_none_or(|point| m.kickoff > point.end) {
            unplayed(m)
        } else {
            m.clone()
        }
    };
    let record = records::Stage {
        changed: Timestamp::UNIX_EPOCH,
        matches: facts.matches.iter().map(then).collect(),
    };
    let season = Season::with_before(facts.teams.clone(), &record.matches, facts.before.clone());
    let places = facts.league.playoff_places();
    let mut question = season.question(Model::DEFAULT, places, facts.bracket.clone());
    if !is_latest {
        question.iterations = ITERATIONS_BEFORE;
    }
    // As in Explore, a season that the engine refuses has no forecast.
    let Ok(forecast) = forecast::forecast(&question) else {
        return Ok(None);
    };
    // With nothing left to play, the table says who got what, by the season's own rules.
    let table = standings::places(facts.stage, facts.league, &record);
    let (clinched, eliminated) = if point.is_some() {
        let clinching = Clinching::new(facts.stage, &record)?;
        certain(&clinching, facts.league, &record, &facts.teams)
    } else {
        // Nothing is before the first result.
        let none = || vec![vec![]; facts.teams.len()];
        (none(), none())
    };
    let teams = facts.teams.keys().zip(&forecast.teams).enumerate();
    let teams = teams.map(|(at, (id, team))| {
        let chances = [(places, team.playoffs), (1, team.shield)].map(|(places, value)| {
            if let Some(place) = table.get(id) {
                let got = *place <= places;
                return Chance {
                    value: if got { 1.0 } else { 0.0 },
                    text: if got { "100%" } else { "0%" }.into(),
                };
            }
            let out = eliminated[at].contains(&facts.league.playoff_places())
                || eliminated[at].contains(&places);
            Chance {
                value,
                text: chance(value, clinched[at].contains(&places), out).into_owned(),
            }
        });
        (chances, team.expected_points)
    });
    Ok(Some(teams.collect()))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let question = &facts.history.0.question;
    let stage = question.stage;
    let over = facts.phase == Phase::Over;
    let across = facts.history.across();
    let at_points = facts.history.answer()?;
    let page = Page {
        layout: Layout::new(
            &format!("{}{RACE}", stage.path()),
            format!("{} NWSL playoff and Shield race", stage.season),
            format!(
                "How each team's chances of the {} NWSL playoffs and Shield changed after every matchday.",
                stage.season
            ),
            facts.menu.clone(),
        )
        .with_stage(stage.key(), facts.phase),
        season: stage.season,
        timing: facts.timing.as_ref().map_or_else(String::new, Timing::text),
        model: DEFAULT_NAME,
        simulations: [ITERATIONS, ITERATIONS_BEFORE].map(nwsl_engine::thousands),
        decisions: !stage.awarded().is_empty() || !question.league.deductions.is_empty(),
        over,
        forecast: FORECAST,
        points: &question.points,
        rows: rows(question, &across, at_points),
        across,
    };
    page.render().map_err(|error| error.to_string())
}

/// How many teams each part of the recap has.
const SURPRISES: usize = 4;

#[derive(Template)]
#[template(path = "recap.html")]
struct Recap {
    layout: Layout,
    season: &'static str,
    /// The next season, which the forecast waits for.
    next: String,
    race: String,
    /// The first matchday that the chances are from.
    first: String,
    teams: usize,
    parts: Vec<Part>,
}

/// Teams that finished on the other side of the cut from where they started.
struct Part {
    heading: &'static str,
    note: &'static str,
    teams: Vec<Surprise>,
}

struct Surprise {
    team: TeamText,
    /// Its chance of the playoffs after the first matchday.
    first: String,
    /// Where it finished, such as "4th", if the rules could tell.
    finished: Option<String>,
    /// For a `polyline`.
    path: String,
}

/// Plans the forecast's page from the last result of a season until the next one has a
/// schedule.
pub fn recap<'a>(phase: Phase, history: History<'a>, input: &Input) -> Planned<'a> {
    let facts = Facts {
        phase,
        menu: Menu::of_site(input, Section::Forecast),
        timing: None,
        history,
    };
    Planned::new(facts, draw_recap)
}

fn draw_recap(facts: &Facts) -> Result<String, String> {
    let question = &facts.history.0.question;
    let stage = question.stage;
    let season = stage.season;
    let across = facts.history.across();
    let at_points = facts.history.answer()?;
    let record = question.record();
    let table = standings::places(stage, question.league, &record);
    let teams = question
        .teams
        .iter()
        .enumerate()
        .filter_map(|(at, (id, team))| {
            let chances: Vec<_> = at_points
                .iter()
                .map(|teams| teams[at].0[0].clone())
                .collect();
            let (first, last) = (chances.first()?, chances.last()?);
            let made = last.value >= 1.0;
            let surprise = Surprise {
                team: TeamText::new(id, team),
                first: first.text.clone(),
                finished: table.get(id).map(|place| ordinal(*place)),
                path: Line::new(&across, &chances).path,
            };
            // A season that wasn't settled leaves some teams on neither side.
            (made || last.value <= 0.0).then_some((made, first.value, surprise))
        });
    let (mut made, mut missed): (Vec<_>, Vec<_>) = teams.partition(|(made, ..)| *made);
    made.sort_by(|a, b| a.1.total_cmp(&b.1));
    missed.sort_by(|a, b| b.1.total_cmp(&a.1));
    let part = |heading, note, teams: Vec<(bool, f64, Surprise)>| Part {
        heading,
        note,
        teams: teams
            .into_iter()
            .take(SURPRISES)
            .map(|(.., team)| team)
            .collect(),
    };
    let mut parts = vec![
        part(
            "Made it from the longest odds",
            "Playoff chance after each matchday, for the playoff teams with the lowest chances after the first one.",
            made,
        ),
        part(
            "Fell short from the best odds",
            "The same, for the teams with the highest chances that missed the playoffs.",
            missed,
        ),
    ];
    parts.retain(|part| !part.teams.is_empty());
    let page = Recap {
        layout: Layout::new(
            FORECAST,
            format!("{season} NWSL playoff forecast"),
            format!(
                "How the {season} NWSL playoff race compared with the forecast: who made it from the longest odds, and who fell short from the best."
            ),
            facts.menu.clone(),
        )
        .with_stage(stage.key(), facts.phase),
        season,
        next: season.parse::<u32>().map_or_else(|_| "next".into(), |year| (year + 1).to_string()),
        race: format!("{}{RACE}", stage.path()),
        first: question
            .points
            .first()
            .map_or_else(String::new, |point| format!("Matchday {}", point.matchday)),
        teams: question.teams.len(),
        parts,
    };
    page.render().map_err(|error| error.to_string())
}

/// The teams in order of the final table, or of projected points until there is one.
fn rows(facts: &Question, across: &[String], at_points: &[AtPoint]) -> Vec<Row> {
    let Some(latest) = at_points.last() else {
        return vec![];
    };
    let record = facts.record();
    let table = standings::places(facts.stage, facts.league, &record);
    let mut order: Vec<_> = facts.teams.iter().enumerate().collect();
    order.sort_by(|(a, (a_id, a_team)), (b, (b_id, b_team))| {
        let place = |id: &String| table.get(id).copied().unwrap_or(usize::MAX);
        let placed = place(a_id).cmp(&place(b_id));
        placed
            .then(latest[*b].1.total_cmp(&latest[*a].1))
            .then_with(|| (&a_team.name, a_id).cmp(&(&b_team.name, b_id)))
    });
    let rows = order.into_iter().map(|(at, (id, team))| Row {
        team: TeamText::new(id, team),
        lines: [0, 1].map(|outcome| {
            let chances = at_points.iter().map(|teams| teams[at].0[outcome].clone());
            Line::new(across, &chances.collect::<Vec<_>>())
        }),
    });
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A match on a day of 2026, which has a result unless it is left.
    fn on(matchday: u32, day: &str, is_left: bool) -> Match {
        let m = Match {
            id: format!("{matchday}-{day}"),
            kickoff: format!("2026-{day}T20:00:00Z").parse().unwrap(),
            matchday: Some(matchday),
            home: "ash".into(),
            away: "birch".into(),
            stadium: None,
            status: Status::FullTime,
            score: Some([1, 0]),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        };
        if is_left { unplayed(&m) } else { m }
    }

    fn labels(matches: &[Match]) -> Vec<String> {
        let points = points(matches, &Zones::default());
        let labels = points
            .iter()
            .map(|point| point.label().replace('\u{a0}', " "));
        labels.collect()
    }

    #[test]
    fn a_postponed_match_does_not_hold_its_matchday_back() {
        let mut matches = vec![
            on(1, "04-01", false),
            on(1, "04-02", false),
            // Played after matchday 2.
            on(1, "04-20", false),
            on(2, "04-08", false),
            on(2, "04-09", false),
            on(3, "04-29", false),
            on(3, "04-30", true),
        ];
        assert_eq!(
            labels(&matches),
            [
                "Matchday 1, Apr 2",
                "Matchday 2, Apr 9",
                "Matchday 3 so far, Apr 29"
            ]
        );
        let points = points(&matches, &Zones::default());
        let makeup = matches[2].kickoff;
        assert!(points[1].end < makeup && makeup < points[2].end);

        // One that still has its first date doesn't leave the matchday open once the
        // next has a result.
        matches[4] = on(2, "04-09", true);
        assert_eq!(labels(&matches)[1], "Matchday 2, Apr 8");
        // The last point counts every result, even one played after its matchday.
        matches[6] = on(3, "04-30", false);
        matches.push(on(2, "05-20", false));
        assert_eq!(labels(&matches)[2], "Matchday 3, May 20");
    }

    #[test]
    fn a_matchday_played_after_a_later_one_has_no_point() {
        let matches = [
            on(1, "04-01", false),
            on(2, "04-22", false),
            on(3, "04-15", false),
            on(4, "04-29", false),
        ];
        assert_eq!(
            labels(&matches),
            [
                "Matchday 1, Apr 1",
                "Matchday 3, Apr 15",
                "Matchday 4, Apr 29"
            ]
        );
        assert_eq!(points(&[], &Zones::default()), []);
        assert_eq!(points(&[on(1, "04-01", true)], &Zones::default()), []);
    }
}
