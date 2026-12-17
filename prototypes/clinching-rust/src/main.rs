//! THROWAWAY PROTOTYPE. See README.md for the question and how to run it.

mod brute;
mod cubes;
mod group;
mod search;

use rayon::prelude::*;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::time::Instant;

#[derive(Deserialize)]
pub struct GoAnswer {
    team: usize,
    top_k: usize,
    state: String,
    limited: bool,
    certified: usize,
    unresolved: usize,
    clauses: Vec<Vec<u8>>,
    tracks_elimination: bool,
    already_eliminated: bool,
    elimination: Vec<Vec<u8>>,
}

#[derive(Deserialize)]
pub struct Cutoff {
    name: String,
    teams: Vec<String>,
    games: Vec<search::Game>,
    answers: Vec<GoAnswer>,
    go_team_ms: Vec<f64>,
}

fn set(cubes: &[Vec<u8>]) -> BTreeSet<&Vec<u8>> {
    cubes.iter().collect()
}

/// Whether one of `wide` allows everything `narrow` does.
fn covered(narrow: &[u8], wide: &[Vec<u8>]) -> bool {
    wide.iter()
        .any(|w| w.iter().zip(narrow).all(|(w, n)| w & n == *n))
}

fn compare(go: &GoAnswer, rust: &search::Answer) -> Result<(), String> {
    if go.limited {
        // Go ran out of time. What it did prove must still be in our answer.
        let ok = rust.already_eliminated == go.already_eliminated
            && go.clauses.iter().all(|c| covered(c, &rust.clauses))
            && go.elimination.iter().all(|c| covered(c, &rust.elimination));
        return if ok {
            Ok(())
        } else {
            Err("a scenario Go proved is missing".into())
        };
    }
    let same = go.state == rust.state
        && go.certified == rust.certified
        && go.unresolved == rust.unresolved
        && go.already_eliminated == rust.already_eliminated
        && set(&go.clauses) == set(&rust.clauses)
        && set(&go.elimination) == set(&rust.elimination);
    if same {
        return Ok(());
    }
    Err(format!(
        "go {} certified {} unresolved {} clauses {} out {} {}; rust {} {} {} {} {} {}",
        go.state,
        go.certified,
        go.unresolved,
        go.clauses.len(),
        go.already_eliminated,
        go.elimination.len(),
        rust.state,
        rust.certified,
        rust.unresolved,
        rust.clauses.len(),
        rust.already_eliminated,
        rust.elimination.len()
    ))
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--brute") {
        return brute::run(&std::env::args().nth(2).expect("data file"));
    }
    let mut bad = 0;
    for path in std::env::args().skip(1) {
        let cutoffs: Vec<Cutoff> =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read data"))
                .expect("parse data");
        println!("\n{path}");
        println!(
            "{:<22}{:>5}{:>6}{:>12}{:>6}{:>11}{:>11}{:>11}{:>10}{:>9}{:>10}{:>7}",
            "cutoff",
            "left",
            "slate",
            "go ms*",
            "cut",
            "rust ms",
            "slowest",
            "parallel",
            "nodes",
            "search",
            "scenarios",
            "wrong"
        );
        let (mut exact, mut partial) = (0, 0);
        for c in &cutoffs {
            let left = c.games.iter().filter(|g| g.result < 0).count();
            let slate = c.games.iter().filter(|g| g.slate >= 0).count();
            let run = |a: &GoAnswer| search::team(&c.games, a.team, a.top_k, a.tracks_elimination);
            let (mut total, mut slowest) = (0.0, 0.0f64);
            let mut work = search::Work::default();
            let (mut wrong, mut scenarios) = (0, 0);
            for a in &c.answers {
                let started = Instant::now();
                let (answer, w) = run(a);
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                total += ms;
                slowest = slowest.max(ms);
                work.nodes += w.nodes;
                work.asked += w.asked;
                work.searched += w.searched;
                scenarios += answer.clauses.len() + answer.elimination.len();
                if a.limited {
                    partial += 1
                } else {
                    exact += 1
                }
                if let Err(why) = compare(a, &answer) {
                    wrong += 1;
                    if bad + wrong <= 12 {
                        println!(
                            "  WRONG {} {} top {}: {why}",
                            c.name, c.teams[a.team], a.top_k
                        );
                    }
                }
            }
            let started = Instant::now();
            let all: Vec<_> = c.answers.par_iter().map(run).collect();
            let parallel = started.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(all.len(), c.answers.len());
            bad += wrong;
            let limited = c.answers.iter().filter(|a| a.limited).count();
            println!(
                "{:<22}{left:>5}{slate:>6}{:>12.0}{limited:>6}{total:>11.2}{slowest:>11.2}{parallel:>11.2}{:>10}{:>9}{scenarios:>10}{wrong:>7}",
                c.name,
                c.go_team_ms.iter().sum::<f64>(),
                work.nodes,
                work.searched
            );
        }
        println!("{exact} answers compared in full, {partial} where Go ran out of time");
    }
    println!(
        "\n* Go's time is the sum over teams, run several at once for checking; use the README's command for a fair timing."
    );
    println!("{bad} wrong");
    std::process::exit(i32::from(bad > 0));
}
