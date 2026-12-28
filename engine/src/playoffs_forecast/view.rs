//! Turns playoff forecasts into the HTML inside the scenario root.

use std::borrow::Cow;
use std::cmp::Ordering;

use askama::Template;

use crate::forecast::{Forecast, Sides, TeamForecast};
use crate::small_sort::SmallSort;
use crate::web::{Team, bounded, chance, model_path, percent, thousands};

use super::PendingImpact;
use super::lab::{Lab, Model};
use super::scenario::{Assumed, Scenario, selection_value};

#[derive(Template)]
#[template(path = "playoffs_forecast.html")]
pub struct Page<'a> {
    lab: &'a Lab,
    model: &'a Model,
    comparison: Option<&'a Model>,
    /// What an address on this page starts with to reach the default model's.
    up: &'static str,
    simulations: String,
    remaining: usize,
    fixed: usize,
    round_columns: Vec<String>,
    end_columns: Vec<String>,
    rows: Vec<Row<'a>>,
    bracket_rounds: Vec<BracketRound<'a>>,
    impact: Vec<ImpactMatch<'a>>,
    scenario_matches: Vec<ScenarioMatch<'a>>,
    assumptions: Vec<Assumption>,
    reset: String,
}

struct Row<'a> {
    team_index: usize,
    team: &'a Team,
    seed: usize,
    seed_text: String,
    elimination_text: String,
    rounds: Vec<Cow<'static, str>>,
    ends: Vec<EndCell>,
    champion: Cow<'static, str>,
    comparison: Cow<'static, str>,
    out: bool,
    eliminated_round: Option<usize>,
    chance: f64,
}

struct EndCell {
    text: Cow<'static, str>,
    intensity: String,
}

struct BracketRound<'a> {
    label: &'a str,
    slots: Vec<BracketSlot<'a>>,
}

struct BracketSlot<'a> {
    id: &'a str,
    label: &'a str,
    sides: Vec<BracketSide<'a>>,
}

struct BracketSide<'a> {
    source_id: &'a str,
    source_label: String,
    teams: Vec<PositionTeam<'a>>,
}

struct PositionTeam<'a> {
    team: &'a Team,
    seed: usize,
    text: Cow<'static, str>,
    width: String,
    probability: f64,
    out: bool,
}

struct ImpactMatch<'a> {
    label: &'a str,
    fixture: String,
    metrics: Vec<&'a str>,
    outcomes: Vec<ImpactOutcome<'a>>,
    rows: Vec<ImpactRow<'a>>,
}

struct ImpactOutcome<'a> {
    team: &'a Team,
    advance: Cow<'static, str>,
}

struct ImpactRow<'a> {
    team: &'a Team,
    seed_text: String,
    elimination_text: &'static str,
    now: Vec<Cow<'static, str>>,
    cells: Vec<Vec<Cow<'static, str>>>,
    participant: bool,
}

struct ScenarioMatch<'a> {
    id: &'a str,
    label: &'a str,
    fixture: String,
    options: Vec<ScenarioOption<'a>>,
}

struct ScenarioOption<'a> {
    value: String,
    label: &'a str,
}

struct Assumption {
    fixture: String,
    remove: String,
}

impl<'a> Page<'a> {
    pub fn new(
        lab: &'a Lab,
        scenario: &Scenario<'a>,
        forecasts: &[Forecast],
        pending_impact: &[PendingImpact],
        impact_forecasts: &[Forecast],
    ) -> Self {
        let withheld = !lab.warning.is_empty();
        let forecast = (!withheld).then(|| &forecasts[0]);
        let other = (!withheld).then(|| forecasts.get(1)).flatten();
        let recorded = lab.recorded();
        let remaining = recorded
            .iter()
            .filter(|m| m.and_then(|m| m.winner).is_none())
            .count();

        let (round_columns, column_rounds, end_columns) = columns(lab, &recorded);
        let rows = build_rows(lab, &column_rounds, forecast, other);
        let bracket_rounds = build_bracket(lab, scenario, &recorded, forecast);
        let impact = forecast.map_or_else(Vec::new, |base| {
            build_impact(lab, base, &rows, pending_impact, impact_forecasts)
        });
        let (assumptions, scenario_matches) = build_controls(lab, scenario);

        Self {
            lab,
            model: scenario.model,
            comparison: scenario.comparison,
            up: if scenario.model.default { "" } else { "../" },
            simulations: thousands(if withheld { 0 } else { lab.iterations }),
            remaining,
            fixed: scenario.assumed.len(),
            round_columns,
            end_columns,
            rows,
            bracket_rounds,
            impact,
            scenario_matches,
            assumptions,
            reset: scenario.link(&Assumed::new()),
        }
    }

    /// Where a model's page is, from this one.
    fn path<'m>(&self, model: &'m Model) -> Cow<'m, str> {
        model_path(self.model.default, model.default, &model.id)
    }

    fn is_compared(&self, model: &Model) -> bool {
        self.comparison.is_some_and(|c| c.id == model.id)
    }
}

fn columns(
    lab: &Lab,
    recorded: &[Option<crate::forecast::PlayoffMatch>],
) -> (Vec<String>, Vec<usize>, Vec<String>) {
    let mut round_columns = Vec::new();
    let mut column_rounds = Vec::new();
    let mut end_columns = Vec::with_capacity(lab.rounds.len() + 1);
    for (ri, round) in lab.rounds.iter().enumerate() {
        let lower = round.singular.to_lowercase();
        end_columns.push(format!("Out in {lower}"));
        let complete = lab
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.round == ri)
            .all(|(at, _)| recorded[at].and_then(|m| m.winner).is_some());
        if ri > 0 && !complete {
            round_columns.push(format!("Reach {lower}"));
            column_rounds.push(ri);
        }
    }
    // Champion follows Team, so later rounds read outward from it.
    round_columns.reverse();
    column_rounds.reverse();
    if let Some(last) = end_columns.last_mut() {
        *last = "Runner-up".into();
    }
    end_columns.push("Champion".into());
    (round_columns, column_rounds, end_columns)
}

fn build_rows<'a>(
    lab: &'a Lab,
    column_rounds: &[usize],
    forecast: Option<&Forecast>,
    other: Option<&Forecast>,
) -> Vec<Row<'a>> {
    let mut rows: Vec<Row<'a>> = lab
        .qualifiers
        .iter()
        .map(|&qualifier| build_row(lab, qualifier, column_rounds, forecast, other))
        .collect();
    rows.small_sort_by(|a, b| {
        a.out
            .cmp(&b.out)
            .then_with(|| {
                if a.out {
                    b.eliminated_round.cmp(&a.eliminated_round)
                } else {
                    Ordering::Equal
                }
            })
            .then_with(|| {
                if a.out {
                    Ordering::Equal
                } else {
                    b.chance.total_cmp(&a.chance)
                }
            })
            .then_with(|| a.seed.cmp(&b.seed))
    });
    rows
}

fn build_row<'a>(
    lab: &'a Lab,
    qualifier: super::lab::Qualifier,
    column_rounds: &[usize],
    forecast: Option<&Forecast>,
    other: Option<&Forecast>,
) -> Row<'a> {
    let withheld = forecast.is_none();
    let team_index = qualifier.team;
    let recorded_elim = lab.eliminated.iter().find(|e| e.team == team_index);
    let seed_text = lab
        .seed_of(team_index)
        .map_or_else(|| "—".into(), |s| s.to_string());

    let tf = forecast.map(|f| &f.teams[team_index]);
    let settled = tf.and_then(|t| t.settled.as_ref());
    let champ_clinched = settled.is_some_and(|s| s.champion);
    let champ_eliminated = settled.is_some_and(|s| !s.contending);
    let reached = |ri: usize| settled.is_some_and(|s| s.reached.contains(&ri));

    let out = champ_eliminated || recorded_elim.is_some();
    let eliminated_round = settled
        .and_then(|s| s.lost)
        .or_else(|| recorded_elim.and_then(|e| e.round));
    let eliminated = eliminated_round.map_or_else(
        || "Out".into(),
        |ri| format!("Out in {}", lab.rounds[ri].singular.to_lowercase()),
    );
    let elimination_text = if out {
        eliminated.clone()
    } else {
        String::new()
    };

    let rounds = column_rounds
        .iter()
        .map(|&ri| {
            if withheld {
                Cow::Borrowed(if out { "Out" } else { "—" })
            } else if reached(ri) {
                Cow::Borrowed("Through")
            } else if out {
                Cow::Owned(eliminated.clone())
            } else {
                chance(tf.map_or(0.0, |t| t.reach[ri]), false, false)
            }
        })
        .collect();

    let (champion, comparison) = if withheld {
        let text = Cow::Borrowed(if out { "Out" } else { "—" });
        (text.clone(), text)
    } else {
        let champ = chance(
            tf.map_or(0.0, |t| t.champion),
            champ_clinched,
            champ_eliminated,
        );
        let comp = other.map_or(Cow::Borrowed(""), |o| {
            chance(
                o.teams[team_index].champion,
                champ_clinched,
                champ_eliminated,
            )
        });
        (champ, comp)
    };

    let mut ends = Vec::with_capacity(lab.rounds.len() + 1);
    for ri in 0..lab.rounds.len() {
        let prob = tf.map_or(0.0, |t| t.lose[ri]);
        let exact = settled.and_then(|s| s.lost).is_some()
            || champ_clinched
            || (ri + 1 < lab.rounds.len() && reached(ri + 1));
        ends.push(end_cell(prob, exact, withheld, out));
    }
    ends.push(end_cell(
        tf.map_or(0.0, |t| t.champion),
        champ_clinched || champ_eliminated,
        withheld,
        out,
    ));

    Row {
        team_index,
        team: &lab.teams[team_index],
        seed: qualifier.seed,
        seed_text,
        elimination_text,
        rounds,
        ends,
        champion,
        comparison,
        out,
        eliminated_round,
        chance: tf.map_or(0.0, |t| t.champion),
    }
}

fn end_cell(probability: f64, exact: bool, withheld: bool, out: bool) -> EndCell {
    if withheld {
        return EndCell {
            text: if out { "Out".into() } else { "—".into() },
            intensity: String::new(),
        };
    }
    EndCell {
        text: chance(
            probability,
            exact && probability >= 1.0,
            exact && probability <= 0.0,
        ),
        intensity: format!("{:.4}%", probability * 100.0),
    }
}

fn build_bracket<'a>(
    lab: &'a Lab,
    scenario: &Scenario<'a>,
    recorded: &[Option<crate::forecast::PlayoffMatch>],
    forecast: Option<&Forecast>,
) -> Vec<BracketRound<'a>> {
    let mut winners: Vec<Vec<usize>> = vec![vec![]; lab.slots.len()];
    let mut rounds = Vec::new();
    for (ri, round) in lab.rounds.iter().enumerate() {
        let mut column_slots = Vec::new();
        for (at, slot) in lab.slots.iter().enumerate() {
            if slot.round != ri {
                continue;
            }
            let sides: [Vec<usize>; 2] = match slot.sides {
                Sides::Seeds([a, b]) => [
                    lab.seeds.get(a - 1).copied().into_iter().collect(),
                    lab.seeds.get(b - 1).copied().into_iter().collect(),
                ],
                Sides::Winners([a, b]) => [winners[a].clone(), winners[b].clone()],
            };
            let recorded_winner = recorded[at].and_then(|m| m.winner);
            let fixed = recorded_winner.or_else(|| scenario.assumed.get(&at).map(|a| a.winner));
            winners[at] = if let Some(w) = fixed {
                vec![w]
            } else {
                let mut both = Vec::with_capacity(sides[0].len() + sides[1].len());
                both.extend_from_slice(&sides[0]);
                both.extend_from_slice(&sides[1]);
                both
            };
            if ri == 0 || recorded_winner.is_some() {
                continue;
            }
            column_slots.push(build_bracket_slot(lab, at, ri, &sides, forecast));
        }
        if !column_slots.is_empty() {
            rounds.push(BracketRound {
                label: &round.label,
                slots: column_slots,
            });
        }
    }
    rounds.push(build_champion_round(lab, forecast));
    rounds
}

fn build_bracket_slot<'a>(
    lab: &'a Lab,
    at: usize,
    ri: usize,
    sides: &[Vec<usize>; 2],
    forecast: Option<&Forecast>,
) -> BracketSlot<'a> {
    let slot = &lab.slots[at];
    let mut card_sides = Vec::with_capacity(2);
    for (side, ids) in sides.iter().enumerate() {
        let (source_id, source_label) = match slot.sides {
            Sides::Winners(from) => {
                let feeder = &lab.slots[from[side]];
                (feeder.id.as_str(), format!("Winner of {}", feeder.label))
            }
            Sides::Seeds(_) => ("", String::new()),
        };
        let mut teams = Vec::with_capacity(ids.len());
        for &team_index in ids {
            let seed = lab.seed_of(team_index).unwrap_or(0);
            let (probability, text, width, out) = if let Some(f) = forecast {
                let prob = f.slots[at][side][team_index];
                let settled = f.teams[team_index].settled.as_ref();
                let reached = settled.is_some_and(|s| s.reached.contains(&ri));
                let exact = reached && prob >= 1.0;
                let out = settled.is_some_and(|s| !s.contending) && !reached;
                (prob, chance(prob, exact, out), percent(prob), out)
            } else {
                let out = lab.eliminated.iter().any(|e| e.team == team_index);
                let text = if out { "Out".into() } else { "—".into() };
                (0.0, text, String::new(), out)
            };
            teams.push(PositionTeam {
                team: &lab.teams[team_index],
                seed,
                text,
                width,
                probability,
                out,
            });
        }
        sort_position_teams(&mut teams);
        card_sides.push(BracketSide {
            source_id,
            source_label,
            teams,
        });
    }
    BracketSlot {
        id: &slot.id,
        label: &slot.label,
        sides: card_sides,
    }
}

fn build_champion_round<'a>(lab: &'a Lab, forecast: Option<&Forecast>) -> BracketRound<'a> {
    // The card's Champion heading already names the position; the source ID
    // keeps the connector from the Final.
    let final_id = lab.slots.last().map_or("final", |s| s.id.as_str());
    let mut champion_teams = Vec::new();
    for (idx, &team_index) in lab.seeds.iter().enumerate() {
        let seed = idx + 1;
        if seed > lab.slots.len() + 1 {
            continue;
        }
        let recorded_out = lab.eliminated.iter().any(|e| e.team == team_index);
        let settled_out = forecast
            .and_then(|f| f.teams[team_index].settled.as_ref())
            .is_some_and(|s| !s.contending);
        if settled_out || recorded_out {
            continue;
        }
        let (probability, text, width) = if let Some(f) = forecast {
            let tf = &f.teams[team_index];
            let clinched = tf.settled.as_ref().is_some_and(|s| s.champion);
            (
                tf.champion,
                chance(tf.champion, clinched, false),
                percent(tf.champion),
            )
        } else {
            (0.0, "—".into(), String::new())
        };
        champion_teams.push(PositionTeam {
            team: &lab.teams[team_index],
            seed,
            text,
            width,
            probability,
            out: false,
        });
    }
    sort_position_teams(&mut champion_teams);
    BracketRound {
        label: "Champion",
        slots: vec![BracketSlot {
            id: "champion",
            label: "Champion",
            sides: vec![BracketSide {
                source_id: final_id,
                source_label: String::new(),
                teams: champion_teams,
            }],
        }],
    }
}

fn sort_position_teams(teams: &mut [PositionTeam<'_>]) {
    teams.small_sort_by(|a, b| {
        a.out
            .cmp(&b.out)
            .then_with(|| b.probability.total_cmp(&a.probability))
            .then_with(|| a.seed.cmp(&b.seed))
    });
}

fn build_impact<'a>(
    lab: &'a Lab,
    base: &Forecast,
    rows: &[Row<'a>],
    pending: &[PendingImpact],
    impact_forecasts: &[Forecast],
) -> Vec<ImpactMatch<'a>> {
    if pending.is_empty() || impact_forecasts.len() != pending.len() * 2 {
        return Vec::new();
    }
    let mut views = Vec::with_capacity(pending.len());
    for (idx, item) in pending.iter().enumerate() {
        let slot = &lab.slots[item.slot];
        let fixture = format!(
            "{} vs {}",
            lab.teams[item.sides[0]].name, lab.teams[item.sides[1]].name
        );
        // The winner reaches the next round for certain, so only rounds beyond
        // it still carry a chance worth comparing, then the title itself.
        let reached_rounds: Vec<usize> = ((item.round + 2)..lab.rounds.len()).collect();
        let mut metrics: Vec<&'a str> = reached_rounds
            .iter()
            .map(|&ri| lab.rounds[ri].singular.as_str())
            .collect();
        metrics.push("Champion");

        let texts = |tf: &TeamForecast| -> Vec<Cow<'static, str>> {
            let settled = tf.settled.as_ref();
            if settled.is_some_and(|s| !s.contending) {
                return vec![Cow::Borrowed("Out"); metrics.len()];
            }
            let mut out = Vec::with_capacity(metrics.len());
            for &ri in &reached_rounds {
                out.push(chance(
                    tf.reach[ri],
                    settled.is_some_and(|s| s.reached.contains(&ri)),
                    false,
                ));
            }
            out.push(chance(
                tf.champion,
                settled.is_some_and(|s| s.champion),
                false,
            ));
            out
        };

        let cond = [&impact_forecasts[idx * 2], &impact_forecasts[idx * 2 + 1]];
        let outcomes = item
            .sides
            .iter()
            .map(|&side_team| {
                let advance = base.teams[side_team].reach[item.round + 1];
                ImpactOutcome {
                    team: &lab.teams[side_team],
                    advance: bounded(advance),
                }
            })
            .collect();

        let impact_rows = rows
            .iter()
            .filter(|r| !r.out)
            .map(|row| ImpactRow {
                team: row.team,
                seed_text: row.seed_text.clone(),
                elimination_text: "",
                now: texts(&base.teams[row.team_index]),
                cells: cond
                    .iter()
                    .map(|c| texts(&c.teams[row.team_index]))
                    .collect(),
                participant: row.team_index == item.sides[0] || row.team_index == item.sides[1],
            })
            .collect();

        views.push(ImpactMatch {
            label: &slot.label,
            fixture,
            metrics,
            outcomes,
            rows: impact_rows,
        });
    }
    views
}

fn build_controls<'a>(
    lab: &'a Lab,
    scenario: &Scenario<'a>,
) -> (Vec<Assumption>, Vec<ScenarioMatch<'a>>) {
    let mut assumptions = Vec::new();
    let mut scenario_matches = Vec::new();
    for (at, slot) in lab.slots.iter().enumerate() {
        let Some(current) = scenario.eligible[at] else {
            continue;
        };
        if let Some(fixed) = scenario.assumed.get(&at) {
            assumptions.push(Assumption {
                fixture: format!(
                    "{}: {} {}",
                    slot.label,
                    lab.teams[fixed.winner].name,
                    if slot.round + 1 == lab.rounds.len() {
                        "wins"
                    } else {
                        "advances"
                    },
                ),
                remove: scenario.without(at),
            });
            continue;
        }
        let fixture = format!(
            "{} vs {}",
            lab.teams[current.home].name, lab.teams[current.away].name
        );
        let options = [current.home, current.away]
            .into_iter()
            .map(|winner| ScenarioOption {
                value: selection_value(lab, at, winner, current.home, current.away),
                label: &lab.teams[winner].name,
            })
            .collect();
        scenario_matches.push(ScenarioMatch {
            id: &slot.id,
            label: &slot.label,
            fixture,
            options,
        });
    }
    (assumptions, scenario_matches)
}
