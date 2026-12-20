//! The bracket of a finished knockout stage, such as `/seasons/2016/playoffs`.

use std::collections::BTreeMap;

use askama::Template;
use jiff::Timestamp;
use serde::Serialize;

use super::layout::Layout;
use super::stage::{self, Pickers, TeamText};
use super::{Input, Page as Planned, Seeds, teams_in};
use crate::catalog::{self, Entrant, Slot, Stage};
use crate::records::{self, Team};

#[derive(Template)]
#[template(path = "bracket.html")]
struct Page<'a> {
    layout: Layout,
    pickers: &'a Pickers,
    heading: &'static str,
    match_list: String,
    state: State,
    rounds: Vec<Round>,
    problems: Vec<&'static str>,
}

struct Round {
    label: &'static str,
    cards: Vec<Card>,
}

/// One match.
struct Card {
    id: String,
    label: String,
    details: Option<Details>,
    /// With the bracket's upper team first, so that lines never cross.
    sides: [Side; 2],
}

struct Details {
    path: Option<String>,
    kickoff: Timestamp,
    /// How it was decided, if not in 90 minutes.
    facts: String,
}

impl Card {
    fn path(&self) -> Option<&String> {
        self.details.as_ref()?.path.as_ref()
    }

    fn has_score(&self) -> bool {
        self.sides[0].score.is_some()
    }

    fn has_xg(&self) -> bool {
        self.sides[0].xg.is_some()
    }

    fn shootout(&self) -> Option<[u32; 2]> {
        Some([self.sides[0].shootout?, self.sides[1].shootout?])
    }
}

struct Side {
    team: Option<TeamText>,
    /// What to call it until its team is known.
    name: String,
    /// "winner" or "loser", once there is one.
    result: Option<&'static str>,
    /// The card that its team came from.
    source: Option<String>,
    /// How its team got here, until the match has a winner.
    caption: Option<String>,
    score: Option<u32>,
    shootout: Option<u32>,
    xg: Option<String>,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // These two are compiled in, so only a new program changes them.
    #[serde(skip)]
    stage: &'static Stage,
    #[serde(skip)]
    slots: &'static [Slot],
    pickers: Pickers,
    teams: BTreeMap<&'a String, &'a Team>,
    seeds: Seeds<'a>,
    /// In order of kickoff.
    matches: Vec<Match<'a>>,
}

#[derive(Serialize)]
struct Match<'a> {
    id: &'a String,
    kickoff: Timestamp,
    teams: [&'a String; 2],
    score: Option<[u32; 2]>,
    shootout: Option<[u32; 2]>,
    extra_time: bool,
    xg: Option<[f64; 2]>,
}

impl Match<'_> {
    fn winner(&self) -> Option<&String> {
        let side = stage::winner(self.score?, self.shootout)?;
        Some(self.teams[side])
    }
}

/// Plans the page from a finished knockout stage's record.
pub fn page<'a>(
    stage: &'static Stage,
    slots: &'static [Slot],
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let facts = Facts {
        stage,
        slots,
        pickers: Pickers::new(input, stage, ""),
        teams: teams_in(record, &input.teams)?,
        seeds: input.seeds(stage, record),
        matches: record
            .matches
            .iter()
            .map(|m| Match {
                id: &m.id,
                kickoff: m.kickoff,
                teams: [&m.home, &m.away],
                score: m.score,
                shootout: m.shootout,
                extra_time: m.extra_time == Some(true),
                xg: m.xg.as_ref().map(|xg| xg.all),
            })
            .collect(),
    };
    Ok(Planned::new(facts, draw))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let Facts { stage, slots, .. } = facts;
    // Go goes by kickoff alone in these seasons, so seeds 2 and 3 can be in the upper
    // semifinal. Use the seeds here too once Go is gone.
    let none = Seeds::new();
    let seeds = if stage.season < "2019" {
        &none
    } else {
        &facts.seeds
    };
    let placed = place(slots, &facts.matches, seeds);
    let title = format!("{} bracket", stage::title(stage));
    let description = format!(
        "Every round of the {} bracket, with matchups and results.",
        stage::adjective(stage)
    );
    let mut rounds: Vec<Round> = Vec::new();
    for (at, slot) in slots.iter().enumerate() {
        let label = round_label(slot.round);
        let card = card(facts, &placed, at);
        match rounds.last_mut() {
            Some(round) if round.label == label => round.cards.push(card),
            _ => rounds.push(Round {
                label,
                cards: vec![card],
            }),
        }
    }
    let page = Page {
        layout: Layout::new(stage.path(), title, description).with_stage(
            stage.key(),
            stage::navigation(stage, "", stage::Phase::Over),
        ),
        pickers: &facts.pickers,
        heading: stage.asa_name(),
        match_list: format!("{}{}", stage.path(), stage::MATCH_LIST),
        state: placed.state,
        rounds,
        problems: placed.problems,
    };
    page.render().map_err(|error| error.to_string())
}

/// From the best to the worst.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum State {
    Ready,
    /// A match has no winner, so we can't tell who went on.
    Unresolved,
    /// A match is between teams that the bracket doesn't put together.
    Mismatch,
}

impl State {
    /// Its name for scripts and styles.
    fn name(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Unresolved => "unresolved",
            Self::Mismatch => "format_mismatch",
        }
    }
}

struct Placed<'a> {
    /// The match in each slot.
    matches: Vec<Option<&'a Match<'a>>>,
    state: State,
    problems: Vec<&'static str>,
}

/// Why a bracket isn't whole.
#[derive(Clone, Copy)]
enum Problem {
    /// We can't tell a match's slot, because an earlier one has no winner.
    Waits,
    /// A match's teams didn't win their way to any slot it could have.
    Impossible,
    /// A match ended level, and so did its shootout if it had one.
    Level { shootout: bool },
}

impl Placed<'_> {
    /// The text is Go's.
    fn add(&mut self, problem: Problem) {
        let (state, text) = match problem {
            Problem::Waits => (
                State::Unresolved,
                Some(
                    "later-round source game cannot be assigned until fixed prior-round winners are known",
                ),
            ),
            Problem::Impossible => (
                State::Mismatch,
                Some("source game participants do not match any fixed prior-round winners"),
            ),
            Problem::Level { shootout } => (
                State::Unresolved,
                shootout.then_some("tied source game has no valid unequal shootout tally"),
            ),
        };
        self.state = self.state.max(state);
        self.problems.extend(text);
    }

    fn winner(&self, slot: usize) -> Option<&String> {
        self.matches[slot]?.winner()
    }
}

/// Finds each match's slot. They are played round by round, so the order of kickoff
/// tells the round. Within it, the winners of earlier rounds have to be in the right
/// slot. Seeds only help to choose between slots: the matches say who played, even
/// if a correction to the regular season changes its table later.
fn place<'a>(slots: &[Slot], matches: &'a [Match<'a>], seeds: &Seeds) -> Placed<'a> {
    let mut placed = Placed {
        matches: vec![None; slots.len()],
        state: State::Ready,
        problems: Vec::new(),
    };
    let mut rest = matches;
    let mut start = 0;
    for round in slots.chunk_by(|a, b| a.round == b.round) {
        let (now, later) = rest.split_at(round.len().min(rest.len()));
        rest = later;
        let here = start..start + round.len();
        start = here.end;
        let mut left: Vec<&Match> = now.iter().collect();
        for by_seed in [true, false] {
            left.retain(|m| {
                let slot = here.clone().find(|at| {
                    placed.matches[*at].is_none()
                        && has_winners(&slots[*at], m, &placed)
                        && (!by_seed || has_seed(&slots[*at], m, seeds))
                });
                if let Some(at) = slot {
                    placed.matches[at] = Some(m);
                }
                slot.is_none()
            });
        }
        // The rest may fit once an earlier match has a winner.
        let waits = here.clone().any(|at| {
            let mut from = winners_from(&slots[at]);
            placed.matches[at].is_none() && from.any(|slot| placed.winner(slot).is_none())
        });
        for _ in left {
            placed.add(if waits {
                Problem::Waits
            } else {
                Problem::Impossible
            });
        }
        for at in here {
            if let Some(m) = placed.matches[at].filter(|m| m.score.is_some())
                && m.winner().is_none()
            {
                placed.add(Problem::Level {
                    shootout: m.shootout.is_some(),
                });
            }
        }
    }
    placed
}

fn card(facts: &Facts, placed: &Placed, at: usize) -> Card {
    let Facts { stage, slots, .. } = facts;
    let m = placed.matches[at];
    let (mut from, mut rows) = (slots[at].from, [0, 1]);
    if let Some(m) = m {
        let is_winner_of = |team: usize, entrant: Entrant| match entrant {
            Entrant::Winner(from) => placed.winner(from) == Some(m.teams[team]),
            Entrant::Seed(_) | Entrant::Unknown => false,
        };
        if is_winner_of(0, from[1]) {
            match from[0] {
                Entrant::Winner(_) => rows = [1, 0],
                // Next to a team that skipped a round there are no lines to cross.
                Entrant::Seed(_) | Entrant::Unknown => from = [from[1], from[0]],
            }
        }
    }
    let winner = m.and_then(Match::winner);
    let has_bye = winners_from(&slots[at]).count() == 1;
    let side = |row: usize| {
        let (source, origin) = match from[row] {
            Entrant::Winner(slot) => {
                let label = card_label(slots, slot);
                (Some(slot), Some(format!("Winner of {label}")))
            }
            Entrant::Seed(_) if has_bye => (None, Some("First-round bye".into())),
            Entrant::Seed(_) | Entrant::Unknown => (None, None),
        };
        let id = match (m, source) {
            (Some(m), _) => Some(m.teams[rows[row]]),
            (None, Some(slot)) => placed.winner(slot),
            (None, None) => None,
        };
        let team = id.map(|id| {
            let seed = facts.seeds.get(id).copied();
            TeamText::new(id, facts.teams[id]).with_seed(seed)
        });
        let name = match (&team, source) {
            (Some(team), _) => team.name.clone(),
            (None, Some(slot)) => format!("Winner of {}", card_label(slots, slot)),
            (None, None) => "TBD".into(),
        };
        let xg = m.and_then(|m| m.xg);
        Side {
            result: winner.map(|w| if Some(w) == id { "winner" } else { "loser" }),
            source: source.map(|slot| card_id(slots, slot)),
            caption: origin.filter(|_| team.is_some() && winner.is_none()),
            score: m.and_then(|m| m.score).map(|score| score[rows[row]]),
            shootout: m.and_then(|m| m.shootout).map(|goals| goals[rows[row]]),
            xg: xg.map(|xg| format!("{:.2}", xg[rows[row]])),
            team,
            name,
        }
    };
    let details = m.map(|m| {
        let shootout = m.shootout.map(|goals| rows.map(|row| goals[row]));
        let decided = [
            m.extra_time.then(|| stage::AFTER_EXTRA_TIME.into()),
            shootout.map(stage::shootout_text),
        ];
        Details {
            path: stage::match_path(stage, m.id),
            kickoff: m.kickoff,
            facts: decided
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
        }
    });
    Card {
        id: card_id(slots, at),
        label: card_label(slots, at),
        details,
        sides: [side(0), side(1)],
    }
}

fn round_label(round: catalog::Round) -> &'static str {
    match round {
        catalog::Round::Quarterfinals => "Quarterfinals",
        catalog::Round::Semifinals => "Semifinals",
        catalog::Round::Final => "Final",
    }
}

/// The name of a slot, such as "Semifinal 2".
fn card_label(slots: &[Slot], at: usize) -> String {
    let round = slots[at].round;
    let name = match round {
        catalog::Round::Quarterfinals => "Quarterfinal",
        catalog::Round::Semifinals => "Semifinal",
        catalog::Round::Final => return "Final".into(),
    };
    let before = slots[..at].iter().filter(|slot| slot.round == round);
    format!("{name} {}", before.count() + 1)
}

/// Its name for scripts, such as "semifinal-2".
fn card_id(slots: &[Slot], at: usize) -> String {
    card_label(slots, at).to_lowercase().replace(' ', "-")
}

/// The slots whose winners play in this one.
fn winners_from(slot: &Slot) -> impl Iterator<Item = usize> {
    slot.from.iter().filter_map(|entrant| match entrant {
        Entrant::Winner(from) => Some(*from),
        Entrant::Seed(_) | Entrant::Unknown => None,
    })
}

/// Whether a match has every team that won its way to a slot.
fn has_winners(slot: &Slot, m: &Match, placed: &Placed) -> bool {
    winners_from(slot).all(|from| placed.winner(from).is_some_and(|id| m.teams.contains(&id)))
}

/// Whether a match has a team whose seed belongs in a slot.
fn has_seed(slot: &Slot, m: &Match, seeds: &Seeds) -> bool {
    let seeds = m.teams.map(|id| seeds.get(id).copied());
    slot.from.iter().any(|entrant| match entrant {
        Entrant::Seed(seed) => seeds.contains(&Some(*seed)),
        Entrant::Winner(_) | Entrant::Unknown => false,
    })
}

#[cfg(test)]
mod tests {
    use std::array::from_fn;

    use super::*;
    use crate::catalog::STAGES;

    fn slots(key: &str) -> &'static [Slot] {
        let stage = STAGES.iter().find(|stage| stage.key() == key).unwrap();
        stage.bracket().unwrap()
    }

    /// Teams named "0" to "9".
    fn teams() -> [String; 10] {
        from_fn(|n| n.to_string())
    }

    /// Places matches between teams named by their seeds, given with their scores in
    /// order of kickoff. Returns each slot's teams.
    fn placed(
        slots: &[Slot],
        with_seeds: &[usize],
        matches: &[([usize; 2], [u32; 2])],
    ) -> (State, Vec<String>, usize) {
        let teams = teams();
        let seeds = with_seeds.iter().map(|n| (&teams[*n], *n)).collect();
        let matches: Vec<_> = matches
            .iter()
            .map(|(sides, score)| Match {
                id: &teams[0],
                kickoff: Timestamp::UNIX_EPOCH,
                teams: sides.map(|n| &teams[n]),
                score: Some(*score),
                shootout: None,
                extra_time: false,
                xg: None,
            })
            .collect();
        let placed = place(slots, &matches, &seeds);
        let cards = placed.matches.iter().map(|m| match m {
            Some(m) => format!("{}-{}", m.teams[0], m.teams[1]),
            None => "none".into(),
        });
        (placed.state, cards.collect(), placed.problems.len())
    }

    const HOME: [u32; 2] = [1, 0];
    const AWAY: [u32; 2] = [0, 1];
    const LEVEL: [u32; 2] = [1, 1];

    #[test]
    fn seeds_pick_the_slot_whatever_the_order_of_kickoff() {
        let matches = [
            ([3, 6], HOME),
            ([4, 5], AWAY),
            ([1, 8], HOME),
            ([2, 7], HOME),
            ([2, 3], AWAY),
            ([1, 5], HOME),
            ([3, 1], HOME),
        ];
        let cards = ["1-8", "4-5", "2-7", "3-6", "1-5", "2-3", "3-1"];
        let eight = slots("2025/playoffs");
        let whole = |seeds: &[usize]| {
            let (state, placed, problems) = placed(eight, seeds, &matches);
            assert_eq!((state, problems), (State::Ready, 0));
            placed
        };
        assert_eq!(whole(&[1, 2, 3, 4, 5, 6, 7, 8]), cards);
        // Seeds 3 and 4 were level, and so were 7 and 8.
        assert_eq!(whole(&[1, 2, 5, 6]), cards);
        // Without any, the first match to kick off is at the top.
        let found = placed(eight, &[], &matches);
        assert_eq!(found.1[..4], ["3-6", "4-5", "1-8", "2-7"]);
    }

    #[test]
    fn a_table_that_disagrees_with_the_matches_changes_nothing_but_their_order() {
        let matches = [([1, 2], HOME), ([3, 4], HOME), ([1, 3], HOME)];
        let (state, cards, problems) = placed(slots("2019/playoffs"), &[1, 2, 3, 4], &matches);
        assert_eq!((state, problems), (State::Ready, 0));
        assert_eq!(cards, ["1-2", "3-4", "1-3"]);
    }

    #[test]
    fn the_winner_of_a_first_round_match_meets_the_team_that_skipped_it() {
        let matches = [
            ([3, 6], AWAY),
            ([4, 5], HOME),
            ([2, 6], HOME),
            ([1, 4], AWAY),
            ([2, 4], HOME),
        ];
        let (state, cards, _) = placed(slots("2023/playoffs"), &[1, 2, 3, 4, 5, 6], &matches);
        assert_eq!(state, State::Ready);
        assert_eq!(cards, ["4-5", "3-6", "1-4", "2-6", "2-4"]);
    }

    #[test]
    fn a_match_waits_until_we_know_who_won_the_one_before() {
        let four = slots("2019/playoffs");
        let matches = [([1, 4], LEVEL), ([2, 3], HOME), ([1, 2], HOME)];
        let found = placed(four, &[1, 2, 3, 4], &matches);
        let cards = ["1-4", "2-3", "none"].map(String::from).to_vec();
        assert_eq!(found, (State::Unresolved, cards, 1));
    }

    #[test]
    fn a_team_that_lost_cant_play_on() {
        let four = slots("2019/playoffs");
        let matches = [([1, 4], HOME), ([2, 3], HOME), ([1, 3], HOME)];
        let found = placed(four, &[1, 2, 3, 4], &matches);
        let cards = ["1-4", "2-3", "none"].map(String::from).to_vec();
        assert_eq!(found, (State::Mismatch, cards, 1));
    }
}
