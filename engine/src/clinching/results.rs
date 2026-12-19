//! Sets of matchday results, and the widest scenarios that describe them.
//!
//! A set is a decision diagram: each node has a child for a home win, a draw
//! and an away win in one match, and equal parts are stored once. So a
//! matchday of many matches costs only as much as its answer is complicated.

use std::rc::Rc;

use super::season::MAX_MATCHDAY;
use super::steps::{OutOfSteps, Steps};
use crate::hash::Map;

const _: () = assert!(3 * MAX_MATCHDAY < Packed::BITS as usize);

/// A part of a diagram. Below `LEAVES` it is an answer that holds whatever the
/// remaining matches bring.
pub type Node = u32;
const LEAVES: Node = 3;

pub const NO: Node = 0;
pub const YES: Node = 1;

/// A scenario: three bits for each match, the first match highest. They allow
/// a home win, a draw and an away win.
type Packed = u64;
const ANY: u8 = 0b111;

/// The results a scenario allows in each match: 1 for a home win, 2 for a draw
/// and 4 for an away win, added up.
pub type Scenario = Vec<u8>;

#[derive(Default)]
pub struct Diagram {
    nodes: Vec<[Node; 3]>,
    index: Map<[Node; 3], Node>,
    both: Map<(Node, Node), Node>,
    widest: Map<(Node, usize), Rc<Vec<Packed>>>,
    empty: Rc<Vec<Packed>>,
}

impl Diagram {
    /// The node with these children.
    pub fn join(&mut self, children: [Node; 3]) -> Node {
        let [first, second, third] = children;
        if first < LEAVES && first == second && second == third {
            return first;
        }
        *self.index.entry(children).or_insert_with(|| {
            self.nodes.push(children);
            LEAVES + self.nodes.len() as Node - 1
        })
    }

    fn children(&self, node: Node) -> [Node; 3] {
        match node.checked_sub(LEAVES) {
            Some(at) => self.nodes[at as usize],
            None => [node; 3],
        }
    }

    /// The set of results whose answer is `leaf`.
    pub fn only(&mut self, node: Node, leaf: Node) -> Node {
        self.only_known(node, leaf, &mut Map::default())
    }

    fn only_known(&mut self, node: Node, leaf: Node, known: &mut Map<Node, Node>) -> Node {
        if node < LEAVES {
            return if node == leaf { YES } else { NO };
        }
        if let Some(&answer) = known.get(&node) {
            return answer;
        }
        let children = self
            .children(node)
            .map(|child| self.only_known(child, leaf, known));
        let answer = self.join(children);
        known.insert(node, answer);
        answer
    }

    /// How many sets of results over `left` matches have the answer `leaf`.
    pub fn count(&self, node: Node, leaf: Node, left: usize) -> u64 {
        self.count_known(node, leaf, left, &mut Map::default())
    }

    fn count_known(
        &self,
        node: Node,
        leaf: Node,
        left: usize,
        known: &mut Map<(Node, usize), u64>,
    ) -> u64 {
        if node < LEAVES {
            return if node == leaf {
                3u64.pow(left as u32)
            } else {
                0
            };
        }
        if let Some(&count) = known.get(&(node, left)) {
            return count;
        }
        let count = self
            .children(node)
            .map(|child| self.count_known(child, leaf, left - 1, known))
            .iter()
            .sum();
        known.insert((node, left), count);
        count
    }

    /// The results in both of two sets.
    fn both(&mut self, a: Node, b: Node, steps: &mut Steps) -> Result<Node, OutOfSteps> {
        if (a < LEAVES && a != YES) || (b < LEAVES && b != YES) {
            return Ok(NO);
        }
        if a == YES || a == b {
            return Ok(b);
        }
        if b == YES {
            return Ok(a);
        }
        let pair = (a.min(b), a.max(b));
        if let Some(&known) = self.both.get(&pair) {
            return Ok(known);
        }
        steps.take()?;
        let (x, y) = (self.children(a), self.children(b));
        let mut children = [NO; 3];
        for r in 0..3 {
            children[r] = self.both(x[r], y[r], steps)?;
        }
        let answer = self.join(children);
        self.both.insert(pair, answer);
        Ok(answer)
    }

    /// Whether the set has every set of results that the scenario allows.
    fn covers(
        &self,
        set: Node,
        scenario: Packed,
        left: usize,
        steps: &mut Steps,
    ) -> Result<bool, OutOfSteps> {
        if set < LEAVES {
            return Ok(set == YES);
        }
        steps.take()?;
        let allowed = scenario >> (3 * (left - 1));
        for (r, child) in self.children(set).into_iter().enumerate() {
            if allowed & (1 << r) != 0 && !self.covers(child, scenario, left - 1, steps)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Every scenario inside a set of results over `left` matches that can't
    /// allow one more result.
    pub fn scenarios(
        &mut self,
        set: Node,
        left: usize,
        steps: &mut Steps,
    ) -> Result<Vec<Scenario>, OutOfSteps> {
        let unpack = |packed: &Packed| {
            (0..left)
                .rev()
                .map(|at| (packed >> (3 * at)) as u8 & ANY)
                .collect()
        };
        Ok(self.widest(set, left, steps)?.iter().map(unpack).collect())
    }

    fn widest(
        &mut self,
        set: Node,
        left: usize,
        steps: &mut Steps,
    ) -> Result<Rc<Vec<Packed>>, OutOfSteps> {
        if set == YES {
            return Ok(Rc::new(vec![(1 << (3 * left)) - 1]));
        }
        if set < LEAVES {
            return Ok(Rc::clone(&self.empty));
        }
        if let Some(known) = self.widest.get(&(set, left)) {
            return Ok(known.clone());
        }
        let children = self.children(set);
        let mut found = vec![];
        for allowed in 1..=ANY {
            let allows = |r: usize| allowed & (1 << r) != 0;
            let mut rest = YES;
            for r in (0..3).filter(|&r| allows(r)) {
                rest = self.both(rest, children[r], steps)?;
            }
            'next: for &scenario in self.widest(rest, left - 1, steps)?.iter() {
                steps.take()?;
                // Skip it if this match could allow another result too.
                for r in (0..3).filter(|&r| !allows(r)) {
                    if self.covers(children[r], scenario, left - 1, steps)? {
                        continue 'next;
                    }
                }
                found.push(Packed::from(allowed) << (3 * (left - 1)) | scenario);
            }
        }
        let found = Rc::new(found);
        self.widest.insert((set, left), found.clone());
        Ok(found)
    }
}
