//! Works out a match's goals, in order, from its shots. ASA leaves own goals out of
//! its shots, but each shot has the score before it.

use crate::records::{Match, Shot};

/// A goal in a match, but not in its shootout.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Goal {
    /// Who it counts for: 0 for the home team, or 1 for the away team.
    pub side: usize,
    pub from: From,
}

/// What a goal came from. A number is a place in the match's shots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum From {
    Shot(usize),
    /// An own goal, some time before this shot and after the one before it. That is
    /// all that is known, so never show a minute for it as if it were certain.
    OwnGoalBefore(usize),
    /// An own goal, some time after the last shot.
    OwnGoalAtEnd,
}

/// Why a match's shots don't tell its goals.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrong {
    /// A shot is by a team that isn't in the match.
    OtherTeam,
    /// A shot has a lower score before it than an earlier one left.
    GoesDown,
    /// They don't give the final score, or both teams got an own goal between the same
    /// two shots, so nothing tells which was first.
    DoesNotAddUp,
}

/// The goals of a finished match, in order.
pub fn goals(m: &Match, shots: &[Shot]) -> Result<Vec<Goal>, Wrong> {
    let mut goals = Vec::new();
    let mut score = [0, 0];
    // Going through all of them first tells a score that goes down from one that only
    // doesn't add up.
    let mut unclear = false;
    for (at, shot) in shots.iter().enumerate() {
        let side = side(m, shot).ok_or(Wrong::OtherTeam)?;
        let own = own_goals(score, shot.before).ok_or(Wrong::GoesDown)?;
        unclear |= own[0] > 0 && own[1] > 0;
        push_own(&mut goals, own, From::OwnGoalBefore(at));
        score = shot.before;
        if shot.goal {
            score[side] += 1;
            goals.push(Goal {
                side,
                from: From::Shot(at),
            });
        }
    }
    let own = m.score.and_then(|end| own_goals(score, end));
    match own {
        // More than one is most likely a list that stops too soon: no match since 2016
        // has had two.
        Some(own) if own[0] + own[1] <= 1 && !unclear => {
            push_own(&mut goals, own, From::OwnGoalAtEnd);
            Ok(goals)
        }
        _ => Err(Wrong::DoesNotAddUp),
    }
}

/// Whether each side was ahead at any time, home first.
pub fn led(goals: &[Goal]) -> [bool; 2] {
    let mut score = [0, 0];
    let mut led = [false; 2];
    for goal in goals {
        score[goal.side] += 1;
        led[goal.side] |= score[goal.side] > score[1 - goal.side];
    }
    led
}

/// Which side took a shot, if either did.
fn side(m: &Match, shot: &Shot) -> Option<usize> {
    [&m.home, &m.away]
        .iter()
        .position(|team| **team == shot.team)
}

/// How many goals each side gained without a shot, unless one lost some.
fn own_goals(from: [u32; 2], to: [u32; 2]) -> Option<[u32; 2]> {
    Some([to[0].checked_sub(from[0])?, to[1].checked_sub(from[1])?])
}

fn push_own(goals: &mut Vec<Goal>, own: [u32; 2], from: From) {
    for (side, count) in own.into_iter().enumerate() {
        goals.extend((0..count).map(|_| Goal { side, from }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_side_that_was_ahead() {
        let after = |sides: &[usize]| {
            let from = From::OwnGoalAtEnd;
            let goals: Vec<_> = sides.iter().map(|&side| Goal { side, from }).collect();
            led(&goals)
        };
        assert_eq!(after(&[]), [false, false]);
        assert_eq!(after(&[0, 1]), [true, false]);
        assert_eq!(after(&[1, 0, 0]), [true, true]);
        assert_eq!(after(&[1, 0, 1]), [false, true]);
    }
}
