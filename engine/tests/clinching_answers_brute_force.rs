//! Checks the one-line clinching answers without Go: plays out every
//! combination of the last results, and finishes small leagues with every low
//! scoreline. What it expects comes only from adding up points and from the
//! table that `standings.rs` ranks.

mod common;

use std::collections::{HashMap, HashSet};
use std::fmt::Debug;

use common::{Random, on_all_cores};
use nwsl_engine::clinching::Played;
use nwsl_engine::clinching_answers::{
    Answer, AnswerKind, AnswerRow, Answers, AssumedTiebreak, LineState, Match, Request, RivalLimit,
    ScoreRecord, Tiebreak, answer,
};
use nwsl_engine::standings::{Game, Order, Record, Rules, rank, records};
use serde::Deserialize;

const RESULTS: [Played; 3] = [Played::HomeWin, Played::Draw, Played::AwayWin];

/// The record before 2026.
const RECORD: ScoreRecord = ScoreRecord {
    margin: 6,
    goals: 7,
};

// --- What the answers say ---

/// A season outcome, missing one, or an exact finish: it happens when the number
/// of teams that finish ahead is from `low` to `high`.
struct Question {
    name: String,
    low: usize,
    high: usize,
    /// Whether the answers say that it can happen, and that it can fail to.
    /// Nothing says whether an exact finish can fail.
    can: bool,
    can_fail: Option<bool>,
    /// What is said for each [`set`] of the team's own results. A set with
    /// nothing said is missing.
    said: HashMap<usize, Answer>,
}

impl Question {
    fn holds(&self, ahead: usize) -> bool {
        (self.low..=self.high).contains(&ahead)
    }
}

const NEVER: Answer = Answer {
    kind: AnswerKind::No,
    need: 0,
    rivals: vec![],
    matter: 0,
    assumed: vec![],
};

/// A number for each set of results of the same matches.
fn set(results: &[Played]) -> usize {
    results
        .iter()
        .fold(0, |set, &result| 3 * set + result as usize)
}

/// Every way that a number of matches can end.
fn every_result(matches: usize) -> Vec<Vec<Played>> {
    (0..matches).fold(vec![vec![]], |sets, _| {
        let longer =
            |results: &Vec<Played>| RESULTS.map(|next| [results.as_slice(), &[next]].concat());
        sets.iter().flat_map(longer).collect()
    })
}

fn by_own_results<'a>(rows: impl IntoIterator<Item = &'a AnswerRow>) -> HashMap<usize, Answer> {
    let mut said = HashMap::new();
    for row in rows {
        for own in &row.own {
            let again = said.insert(set(own), row.answer.clone());
            assert!(again.is_none(), "two answers for {own:?}");
        }
    }
    said
}

/// Everything the answers say, as questions to check.
fn questions(request: &Request, answers: &Answers) -> Vec<Question> {
    let own = every_result(answers.games.len());
    let mut all = vec![];
    for line in &answers.lines {
        let (can, can_fail) = (
            line.state != LineState::Impossible,
            line.state != LineState::Clinched,
        );
        all.push(Question {
            name: format!("top {}", line.top_k),
            low: 0,
            high: line.top_k - 1,
            can,
            can_fail: Some(can_fail),
            said: by_own_results(&line.rows),
        });
        assert_eq!(line.misses.is_some(), request.complete);
        if let Some(misses) = &line.misses {
            all.push(Question {
                name: format!("missing the top {}", line.top_k),
                low: line.top_k,
                high: usize::MAX,
                can: can_fail,
                can_fail: Some(can),
                said: by_own_results(misses),
            });
        }
    }
    for question in &all {
        assert_eq!(question.said.len(), own.len(), "{}", question.name);
        // With no limit on rivals, a list of all of them always works.
        let many = |answer: &Answer| answer.kind == AnswerKind::Many;
        assert!(!request.complete || !question.said.values().any(many));
    }
    for place in 1..=request.places {
        let finish = answers.finishes.iter().find(|f| f.place == place);
        let mut said = finish.map_or_else(HashMap::new, |finish| {
            by_own_results(finish.rows.iter().chain(&finish.rare))
        });
        // The ways to a finish are all there or not given, so the results that
        // are left out can't reach it.
        if finish.is_none() || !said.is_empty() {
            for own in &own {
                said.entry(set(own)).or_insert(NEVER);
            }
        }
        all.push(Question {
            name: format!("place {place}"),
            low: place - 1,
            high: place - 1,
            can: finish.is_some(),
            can_fail: None,
            said,
        });
    }
    all
}

/// Whether a rival does what its limit says, once it has taken `points` from
/// the matches that the limit names.
fn meets(limit: &RivalLimit, points: i32, team_ahead: bool) -> bool {
    if points == limit.points && limit.tiebreak.is_some() {
        team_ahead != limit.ahead
    } else if limit.ahead {
        points >= limit.points
    } else {
        points <= limit.points
    }
}

/// Whether an answer says that its question's outcome happens, or `None` when
/// it doesn't say.
fn says(answer: &Answer, meets: impl Fn(&RivalLimit) -> bool) -> Option<bool> {
    match answer.kind {
        AnswerKind::Yes => Some(true),
        AnswerKind::No => Some(false),
        AnswerKind::Needs => {
            Some(answer.rivals.iter().filter(|limit| meets(limit)).count() >= answer.need)
        }
        AnswerKind::Many => None,
    }
}

// --- Seasons ---

fn points(result: Played) -> [i32; 2] {
    match result {
        Played::HomeWin => [3, 0],
        Played::Draw => [1, 1],
        Played::AwayWin => [0, 3],
    }
}

/// The points that the league took from a team.
fn taken_from(request: &Request, team: usize) -> i32 {
    request.deductions.get(team).map_or(0, |d| d.cast_signed())
}

/// Every team's record, with what the league took from it.
fn all_records(request: &Request, games: &[Game]) -> Vec<Record> {
    let mut all = records(request.teams, games);
    for (team, record) in all.iter_mut().enumerate() {
        record.deducted = taken_from(request, team);
    }
    all
}

fn result([home, away]: [i32; 2]) -> Played {
    match home.cmp(&away) {
        std::cmp::Ordering::Greater => Played::HomeWin,
        std::cmp::Ordering::Equal => Played::Draw,
        std::cmp::Ordering::Less => Played::AwayWin,
    }
}

fn plays(m: &Match, team: usize) -> bool {
    m.home == team || m.away == team
}

/// The matches still to play that have no assumed result.
fn open(matches: &[Match]) -> Vec<usize> {
    (0..matches.len())
        .filter(|&at| matches[at].score.is_none() && matches[at].assumed.is_none())
        .collect()
}

/// Whether a score is one that past matches have had.
fn within(record: ScoreRecord, [home, away]: [i32; 2]) -> bool {
    home.max(away) <= record.goals && (home - away).abs() <= record.margin
}

/// How many teams finish ahead of each, with `team` first or last of any that
/// only disciplinary points could separate it from. `records` are those of `games`.
fn places(records: &[Record], games: &[Game], team: usize, first: bool) -> Vec<usize> {
    let teams = records.len();
    // Teams that the rules can't separate stay in the order of their numbers.
    let end = if first { 0 } else { teams - 1 };
    let number = |at: usize| match at {
        at if at == team => end,
        at if at == end => team,
        at => at,
    };
    let games: Vec<Game> = games
        .iter()
        .map(|game| Game {
            home: number(game.home),
            away: number(game.away),
            goals: game.goals,
        })
        .collect();
    let mut records = records.to_vec();
    records.swap(team, end);
    let table = rank(Rules::Since2022, Order::Total, &records, &games);
    let mut places = vec![0; teams];
    for (at, place) in table.iter().enumerate() {
        places[number(place.team)] = at;
    }
    places
}

// --- Every combination of results ---

/// Which of two teams level on points some scoreline puts first.
#[derive(Clone, Copy, Default, Debug)]
struct Orders {
    ahead: bool,
    behind: bool,
    /// Some scoreline leaves only head-to-head to separate them.
    level: bool,
}

impl Orders {
    fn add(&mut self, team_ahead: bool) {
        self.ahead |= team_ahead;
        self.behind |= !team_ahead;
    }

    /// Head-to-head could be among three teams, so no pair settles it.
    fn leave_level_open(&mut self) {
        self.ahead |= self.level;
        self.behind |= self.level;
    }
}

/// The most goals a team scores in a match when looking for an exact tie.
const MOST_FOR_TIE: i32 = 8;

/// Whether any scores of up to [`MOST_FOR_TIE`] goals a team leave teams 0 and 1
/// level on goal difference and goals scored. It tries them all, so unlike random
/// scores it can't miss a tie that only a few of them give.
fn can_tie(games: &[Game], left: &[(usize, Option<Played>)]) -> bool {
    // What team 0 gains on team 1 in goal difference and in goals scored.
    let gain = |game: &Game, [home, away]: [i32; 2]| {
        let side = |team| i32::from(team == 0) - i32::from(team == 1);
        let (h, a) = (side(game.home), side(game.away));
        [(h - a) * (home - away), h * home + a * away]
    };
    let add = |[a, b]: [i32; 2], [c, d]: [i32; 2]| [a + c, b + d];
    let now = (0..games.len())
        .filter(|at| left.iter().all(|(open, _)| open != at))
        .fold([0; 2], |now, at| {
            add(now, gain(&games[at], games[at].goals))
        });
    let every_gain = |left: &[(usize, Option<Played>)]| {
        left.iter()
            .fold(HashSet::from([[0; 2]]), |gains, &(at, fixed)| {
                let scores = (0..=MOST_FOR_TIE)
                    .flat_map(|home| (0..=MOST_FOR_TIE).map(move |away| [home, away]))
                    .filter(|&score| Some(result(score)) == fixed);
                let more: HashSet<_> = scores.map(|score| gain(&games[at], score)).collect();
                gains
                    .iter()
                    .flat_map(|&gain| more.iter().map(move |&more| add(gain, more)))
                    .collect()
            })
    };
    let (one, two) = left.split_at(left.len() / 2);
    let two = every_gain(two);
    every_gain(one).into_iter().any(|gain| {
        let [difference, goals] = add(now, gain);
        two.contains(&[-difference, -goals])
    })
}

/// A margin that outweighs any goal difference and several other matches.
const WIDE: i32 = 1000;

/// Plays both teams' matches out with many scorelines, some small and some
/// huge, over every set of the rival's results that leaves the two level on
/// points. Returns the orders that the table gives, for every scoreline and for
/// only those within the record. `fixed` has the results of all other matches.
fn level_orders(
    request: &Request,
    fixed: &[Option<Played>],
    rival: usize,
    random: &mut Random,
) -> [Orders; 2] {
    let team = request.team;
    // A table of only these two: the team is 0 and the rival is 1. Nothing asks
    // about 2, any other team.
    let number = |at: usize| match at {
        at if at == team => 0,
        at if at == rival => 1,
        _ => 2,
    };
    let mut games = vec![];
    let mut left = vec![];
    let mut free = vec![];
    for (m, &fixed) in request.matches.iter().zip(fixed) {
        if !plays(m, team) && !plays(m, rival) {
            continue;
        }
        if m.score.is_none() {
            if fixed.is_none() {
                free.push(left.len());
            }
            left.push((games.len(), fixed));
        }
        games.push(Game {
            home: number(m.home),
            away: number(m.away),
            goals: m.score.unwrap_or_default(),
        });
    }
    let mut found = [Orders::default(); 2];
    for results in every_result(free.len()) {
        for (&at, result) in free.iter().zip(results) {
            left[at].1 = Some(result);
        }
        // Every mix of narrow and wide margins, and of few and many goals, first
        // within the record and then far past it. They show each order that no
        // single score has to be exact for. Random scores find the rest.
        let mut level = false;
        let mut same_wins = false;
        let mixes = 4usize.pow(left.len() as u32);
        for sample in 0..2 * mixes + 100 {
            let mut usual = true;
            for (i, &(at, result)) in left.iter().enumerate() {
                let result = result.expect("a result for every match");
                let (margin, low) = if sample < 2 * mixes {
                    let mix = (sample % mixes) >> (2 * i);
                    let (wide, most) = if sample < mixes {
                        (request.record.margin.max(1), request.record.goals.max(1))
                    } else {
                        (WIDE, 2 * WIDE)
                    };
                    let margin = if mix & 1 == 0 { 1 } else { wide };
                    let scored = if result == Played::Draw { 0 } else { margin };
                    (margin, if mix & 2 == 0 { 0 } else { most - scored })
                } else {
                    let spread = [1, 2, 3, 7][sample % 4];
                    let margin = 1 + random.below(spread) as i32;
                    (margin, random.below(spread + 1) as i32)
                };
                games[at].goals = match result {
                    Played::HomeWin => [low + margin, low],
                    Played::Draw => [low, low],
                    Played::AwayWin => [low, low + margin],
                };
                usual &= within(request.record, games[at].goals);
            }
            let mut both = records(2, &games);
            for (record, team) in both.iter_mut().zip([team, rival]) {
                record.deducted = taken_from(request, team);
            }
            if both[0].points() != both[1].points() {
                break;
            }
            same_wins = both[0].wins == both[1].wins;
            let [team, rival] =
                [&both[0], &both[1]].map(|r| (r.goal_difference(), r.wins, r.goals_for));
            level |= team == rival;
            for first in [true, false] {
                let places = places(&both, &games, 0, first);
                let team_ahead = places[0] < places[1];
                found[0].add(team_ahead);
                if usual {
                    found[1].add(team_ahead);
                }
            }
        }
        found[0].level |= level || same_wins && can_tie(&games, &left);
    }
    found
}

/// The points that each team takes from some matches, four bits a team, for
/// every combination of their results.
fn every_total(matches: &[&Match]) -> Vec<u64> {
    matches.iter().fold(vec![0], |totals, m| {
        let add = RESULTS.map(|result| {
            let [home, away] = points(result);
            ((home as u64) << (4 * m.home)) + ((away as u64) << (4 * m.away))
        });
        let more = |total: &u64| add.map(|add| total + add);
        totals.iter().flat_map(more).collect()
    })
}

fn taken(total: u64, team: usize) -> i32 {
    (total >> (4 * team) & 15) as i32
}

/// One question for one set of the team's own results.
struct Check<'a> {
    question: &'a Question,
    answer: Option<&'a Answer>,
    /// The rivals whose order the answer assumes, and those of them it assumes
    /// finish ahead of the team.
    assumed: u32,
    above: u32,
    /// Whether it happened, and failed to, in any combination.
    happened: [bool; 2],
}

struct State {
    name: String,
    request: Request,
}

/// Checks one team's answers in every combination of results.
///
/// Where teams finish level on points, an answer must hold for every order that
/// some scoreline gives, except one that it assumes won't happen.
///
/// Whatever an answer says can happen must happen in some combination. If one
/// fails for that, first look for a scoreline that [`level_orders`] missed: it
/// tries every low score for an exact tie, but only samples the rest.
///
/// Returns the number of combinations, each with one order of any teams level on
/// points.
fn check_every_combination(state: &State) -> usize {
    let request = &state.request;
    let answers = answer(request).unwrap();
    let questions = questions(request, &answers);
    let name = &state.name;
    let own: Vec<usize> = open(&request.matches)
        .into_iter()
        .filter(|&at| plays(&request.matches[at], request.team))
        .collect();
    assert_eq!(answers.games, own, "{name}");

    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut happened = vec![[false; 2]; questions.len()];
    let mut orders = 0;
    for results in every_result(own.len()) {
        let mut fixed: Vec<_> = request.matches.iter().map(|m| m.assumed).collect();
        for (&at, &result) in own.iter().zip(&results) {
            fixed[at] = Some(result);
        }
        let mut checks: Vec<Check> = questions
            .iter()
            .map(|question| {
                let answer = question.said.get(&set(&results));
                let bits = |assumed: &dyn Fn(&&AssumedTiebreak) -> bool| {
                    let all = answer.iter().flat_map(|answer| &answer.assumed);
                    all.filter(assumed).fold(0, |bits, a| bits | 1 << a.rival)
                };
                Check {
                    question,
                    answer,
                    assumed: bits(&|_| true),
                    above: bits(&|assumed| !assumed.team_ahead),
                    happened: [false; 2],
                }
            })
            .collect();
        orders += check_own_results(
            request,
            &fixed,
            &mut checks,
            &mut random,
            &format!("{name}, own results {results:?}"),
        );
        for (check, happened) in checks.iter().zip(&mut happened) {
            happened[0] |= check.happened[0];
            happened[1] |= check.happened[1];
            // An answer that depends on others can go either way.
            let depends =
                |answer: &Answer| matches!(answer.kind, AnswerKind::Needs | AnswerKind::Many);
            assert!(
                !check.answer.is_some_and(depends) || check.happened == [true; 2],
                "{name} {} {results:?}: found {:?} for {:?}",
                check.question.name,
                check.happened,
                check.answer
            );
        }
    }
    for (question, happened) in questions.iter().zip(happened) {
        let said = [question.can, question.can_fail.unwrap_or(happened[1])];
        assert_eq!(said, happened, "{name} {}", question.name);
    }
    orders
}

/// Each team's points before the matches that are still free.
fn points_so_far(request: &Request, fixed: &[Option<Played>]) -> Vec<i32> {
    let mut now: Vec<_> = (0..request.teams)
        .map(|team| -taken_from(request, team))
        .collect();
    for (m, fixed) in request.matches.iter().zip(fixed) {
        if let Some(result) = m.score.map(result).or(*fixed) {
            let [home, away] = points(result);
            now[m.home] += home;
            now[m.away] += away;
        }
    }
    now
}

/// Checks that what an answer says about a rival is about all its matches that
/// are still free.
fn check_named_matches(request: &Request, free: &[usize], checks: &[Check], name: &str) {
    for check in checks {
        if let Some(answer) = check.answer {
            let limits = answer.rivals.iter().map(|r| (r.rival, &r.games));
            let assumed = answer.assumed.iter().map(|a| (a.rival, &a.games));
            for (rival, games) in limits.chain(assumed) {
                let plays = |at: &&usize| plays(&request.matches[**at], rival);
                assert!(free.iter().filter(plays).eq(games), "{name} {answer:?}");
            }
        }
    }
}

/// Checks the answers for one set of the team's own results. Returns how many
/// orders that was.
fn check_own_results(
    request: &Request,
    fixed: &[Option<Played>],
    checks: &mut [Check],
    random: &mut Random,
    name: &str,
) -> usize {
    let now = points_so_far(request, fixed);
    let total = now[request.team];
    let free: Vec<usize> = (0..fixed.len())
        .filter(|&at| request.matches[at].score.is_none() && fixed[at].is_none())
        .collect();

    check_named_matches(request, &free, checks, name);

    // How each rival can finish: ahead by points, level, or neither. One whose
    // finish is certain is the same in every combination.
    let mut certain = 0u64;
    let mut orders = vec![[Orders::default(); 2]; request.teams];
    for rival in (0..request.teams).filter(|&rival| rival != request.team) {
        let matches = free
            .iter()
            .filter(|&&at| plays(&request.matches[at], rival));
        let most = now[rival] + 3 * matches.count() as i32;
        if now[rival] > total || most < total {
            certain |= 15 << (4 * rival);
        } else {
            orders[rival] = level_orders(request, fixed, rival, random);
        }
    }
    if orders.iter().filter(|[every, _]| every.level).count() > 1 {
        for orders in orders.iter_mut().flatten() {
            orders.leave_level_open();
        }
    }
    let mut always_above = 0u32;
    let mut either = 0u32;
    for (rival, [every, _]) in orders.iter().enumerate() {
        match (every.ahead, every.behind) {
            (true, true) => either |= 1 << rival,
            (false, true) => always_above |= 1 << rival,
            _ => {}
        }
    }
    certain |= 15 << (4 * request.team);

    // An order is assumed only when the other takes a score outside the record.
    for check in checks.iter() {
        for assumed in check.answer.iter().flat_map(|answer| &answer.assumed) {
            let [_, usual] = orders[assumed.rival];
            let other = [usual.ahead, usual.behind][usize::from(assumed.team_ahead)];
            assert!(!other, "{name} {}: {assumed:?}", check.question.name);
            assert_eq!(now[assumed.rival] + assumed.points, total, "{name}");
        }
    }

    let matches: Vec<&Match> = free.iter().map(|&at| &request.matches[at]).collect();
    let (one, two) = matches.split_at(matches.len() / 2);
    let halves = [one, two].map(|half| {
        let mut totals = every_total(half);
        for total in &mut totals {
            *total &= !certain;
        }
        totals.sort_unstable();
        totals.dedup();
        totals
    });
    let rivals: Vec<usize> = (0..request.teams)
        .filter(|&rival| taken(certain, rival) == 0)
        .collect();
    let certain_ahead = (0..request.teams)
        .filter(|&rival| now[rival] > total)
        .count();

    let mut combinations = 0;
    for &one in &halves[0] {
        for &two in &halves[1] {
            let points = one + two;
            let mut ahead = certain_ahead;
            let mut level = 0u32;
            for &rival in &rivals {
                match (now[rival] + taken(points, rival)).cmp(&total) {
                    std::cmp::Ordering::Greater => ahead += 1,
                    std::cmp::Ordering::Equal => level |= 1 << rival,
                    std::cmp::Ordering::Less => {}
                }
            }
            // Every set of level rivals that can finish above the team.
            let open = level & either;
            let mut some = open;
            loop {
                let above = some | (level & always_above);
                combinations += 1;
                check_order(checks, points, level, above, ahead, name);
                if some == 0 {
                    break;
                }
                some = (some - 1) & open;
            }
        }
    }
    combinations
}

/// Checks every answer against one combination of results and one order of the
/// rivals that finish level on points: those in `above` finish above the team.
fn check_order(
    checks: &mut [Check],
    points: u64,
    level: u32,
    above: u32,
    ahead: usize,
    name: &str,
) {
    let ahead = ahead + above.count_ones() as usize;
    for check in checks {
        let holds = check.question.holds(ahead);
        check.happened[usize::from(!holds)] = true;
        if (above ^ check.above) & check.assumed & level != 0 {
            continue; // the exception that the answer names
        }
        let said = check.answer.and_then(|answer| {
            says(answer, |limit| {
                let team_ahead = above & 1 << limit.rival == 0;
                meets(limit, taken(points, limit.rival), team_ahead)
            })
        });
        assert!(
            said.is_none_or(|said| said == holds),
            "{name}, {}: {:?}, but {ahead} teams finish ahead with points {points:016x}",
            check.question.name,
            check.answer,
        );
    }
}

/// The 2026 season with one matchday left, or two.
#[derive(Deserialize)]
struct Season {
    teams: usize,
    matches: Vec<Match>,
}

fn season_with_left(left: usize) -> Season {
    #[derive(Deserialize)]
    struct Recording {
        seasons: Vec<Season>,
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/testdata/clinching-one-line-answers.json"
    );
    let json = std::fs::read_to_string(path).expect("read the recording");
    let recording: Recording = serde_json::from_str(&json).expect("parse the recording");
    recording
        .seasons
        .into_iter()
        .find(|season| season.teams == 16 && open(&season.matches).len() == left)
        .expect("a season with that many matches left")
}

/// One state for each team of the 2026 season with `left` matches left: as it
/// was in version 0, and then with its scores dealt to different matches.
/// Results are assumed at random until `free` matches are left.
fn seasons(left: usize, free: usize, versions: std::ops::Range<usize>) -> Vec<State> {
    let mut states = vec![];
    for version in versions {
        let mut random = Random(0xD1B5_4A32_D192_ED03 + version as u64);
        let mut season = season_with_left(left);
        if version > 0 {
            let played = season.matches.len() - left;
            for at in (1..played).rev() {
                let other = random.below(at + 1);
                let score = season.matches[at].score;
                season.matches[at].score = season.matches[other].score;
                season.matches[other].score = score;
            }
        }
        loop {
            let open = open(&season.matches);
            if open.len() <= free {
                break;
            }
            let at = open[random.below(open.len())];
            season.matches[at].assumed = Some(RESULTS[random.below(3)]);
        }
        for team in 0..season.teams {
            states.push(State {
                name: format!("version {version} with {left} left, team {team}"),
                request: Request {
                    deductions: vec![],
                    teams: season.teams,
                    matches: season.matches.clone(),
                    team,
                    achievements: vec![1, 4, 8],
                    places: 8,
                    record: RECORD,
                    complete: left == 8,
                    finishes: None,
                },
            });
        }
    }
    states
}

/// Small leagues, where teams that meet in a match still to play often have
/// others left too.
fn small_states(leagues: std::ops::Range<usize>, most_left: usize) -> Vec<State> {
    leagues
        .flat_map(|at| {
            let league = small_league(at, most_left);
            (0..league.teams).map(move |team| State {
                name: format!("small league {at}, team {team}"),
                request: Request {
                    team,
                    ..league.clone()
                },
            })
        })
        .collect()
}

fn check_combinations(states: &[State]) {
    let orders: usize = on_all_cores(states, check_every_combination).iter().sum();
    println!("{} teams' answers in {orders} orders", states.len());
}

#[test]
fn right_for_every_combination_of_results() {
    // All 3⁸ combinations with one matchday left, and as many partway through
    // the one before it.
    check_combinations(&seasons(8, 8, 0..4));
    check_combinations(&seasons(16, 8, 0..4));
    check_combinations(&small_states(0..500, 4));
    // To draw level on goal difference here, a team has to score too many goals to
    // be level on those too.
    check_combinations(&small_states(5541..5542, 4));
}

/// All 3¹⁶ combinations with two matchdays left, and many more seasons:
/// `mise run test-engine-full`.
#[test]
#[ignore = "takes a while"]
fn right_for_every_combination_of_results_full() {
    check_combinations(&seasons(8, 8, 4..60));
    check_combinations(&seasons(16, 8, 4..60));
    check_combinations(&seasons(16, 16, 0..4));
    check_combinations(&small_states(500..10_000, 4));
}

// --- Every low scoreline ---

/// What the small leagues reached, so that they can't pass by testing nothing.
#[derive(Default, Debug)]
struct Reached {
    scorelines: usize,
    /// Three or more teams level before head-to-head.
    three_level: usize,
    /// Level before disciplinary points.
    undecided: usize,
    /// Tiebreaks that were part of an answer and separated two teams.
    stated: usize,
    /// Scorelines that took an exception.
    exceptions: usize,
}

/// A finished league from one team's side.
struct Finished<'a> {
    request: &'a Request,
    games: &'a [Game],
    now: &'a [Record],
    records: &'a [Record],
    places: &'a [usize],
    /// The rules separate the team from every other.
    decided: bool,
}

impl Finished<'_> {
    fn level_on_points(&self, rival: usize) -> bool {
        self.records[rival].points() == self.records[self.request.team].points()
    }

    fn ahead_of(&self, rival: usize) -> bool {
        self.places[self.request.team] < self.places[rival]
    }

    fn goals_since(&self, team: usize) -> i32 {
        self.records[team].goals_for - self.now[team].goals_for
    }

    /// The goal difference that the rival gained on the team.
    fn gain(&self, rival: usize) -> i32 {
        let since =
            |team: usize| self.records[team].goal_difference() - self.now[team].goal_difference();
        since(rival) - since(self.request.team)
    }

    fn meets(&self, limit: &RivalLimit) -> bool {
        let taken = limit.games.iter().map(|&at| {
            let game = self.games[at];
            points(result(game.goals))[usize::from(game.away == limit.rival)]
        });
        meets(limit, taken.sum(), self.ahead_of(limit.rival))
    }

    /// Whether the season took the exception that an answer names.
    fn breaks(&self, assumed: &AssumedTiebreak) -> bool {
        self.level_on_points(assumed.rival) && self.ahead_of(assumed.rival) != assumed.team_ahead
    }

    /// Whether every score by the team and the rival since is within the record.
    fn within_record(&self, rival: usize) -> bool {
        let teams = [self.request.team, rival];
        self.request
            .matches
            .iter()
            .zip(self.games)
            .filter(|(m, _)| m.score.is_none() && teams.iter().any(|&team| plays(m, team)))
            .all(|(_, game)| within(self.request.record, game.goals))
    }

    /// Checks the margins that a tiebreak gives against the order of two teams
    /// level on points. Returns whether they were.
    fn check_margins(&self, rival: usize, tiebreak: &Tiebreak, name: &dyn Debug) -> bool {
        if !self.level_on_points(rival) || !self.decided {
            return false;
        }
        let team = self.request.team;
        let ahead = self.ahead_of(rival);
        let gain = self.gain(rival);
        let level = gain == tiebreak.level_gain();
        if tiebreak.goals_only {
            assert!(level, "not level on goal difference: {name:?}");
            let outscored = self.goals_since(rival) - self.goals_since(team);
            let said = outscored <= tiebreak.goals_margin();
            assert!(tiebreak.undecided || ahead == said, "goals: {name:?}");
        } else {
            let said = gain <= tiebreak.gain;
            let open = tiebreak.undecided && level;
            assert!(open || ahead == said, "gain of {gain}: {name:?}");
        }
        // Level on goal difference, one of them goes ahead only with this many.
        let usual = tiebreak.gain == tiebreak.level_gain();
        if tiebreak.fewest_goals > 0 && level && ahead != usual {
            let scorer = if usual { rival } else { team };
            let goals = self.goals_since(scorer);
            assert!(goals >= tiebreak.fewest_goals, "{goals} goals: {name:?}");
        }
        true
    }

    fn check(&self, question: &Question, own: &[Played], name: &str, reached: &mut Reached) {
        let holds = question.holds(self.places[self.request.team]);
        let (what, games) = (&question.name, &self.games);
        assert!(!holds || question.can, "{name} {what}: {games:?}");
        assert!(
            holds || question.can_fail != Some(false),
            "{name} {what}: {games:?}"
        );
        let Some(answer) = question.said.get(&set(own)) else {
            return;
        };
        let name = &(name, what, answer, games);
        for limit in &answer.rivals {
            if let Some(tiebreak) = &limit.tiebreak {
                reached.stated += usize::from(self.check_margins(limit.rival, tiebreak, name));
            }
        }
        let mut broken = false;
        for assumed in &answer.assumed {
            self.check_margins(assumed.rival, &assumed.tiebreak, name);
            if self.breaks(assumed) {
                broken = true;
                assert!(!self.within_record(assumed.rival), "likely: {name:?}");
                let level = self.gain(assumed.rival) == assumed.tiebreak.level_gain();
                assert!(assumed.past || level || !self.decided, "past: {name:?}");
            }
        }
        if broken {
            reached.exceptions += 1;
            return;
        }
        let said = says(answer, |limit| self.meets(limit));
        assert!(said.is_none_or(|said| said == holds), "{name:?}");
    }
}

/// A league whose teams each meet once, with a few matches left. Few teams and
/// low scores often leave teams level on goals scored.
fn small_league(seed: usize, most_left: usize) -> Request {
    let mut random = Random(0x2545_F491_4F6C_DD1D ^ (seed as u64 + 1) << 20);
    for _ in 0..8 {
        random.below(2); // seeds that are close start alike
    }
    let teams = 4 + seed % 2;
    let mut matches = vec![];
    for home in 0..teams {
        for away in home + 1..teams {
            matches.push(Match {
                home,
                away,
                score: Some([random.below(2) as i32, random.below(2) as i32]),
                assumed: None,
            });
        }
    }
    // Some teams meet again.
    for _ in 0..2 + random.below(most_left - 1) {
        let at = random.below(teams * (teams - 1) / 2);
        let (home, away) = (matches[at].away, matches[at].home);
        matches.push(Match {
            home,
            away,
            score: None,
            assumed: None,
        });
    }
    if seed.is_multiple_of(5) {
        matches.last_mut().unwrap().assumed = Some(RESULTS[random.below(3)]);
    }
    // The league took points from one team in some.
    let deductions = if seed % 7 == 3 {
        let mut each = vec![0; teams];
        each[seed / 7 % teams] = 1 + (seed / 28 % 4) as u32;
        each
    } else {
        vec![]
    };
    // Some leagues have a record, which some of the scorelines break.
    let most = (seed / 2 % 3) as i32;
    Request {
        teams,
        matches,
        team: 0,
        achievements: vec![1, 2],
        places: teams,
        record: ScoreRecord {
            margin: most.min(1),
            goals: most,
        },
        complete: seed.is_multiple_of(3),
        deductions,
        finishes: None,
    }
}

/// Finishes a league with every scoreline of up to two goals a team.
fn check_every_scoreline(league: &Request) -> Reached {
    const SCORES: usize = 9;
    let mut reached = Reached::default();
    let teams: Vec<_> = (0..league.teams)
        .map(|team| {
            let request = Request {
                team,
                ..league.clone()
            };
            let answers = answer(&request).unwrap();
            let questions = questions(&request, &answers);
            let assumes = |question: &Question| {
                let mut said = question.said.values();
                said.any(|answer| !answer.assumed.is_empty())
            };
            assert!(league.record.goals > 0 || !questions.iter().any(assumes));
            (request, answers.games, questions)
        })
        .collect();
    let played: Vec<Game> = league
        .matches
        .iter()
        .filter_map(|m| {
            m.score.map(|goals| Game {
                home: m.home,
                away: m.away,
                goals,
            })
        })
        .collect();
    let now = all_records(league, &played);
    let left = league.matches.len() - played.len();
    for scoreline in 0..SCORES.pow(left as u32) {
        let mut rest = scoreline;
        let games: Vec<Game> = league
            .matches
            .iter()
            .map(|m| Game {
                home: m.home,
                away: m.away,
                goals: m.score.unwrap_or_else(|| {
                    let score = rest % SCORES;
                    rest /= SCORES;
                    [(score / 3) as i32, (score % 3) as i32]
                }),
            })
            .collect();
        let as_assumed = |(m, game): (&Match, &Game)| {
            m.assumed
                .is_none_or(|assumed| assumed == result(game.goals))
        };
        if !league.matches.iter().zip(&games).all(as_assumed) {
            continue;
        }
        reached.scorelines += 1;
        let records = all_records(league, &games);
        let key = |r: &Record| (r.points(), r.goal_difference(), r.wins, r.goals_for);
        let level_with = |a: &Record| records.iter().filter(|b| key(b) == key(a)).count();
        let three_level = records.iter().any(|record| level_with(record) > 2);
        reached.three_level += usize::from(three_level);
        for (request, own, questions) in &teams {
            let own: Vec<Played> = own.iter().map(|&at| result(games[at].goals)).collect();
            // Disciplinary points could put the team ahead of all that it is
            // level with, or of none.
            let ends = [true, false].map(|end| places(&records, &games, request.team, end));
            let decided = ends[0][request.team] == ends[1][request.team];
            reached.undecided += usize::from(!decided);
            let name = format!("team {}", request.team);
            for places in &ends {
                let finished = Finished {
                    request,
                    games: &games,
                    now: &now,
                    records: &records,
                    places,
                    decided,
                };
                for question in questions {
                    finished.check(question, &own, &name, &mut reached);
                }
            }
        }
    }
    reached
}

fn check_small_leagues(leagues: usize, most_left: usize) {
    let leagues: Vec<Request> = (0..leagues).map(|at| small_league(at, most_left)).collect();
    let mut all = Reached::default();
    for reached in on_all_cores(&leagues, check_every_scoreline) {
        all.scorelines += reached.scorelines;
        all.three_level += reached.three_level;
        all.undecided += reached.undecided;
        all.stated += reached.stated;
        all.exceptions += reached.exceptions;
    }
    println!("{} leagues: {all:?}", leagues.len());
    let least = [all.three_level, all.undecided, all.stated, all.exceptions];
    assert!(least.iter().all(|&reached| reached > 0), "{all:?}");
}

#[test]
fn right_for_every_low_scoreline() {
    check_small_leagues(120, 3);
}

/// The same with many more leagues, and more matches left:
/// `mise run test-engine-full`.
#[test]
#[ignore = "takes a while"]
fn right_for_every_low_scoreline_full() {
    check_small_leagues(3000, 4);
}
