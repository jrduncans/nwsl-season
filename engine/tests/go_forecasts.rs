//! The engine's chances agree with the Go simulation it replaced. The two draw
//! different random numbers, so they differ a little, but only as much as
//! chance allows.

mod common;

use std::collections::HashMap;

use common::forecasts::{Case, cases};
use common::on_all_cores;
use nwsl_engine::clinching::Played;
use nwsl_engine::forecast::{Forecast, forecast};

const RUNS: u32 = 1_000_000;

/// Pairs of chances that should agree, each with what it is.
fn pairs(case: &Case, engine: &Forecast) -> Vec<(String, f64, f64)> {
    let mut pairs = vec![];
    let mut add = |what: String, go: f64, engine: f64| pairs.push((what, go, engine));
    assert_eq!(case.teams.len(), engine.teams.len());
    for (t, (go, engine)) in case.teams.iter().zip(&engine.teams).enumerate() {
        for points in 0..=120 {
            let found = engine.points.iter().find(|p| p.points == points);
            let chance = found.map_or(0.0, |p| p.chance);
            let known = go.points.get(&points).copied().unwrap_or_default();
            add(format!("team {t}: {points} points"), known, chance);
        }
        let lists = [
            ("place", &go.positions, &engine.positions),
            ("reach", &go.reach, &engine.reach),
            ("lose", &go.lose, &engine.lose),
        ];
        for (what, go, engine) in lists {
            assert_eq!(go.len(), engine.len());
            for (at, (&go, &engine)) in go.iter().zip(engine).enumerate() {
                add(format!("team {t}: {what} {at}"), go, engine);
            }
        }
        add(format!("team {t}: miss"), go.miss, engine.miss);
        add(format!("team {t}: champion"), go.champion, engine.champion);
    }
    assert_eq!(case.slots.len(), engine.slots.len());
    for (s, (go, engine)) in case.slots.iter().zip(&engine.slots).enumerate() {
        for side in 0..2 {
            for (t, (&go, &engine)) in go[side].iter().zip(&engine[side]).enumerate() {
                add(format!("slot {s}, side {side}: team {t}"), go, engine);
            }
        }
    }
    let mut seedings: HashMap<_, [f64; 2]> = HashMap::new();
    for s in &case.seedings {
        seedings
            .entry((s.team, s.seed, s.opponent, s.own.clone()))
            .or_default()[0] = s.chance;
    }
    for s in &engine.seedings {
        let letter = |played: &Played| match played {
            Played::HomeWin => 'h',
            Played::Draw => 'd',
            Played::AwayWin => 'a',
        };
        let own = s.own.iter().map(letter).collect();
        seedings
            .entry((s.team, s.seed, s.opponent, own))
            .or_default()[1] = s.chance;
    }
    for (what, [go, engine]) in seedings {
        add(format!("finish {what:?}"), go, engine);
    }
    pairs
}

/// Checks a case, and returns how many chances it compared.
fn check(case: &Case) -> u32 {
    let mut request = case.request.clone();
    request.iterations = RUNS as usize;
    let engine = forecast(&request).unwrap();
    let mut compared = 0u32;
    let mut squares = 0.0;
    for (what, go, engine) in pairs(case, &engine) {
        // The chances of both, taken together, say how far apart two samples
        // of these sizes usually are.
        let (n, m) = (f64::from(case.runs), f64::from(RUNS));
        let pooled = (go * n + engine * m) / (n + m);
        let usual = (pooled * (1.0 - pooled) * (1.0 / n + 1.0 / m)).sqrt();
        if usual == 0.0 {
            assert!(
                (go - engine).abs() < 1e-6,
                "{}: {what}: {go}, {engine}",
                case.name
            );
            continue;
        }
        let apart = (go - engine) / usual;
        assert!(
            apart.abs() < 5.5,
            "{}: {what}: {go} in Go, {engine} here, {apart:.1} times the usual difference",
            case.name
        );
        // Rarer ones are too uneven to average.
        if pooled > 1e-4 {
            compared += 1;
            squares += apart * apart;
        }
    }
    // A small difference everywhere would pass the check above, but pushes
    // this average above 1. In the playoffs alone the few chances are nearly
    // all the same seven matches, so one unlucky match moves it too.
    let average = squares / f64::from(compared.max(1));
    println!("{}: {compared} chances, average {average:.2}", case.name);
    assert!(
        average < 1.25 || compared < 200,
        "{}: average {average:.2}",
        case.name
    );
    compared
}

#[test]
fn same_chances_as_the_go_simulation() {
    let compared: u32 = on_all_cores(&cases(), check).into_iter().sum();
    assert!(compared > 5_000, "{compared}");
}
