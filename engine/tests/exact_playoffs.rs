//! The playoffs' chances agree with working them out, which a fixed bracket
//! allows: the chance of every pairing follows from the rounds before it.

mod common;

use common::forecasts::cases;
use common::on_all_cores;
use nwsl_engine::forecast::{Request, Sides, forecast};

const RUNS: u32 = 1_000_000;

/// Each team's chance to win each slot, with nothing known but the seeds.
fn winners(request: &Request) -> Vec<Vec<f64>> {
    let bracket = request.bracket.as_ref().unwrap();
    let seeds = &bracket.progress.as_ref().unwrap().seeds;
    let seed_of = |team: usize| seeds.iter().position(|&t| t == team);
    let mut won: Vec<Vec<f64>> = vec![];
    for (at, slot) in bracket.slots.iter().enumerate() {
        let sides = match slot.sides {
            Sides::Seeds(pair) => pair.map(|seed| {
                let mut sure = vec![0.0; request.teams];
                sure[seeds[seed - 1]] = 1.0;
                sure
            }),
            Sides::Winners(from) => from.map(|s| won[s].clone()),
        };
        let mut wins = vec![0.0; request.teams];
        for (a, a_there) in sides[0].iter().enumerate() {
            for (b, b_there) in sides[1].iter().enumerate() {
                let both = a_there * b_there;
                if both == 0.0 {
                    continue;
                }
                let (home, away) = if seed_of(a) < seed_of(b) {
                    (a, b)
                } else {
                    (b, a)
                };
                let at_home = bracket.advance[home][away];
                let home_wins = if at + 1 == bracket.slots.len() {
                    f64::midpoint(at_home, 1.0 - bracket.advance[away][home])
                } else {
                    at_home
                };
                wins[home] += both * home_wins;
                wins[away] += both * (1.0 - home_wins);
            }
        }
        won.push(wins);
    }
    won
}

#[test]
fn the_playoffs_match_an_exact_calculation() {
    let case = cases()
        .into_iter()
        .find(|c| c.name == "before the playoffs");
    let request = case.expect("the recording has it").request;
    let won = winners(&request);
    let slots = &request.bracket.as_ref().unwrap().slots;
    let seeds: Vec<u64> = (1..=40).collect();
    let squares = on_all_cores(&seeds, |&seed| {
        let mut request = request.clone();
        (request.seed, request.iterations) = (seed, RUNS as usize);
        let answer = forecast(&request).unwrap();
        let mut squares = vec![];
        for (at, wins) in won.iter().enumerate() {
            for (t, &chance) in wins.iter().enumerate().filter(|w| *w.1 > 0.0) {
                let team = &answer.teams[t];
                let got = if at + 1 == won.len() {
                    team.champion
                } else {
                    team.reach[slots[at].round + 1]
                };
                let usual = (chance * (1.0 - chance) / f64::from(RUNS)).sqrt();
                if usual == 0.0 {
                    assert!(
                        (got - chance).abs() < 1e-12,
                        "slot {at}, team {t}: {got}, not {chance}"
                    );
                    continue;
                }
                let apart = (got - chance) / usual;
                assert!(
                    apart.abs() < 5.5,
                    "slot {at}, team {t}: {got}, not {chance}"
                );
                squares.push(apart * apart);
            }
        }
        squares
    })
    .concat();
    let average = squares.iter().sum::<f64>() / f64::from(squares.len() as u32);
    println!("{} chances, average {average:.2}", squares.len());
    assert!((0.7..1.3).contains(&average), "{average}");
}
