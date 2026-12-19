//! Turns forecasts into the text on the page.

use std::cmp::Ordering;

use askama::Template;

use crate::clinching::Played;
use crate::forecast::{Forecast, TeamForecast};

use super::lab::{Fixture, Lab, Match, Model, Team};
use super::scenario::{Assumed, MAX_ASSUMED, Scenario, without_assumed};

#[derive(Template)]
#[template(path = "forecast_lab.html")]
pub struct Page<'a> {
    lab: &'a Lab,
    model: &'a Model,
    comparison: Option<&'a Model>,
    /// What an address on this page starts with to reach the default model's.
    up: &'static str,
    note: String,
    simulations: String,
    remaining: usize,
    fixed: usize,
    championship: bool,
    /// The top of the scale that finishing-position bars are drawn to.
    scale: String,
    rows: Vec<Row<'a>>,
    places: Vec<Place>,
    groups: Vec<Group>,
    /// Teams by name, to filter matches by.
    teams: Vec<&'a Team>,
    open: Vec<Open<'a>>,
    assumptions: Vec<Assumption<'a>>,
    /// The scenario without its assumptions.
    reset: String,
    clinching: bool,
}

struct Row<'a> {
    team: &'a Team,
    last_in: bool,
    text: Text,
    points_range: [usize; 2],
    position_range: [usize; 2],
    playoffs_width: String,
    top_four_width: String,
    shield_width: String,
    champion_width: String,
    finishes: Vec<Finish>,
    cells: Vec<Cell>,
    against: Option<Against>,
}

/// A team's numbers as the page shows them.
struct Text {
    points: String,
    playoffs: String,
    top_four: String,
    shield: String,
    champion: String,
}

/// The same for the model compared with, and what changes from it.
struct Against {
    text: Text,
    points: Change,
    playoffs: Change,
    top_four: Change,
    shield: Change,
    champion: Change,
}

struct Change {
    label: String,
    tone: &'static str,
}

struct Finish {
    place: usize,
    chance: String,
    width: String,
}

/// A column of the heatmap.
#[derive(Clone, Copy)]
struct Place {
    number: usize,
    outside: bool,
    last_home: bool,
    last_in: bool,
}

struct Cell {
    place: Place,
    chance: String,
    intensity: String,
    sampled: bool,
}

struct Group {
    label: &'static str,
    span: usize,
    outside: bool,
}

/// A match a visitor can still assume a result for.
pub(crate) struct Open<'a> {
    pub id: &'a str,
    pub fixture: &'a Fixture,
    pub home: &'a Team,
    pub away: &'a Team,
}

pub(crate) struct Assumption<'a> {
    pub result: String,
    pub kickoff: &'a str,
    pub kickoff_utc: &'a str,
    pub teams: String,
    /// The scenario without it.
    pub remove: String,
}

impl<'a> Page<'a> {
    pub fn new(lab: &'a Lab, scenario: &Scenario<'a>, forecasts: &[Forecast]) -> Self {
        let (forecast, other) = (&forecasts[0], forecasts.get(1));
        let championship = lab.bracket.is_some();
        let places = places(lab.teams.len(), lab.playoff_places);
        let scale = scale(forecast);
        let mut order: Vec<_> = (0..lab.teams.len()).collect();
        order.sort_by(|&a, &b| compare(lab, forecast, a, b));
        let rows = order.iter().enumerate().map(|(rank, &team)| {
            let chances = &forecast.teams[team];
            let text = Text::new(lab, team, chances);
            let against = other.map(|other| Against::new(lab, team, chances, &other.teams[team]));
            Row {
                team: &lab.teams[team],
                last_in: rank + 1 == lab.playoff_places,
                points_range: chances.points_range,
                position_range: chances.position_range,
                playoffs_width: percent(chances.playoffs),
                top_four_width: percent(chances.top_four),
                shield_width: percent(chances.shield),
                champion_width: percent(chances.champion),
                finishes: finishes(chances, scale),
                cells: cells(chances, &places),
                text,
                against,
            }
        });
        let teams = sorted_teams(&lab.teams);
        let comparison_id = scenario.comparison.map(|m| m.id.as_str());
        Self {
            lab,
            model: scenario.model,
            comparison: scenario.comparison,
            up: if scenario.model.default { "" } else { "../" },
            note: note(lab, scenario),
            simulations: thousands(lab.iterations),
            remaining: lab.remaining(),
            fixed: scenario.assumed.len(),
            championship,
            scale: format!("{:.0}%", scale * 100.0),
            rows: rows.collect(),
            places,
            groups: groups(lab.teams.len(), lab.playoff_places),
            teams,
            open: open_fixtures(&lab.teams, &lab.matches, &lab.fixtures, &scenario.assumed),
            assumptions: assumed_views(
                &lab.teams,
                &lab.matches,
                &lab.fixtures,
                &scenario.assumed,
                comparison_id,
            ),
            reset: scenario.link(&Assumed::new()),
            clinching: false,
        }
    }

    fn at_limit(&self) -> bool {
        self.fixed >= MAX_ASSUMED
    }

    fn can_add(&self) -> bool {
        !self.open.is_empty() && !self.at_limit()
    }

    /// Where a model's page is, from this one.
    fn path(&self, model: &Model) -> String {
        model_path(self.model.default, model.default, &model.id)
    }

    fn is_compared(&self, model: &Model) -> bool {
        self.comparison.is_some_and(|c| c.id == model.id)
    }
}

/// Best first, as `sortTeamResults` orders them for the rest of the site.
fn compare(lab: &Lab, forecast: &Forecast, a: usize, b: usize) -> Ordering {
    let (left, right) = (&forecast.teams[a], &forecast.teams[b]);
    let name = |team: usize| (&lab.teams[team].name, &lab.teams[team].id);
    right
        .expected_points
        .total_cmp(&left.expected_points)
        .then(right.playoffs.total_cmp(&left.playoffs))
        .then(right.top_four.total_cmp(&left.top_four))
        .then_with(|| name(a).cmp(&name(b)))
}

fn note(lab: &Lab, scenario: &Scenario) -> String {
    let venue = scenario.models().iter().any(|m| m.venue_pending);
    let notes = [venue.then_some(&lab.venue_note), Some(&lab.schedule_note)];
    let notes = notes.into_iter().flatten().filter(|n| !n.is_empty());
    notes.map(String::as_str).collect::<Vec<_>>().join(" ")
}

impl Text {
    fn new(lab: &Lab, team: usize, chances: &TeamForecast) -> Self {
        let certain = |places| lab.clinched[team].contains(&places);
        let out = lab.eliminated[team].contains(&lab.playoff_places);
        let never = |places| out || lab.eliminated[team].contains(&places);
        let (won, lost) = chances
            .settled
            .as_ref()
            .map_or((false, false), |run| (run.champion, !run.contending));
        Self {
            points: format!("{:.1}", chances.expected_points),
            shield: chance(chances.shield, certain(1), never(1)),
            top_four: chance(chances.top_four, certain(4), never(4)),
            playoffs: chance(chances.playoffs, certain(lab.playoff_places), out),
            champion: chance(chances.champion, won, out || lost),
        }
    }
}

impl Against {
    fn new(lab: &Lab, team: usize, chances: &TeamForecast, other: &TeamForecast) -> Self {
        let points =
            |now: f64, before: f64| Change::new((now - before) * 100.0, "pp higher", "pp lower");
        Self {
            text: Text::new(lab, team, other),
            points: Change::new(
                chances.expected_points - other.expected_points,
                "more points",
                "fewer points",
            ),
            playoffs: points(chances.playoffs, other.playoffs),
            top_four: points(chances.top_four, other.top_four),
            shield: points(chances.shield, other.shield),
            champion: points(chances.champion, other.champion),
        }
    }
}

impl Change {
    fn new(by: f64, up: &str, down: &str) -> Self {
        let label = if by.abs() < 0.05 {
            "No material change".into()
        } else {
            format!("{:.1} {}", by.abs(), if by < 0.0 { down } else { up })
        };
        let tone = if by > 0.05 {
            "better"
        } else if by < -0.05 {
            "worse"
        } else {
            "neutral"
        };
        Self { label, tone }
    }
}

/// Where a model's Forecast Lab page is, from the current model's page.
pub fn model_path(current_default: bool, target_default: bool, target_id: &str) -> String {
    match (current_default, target_default) {
        (true, true) => "forecast".into(),
        (true, false) => format!("forecast/{target_id}"),
        (false, true) => "../forecast".into(),
        (false, false) => target_id.into(),
    }
}

/// A simulated chance. Only a proven one is exactly 100% or 0%.
pub fn chance(value: f64, certain: bool, never: bool) -> String {
    if certain {
        "100%".into()
    } else if never {
        "0%".into()
    } else {
        bounded(value)
    }
}

/// Keeps rounding from making a rare finish look impossible, or an open one
/// settled.
pub fn bounded(value: f64) -> String {
    if value >= 0.9995 {
        ">99.9%".into()
    } else if value < 0.0005 {
        "<0.1%".into()
    } else {
        percent(value)
    }
}

pub fn percent(value: f64) -> String {
    format!("{:.1}%", value * 100.0)
}

pub fn thousands(value: usize) -> String {
    let digits = value.to_string();
    let grouped = digits.as_bytes().rchunks(3).rev();
    let groups: Vec<_> = grouped.map(String::from_utf8_lossy).collect();
    groups.join(",")
}

/// The likeliest finish of any team, rounded up to a tenth.
fn scale(forecast: &Forecast) -> f64 {
    let chances = forecast.teams.iter().flat_map(|t| &t.positions);
    let most = chances.copied().fold(0.0, f64::max);
    ((most * 10.0 - 1e-9).ceil() / 10.0).clamp(0.1, 1.0)
}

fn finishes(chances: &TeamForecast, scale: f64) -> Vec<Finish> {
    let likely = (1..).zip(&chances.positions).filter(|&(_, &c)| c >= 0.0005);
    likely
        .map(|(place, &chance)| Finish {
            place,
            chance: bounded(chance),
            width: format!("{:.1}%", (chance / scale * 100.0).min(100.0)),
        })
        .collect()
}

fn cells(chances: &TeamForecast, places: &[Place]) -> Vec<Cell> {
    places
        .iter()
        .zip(&chances.positions)
        .map(|(&place, &chance)| Cell {
            place,
            chance: bounded(chance),
            intensity: format!("{:.4}%", chance * 100.0),
            sampled: chance > 0.0,
        })
        .collect()
}

fn places(teams: usize, playoffs: usize) -> Vec<Place> {
    let home = playoffs.min(4);
    (1..=teams)
        .map(|number| Place {
            number,
            outside: number > playoffs,
            last_home: number == home && home < playoffs,
            last_in: number == playoffs && playoffs < teams,
        })
        .collect()
}

fn groups(teams: usize, playoffs: usize) -> Vec<Group> {
    let home = playoffs.min(4);
    let groups = [
        ("Home playoff", home, false),
        ("Away playoff", playoffs - home, false),
        ("Outside playoffs", teams - playoffs, true),
    ];
    groups
        .into_iter()
        .filter(|&(_, span, _)| span > 0)
        .map(|(label, span, outside)| Group {
            label,
            span,
            outside,
        })
        .collect()
}

pub(crate) fn sorted_teams(teams: &[Team]) -> Vec<&Team> {
    let mut out: Vec<_> = teams.iter().collect();
    out.sort_by_key(|t| (&t.name, &t.id));
    out
}

pub(crate) fn open_fixtures<'a>(
    teams: &'a [Team],
    matches: &'a [Match],
    fixtures: &'a [Fixture],
    assumed: &Assumed,
) -> Vec<Open<'a>> {
    fixtures
        .iter()
        .filter(|f| !assumed.contains_key(&f.at))
        .map(|fixture| {
            let m = &matches[fixture.at];
            Open {
                id: &m.id,
                fixture,
                home: &teams[m.home],
                away: &teams[m.away],
            }
        })
        .collect()
}

pub(crate) fn assumed_views<'a>(
    teams: &'a [Team],
    matches: &'a [Match],
    fixtures: &'a [Fixture],
    assumed: &Assumed,
    comparison: Option<&str>,
) -> Vec<Assumption<'a>> {
    let mut assumptions: Vec<_> = assumed
        .iter()
        .map(|(&at, &result)| {
            let m = &matches[at];
            let fixture = fixtures.iter().find(|f| f.at == at);
            Assumption {
                result: described(teams, m, result),
                kickoff: fixture.map_or("", |f| &f.kickoff),
                kickoff_utc: fixture.map_or("", |f| &f.kickoff_utc),
                teams: format!("{} vs {}", teams[m.home].name, teams[m.away].name),
                remove: without_assumed(matches, comparison, assumed, at),
            }
        })
        .collect();
    assumptions.sort_by(|a, b| a.teams.cmp(&b.teams));
    assumptions
}

fn described(teams: &[Team], m: &Match, result: Played) -> String {
    let winner = match result {
        Played::HomeWin => m.home,
        Played::AwayWin => m.away,
        Played::Draw => return "Draw".into(),
    };
    format!("{} win", teams[winner].name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chances_are_exact_only_when_proven() {
        for (value, certain, never, want) in [
            (1.0, false, false, ">99.9%"),
            (0.9994, false, false, "99.9%"),
            (0.0004, false, false, "<0.1%"),
            (0.0005, false, false, "0.1%"),
            (1.0, true, false, "100%"),
            (0.0, false, true, "0%"),
        ] {
            assert_eq!(chance(value, certain, never), want);
        }
    }

    #[test]
    fn changes_under_a_rounding_step_are_not_changes() {
        let change = |by| {
            let change = Change::new(by, "up", "down");
            (change.label, change.tone)
        };
        assert_eq!(change(0.04), ("No material change".into(), "neutral"));
        assert_eq!(change(1.26), ("1.3 up".into(), "better"));
        assert_eq!(change(-2.0), ("2.0 down".into(), "worse"));
    }

    #[test]
    fn large_numbers_have_commas() {
        assert_eq!(thousands(20), "20");
        assert_eq!(thousands(50_000), "50,000");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
