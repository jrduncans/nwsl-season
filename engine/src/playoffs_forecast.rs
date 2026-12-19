//! Playoffs Forecast Lab, drawn as HTML.
//!
//! The server draws its pages with this, and a visitor's browser draws
//! scenarios with it, so the view has one copy. [`lab`] is what both start
//! from: one season's playoff data file, which the server publishes.
//! [`scenario`] reads a visitor's choices, and [`view`] turns forecasts into
//! the HTML on the page. The templates are in `engine/templates`.

mod lab;
mod scenario;
mod view;

use std::borrow::Cow;

use askama::Template;
use serde::Deserialize;

pub use lab::Lab;

use crate::forecast::{Forecast, forecast};
use crate::web::{Answer, ScenarioError};
use scenario::{AssumedWinner, Scenario};

/// One precomputed conditional forecast for the By match view, keyed by slot
/// and assumed winner IDs so callers do not rely on positional ordering.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ConditionalForecast {
    pub slot: String,
    pub winner: String,
    pub forecast: Forecast,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub lab: Lab,
    /// The page's model.
    pub model: String,
    /// The model to compare it with. Empty for none.
    #[serde(default)]
    pub comparison: String,
    /// Assumed playoff winners, as a scenario link has them:
    /// `{slot-id}:{winner-id}:{team-a}:{team-b}`.
    #[serde(default)]
    pub assumed: Vec<String>,
    /// The model's forecast of this scenario, then the comparison's, from a
    /// caller that has them already. Empty to calculate them.
    #[serde(default)]
    pub forecasts: Vec<Forecast>,
    /// Conditional forecasts for the By match view, keyed by slot and winner
    /// IDs, from a caller that has them already. Empty to calculate them.
    #[serde(default)]
    pub impact: Vec<ConditionalForecast>,
    /// Omit the By match view even when eligible matches exist (for example,
    /// when a server's conditional runs failed and degraded the page).
    #[serde(default)]
    pub omit_impact: bool,
}

/// One unplayed, unassumed non-final match with known participants, whose two
/// possible winners feed the By match view.
#[derive(Clone, Copy, Debug)]
pub struct PendingImpact {
    pub slot: usize,
    pub round: usize,
    pub home: usize,
    pub away: usize,
    /// Participants ordered better seed first.
    pub sides: [usize; 2],
}

/// Draws a playoff scenario, or the page without one.
pub fn draw(request: &Request) -> Result<Answer, String> {
    let lab = &request.lab;
    lab.check()?;
    let scenario = match Scenario::read(request) {
        Ok(scenario) => scenario,
        Err(ScenarioError::Refused(refusal)) => return Ok(Answer::Refused(refusal)),
        Err(ScenarioError::Invalid(err)) => return Err(err),
    };
    if !lab.warning.is_empty() {
        let page = view::Page::new(lab, &scenario, &[], &[], &[]);
        return page.render().map(Answer::Html).map_err(|e| e.to_string());
    }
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
            && f.slots.len() == lab.slots.len()
            && f.slots
                .iter()
                .all(|s| s[0].len() == lab.teams.len() && s[1].len() == lab.teams.len())
            && f.teams.iter().all(|t| {
                t.reach.len() == lab.rounds.len()
                    && t.lose.len() == lab.rounds.len()
                    && t.settled
                        .as_ref()
                        .and_then(|s| s.lost)
                        .is_none_or(|r| r < lab.rounds.len())
            })
    };
    if forecasts.len() != models.len() || !forecasts.iter().all(fits) {
        return Err("the forecasts aren't of this playoff scenario".into());
    }
    let pending = if request.omit_impact {
        Vec::new()
    } else {
        pending_impact(lab, &scenario)
    };
    let mut calculated_impact: Vec<Forecast> = Vec::new();
    let impact_refs: Vec<&Forecast> = if pending.is_empty() {
        Vec::new()
    } else if request.impact.is_empty() {
        calculated_impact.reserve(pending.len() * 2);
        for item in &pending {
            for winner in item.sides {
                let mut next = scenario.assumed.clone();
                next.insert(
                    item.slot,
                    AssumedWinner {
                        home: item.home,
                        away: item.away,
                        winner,
                    },
                );
                calculated_impact.push(forecast(&lab.question(scenario.model, &next))?);
            }
        }
        calculated_impact.iter().collect()
    } else {
        if request.impact.len() != pending.len() * 2
            || !request.impact.iter().all(|c| fits(&c.forecast))
        {
            return Err("the conditional forecasts aren't of this playoff scenario".into());
        }
        let mut matched = Vec::with_capacity(pending.len() * 2);
        for item in &pending {
            let slot_id = &lab.slots[item.slot].id;
            for winner in item.sides {
                let winner_id = &lab.teams[winner].id;
                let entry = request
                    .impact
                    .iter()
                    .find(|c| c.slot == *slot_id && c.winner == *winner_id)
                    .ok_or("the conditional forecasts aren't of this playoff scenario")?;
                matched.push(&entry.forecast);
            }
        }
        matched
    };
    let page = view::Page::new(lab, &scenario, &forecasts, &pending, &impact_refs);
    page.render().map(Answer::Html).map_err(|e| e.to_string())
}

fn pending_impact(lab: &Lab, scenario: &Scenario<'_>) -> Vec<PendingImpact> {
    let last_round = lab.rounds.len().saturating_sub(1);
    let mut matches = Vec::new();
    for (ri, _) in lab.rounds.iter().enumerate() {
        if ri == last_round {
            // Winning the final is winning the title, so the result adds
            // nothing the table does not already say.
            continue;
        }
        for (at, slot) in lab.slots.iter().enumerate() {
            if slot.round != ri || scenario.assumed.contains_key(&at) {
                continue;
            }
            let Some(current) = scenario.eligible[at] else {
                continue;
            };
            let mut sides = [current.home, current.away];
            if lab.seed_of(sides[0]) > lab.seed_of(sides[1]) {
                sides.swap(0, 1);
            }
            matches.push(PendingImpact {
                slot: at,
                round: ri,
                home: current.home,
                away: current.away,
                sides,
            });
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Four-team bracket (semifinals + final) with two models.
    fn lab() -> Value {
        let team = |id: &str, name: &str, code: &str| json!({"id": id, "name": name, "code": code, "logo": ""});
        // Stronger team wins 70% at home, 60% away.
        let advance = vec![
            vec![0.0, 0.7, 0.8, 0.9],
            vec![0.4, 0.0, 0.7, 0.8],
            vec![0.3, 0.4, 0.0, 0.7],
            vec![0.2, 0.3, 0.4, 0.0],
        ];
        json!({
            "season": "2026",
            "iterations": 200,
            "playoff_places": 4,
            "teams": [
                team("t1", "Alpha FC", "ALP"),
                team("t2", "Bravo SC", "BRV"),
                team("t3", "Charlie United", "CHA"),
                team("t4", "Delta Wave", "DEL"),
            ],
            "qualifiers": [
                {"team": 0, "seed": 1},
                {"team": 1, "seed": 2},
                {"team": 2, "seed": 3},
                {"team": 3, "seed": 4},
            ],
            "rounds": [
                {"id": "semifinals", "label": "Semifinals", "singular": "Semifinal"},
                {"id": "final", "label": "Final", "singular": "Final"},
            ],
            "slots": [
                {"id": "semifinal-1", "label": "Semifinal 1", "round": 0, "sides": {"seeds": [1, 4]}},
                {"id": "semifinal-2", "label": "Semifinal 2", "round": 0, "sides": {"seeds": [2, 3]}},
                {"id": "final", "label": "Final", "round": 1, "sides": {"winners": [0, 1]}},
            ],
            "seeds": [0, 1, 2, 3],
            "models": [
                {"id": "one", "name": "One", "description": "First model.", "default": true, "seed": 1, "advance": advance},
                {"id": "two", "name": "Two", "description": "Second model.", "seed": 2, "advance": advance},
            ],
        })
    }

    fn draw_value(request: Value) -> Answer {
        let request: Request = serde_json::from_value(request).expect("valid request");
        draw(&request).expect("drawn answer")
    }

    fn html(request: Value) -> String {
        match draw_value(request) {
            Answer::Html(html) => html,
            Answer::Refused(why) => panic!("refused: {why}"),
        }
    }

    #[test]
    fn baseline_scenario_and_comparison_render_expected_sections() {
        let page = html(json!({
            "lab": lab(),
            "model": "one",
            "comparison": "two",
            "assumed": ["semifinal-1:t4:t1:t4"],
        }));
        for wanted in [
            "2026 playoffs · One",
            "Two · Champion",
            "Semifinal 1: Delta Wave advances",
            "Out in semifinal",
            "Through",
            r#"data-scenario-state="c=two">Remove"#,
            r#"data-scenario-state="c=two">Reset scenario"#,
            "Semifinal 2",
            r#"value="semifinal-2:t2:t2:t3""#,
            "playoff-impact",
        ] {
            assert!(page.contains(wanted), "missing {wanted:?} in {page}");
        }
        // Semifinal 1 is assumed, so only Semifinal 2 has an impact table.
        assert_eq!(page.matches("class=\"playoff-impact\"").count(), 1);
    }

    #[test]
    fn withheld_forecast_omits_percentages_and_refuses_assumptions() {
        let mut withheld = lab();
        withheld["warning"] = json!("Championship odds are withheld.");
        withheld["eliminated"] = json!([{"team": 3, "round": 0}]);
        let page = html(json!({"lab": withheld, "model": "one"}));
        assert!(page.contains("Championship odds are withheld."));
        assert!(page.contains("Out in semifinal"));
        assert!(page.contains("—"));
        assert!(!page.contains("playoff-impact"));
        assert!(!page.contains("0.0%"));
        assert!(page.contains("<dd>0</dd>"));

        let refused = draw_value(json!({
            "lab": withheld,
            "model": "one",
            "assumed": ["semifinal-1:t1:t1:t4"],
        }));
        match refused {
            Answer::Refused(msg) => assert!(msg.contains("out of date"), "got {msg:?}"),
            Answer::Html(_) => panic!("expected refusal on withheld page"),
        }
    }

    #[test]
    fn option_values_sort_participant_ids() {
        let mut custom = lab();
        // Give seed 1 an ID that sorts after seed 4.
        custom["teams"][0]["id"] = json!("zzz");
        custom["teams"][3]["id"] = json!("aaa");
        let page = html(json!({"lab": custom, "model": "one"}));
        assert!(
            page.contains(r#"value="semifinal-1:zzz:aaa:zzz""#),
            "expected sorted participants in option value: {page}"
        );
    }

    #[test]
    fn syntax_errors_precede_staleness() {
        match draw_value(json!({
            "lab": lab(),
            "model": "one",
            "assumed": ["semifinal-1:t1:t1:t2", "bad"],
        })) {
            Answer::Refused(msg) => assert_eq!(msg, r#"invalid playoff selection "bad""#),
            Answer::Html(_) => panic!("expected refusal"),
        }
    }

    /// Eight-team bracket (quarterfinals, semifinals, final) with one model.
    fn eight_team_lab(iterations: usize, matches: &[Value], model: &Value) -> Value {
        json!({
            "season": "2026",
            "iterations": iterations,
            "playoff_places": 8,
            "teams": (1..=8).map(|i| json!({
                "id": format!("t{i}"), "name": format!("Team {i}"), "code": format!("T{i}"), "logo": ""
            })).collect::<Vec<_>>(),
            "qualifiers": (1..=8).map(|i| json!({"team": i - 1, "seed": i})).collect::<Vec<_>>(),
            "rounds": [
                {"id": "quarterfinals", "label": "Quarterfinals", "singular": "Quarterfinal"},
                {"id": "semifinals", "label": "Semifinals", "singular": "Semifinal"},
                {"id": "final", "label": "Final", "singular": "Final"},
            ],
            "slots": [
                {"id": "quarterfinal-1", "label": "Quarterfinal 1", "round": 0, "sides": {"seeds": [1, 8]}},
                {"id": "quarterfinal-2", "label": "Quarterfinal 2", "round": 0, "sides": {"seeds": [4, 5]}},
                {"id": "quarterfinal-3", "label": "Quarterfinal 3", "round": 0, "sides": {"seeds": [2, 7]}},
                {"id": "quarterfinal-4", "label": "Quarterfinal 4", "round": 0, "sides": {"seeds": [3, 6]}},
                {"id": "semifinal-1", "label": "Semifinal 1", "round": 1, "sides": {"winners": [0, 1]}},
                {"id": "semifinal-2", "label": "Semifinal 2", "round": 1, "sides": {"winners": [2, 3]}},
                {"id": "final", "label": "Final", "round": 2, "sides": {"winners": [4, 5]}},
            ],
            "seeds": [0, 1, 2, 3, 4, 5, 6, 7],
            "matches": matches,
            "models": [model],
        })
    }

    #[test]
    fn rows_sort_and_bound_unproven_extremes() {
        let eight = eight_team_lab(
            100,
            &[],
            &json!({"id": "one", "name": "One", "description": "", "default": true}),
        );
        let team_forecast = |seed: usize| {
            let (champ, settled) = match seed {
                1 => (
                    1.0,
                    json!({"champion": false, "contending": true, "reached": [0]}),
                ),
                7 => (
                    0.0,
                    json!({"champion": false, "contending": false, "reached": [0], "lost": 0}),
                ),
                8 => (
                    0.0,
                    json!({"champion": false, "contending": false, "reached": [0, 1], "lost": 1}),
                ),
                _ => (
                    0.2,
                    json!({"champion": false, "contending": true, "reached": [0]}),
                ),
            };
            json!({
                "expected_points": 0.0, "points_range": [0, 0], "points": [],
                "expected_position": 1.0, "position_range": [1, 1], "positions": vec![0.0; 8],
                "shield": 0.0, "top_four": 0.0, "playoffs": 0.0,
                "reach": [1.0, 1.0, 0.0], "lose": [0.0, 0.0, 0.0], "miss": 0.0,
                "champion": champ, "settled": settled,
            })
        };
        let forecast = json!({
            "teams": (1..=8).map(team_forecast).collect::<Vec<_>>(),
            "slots": vec![[vec![0.0; 8], vec![0.0; 8]]; 7],
        });
        let page = html(json!({
            "lab": eight,
            "model": "one",
            "forecasts": [forecast],
            "omit_impact": true,
        }));
        let table = page
            .split("<tbody>")
            .nth(1)
            .and_then(|s| s.split("</tbody>").next())
            .expect("table body");
        let rows: Vec<&str> = table.split("<tr").skip(1).collect();
        assert_eq!(rows.len(), 8);
        // Unproven 100% championship and semifinal reach render as >99.9%.
        assert!(rows[0].contains("Team 1"), "row 0: {}", rows[0]);
        assert!(rows[0].contains("<strong>&#62;99.9%</strong>"));
        assert!(rows[0].contains("&#62;99.9%"));
        // Seed 8 (out in semifinal) sorts ahead of seed 7 (out in quarterfinal).
        assert!(rows[6].contains("Team 8"), "row 6: {}", rows[6]);
        assert!(rows[6].contains("Out in semifinal"));
        assert!(rows[6].contains("Through"));
        assert!(rows[7].contains("Team 7"), "row 7: {}", rows[7]);
        assert!(rows[7].contains("Out in quarterfinal"));
    }

    #[test]
    fn bracket_position_lists_conserve_probability_across_steps() {
        let advance: Vec<Vec<f64>> = (0..8)
            .map(|h| (0..8).map(|a| if h < a { 0.65 } else { 0.45 }).collect())
            .collect();
        let pairs: [(usize, usize, usize); 7] = [
            (0, 0, 7),
            (1, 3, 4),
            (2, 1, 6),
            (3, 2, 5),
            (4, 0, 3),
            (5, 1, 2),
            (6, 0, 1),
        ];
        for step in 0..=pairs.len() {
            let matches: Vec<Value> = pairs[..step]
                .iter()
                .map(|&(slot, home, away)| {
                    json!({"slot": slot, "home": home, "away": away, "winner": home})
                })
                .collect();
            let lab_val = eight_team_lab(
                200,
                &matches,
                &json!({"id": "one", "name": "One", "description": "", "default": true, "seed": 7, "advance": advance}),
            );
            let lab: Lab = serde_json::from_value(lab_val.clone()).expect("lab");
            let f = forecast(&lab.question(&lab.models[0], &scenario::Assumed::new()))
                .expect("forecast");
            for slot in &f.slots {
                for side in slot {
                    let sum: f64 = side.iter().sum();
                    assert!((sum - 1.0).abs() < 1e-10, "step {step} side sum = {sum}");
                }
            }
            let page = html(json!({"lab": lab_val, "model": "one", "omit_impact": true}));
            let champion_card = page
                .split(r#"data-bracket-node="champion""#)
                .nth(1)
                .expect("champion card");
            assert_eq!(
                champion_card.matches("<li").count(),
                8 - step,
                "step {step} contenders"
            );
            if step == 7 {
                assert_eq!(page.matches("data-bracket-round").count(), 1);
                assert!(champion_card.contains(">100%<"));
            }
        }
    }

    #[test]
    fn assumed_winner_leaves_unrelated_quarterfinals_unchanged() {
        let advance: Vec<Vec<f64>> = (0..8)
            .map(|h| (0..8).map(|a| if h < a { 0.65 } else { 0.45 }).collect())
            .collect();
        let lab_val = eight_team_lab(
            50_000,
            &[],
            &json!({"id": "one", "name": "One", "description": "", "default": true, "seed": 42, "advance": advance}),
        );
        let lab: Lab = serde_json::from_value(lab_val).expect("lab");
        let baseline = forecast(&lab.question(&lab.models[0], &scenario::Assumed::new()))
            .expect("baseline forecast");
        let mut assumed = scenario::Assumed::new();
        assumed.insert(
            0,
            AssumedWinner {
                home: 0,
                away: 7,
                winner: 7,
            },
        );
        let scenario =
            forecast(&lab.question(&lab.models[0], &assumed)).expect("scenario forecast");
        // Quarterfinals 2, 3, 4 (teams 1..=6) keep identical semifinal reach,
        // and the opposite bracket half (teams 1, 2, 5, 6 -> semifinal 2) keeps
        // identical final reach because every slot draws from the same stream.
        for team in 1..=6 {
            assert_eq!(
                baseline.teams[team].reach[1].to_bits(),
                scenario.teams[team].reach[1].to_bits(),
                "team {team} semifinal reach shifted"
            );
        }
        for team in [1, 2, 5, 6] {
            assert_eq!(
                baseline.teams[team].reach[2].to_bits(),
                scenario.teams[team].reach[2].to_bits(),
                "team {team} final reach shifted"
            );
        }
    }

    #[test]
    fn rejects_invalid_precomputed_forecasts_and_counts_remaining_slots() {
        let mut bad_lab = lab();
        bad_lab["matches"] = json!([
            {"slot": 0, "home": 0, "away": 3, "winner": 0},
            {"slot": 0, "home": 0, "away": 3, "winner": 0}
        ]);
        let req: Request =
            serde_json::from_value(json!({"lab": bad_lab, "model": "one"})).expect("request");
        assert!(draw(&req).is_err());

        // With 1 of 3 slots decided, Matches left should be 2.
        let mut one_played = lab();
        one_played["matches"] = json!([{"slot": 0, "home": 0, "away": 3, "winner": 0}]);
        let page = html(json!({
            "lab": one_played,
            "model": "one",
        }));
        assert!(page.contains("<dt>Matches left</dt><dd>2</dd>"), "{page}");

        // Precomputed forecast with short slot side vector is rejected.
        let bad_fc = json!({
            "teams": (0..4).map(|_| json!({
                "expected_points": 0.0, "points_range": [0, 0], "points": [],
                "expected_position": 1.0, "position_range": [1, 1], "positions": [1.0, 0.0, 0.0, 0.0],
                "shield": 0.0, "top_four": 1.0, "playoffs": 1.0,
                "reach": [1.0, 0.5], "lose": [0.5, 0.5], "miss": 0.0, "champion": 0.25,
            })).collect::<Vec<_>>(),
            "slots": [[[1.0], [1.0]], [[1.0], [1.0]], [[1.0], [1.0]]],
        });
        let req: Request = serde_json::from_value(json!({
            "lab": lab(),
            "model": "one",
            "forecasts": [bad_fc],
        }))
        .expect("request");
        assert!(draw(&req).is_err());
    }
}
