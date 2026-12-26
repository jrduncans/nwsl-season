//! The regular season's forecast, drawn as HTML.
//!
//! The publisher draws its pages with this, and a visitor's browser draws
//! scenarios with it, so a view has one copy. [`lab`] is what both start from:
//! one season's data file, which it publishes. [`scenario`] reads a
//! visitor's choices, and [`view`] turns forecasts into the text on the page.
//! The templates are in `engine/templates`.

mod lab;
mod scenario;
mod view;

use std::borrow::Cow;

use askama::Template;
use serde::Deserialize;

pub use crate::web::{Answer, Fixture, Match, Team, percent};
pub use lab::{Lab, Model};

use crate::forecast::{Forecast, forecast};
use crate::web::ScenarioError;
use scenario::Scenario;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub lab: Lab,
    /// The page's model.
    pub model: String,
    /// The model to compare it with. Empty for none.
    #[serde(default)]
    pub comparison: String,
    /// Assumed results, as a scenario link has them: a match's ID, a colon,
    /// and `h`, `d` or `a`.
    #[serde(default)]
    pub assumed: Vec<String>,
    /// The model's forecast of this scenario, then the comparison's, from a
    /// caller that has them already. Empty to calculate them.
    #[serde(default)]
    pub forecasts: Vec<Forecast>,
}

/// Draws a scenario, or the page without one.
pub fn draw(request: &Request) -> Result<Answer, String> {
    let lab = &request.lab;
    lab.check()?;
    let scenario = match Scenario::read(request) {
        Ok(scenario) => scenario,
        Err(ScenarioError::Refused(refusal)) => return Ok(Answer::Refused(refusal)),
        Err(ScenarioError::Invalid(err)) => return Err(err),
    };
    let models = scenario.models();
    let forecasts: Cow<'_, [Forecast]> = if request.forecasts.is_empty() {
        Cow::Owned(
            models
                .iter()
                .map(|model| forecast(&lab.question(model, &scenario.assumed)))
                .collect::<Result<_, _>>()?,
        )
    } else {
        Cow::Borrowed(&request.forecasts)
    };
    let fits = |f: &Forecast| {
        f.teams.len() == lab.teams.len()
            && f.teams.iter().all(|t| t.positions.len() == lab.teams.len())
    };
    if forecasts.len() != models.len() || !forecasts.iter().all(fits) {
        return Err("the forecasts aren't of this scenario".into());
    }
    let page = view::Page::new(lab, &scenario, &forecasts);
    page.render().map(Answer::Html).map_err(|e| e.to_string())
}

/// Draws the table and the heatmap alone, from a forecast of a season that has no
/// schedule to assume results in. `notes` has the text under each team.
pub fn outlook(
    lab: &Lab,
    caption: &str,
    notes: &[String],
    forecast: &Forecast,
) -> Result<String, String> {
    lab.check()?;
    let teams = lab.teams.len();
    let fits = |team: &crate::forecast::TeamForecast| team.positions.len() == teams;
    if notes.len() != teams || forecast.teams.len() != teams || !forecast.teams.iter().all(fits) {
        return Err("the notes or the forecast aren't of these teams".into());
    }
    let page = view::Outlook::new(lab, caption, notes, forecast);
    page.render().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Four teams with one match left, and two playoff places.
    fn lab() -> Value {
        let team = |name: &str| json!({"id": name.to_lowercase(), "name": name, "code": &name[..3], "logo": ""});
        json!({
            "season": "2026", "results_through": "May 3, 2026", "schedule_note": "Note.",
            "iterations": 1000, "playoff_places": 2,
            "teams": [team("Alpha"), team("Bravo"), team("Charlie"), team("Delta")],
            "matches": [{"id": "m1", "home": 0, "away": 1, "score": [1, 0]}, {"id": "m2", "home": 2, "away": 3}],
            "fixtures": [{"match": 1, "kickoff": "Sun May 10, 4:00 PM EDT", "kickoff_utc": "2026-05-10T20:00:00Z"}],
            "clinched": [[2], [], [], []], "eliminated": [[], [1], [], [2]],
            "models": [
                {"id": "one", "name": "One", "description": "", "inputs": "", "assumptions": "", "default": true, "seed": 1, "expected": [[1.5, 1.0]]},
                {"id": "two", "name": "Two", "description": "", "inputs": "", "assumptions": "", "seed": 2, "expected": [[1.0, 1.0]]},
            ],
        })
    }

    fn team(positions: [f64; 4]) -> Value {
        json!({
            "expected_points": 3.0, "points_range": [1, 4], "points": [], "expected_position": 2.0,
            "position_range": [1, 3], "positions": positions, "shield": positions[0], "top_four": 1.0,
            "playoffs": positions[0] + positions[1], "miss": 0.0, "champion": 0.0,
        })
    }

    fn html(request: Value) -> String {
        let request = serde_json::from_value(request).expect("a request");
        match draw(&request).expect("an answer") {
            Answer::Html(html) => html,
            Answer::Refused(why) => panic!("refused: {why}"),
        }
    }

    fn forecasts(teams: [[f64; 4]; 4]) -> String {
        html(json!({"lab": lab(), "model": "one", "forecasts": [{"teams": teams.map(team)}]}))
    }

    #[track_caller]
    fn has(html: &str, wanted: &[&str]) {
        for text in wanted {
            assert!(html.contains(text), "no {text:?} in {html}");
        }
    }

    #[test]
    fn finish_bars_share_one_rounded_scale() {
        let page = forecasts([
            [0.1875, 0.10, 0.0, 0.0],
            [0.05, 0.0625, 0.0, 0.0],
            [0.0; 4],
            [0.0; 4],
        ]);
        has(&page, &["<span>20%</span>", "width: 93.8%", "width: 25.0%"]);
        let settled = forecasts([[1.0, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]]);
        has(&settled, &["<span>100%</span>", "width: 100.0%"]);
    }

    #[test]
    fn heatmap_tells_rare_finishes_from_ones_that_never_came_up() {
        let page = forecasts([
            [0.49999, 0.00001, 0.5, 0.0],
            [0.25; 4],
            [0.25; 4],
            [0.25; 4],
        ]);
        has(
            &page,
            &[
                r#"--forecast-probability: 0.0010%">&#60;0.1%<"#,
                r#"--forecast-probability: 0.0000%"><span class="visually-hidden">No simulated"#,
                "--forecast-probability: 50.0000%",
                // Two playoff places, both at home, and two outside.
                r#"colspan="2">Home playoff"#,
                r#"colspan="2" class="forecast-heatmap-outside">Outside playoffs"#,
            ],
        );
        assert!(!page.contains("Away playoff"));
    }

    #[test]
    fn only_proven_finishes_are_exact() {
        let page = forecasts([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0; 4],
            [0.0; 4],
        ]);
        let row = |name: &str| {
            let from = page
                .find(&format!(
                    "Finish distribution<span class=\"visually-hidden\"> for {name}<"
                ))
                .expect("a row");
            let cells = page[from..].split("<strong>").skip(2).take(3);
            let text = cells.map(|c| c.split("</strong>").next().unwrap_or_default());
            text.collect::<Vec<_>>()
        };
        // Playoffs, home playoff and Shield.
        assert_eq!(row("Alpha"), ["100%", "&#62;99.9%", "&#62;99.9%"]);
        assert_eq!(row("Bravo"), ["&#62;99.9%", "&#62;99.9%", "0%"]);
        assert_eq!(row("Delta"), ["0%", "0%", "0%"]);
    }

    #[test]
    fn a_model_that_is_unsure_leaves_the_one_beside_it_alone() {
        let mut data = lab();
        data["models"][1]["spread"] = json!([0.2, 0.2, 0.2, 0.2]);
        let ask = |lab: &Value, at: usize| {
            let lab: Lab = serde_json::from_value(lab.clone()).unwrap();
            let question = lab.question(&lab.models[at], &crate::web::Assumed::new());
            serde_json::to_value(forecast(&question).unwrap()).unwrap()
        };
        assert_eq!(ask(&data, 0), ask(&lab(), 0));
        assert_ne!(ask(&data, 1), ask(&lab(), 1));
        // Drawing both at once asks for the same.
        let both = |forecasts: Value| {
            html(json!({"lab": data, "model": "one", "comparison": "two", "forecasts": forecasts}))
        };
        assert_eq!(both(json!([])), both(json!([ask(&data, 0), ask(&data, 1)])));
    }

    #[test]
    fn a_scenario_names_its_results_and_comparison() {
        let page =
            html(json!({"lab": lab(), "model": "two", "comparison": "one", "assumed": ["m2:a"]}));
        has(
            &page,
            &[
                "Two vs One",
                "Note.",
                "1 fixed result<",
                "<strong>Delta win</strong>",
                "Charlie vs Delta",
                r#"data-scenario-state="c=one">Remove"#,
                r#"data-path="../forecast""#,
                "All available matches are fixed.",
            ],
        );
    }

    #[test]
    fn an_outlook_has_a_note_under_each_team() {
        let lab: Lab = serde_json::from_value(lab()).expect("a lab");
        let teams = [
            [0.1, 0.2, 0.3, 0.4],
            [0.4, 0.3, 0.2, 0.1],
            [0.25; 4],
            [0.25; 4],
        ];
        let forecast = json!({"teams": teams.map(team)});
        let forecast: Forecast = serde_json::from_value(forecast).expect("a forecast");
        let notes = ["a", "b", "c", "d"].map(|note| format!("note {note}"));
        let page = outlook(&lab, "Early look", &notes, &forecast).expect("an outlook");
        assert_eq!(page.matches("<caption><span>Early look<").count(), 2);
        assert!(!page.contains("Finish distribution"), "{page}");
        let row = page.split("<tr").find(|row| row.contains("note b"));
        assert!(row.expect("a row").contains("title=\"Bravo\""), "{page}");
        assert!(outlook(&lab, "", &notes[1..], &forecast).is_err());
    }

    #[test]
    fn forecasts_of_another_season_are_an_error() {
        let one = json!({"teams": [team([0.0; 4])]});
        let request = json!({"lab": lab(), "model": "one", "forecasts": [one]});
        let request = serde_json::from_value(request).expect("a request");
        assert!(draw(&request).is_err());

        // Short `positions` vector in a precomputed forecast is rejected.
        let mut short_team = team([0.0; 4]);
        short_team["positions"] = json!([1.0, 0.0]);
        let short = json!({"teams": [short_team, team([0.0; 4]), team([0.0; 4]), team([0.0; 4])]});
        let request: Request =
            serde_json::from_value(json!({"lab": lab(), "model": "one", "forecasts": [short]}))
                .expect("a request");
        assert!(draw(&request).is_err());

        // `playoff_places > teams.len()` is rejected by `Lab::check`.
        let mut bad_lab = lab();
        bad_lab["playoff_places"] = json!(5);
        let request: Request = serde_json::from_value(json!({
            "lab": bad_lab,
            "model": "one",
            "forecasts": [{"teams": [team([0.0; 4]), team([0.0; 4]), team([0.0; 4]), team([0.0; 4])]}]
        }))
        .expect("a request");
        assert!(draw(&request).is_err());

        // Fixture pointing to a completed match is rejected.
        let mut bad_lab = lab();
        bad_lab["fixtures"] = json!([{"match": 0, "kickoff": "", "kickoff_utc": ""}]);
        let request: Request =
            serde_json::from_value(json!({"lab": bad_lab, "model": "one"})).expect("a request");
        assert!(draw(&request).is_err());
    }
}
