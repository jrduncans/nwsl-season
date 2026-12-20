//! Compares `standings::rank` with the Go table it will replace, over 300 small
//! made-up leagues full of ties. Recorded from commits 5aaa27c (through 2021) and
//! 40ccdc1 (since 2022, where the first team of every third league loses a point).

use nwsl_engine::standings::{Game, Order, Rules, rank, records};
use serde::Deserialize;

#[derive(Deserialize)]
struct League {
    teams: usize,
    games: Vec<Recorded>,
    total: Answer,
    per_match: Answer,
}

#[derive(Deserialize)]
struct Answers {
    total: Answer,
    per_match: Answer,
}

#[derive(Deserialize)]
struct Recorded {
    home: usize,
    away: usize,
    goals: [i32; 2],
}

#[derive(Deserialize, PartialEq, Debug)]
struct Answer {
    order: Vec<usize>,
    level: Vec<usize>,
}

#[test]
fn ranks_as_go_does() {
    let leagues: Vec<League> =
        serde_json::from_str(include_str!("testdata/standings-through-2021.json")).unwrap();
    let since_2022: Vec<Answers> =
        serde_json::from_str(include_str!("testdata/standings-since-2022.json")).unwrap();
    assert_eq!((leagues.len(), since_2022.len()), (300, 300));
    for (at, league) in leagues.iter().enumerate() {
        let games: Vec<_> = league
            .games
            .iter()
            .map(|g| Game {
                home: g.home,
                away: g.away,
                goals: g.goals,
            })
            .collect();
        let mut deducted = records(league.teams, &games);
        deducted[0].deducted = i32::from(at % 3 == 0);
        let recent = &since_2022[at];
        for (rules, order, want) in [
            (Rules::Through2021, Order::Total, &league.total),
            (Rules::Through2021, Order::PerMatch, &league.per_match),
            (Rules::Since2022, Order::Total, &recent.total),
            (Rules::Since2022, Order::PerMatch, &recent.per_match),
        ] {
            let table = match rules {
                Rules::Through2021 => rank(rules, order, &records(league.teams, &games), &games),
                Rules::Since2022 => rank(rules, order, &deducted, &games),
            };
            let got = Answer {
                order: table.iter().map(|p| p.team).collect(),
                level: table.iter().filter(|p| p.level).map(|p| p.team).collect(),
            };
            assert_eq!(&got, want, "league {at}, {rules:?}, {order:?}");
        }
    }
}
