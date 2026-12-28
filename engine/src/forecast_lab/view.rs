//! Turns forecasts into the text on the page.

use std::borrow::Cow;
use std::cmp::Ordering;

use askama::Template;

use crate::forecast::{Forecast, TeamForecast};
use crate::small_sort::SmallSort;
use crate::web::{
    Assumed, Assumption, MAX_ASSUMED, Open, Team, assumed_views, bounded, chance, model_path,
    open_fixtures, percent, sorted_teams, thousands,
};

use super::lab::{Lab, Model};
use super::scenario::Scenario;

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
    caption: String,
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

/// The table and the heatmap alone, for a season without a schedule.
#[derive(Template)]
#[template(path = "forecast_outlook.html")]
pub struct Outlook<'a> {
    lab: &'a Lab,
    caption: String,
    championship: bool,
    scale: String,
    rows: Vec<Row<'a>>,
    places: Vec<Place>,
    groups: Vec<Group>,
}

struct Row<'a> {
    team: &'a Team,
    /// What the table has under the team in place of its finish distribution.
    note: Option<&'a str>,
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
    playoffs: Cow<'static, str>,
    top_four: Cow<'static, str>,
    shield: Cow<'static, str>,
    champion: Cow<'static, str>,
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
    label: Cow<'static, str>,
    tone: &'static str,
}

struct Finish {
    place: usize,
    chance: Cow<'static, str>,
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
    chance: Cow<'static, str>,
    intensity: String,
    sampled: bool,
}

struct Group {
    label: &'static str,
    span: usize,
    outside: bool,
}

impl<'a> Page<'a> {
    pub fn new(lab: &'a Lab, scenario: &Scenario<'a>, forecasts: &[Forecast]) -> Self {
        let (forecast, other) = (&forecasts[0], forecasts.get(1));
        let championship = lab.bracket.is_some();
        let places = places(lab.teams.len(), lab.playoff_places);
        let scale = scale(forecast);
        let teams = sorted_teams(&lab.teams);
        let comparison_id = scenario.comparison.map(|m| m.id.as_str());
        Self {
            lab,
            model: scenario.model,
            comparison: scenario.comparison,
            up: if scenario.model.default { "" } else { "../" },
            note: lab.schedule_note.clone(),
            simulations: thousands(lab.iterations),
            remaining: lab.remaining(),
            fixed: scenario.assumed.len(),
            caption: caption(lab, scenario),
            championship,
            scale: format!("{:.0}%", scale * 100.0),
            rows: rows(lab, forecast, other, &places, scale),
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
    fn path<'m>(&self, model: &'m Model) -> Cow<'m, str> {
        model_path(self.model.default, model.default, &model.id)
    }

    fn is_compared(&self, model: &Model) -> bool {
        self.comparison.is_some_and(|c| c.id == model.id)
    }
}

impl<'a> Outlook<'a> {
    /// `notes` has one for each team, in the order that `lab` has them.
    pub fn new(lab: &'a Lab, caption: &str, notes: &'a [String], forecast: &Forecast) -> Self {
        let places = places(lab.teams.len(), lab.playoff_places);
        let scale = scale(forecast);
        let mut rows = rows(lab, forecast, None, &places, scale);
        for row in &mut rows {
            let at = lab.teams.iter().position(|team| team.id == row.team.id);
            row.note = at.and_then(|at| notes.get(at)).map(String::as_str);
        }
        Self {
            lab,
            caption: caption.into(),
            championship: lab.bracket.is_some(),
            scale: format!("{:.0}%", scale * 100.0),
            rows,
            groups: groups(lab.teams.len(), lab.playoff_places),
            places,
        }
    }
}

/// The table's rows, with the best team first.
fn rows<'a>(
    lab: &'a Lab,
    forecast: &Forecast,
    other: Option<&Forecast>,
    places: &[Place],
    scale: f64,
) -> Vec<Row<'a>> {
    let mut order: Vec<_> = (0..lab.teams.len()).collect();
    order.small_sort_by(|&a, &b| compare(lab, forecast, a, b));
    let rows = order.iter().enumerate().map(|(rank, &team)| {
        let chances = &forecast.teams[team];
        let text = Text::new(lab, team, chances);
        let against = other.map(|other| Against::new(lab, team, chances, &other.teams[team]));
        Row {
            team: &lab.teams[team],
            note: None,
            last_in: rank + 1 == lab.playoff_places,
            points_range: chances.points_range,
            position_range: chances.position_range,
            playoffs_width: percent(chances.playoffs),
            top_four_width: percent(chances.top_four),
            shield_width: percent(chances.shield),
            champion_width: percent(chances.champion),
            finishes: finishes(chances, scale),
            cells: cells(chances, places),
            text,
            against,
        }
    });
    rows.collect()
}

fn caption(lab: &Lab, scenario: &Scenario) -> String {
    let mut parts = vec![
        format!("{} forecast", lab.season),
        scenario.model.name.clone(),
    ];
    if !lab.results_through.is_empty() {
        parts.push(format!("through\u{a0}{}", lab.results_through));
    }
    match scenario.assumed.len() {
        0 => {}
        1 => parts.push("1 fixed result".into()),
        fixed => parts.push(format!("{fixed} fixed results")),
    }
    parts.join(" · ")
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
        let (label, tone) = if !by.is_finite() || by.abs() < 0.05 {
            (Cow::Borrowed("No material change"), "neutral")
        } else if by > 0.0 {
            (Cow::Owned(format!("{by:.1} {up}")), "better")
        } else {
            (Cow::Owned(format!("{:.1} {down}", by.abs())), "worse")
        };
        Self { label, tone }
    }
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
        ("Away playoff", playoffs.saturating_sub(home), false),
        ("Outside playoffs", teams.saturating_sub(playoffs), true),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_under_a_rounding_step_are_not_changes() {
        let change = |by| {
            let change = Change::new(by, "up", "down");
            (change.label, change.tone)
        };
        assert_eq!(
            change(0.04),
            (Cow::Borrowed("No material change"), "neutral")
        );
        assert_eq!(change(0.05), (Cow::Owned("0.1 up".into()), "better"));
        assert_eq!(change(-0.05), (Cow::Owned("0.1 down".into()), "worse"));
        assert_eq!(
            change(f64::NAN),
            (Cow::Borrowed("No material change"), "neutral")
        );
        assert_eq!(change(1.26), (Cow::Owned("1.3 up".into()), "better"));
        assert_eq!(change(-2.0), (Cow::Owned("2.0 down".into()), "worse"));
    }
}
