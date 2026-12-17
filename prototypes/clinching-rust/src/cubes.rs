//! Turns "which sets of results work" into the shortest complete list of
//! scenarios: every scenario that can't allow one more result.

use std::collections::HashMap;
use std::rc::Rc;

/// One allowed-results mask per match: 1 home win, 2 draw, 4 away win.
pub type Cube = Vec<u8>;

/// A yes or no for each set of results. The first match is the highest digit.
pub type Table = Vec<bool>;

fn covers(table: &[bool], cube: &[u8]) -> bool {
    let Some((mask, rest)) = cube.split_first() else {
        return table[0];
    };
    let third = table.len() / 3;
    (0..3).all(|r| mask & (1 << r) == 0 || covers(&table[r * third..(r + 1) * third], rest))
}

pub fn widest(table: &[bool]) -> Vec<Cube> {
    let mut memo = HashMap::new();
    (*solve(table, &mut memo)).clone()
}

fn solve(table: &[bool], memo: &mut HashMap<Vec<bool>, Rc<Vec<Cube>>>) -> Rc<Vec<Cube>> {
    if !table.contains(&true) {
        return Rc::new(vec![]);
    }
    if table.len() == 1 {
        return Rc::new(vec![vec![]]);
    }
    if let Some(known) = memo.get(table) {
        return known.clone();
    }
    let third = table.len() / 3;
    let part = |r: usize| &table[r * third..(r + 1) * third];
    let mut out = vec![];
    if !table.contains(&false) {
        out.push(vec![7; third.ilog(3) as usize + 1]);
    } else {
        for mask in 1u8..8 {
            let allowed: Vec<usize> = (0..3).filter(|r| mask & (1 << r) != 0).collect();
            let both: Table = (0..third)
                .map(|i| allowed.iter().all(|&r| part(r)[i]))
                .collect();
            for rest in solve(&both, memo).iter() {
                // Skip it if this match could allow another result too.
                if (0..3).any(|r| mask & (1 << r) == 0 && covers(part(r), rest)) {
                    continue;
                }
                let mut cube = vec![mask];
                cube.extend(rest);
                out.push(cube);
            }
        }
    }
    let out = Rc::new(out);
    memo.insert(table.to_vec(), out.clone());
    out
}
