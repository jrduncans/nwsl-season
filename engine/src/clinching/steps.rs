//! Counts work, so an unexpectedly hard calculation ends by itself. Counting
//! steps rather than time gives the same answer on every machine.

use serde::Serialize;

/// The most steps one season outcome may take: a few seconds in WebAssembly.
/// The hardest of the recorded seasons takes a hundredth of this, which
/// `tests/go_answers.rs` checks, and the hardest of 3,900 shuffled ones a
/// thirtieth. Matchdays of 14 matches or more can need more; the league plays 8.
const LIMIT: u64 = 50_000_000;

/// How much work a call did, for telemetry.
#[derive(Serialize, Default, Clone, Copy, Debug)]
pub struct Work {
    /// Elementary steps; a calculation stops at a fixed number of them.
    pub steps: u64,
    /// Questions asked about groups of rivals, and how many a remembered
    /// answer settled.
    pub questions: u64,
    pub remembered: u64,
    /// Sets of matchday results visited, partly or fully decided, and how many
    /// of them were fully decided.
    pub visited: u64,
    pub visited_complete: u64,
}

/// The calculation reached its step limit.
#[derive(Debug)]
pub struct OutOfSteps;

pub struct Steps {
    pub work: Work,
    end: u64,
}

impl Steps {
    pub fn new() -> Self {
        Self {
            work: Work::default(),
            end: LIMIT,
        }
    }

    /// Gives the next season outcome a full allowance.
    pub fn renew(&mut self) {
        self.end = self.work.steps.saturating_add(LIMIT);
    }

    pub fn take(&mut self) -> Result<(), OutOfSteps> {
        self.work.steps += 1;
        if self.work.steps > self.end {
            return Err(OutOfSteps);
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn at_most(end: u64) -> Self {
        Self {
            work: Work::default(),
            end,
        }
    }
}
