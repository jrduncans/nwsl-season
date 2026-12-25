//! The bracket of a knockout stage, such as `/seasons/2016/playoffs`, or a Challenge Cup
//! beside a regular season, such as `/seasons/2022/challenge-cup`. Until the
//! current Playoffs are over, the seeds fill the slots that ASA hasn't listed a
//! match for yet, and each match left to play shows its odds.

use std::collections::{BTreeMap, BTreeSet};

use askama::Template;
use jiff::Timestamp;
use nwsl_engine::forecast_models::Model;
use serde::Serialize;

use super::forecasts::{self, PlayoffOdds, Season};
use super::layout::Layout;
use super::match_list::{self, Group, Listed};
use super::menu::{self, Menu, Section, Tab};
use super::stage::{self, Phase, TeamText};
use super::{Input, Page as Planned, Seeds};
use crate::catalog::{self, Entrant, Kind, Slot, Stage};
use crate::records::{self, Status, Team};

#[derive(Template)]
#[template(path = "bracket.html")]
struct Page<'a> {
    layout: Layout,
    heading: String,
    tabs: &'a [Tab],
    match_list: String,
    state: State,
    /// Why the bracket isn't whole yet, while the seeds fill it.
    waiting: Option<&'static str>,
    /// The regular season's final table, for that note.
    standings: String,
    rounds: Vec<Round>,
    problems: Vec<String>,
    /// ASA's last answer about the current Playoffs' matches couldn't be used.
    out_of_date: bool,
    /// The groups of the match list, results then upcoming, if the matches don't
    /// fit the bracket that the seeds expect.
    published: Option<(Vec<Group>, Vec<Group>)>,
    /// The Challenge Cup matches that led to these.
    group_stage: Option<(Vec<Group>, Vec<Group>)>,
    model: &'static str,
}

pub struct Round {
    pub label: &'static str,
    pub cards: Vec<Card>,
}

/// One match.
pub struct Card {
    pub id: String,
    pub label: String,
    pub details: Option<Details>,
    /// With the bracket's upper team first, so that lines never cross.
    pub sides: [Side; 2],
    /// Its odds, if it's left to play, in the order of the sides.
    pub odds: Option<Odds>,
}

/// A match's odds, as text.
pub struct Odds {
    /// Of the upper side winning in 90 minutes, extra time, and the lower side.
    pub outcomes: [Chance; 3],
    /// Of each side going on, or winning the title in the final.
    pub advance: [String; 2],
    pub is_final: bool,
}

pub struct Chance {
    pub text: String,
    /// Of the bar's width.
    pub share: String,
}

impl Odds {
    pub fn new(odds: PlayoffOdds, is_final: bool) -> Self {
        Self {
            outcomes: odds.outcomes.map(|chance| Chance {
                text: percent(chance),
                share: chance.to_string(),
            }),
            advance: odds.advance.map(percent),
            is_final,
        }
    }

    /// What `advance` is the chance of. Nobody goes on from the final.
    pub fn advance_label(&self) -> &'static str {
        advance_label(self.is_final)
    }
}

/// What a side's chance to go on is called where there is little room.
pub fn advance_label(is_final: bool) -> &'static str {
    if is_final { "Champion" } else { "Advance" }
}

pub fn percent(chance: f64) -> String {
    format!("{:.1}%", chance * 100.0)
}

pub struct Details {
    pub match_id: String,
    pub path: Option<String>,
    pub kickoff: Timestamp,
    /// How it was decided, if not in 90 minutes.
    pub facts: String,
}

impl Card {
    pub fn path(&self) -> Option<&String> {
        self.details.as_ref()?.path.as_ref()
    }

    pub fn has_score(&self) -> bool {
        self.sides[0].score.is_some()
    }

    fn has_xg(&self) -> bool {
        self.sides[0].xg.is_some()
    }

    fn shootout(&self) -> Option<[u32; 2]> {
        Some([self.sides[0].shootout?, self.sides[1].shootout?])
    }

    /// The name of each side, known once the odds are.
    fn names(&self) -> [&str; 2] {
        self.sides.each_ref().map(|side| side.name.as_str())
    }

    fn codes(&self) -> [&str; 2] {
        self.sides
            .each_ref()
            .map(|side| side.team.as_ref().map_or("", |team| team.code.as_str()))
    }
}

pub struct Side {
    pub team: Option<TeamText>,
    /// What to call it until its team is known.
    pub name: String,
    /// "winner" or "loser", once there is one.
    pub result: Option<&'static str>,
    /// The card that its team came from.
    pub source: Option<String>,
    /// How its team got here, until the match has a winner.
    caption: Option<String>,
    pub score: Option<u32>,
    pub shootout: Option<u32>,
    xg: Option<String>,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    phase: Phase,
    menu: Menu,
    tabs: Vec<Tab>,
    /// The address of the season's standings, or nothing if it has none.
    standings: String,
    bracket: Bracket<'a>,
    out_of_date: bool,
    /// The matches, as the match list has them, if they don't fit the bracket
    /// that the seeds expect, or one has no winner. The page lists them below it then.
    published: Option<Listed<'a>>,
    group_stage: Option<Listed<'a>>,
}

/// A knockout stage's matches, and what puts them in their slots. The home page shows
/// them too.
#[derive(Serialize)]
pub struct Bracket<'a> {
    // These two are from the catalog, and a change to it draws every page again.
    #[serde(skip)]
    stage: &'static Stage,
    #[serde(skip)]
    slots: &'static [Slot],
    /// Every team that a slot can show.
    teams: BTreeMap<&'a String, &'a Team>,
    seeds: Seeds<'a>,
    /// The team with each seed, if the seeds decide the bracket.
    expected: Option<Expected<'a>>,
    /// In order of kickoff.
    matches: Vec<Match<'a>>,
    /// The odds of each slot that is left to play, in the order of its teams.
    odds: Vec<Option<PlayoffOdds>>,
}

/// The team with each seed. A seed that the rules couldn't settle has none.
type Expected<'a> = BTreeMap<usize, &'a String>;

#[derive(Serialize)]
pub struct Match<'a> {
    pub id: &'a String,
    kickoff: Timestamp,
    teams: [&'a String; 2],
    /// Only a finished match has one.
    score: Option<[u32; 2]>,
    shootout: Option<[u32; 2]>,
    extra_time: bool,
    xg: Option<[f64; 2]>,
    // These two are only for the odds, which are facts of their own.
    #[serde(skip)]
    stadium: Option<&'a String>,
    #[serde(skip)]
    is_upcoming: bool,
}

/// The facts of each match in a record.
fn matches(record: &records::Stage) -> Vec<Match<'_>> {
    record.matches.iter().map(Match::of).collect()
}

impl<'a> Match<'a> {
    fn of(m: &'a records::Match) -> Self {
        Match {
            id: &m.id,
            kickoff: m.kickoff,
            teams: [&m.home, &m.away],
            score: m.score.filter(|_| m.status == Status::FullTime),
            shootout: m.shootout,
            extra_time: m.extra_time == Some(true),
            xg: m.xg.as_ref().map(|xg| xg.all),
            stadium: m.stadium.as_ref(),
            is_upcoming: m.status == Status::PreMatch,
        }
    }

    fn winner(&self) -> Option<&'a String> {
        let side = stage::winner(self.score?, self.shootout)?;
        Some(self.teams[side])
    }
}

/// Whether a stage is a Challenge Cup that was played beside a regular season. It's a tab
/// of the season's matches then.
fn is_beside_season(stage: &Stage, input: &Input) -> bool {
    let mut season = input.catalog.season(stage.season);
    matches!(stage.kind, Kind::CupKnockout | Kind::CupFinal)
        && season.any(|other| other.league.is_some())
}

/// The address of a knockout stage's page.
pub fn address(stage: &Stage, input: &Input) -> String {
    if is_beside_season(stage, input) {
        stage::challenge_cup(stage.season)
    } else {
        stage.path()
    }
}

/// Plans the page from a knockout stage's record.
pub fn page<'a>(
    stage: &'static Stage,
    slots: &'static [Slot],
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let bracket = Bracket::new(stage, slots, record, input)?;
    let is_seeded = bracket.expected.is_some();
    let published = (is_seeded && bracket.is_broken())
        .then(|| match_list::listed(stage, record, input, &BTreeMap::new(), &BTreeMap::new()));
    let mut season = input.catalog.season(stage.season);
    let regular = season.find(|other| other.league.is_some());
    let is_tab = is_beside_season(stage, input);
    let section = if is_tab {
        Section::ChallengeCup
    } else {
        Section::Playoffs
    };
    let mut groups = input.stages.iter();
    let groups = groups
        .find(|(other, _)| is_tab && other.season == stage.season && other.kind == Kind::CupGroups);
    let groups = groups.map(|(groups, record)| {
        match_list::listed(groups, record, input, &BTreeMap::new(), &BTreeMap::new())
    });
    let facts = Facts {
        phase,
        menu: Menu::new(input, stage.season, section),
        tabs: if is_tab {
            menu::match_tabs(input, stage.season, section)
        } else {
            Vec::new()
        },
        group_stage: groups.transpose()?,
        standings: regular.map_or_else(String::new, Stage::path),
        out_of_date: is_seeded && input.is_out_of_date(stage),
        published: published.transpose()?,
        bracket,
    };
    Ok(Planned::new(facts, draw))
}

impl<'a> Bracket<'a> {
    pub fn new(
        stage: &'static Stage,
        slots: &'static [Slot],
        record: &'a records::Stage,
        input: &'a Input,
    ) -> Result<Self, String> {
        let matches = matches(record);
        let expected = expected(stage, input);
        let odds = odds(stage, slots, &matches, expected.as_ref(), input)?;
        // The teams that play, and those the seeds put in a slot.
        let mut shown: BTreeSet<&String> = matches.iter().flat_map(|m| m.teams).collect();
        let seeded = slots.iter().flat_map(|slot| slot.from);
        let seeded = seeded.filter_map(|entrant| match entrant {
            Entrant::Seed(seed) => expected.as_ref()?.get(&seed).copied(),
            Entrant::Winner(_) | Entrant::Unknown => None,
        });
        shown.extend(seeded);
        let mut seeds = input.final_seeds(stage);
        seeds.retain(|id, _| shown.contains(id));
        let teams = shown.into_iter().map(|id| match input.teams.get(id) {
            Some(team) => Ok((id, team)),
            None => Err(format!("team {id:?} isn't in the team list")),
        });
        Ok(Self {
            stage,
            slots,
            teams: teams.collect::<Result<_, String>>()?,
            seeds,
            expected,
            matches,
            odds,
        })
    }

    fn placed(&self) -> Placed<'_> {
        placement(
            self.slots,
            &self.matches,
            self.expected.as_ref(),
            &self.seeds,
        )
    }

    /// Whether a match has no winner, or doesn't fit.
    pub fn is_broken(&self) -> bool {
        self.placed().state >= State::Unresolved
    }

    /// Each round's matches, the first round first.
    pub fn rounds(&self) -> Vec<Round> {
        self.rounds_of(&self.placed())
    }

    fn rounds_of(&self, placed: &Placed) -> Vec<Round> {
        let mut rounds: Vec<Round> = Vec::new();
        for (at, slot) in self.slots.iter().enumerate() {
            let label = round_label(slot.round);
            let card = card(self, placed, at);
            match rounds.last_mut() {
                Some(round) if round.label == label => round.cards.push(card),
                _ => rounds.push(Round {
                    label,
                    cards: vec![card],
                }),
            }
        }
        rounds
    }
}

/// The team with each seed, while the seeds decide the bracket. They do that only in
/// the current Playoffs.
fn expected<'a>(stage: &Stage, input: &'a Input) -> Option<Expected<'a>> {
    if stage.kind != Kind::Playoffs || !input.catalog.is_current(stage) {
        return None;
    }
    let seeds = input.final_seeds(stage);
    (!seeds.is_empty()).then(|| seeds.into_iter().map(|(id, seed)| (seed, id)).collect())
}

/// The odds of each slot whose teams are known and whose match is left to play, in the
/// order of the slot's teams. Only the current Playoffs have them, from the default
/// model fitted to the regular season.
fn odds(
    stage: &Stage,
    slots: &[Slot],
    matches: &[Match],
    expected: Option<&Expected>,
    input: &Input,
) -> Result<Vec<Option<PlayoffOdds>>, String> {
    let mut odds = vec![None; slots.len()];
    let (Some(expected), Some((regular, record))) = (expected, input.regular_season(stage.season))
    else {
        return Ok(odds);
    };
    let placed = place_expected(slots, matches, expected);
    if placed.state >= State::Unresolved {
        return Ok(odds);
    }
    let season = Season::new(regular, record, input)?;
    let model = season.playoffs(Model::DEFAULT);
    let seed_of = |id: &String| {
        expected
            .iter()
            .find(|(_, team)| **team == id)
            .map(|(seed, _)| *seed)
    };
    let last = slots.last().map(|slot| slot.round);
    for (at, slot) in slots.iter().enumerate() {
        let [Some(upper), Some(lower)] = placed.teams[at] else {
            continue;
        };
        let m = placed.matches[at];
        if m.is_some_and(|m| !m.is_upcoming) {
            continue;
        }
        let (mut home, mut away) = (upper, lower);
        if m.is_none() && seed_of(home).unwrap_or(0) > seed_of(away).unwrap_or(0) {
            (home, away) = (away, home);
        }
        let mut neutral = Some(slot.round) == last;
        if let Some(m) = m.filter(|_| neutral)
            && let Some(host) = host(&record.matches, m.stadium, m.teams)
        {
            neutral = false;
            if host != home {
                (home, away) = (away, home);
            }
        }
        let Some(found) = model.odds(home, away, neutral) else {
            continue;
        };
        odds[at] = Some(if home == upper {
            found
        } else {
            found.reversed()
        });
    }
    Ok(odds)
}

/// The finalist that plays the final at its usual stadium, the one it used most for
/// home matches in the regular season. This is a guess, because
/// ASA doesn't say whether a stadium is neutral.
pub fn host<'a>(
    regular: &[records::Match],
    stadium: Option<&String>,
    teams: [&'a String; 2],
) -> Option<&'a String> {
    let stadium = stadium?;
    let usual = |team: &String| {
        let mut counts: BTreeMap<&String, usize> = BTreeMap::new();
        for m in regular.iter().filter(|m| &m.home == team) {
            if let Some(stadium) = &m.stadium {
                *counts.entry(stadium).or_default() += 1;
            }
        }
        let most = counts.values().max().copied()?;
        let mut used_most = counts.into_iter().filter(|(_, count)| *count == most);
        match (used_most.next(), used_most.next()) {
            (Some((stadium, _)), None) => Some(stadium),
            _ => None,
        }
    };
    let hosts: Vec<_> = teams
        .into_iter()
        .filter(|team| usual(team) == Some(stadium))
        .collect();
    // Two finalists that share a stadium have no edge.
    match hosts[..] {
        [host] => Some(host),
        _ => None,
    }
}

/// The odds of each match in the current Playoffs that is left to play, by its ID,
/// in the order of its home and away teams, and whether it is the final.
pub fn match_odds<'a>(
    stage: &Stage,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<BTreeMap<&'a String, (PlayoffOdds, bool)>, String> {
    let Some(slots) = stage.bracket() else {
        return Ok(BTreeMap::new());
    };
    let matches = matches(record);
    let expected = expected(stage, input);
    let odds = odds(stage, slots, &matches, expected.as_ref(), input)?;
    let Some(expected) = &expected else {
        return Ok(BTreeMap::new());
    };
    let placed = place_expected(slots, &matches, expected);
    let last = slots.last().map(|slot| slot.round);
    let found = placed.matches.iter().zip(slots).zip(odds);
    let found = found.filter_map(|((m, slot), odds)| {
        let id = m.as_ref()?.id;
        let m = record.matches.iter().find(|m| m.id == *id)?;
        Some((&m.id, (odds?, Some(slot.round) == last)))
    });
    Ok(found.collect())
}

/// A match in a slot of the current Playoffs.
pub struct Slotted<'a> {
    pub id: &'a String,
    /// Home first, as in the record.
    pub teams: [&'a String; 2],
    pub winner: Option<&'a String>,
    pub stadium: Option<&'a String>,
}

/// The match in each slot while the seeds, by place, decide the bracket. None if a
/// match fits no slot, or we can't tell which, because one before it has no winner.
pub fn slotted<'a>(
    slots: &[Slot],
    matches: impl Iterator<Item = &'a records::Match>,
    seeds: &BTreeMap<usize, &'a String>,
) -> Option<Vec<Option<Slotted<'a>>>> {
    let records: Vec<&'a records::Match> = matches.collect();
    let matches: Vec<_> = records.iter().map(|m| Match::of(m)).collect();
    let placed = place_expected(slots, &matches, seeds);
    if placed.state >= State::Unresolved {
        return None;
    }
    let slotted = placed.matches.iter().map(|m| {
        let placed = (*m)?;
        let at = matches
            .iter()
            .position(|other| std::ptr::eq(other, placed))?;
        let m = records[at];
        Some(Slotted {
            id: &m.id,
            teams: [&m.home, &m.away],
            winner: Match::of(m).winner(),
            stadium: m.stadium.as_ref(),
        })
    });
    Some(slotted.collect())
}

/// Each match's slot, as the page shows it.
fn placement<'a>(
    slots: &[Slot],
    matches: &'a [Match<'a>],
    expected: Option<&Expected<'a>>,
    seeds: &Seeds,
) -> Placed<'a> {
    if let Some(expected) = expected {
        return place_expected(slots, matches, expected);
    }
    place(slots, matches, seeds)
}

/// The round of each match that the bracket has a slot for, by its ID, and whether
/// that round is the final.
pub fn rounds<'a>(
    stage: &Stage,
    record: &'a records::Stage,
    input: &'a Input,
) -> BTreeMap<&'a String, (&'static str, bool)> {
    let Some(slots) = stage.bracket() else {
        return BTreeMap::new();
    };
    let matches = matches(record);
    let expected = expected(stage, input);
    let seeds = input.seeds(stage, record);
    let placed = placement(slots, &matches, expected.as_ref(), &seeds);
    let last = slots.last().map(|slot| slot.round);
    let found = placed.matches.iter().zip(slots);
    found
        .filter_map(|(m, slot)| {
            let id = m.as_ref()?.id;
            let m = record.matches.iter().find(|m| m.id == *id)?;
            let round = (round_label(slot.round), Some(slot.round) == last);
            Some((&m.id, round))
        })
        .collect()
}

fn draw(facts: &Facts) -> Result<String, String> {
    let bracket = &facts.bracket;
    let stage = bracket.stage;
    let placed = bracket.placed();
    let waiting = match (&bracket.expected, placed.state) {
        (None, _) | (_, State::Ready) => None,
        _ if bracket.matches.is_empty() => {
            Some("ASA hasn't published the playoff schedule yet, or this site hasn't picked it up.")
        }
        _ => Some(
            "ASA hasn't published the rest of the playoff schedule yet, or this site hasn't picked it up.",
        ),
    };
    let is_tab = !facts.tabs.is_empty();
    let season = stage.season;
    let (address, heading) = match (stage.kind, is_tab) {
        (Kind::Playoffs, _) => (stage.path(), format!("{season} playoffs")),
        (_, true) => (stage::challenge_cup(season), format!("{season} matches")),
        (_, false) => (stage.path(), format!("{season} Challenge Cup playoffs")),
    };
    let (title, description) = if stage.kind == Kind::CupFinal {
        (
            format!("{season} NWSL Challenge Cup final"),
            format!("The {season} NWSL Challenge Cup final, with the matchup and result."),
        )
    } else {
        let name = match stage.kind {
            Kind::Playoffs => stage::adjective(stage),
            _ => format!("{season} NWSL Challenge Cup"),
        };
        (
            format!("{name} bracket"),
            format!("Every round of the {name} bracket, with matchups and results."),
        )
    };
    let mut layout = Layout::new(&address, title, description, facts.menu.clone())
        .with_stage(stage.key(), facts.phase);
    if bracket.matches.is_empty() {
        // A stage without matches shows no fetch time.
        layout.last_fetched = None;
    }
    let page = Page {
        layout,
        heading,
        tabs: &facts.tabs,
        match_list: stage::matches(season),
        state: placed.state,
        waiting,
        standings: facts.standings.clone(),
        rounds: bracket.rounds_of(&placed),
        problems: placed.problems,
        out_of_date: facts.out_of_date,
        published: facts.published.as_ref().map(match_list::groups),
        group_stage: facts.group_stage.as_ref().map(match_list::groups),
        model: forecasts::DEFAULT_NAME,
    };
    page.render().map_err(|error| error.to_string())
}

/// From the best to the worst.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum State {
    /// The seeds fill it, but ASA hasn't listed a match.
    Empty,
    /// ASA has listed some of the matches.
    Partial,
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
            Self::Empty => "empty",
            Self::Partial => "partial",
            Self::Ready => "ready",
            Self::Unresolved => "unresolved",
            Self::Mismatch => "format_mismatch",
        }
    }
}

struct Placed<'a> {
    /// The match in each slot.
    matches: Vec<Option<&'a Match<'a>>>,
    /// The teams of each slot, in the order of its entrants, once the seeds or the
    /// winners before have told them. Only while the seeds decide the bracket.
    teams: Vec<[Option<&'a String>; 2]>,
    state: State,
    problems: Vec<String>,
}

/// Why a bracket isn't whole.
enum Problem {
    /// We can't tell a match's slot, because an earlier one has no winner.
    Waits,
    /// A match's teams didn't win their way to any slot it could have.
    Impossible,
    /// A match ended level, and so did its shootout if it had one.
    Level { shootout: bool },
    /// A match fits no slot that the seeds and the winners before leave for it.
    Unexpected(String),
}

impl<'a> Placed<'a> {
    fn new(slots: usize) -> Self {
        Self {
            matches: vec![None; slots],
            teams: vec![[None; 2]; slots],
            state: State::Ready,
            problems: Vec::new(),
        }
    }

    /// Keeps the worst state so far, and what to say about each problem.
    fn add(&mut self, problem: Problem) {
        let (state, text) = match problem {
            Problem::Waits => (
                State::Unresolved,
                Some(
                    "later-round source game cannot be assigned until fixed prior-round winners are known".into(),
                ),
            ),
            Problem::Impossible => (
                State::Mismatch,
                Some("source game participants do not match any fixed prior-round winners".into()),
            ),
            Problem::Level { shootout } => (
                State::Unresolved,
                shootout.then(|| "tied source game has no valid unequal shootout tally".into()),
            ),
            Problem::Unexpected(id) => (
                State::Mismatch,
                Some(format!(
                    "Published game {id} cannot be matched to resolved final seeds or known advancement. It may disagree with the expected bracket or require unresolved participants/results; view the published matches."
                )),
            ),
        };
        self.state = self.state.max(state);
        self.problems.extend(text);
    }

    /// Puts a match in a slot.
    fn put(&mut self, at: usize, m: &'a Match<'a>) {
        self.matches[at] = Some(m);
        self.teams[at] = m.teams.map(Some);
        if m.score.is_some() && m.winner().is_none() {
            self.add(Problem::Level {
                shootout: m.shootout.is_some(),
            });
        }
    }

    fn winner(&self, slot: usize) -> Option<&'a String> {
        self.matches[slot]?.winner()
    }
}

/// Finds each match's slot. They are played round by round, so the order of kickoff
/// tells the round. Within it, the winners of earlier rounds have to be in the right
/// slot. Seeds only help to choose between slots: the matches say who played, even
/// if a correction to the regular season changes its table later.
fn place<'a>(slots: &[Slot], matches: &'a [Match<'a>], seeds: &Seeds) -> Placed<'a> {
    let mut placed = Placed::new(slots.len());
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

/// Finds each match's slot while the seeds decide the bracket.
/// A match goes in a slot only if it is between the teams that
/// the seeds or the winners before put there, so a round that ASA has only partly
/// listed can't land in the wrong slots. Where a seed is unsettled, a match takes the
/// one slot that can hold it.
fn place_expected<'a>(
    slots: &[Slot],
    matches: &'a [Match<'a>],
    expected: &Expected<'a>,
) -> Placed<'a> {
    let mut placed = Placed::new(slots.len());
    for (at, slot) in slots.iter().enumerate() {
        placed.teams[at] = slot.from.map(|entrant| match entrant {
            Entrant::Seed(seed) => expected.get(&seed).copied(),
            Entrant::Winner(_) | Entrant::Unknown => None,
        });
    }
    let seeded: BTreeSet<&String> = expected.values().copied().collect();
    let mut used = vec![false; matches.len()];
    let mut ambiguous = vec![false; matches.len()];
    let mut start = 0;
    for round in slots.chunk_by(|a, b| a.round == b.round) {
        let here = start..start + round.len();
        start = here.end;
        for (n, m) in matches.iter().enumerate() {
            if used[n] {
                continue;
            }
            for at in here.clone() {
                let [Some(upper), Some(lower)] = placed.teams[at] else {
                    continue;
                };
                if !is_between(m, upper, lower) || placed.matches[at].is_some() {
                    continue;
                }
                placed.put(at, m);
                used[n] = true;
                break;
            }
        }
        for (n, m) in matches.iter().enumerate() {
            if used[n] {
                continue;
            }
            let mut fits = here.clone().filter(|at| {
                let is_seeded = slots[*at]
                    .from
                    .iter()
                    .all(|e| matches!(e, Entrant::Seed(_)));
                is_seeded
                    && placed.matches[*at].is_none()
                    && fits_unsettled(m, placed.teams[*at], &seeded)
            });
            match (fits.next(), fits.next()) {
                (Some(at), None) => {
                    placed.put(at, m);
                    used[n] = true;
                }
                (Some(_), Some(_)) => ambiguous[n] = true,
                _ => {}
            }
        }
        // The winners go on to slots that haven't a match yet.
        for at in 0..slots.len() {
            if placed.matches[at].is_some() {
                continue;
            }
            let from: Vec<_> = winners_from(&slots[at]).collect();
            let winners: Option<Vec<_>> = from.iter().map(|slot| placed.winner(*slot)).collect();
            match winners.as_deref() {
                // The team that skipped a round stays first.
                Some([winner]) => placed.teams[at][1] = Some(winner),
                Some([upper, lower]) => placed.teams[at] = [Some(upper), Some(lower)],
                _ => {}
            }
        }
    }
    let mut waits = false;
    for (n, m) in matches.iter().enumerate() {
        if ambiguous[n] && !used[n] {
            waits = true;
        } else if !used[n] {
            placed.add(Problem::Unexpected(m.id.clone()));
        }
    }
    if placed.state == State::Ready {
        placed.state = if waits {
            State::Unresolved
        } else if used.iter().filter(|used| **used).count() == slots.len() {
            State::Ready
        } else if matches.is_empty() {
            State::Empty
        } else {
            State::Partial
        };
    }
    placed
}

/// Whether a match is between these two teams, either way round.
fn is_between(m: &Match, upper: &String, lower: &String) -> bool {
    let [home, away] = m.teams;
    (home == upper && away == lower) || (home == lower && away == upper)
}

/// Whether a match could be in a slot that waits for a seed that the rules haven't
/// settled: it has the teams the slot has, and no other team with a seed.
fn fits_unsettled(m: &Match, teams: [Option<&String>; 2], seeded: &BTreeSet<&String>) -> bool {
    if teams.iter().all(Option::is_some) {
        return false;
    }
    let mut others = m
        .teams
        .into_iter()
        .filter(|team| !teams.contains(&Some(*team)));
    let has_others_seeded = others.any(|team| seeded.contains(team));
    let has_slot_teams = teams.iter().flatten().all(|team| m.teams.contains(team));
    !has_others_seeded && has_slot_teams
}

fn card(bracket: &Bracket, placed: &Placed, at: usize) -> Card {
    let Bracket { stage, slots, .. } = bracket;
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
            (None, source) => placed.teams[at][row].or_else(|| placed.winner(source?)),
        };
        let team = id.map(|id| {
            let seed = bracket.seeds.get(id).copied();
            TeamText::new(id, bracket.teams[id]).with_seed(seed)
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
            match_id: m.id.clone(),
            path: stage::match_path(stage, m.id),
            kickoff: m.kickoff,
            facts: decided
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
        }
    });
    let odds = bracket.odds[at].map(|odds| {
        let upper = m.map_or(0, |_| rows[0]);
        let odds = if upper == 0 { odds } else { odds.reversed() };
        let last = slots.last().map(|slot| slot.round);
        Odds::new(odds, Some(slots[at].round) == last)
    });
    Card {
        id: card_id(slots, at),
        label: card_label(slots, at),
        details,
        sides: [side(0), side(1)],
        odds,
    }
}

pub fn round_label(round: catalog::Round) -> &'static str {
    match round {
        catalog::Round::Quarterfinals => "Quarterfinals",
        catalog::Round::Semifinals => "Semifinals",
        catalog::Round::Final => "Final",
    }
}

/// The name of a slot, such as "Semifinal 2".
pub fn card_label(slots: &[Slot], at: usize) -> String {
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
pub fn card_id(slots: &[Slot], at: usize) -> String {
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

    fn played(teams: &[String; 10], sides: [usize; 2], score: Option<[u32; 2]>) -> Match<'_> {
        Match {
            id: &teams[0],
            kickoff: Timestamp::UNIX_EPOCH,
            teams: sides.map(|n| &teams[n]),
            score,
            shootout: None,
            extra_time: false,
            xg: None,
            stadium: None,
            is_upcoming: score.is_none(),
        }
    }

    /// Each slot's match, as its teams.
    fn cards(placed: &Placed) -> Vec<String> {
        let cards = placed.matches.iter().map(|m| match m {
            Some(m) => format!("{}-{}", m.teams[0], m.teams[1]),
            None => "none".into(),
        });
        cards.collect()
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
            .map(|(sides, score)| played(&teams, *sides, Some(*score)))
            .collect();
        let placed = place(slots, &matches, &seeds);
        (placed.state, cards(&placed), placed.problems.len())
    }

    /// The same while the seeds decide the bracket, with matches that may be left to
    /// play. Returns each slot's teams as well.
    fn expected(
        slots: &[Slot],
        with_seeds: &[usize],
        matches: &[([usize; 2], Option<[u32; 2]>)],
    ) -> (State, Vec<String>, Vec<String>) {
        let teams = teams();
        let seeds = with_seeds.iter().map(|n| (*n, &teams[*n])).collect();
        let matches: Vec<_> = matches
            .iter()
            .map(|(sides, score)| played(&teams, *sides, *score))
            .collect();
        let placed = place_expected(slots, &matches, &seeds);
        let sides = placed.teams.iter().map(|sides| {
            let side = |team: Option<&String>| team.map_or("?".into(), Clone::clone);
            format!("{}-{}", side(sides[0]), side(sides[1]))
        });
        (placed.state, cards(&placed), sides.collect())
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
    fn the_seeds_fill_the_slots_until_asa_lists_their_matches() {
        let eight = slots("2026/playoffs");
        let all = [1, 2, 3, 4, 5, 6, 7, 8];
        let (state, cards, sides) = expected(eight, &all, &[]);
        assert_eq!(state, State::Empty);
        assert!(cards.iter().all(|card| card == "none"));
        assert_eq!(sides[..5], ["1-8", "4-5", "2-7", "3-6", "?-?"]);
        // A semifinal listed before the last quarterfinal goes where its teams do.
        let matches = [
            ([5, 4], Some(AWAY)),
            ([1, 8], Some(HOME)),
            ([2, 7], Some(HOME)),
            ([1, 4], None),
        ];
        let (state, cards, sides) = expected(eight, &all, &matches);
        assert_eq!(state, State::Partial);
        assert_eq!(cards[..5], ["1-8", "5-4", "2-7", "none", "1-4"]);
        // A slot is filled only once both teams are known.
        assert_eq!(sides[5..], ["?-?", "?-?"]);
    }

    #[test]
    fn a_match_takes_the_one_slot_an_unsettled_seed_leaves_for_it() {
        let eight = slots("2026/playoffs");
        // Seeds 4 and 5 were level.
        let seeds = [1, 2, 3, 6, 7, 8];
        let (state, cards, _) = expected(eight, &seeds, &[([4, 5], None)]);
        assert_eq!(state, State::Partial);
        assert_eq!(cards[1], "4-5");
        let (state, cards, _) = expected(eight, &seeds, &[([1, 2], None)]);
        assert_eq!(state, State::Mismatch);
        assert!(cards.iter().all(|card| card == "none"));
    }

    #[test]
    fn a_finalist_hosts_only_at_the_stadium_it_used_most() {
        let at_home = |home: &str, stadium: &str| records::Match {
            id: "regular".into(),
            kickoff: Timestamp::UNIX_EPOCH,
            matchday: None,
            home: home.into(),
            away: "9".into(),
            stadium: Some(stadium.into()),
            status: Status::FullTime,
            score: Some([1, 0]),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: None,
        };
        // Team 2 used two stadiums as much as each other.
        let regular = [
            at_home("1", "a"),
            at_home("1", "a"),
            at_home("1", "b"),
            at_home("2", "c"),
            at_home("2", "d"),
        ];
        let teams = teams();
        let host_at = |stadium: &str| {
            let stadium = stadium.to_owned();
            let final_match = played(&teams, [2, 1], None);
            host(&regular, Some(&stadium), final_match.teams).cloned()
        };
        assert_eq!(host_at("a"), Some("1".into()));
        assert_eq!(host_at("b"), None);
        assert_eq!(host_at("c"), None);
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
