//! Compares `standings::rank_through_2021` with the Go table it will replace,
//! over 300 small made-up leagues full of ties. Recorded from commit 5aaa27c.

use nwsl_engine::standings::{Game, Order, rank_through_2021};
use serde::Deserialize;

#[derive(Deserialize)]
struct League {
    teams: usize,
    games: Vec<Recorded>,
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
        serde_json::from_str(include_str!("testdata/early-standings.json")).unwrap();
    assert_eq!(leagues.len(), 300);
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
        for (order, want) in [
            (Order::Total, &league.total),
            (Order::PerMatch, &league.per_match),
        ] {
            let table = rank_through_2021(league.teams, &games, order);
            let got = Answer {
                order: table.iter().map(|p| p.team).collect(),
                level: table.iter().filter(|p| p.level).map(|p| p.team).collect(),
            };
            assert_eq!(&got, want, "league {at}, {order:?}");
        }
    }
}
