//! Checks the search without Go: play out every result of every remaining
//! match, and judge each set of matchday results by what follows it.

use crate::{Cutoff, cubes, search};
use rayon::prelude::*;

const POINTS: [(i32, i32); 3] = [(3, 0), (1, 1), (0, 3)];
const TOPS: [usize; 3] = [1, 4, 8];

/// Small, fixed random numbers, so a failure can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }
}

/// For one season state, the fewest and most rivals strictly ahead, and the
/// most ahead or level, over every completion of each set of matchday results.
fn extremes(games: &[search::Game], slate: usize) -> Vec<Vec<(u8, u8, u8)>> {
    let mut points = [0i32; 16];
    let mut open = vec![];
    for g in games {
        if g.result >= 0 {
            let (h, a) = POINTS[g.result as usize];
            points[g.home] += h;
            points[g.away] += a;
        } else {
            open.push(*g);
        }
    }
    open.sort_by_key(|g| if g.slate < 0 { i32::MAX } else { g.slate });
    let later = open.len() - slate;
    (0..3usize.pow(slate as u32))
        .into_par_iter()
        .map(|x| {
            let mut points = points;
            let mut rest = x;
            for g in open[..slate].iter().rev() {
                let (h, a) = POINTS[rest % 3];
                rest /= 3;
                points[g.home] += h;
                points[g.away] += a;
            }
            let mut out = vec![(u8::MAX, 0, 0); 16];
            for y in 0..3usize.pow(later as u32) {
                let mut points = points;
                let mut rest = y;
                for g in &open[slate..] {
                    let (h, a) = POINTS[rest % 3];
                    rest /= 3;
                    points[g.home] += h;
                    points[g.away] += a;
                }
                for (t, o) in out.iter_mut().enumerate() {
                    let ahead = points.iter().filter(|&&p| p > points[t]).count() as u8;
                    let level = points.iter().filter(|&&p| p >= points[t]).count() as u8 - 1;
                    *o = (o.0.min(ahead), o.1.max(ahead), o.2.max(level));
                }
            }
            out
        })
        .collect()
}

pub fn run(path: &str) {
    let cutoffs: Vec<Cutoff> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("read data"))
            .expect("parse data");
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let (mut states, mut answers, mut wrong) = (0, 0, 0);
    let mut kinds = std::collections::BTreeMap::new();
    for c in &cutoffs {
        let pending = c.games.iter().filter(|g| g.result < 0).count();
        // Whole when small enough to play out. Otherwise decide random matches
        // until few are left, several different ways.
        for _ in 0..if pending <= 12 { 1 } else { 12 } {
            let mut games = c.games.clone();
            while games.iter().filter(|g| g.result < 0).count() > 12 {
                let at = random.below(games.len());
                if games[at].result < 0 {
                    games[at].result = random.below(3) as i8;
                }
            }
            if pending > 12 {
                // Make a random half of what is left the matchday.
                for g in &mut games {
                    g.slate = -1;
                }
                let mut slate = 0;
                while slate < 6 {
                    let at = random.below(games.len());
                    if games[at].result < 0 && games[at].slate < 0 {
                        games[at].slate = slate;
                        slate += 1;
                    }
                }
            }
            let slate = games
                .iter()
                .filter(|g| g.result < 0 && g.slate >= 0)
                .count();
            let truth = extremes(&games, slate);
            states += 1;
            for team in 0..16 {
                for top in TOPS {
                    let k = top as u8;
                    let certified: Vec<bool> = truth.iter().map(|t| t[team].2 < k).collect();
                    let unresolved = truth
                        .iter()
                        .filter(|t| t[team].1 < k && t[team].2 >= k)
                        .count();
                    let eliminated: Vec<bool> = truth.iter().map(|t| t[team].0 >= k).collect();
                    let (got, _) = search::team(&games, team, top, true);
                    answers += 1;
                    let count = certified.iter().filter(|&&x| x).count();
                    let all_out = eliminated.iter().all(|&x| x);
                    let kind = if all_out {
                        "already eliminated"
                    } else if count == truth.len() {
                        "already clinched"
                    } else {
                        got.state
                    };
                    *kinds.entry(kind).or_insert(0) += 1;
                    let ok = if count == truth.len() {
                        got.state == "already_clinched"
                    } else {
                        got.state != "already_clinched"
                            && got.certified == count
                            && got.unresolved == unresolved
                            && same(&got.clauses, &certified)
                            && got.already_eliminated == all_out
                            && (all_out || same(&got.elimination, &eliminated))
                    };
                    if !ok {
                        wrong += 1;
                        println!("WRONG {} {} top {top}: {got:?}", c.name, c.teams[team]);
                    }
                }
            }
        }
    }
    println!("{states} season states played out in full, {answers} answers, {wrong} wrong");
    println!("{kinds:?}");
    std::process::exit(i32::from(wrong > 0));
}

/// The scenarios allow exactly the sets of results in `table`, and none can
/// allow one more result.
fn same(scenarios: &[cubes::Cube], table: &[bool]) -> bool {
    let allows = |cube: &[u8], mut x: usize| {
        cube.iter().rev().all(|mask| {
            let r = x % 3;
            x /= 3;
            mask & (1 << r) != 0
        })
    };
    let exact = (0..table.len()).all(|x| table[x] == scenarios.iter().any(|c| allows(c, x)));
    let widest = scenarios.iter().all(|c| {
        (0..c.len()).all(|m| {
            (0..3).filter(|r| c[m] & (1 << r) == 0).all(|r| {
                let mut wider = c.clone();
                wider[m] |= 1 << r;
                (0..table.len()).any(|x| allows(&wider, x) && !table[x])
            })
        })
    });
    exact && widest
}
