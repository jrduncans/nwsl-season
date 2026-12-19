//! Checks the engine without Go: plays out every result of every remaining
//! match, and judges each set of matchday results by everything that can
//! follow it.

mod common;

use common::{on_all_cores, recording};
use nwsl_engine::clinching::{
    Clinched, Match, MatchdayOutcome, Played, Request, WithoutHelp, matchday, status,
};

const RESULTS: [Played; 3] = [Played::HomeWin, Played::Draw, Played::AwayWin];

/// Small, fixed random numbers, so a failure can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 34).unwrap() % n
    }
}

/// A season state small enough to play out.
struct State {
    name: String,
    teams: usize,
    matches: Vec<Match>,
    matchday: Vec<usize>,
}

impl State {
    fn pending(&self) -> Vec<usize> {
        (0..self.matches.len())
            .filter(|&at| self.matches[at].result.is_none())
            .collect()
    }

    fn request(&self, team: usize, places: &[usize]) -> Request {
        Request {
            teams: self.teams,
            matches: self.matches.clone(),
            team,
            places: places.to_vec(),
            eliminations: places.to_vec(),
            matchday: self.matchday.clone(),
        }
    }
}

/// Over every way the later matches can end: the fewest and most rivals with
/// more points than the team, and the most with at least as many.
#[derive(Clone, Copy)]
struct Extremes {
    fewest_ahead: usize,
    most_ahead: usize,
    most_level: usize,
}

fn add(points: &mut [i32], m: &Match, result: usize, sign: i32) {
    let (home, away) = [(3, 0), (1, 1), (0, 3)][result];
    points[m.home] += sign * home;
    points[m.away] += sign * away;
}

fn play(points: &mut [i32], later: &[&Match], found: &mut [Extremes]) {
    let Some((first, rest)) = later.split_first() else {
        for (team, extremes) in found.iter_mut().enumerate() {
            let own = points[team];
            let ahead = points.iter().filter(|&&p| p > own).count();
            let level = points.iter().filter(|&&p| p >= own).count() - 1;
            extremes.fewest_ahead = extremes.fewest_ahead.min(ahead);
            extremes.most_ahead = extremes.most_ahead.max(ahead);
            extremes.most_level = extremes.most_level.max(level);
        }
        return;
    };
    for result in 0..3 {
        add(points, first, result, 1);
        play(points, rest, found);
        add(points, first, result, -1);
    }
}

/// The truth for each set of matchday results, by team. The first matchday
/// match is the highest digit.
fn truth(state: &State) -> Vec<Vec<Extremes>> {
    let mut points = vec![0; state.teams];
    for m in &state.matches {
        if let Some(result) = m.result {
            add(&mut points, m, result as usize, 1);
        }
    }
    let matchday: Vec<&Match> = state
        .matchday
        .iter()
        .map(|&at| &state.matches[at])
        .collect();
    let later: Vec<&Match> = state
        .pending()
        .into_iter()
        .filter(|at| !state.matchday.contains(at))
        .map(|at| &state.matches[at])
        .collect();
    (0..3usize.pow(u32::try_from(matchday.len()).unwrap()))
        .map(|mut digits| {
            let mut points = points.clone();
            for m in matchday.iter().rev() {
                add(&mut points, m, digits % 3, 1);
                digits /= 3;
            }
            let unknown = Extremes {
                fewest_ahead: usize::MAX,
                most_ahead: 0,
                most_level: 0,
            };
            let mut found = vec![unknown; state.teams];
            play(&mut points, &later, &mut found);
            found
        })
        .collect()
}

/// The scenarios allow exactly the sets of results in `table`, and none can
/// allow one more result.
fn same(scenarios: &[Vec<u8>], table: &[bool]) -> bool {
    let allows = |scenario: &[u8], mut digits: usize| {
        scenario.iter().rev().all(|allowed| {
            let result = digits % 3;
            digits /= 3;
            allowed & (1 << result) != 0
        })
    };
    let exact = (0..table.len()).all(|x| table[x] == scenarios.iter().any(|s| allows(s, x)));
    let widest = scenarios.iter().all(|s| {
        (0..s.len()).all(|at| {
            (0..3).filter(|r| s[at] & (1 << r) == 0).all(|r| {
                let mut wider = s.clone();
                wider[at] |= 1 << r;
                (0..table.len()).any(|x| allows(&wider, x) && !table[x])
            })
        })
    });
    let distinct = (1..scenarios.len()).all(|i| !scenarios[..i].contains(&scenarios[i]));
    exact && widest && distinct
}

fn right(engine: &MatchdayOutcome, places: usize, truth: &[Extremes]) -> bool {
    let clinched: Vec<bool> = truth.iter().map(|t| t.most_level < places).collect();
    let eliminated: Vec<bool> = truth.iter().map(|t| t.fewest_ahead >= places).collect();
    let tiebreak = truth
        .iter()
        .filter(|t| t.most_ahead < places && t.most_level >= places)
        .count();
    let all = |table: &[bool]| table.iter().all(|&x| x);
    if engine.stopped
        || engine.already_clinched != all(&clinched)
        || engine.already_eliminated != all(&eliminated)
    {
        return false;
    }
    if engine.already_clinched || engine.already_eliminated {
        return engine.clinches.is_empty()
            && engine.eliminates.is_empty()
            && engine.clinching_results == 0
            && engine.tiebreak_results == 0;
    }
    engine.clinching_results == clinched.iter().filter(|&&x| x).count() as u64
        && engine.tiebreak_results == tiebreak as u64
        && same(&engine.clinches, &clinched)
        && same(&engine.eliminates, &eliminated)
}

/// Whether the team has clinched, by playing out everything.
fn settled(state: &State, team: usize, places: usize) -> Clinched {
    let whole = State {
        name: String::new(),
        teams: state.teams,
        matches: state.matches.clone(),
        matchday: vec![],
    };
    let t = truth(&whole)[0][team];
    if t.most_ahead >= places {
        Clinched::NotClinched
    } else if t.most_level >= places {
        Clinched::Tiebreak
    } else {
        Clinched::Clinched
    }
}

/// What winning its own next matches does, by playing out everything else.
fn without_help(state: &State, team: usize, places: usize) -> WithoutHelp {
    let mut won = State {
        name: String::new(),
        teams: state.teams,
        matches: state.matches.clone(),
        matchday: vec![],
    };
    let mut last = Clinched::NotClinched;
    let own: Vec<usize> = state
        .pending()
        .into_iter()
        .filter(|&at| [state.matches[at].home, state.matches[at].away].contains(&team))
        .collect();
    for (wins, &at) in own.iter().enumerate() {
        let home = won.matches[at].home == team;
        won.matches[at].result = Some(if home {
            Played::HomeWin
        } else {
            Played::AwayWin
        });
        last = settled(&won, team, places);
        if last == Clinched::Clinched {
            return WithoutHelp::Wins(wins + 1);
        }
    }
    match last {
        Clinched::Tiebreak => WithoutHelp::Tiebreak,
        _ => WithoutHelp::Impossible,
    }
}

/// Checks every team and place threshold of a state, and returns how many
/// answers that was.
fn check(state: &State, places: &[usize]) -> usize {
    let truth = truth(state);
    for team in 0..state.teams {
        let request = state.request(team, places);
        let by_team: Vec<Extremes> = truth.iter().map(|t| t[team]).collect();
        for engine in matchday(&request).unwrap().outcomes {
            let name = format!("{} team {team} top {}", state.name, engine.places);
            assert!(
                right(&engine, engine.places, &by_team),
                "{name}: {engine:?}"
            );
        }
        for engine in status(&request).unwrap().outcomes {
            let name = format!("{} team {team} top {}", state.name, engine.places);
            assert_eq!(engine.status, settled(state, team, engine.places), "{name}");
            let help = (engine.status == Clinched::NotClinched)
                .then(|| without_help(state, team, engine.places));
            assert_eq!(engine.without_help, help, "{name}");
        }
    }
    2 * state.teams * places.len()
}

/// Late states of the recorded seasons, with random results added until at
/// most `pending` matches are left.
fn real_seasons(pending: usize, versions: usize) -> Vec<State> {
    let recording = recording();
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut states = vec![];
    for cutoff in &recording.cutoffs {
        for version in 0..versions {
            let mut state = State {
                name: format!("{} version {version}", cutoff.name),
                teams: recording.teams.len(),
                matches: recording.played(cutoff),
                matchday: vec![],
            };
            while state.pending().len() > pending {
                let left = state.pending();
                let at = left[random.below(left.len())];
                state.matches[at].result = Some(RESULTS[random.below(3)]);
            }
            choose_matchday(&mut state, &mut random);
            states.push(state);
        }
    }
    states
}

/// Makes a random half of what is left the matchday.
fn choose_matchday(state: &mut State, random: &mut Random) {
    let mut left = state.pending();
    for _ in 0..left.len() / 2 {
        let at = left.remove(random.below(left.len()));
        state.matchday.push(at);
    }
}

/// Small leagues, whose teams meet more than once and where every place
/// threshold is close.
fn small_leagues(pending: usize, count: usize) -> Vec<State> {
    let mut random = Random(0xD1B5_4A32_D192_ED03);
    (0..count)
        .map(|at| {
            let teams = 3 + random.below(4);
            let mut matches = vec![];
            for _ in 0..pending + random.below(8) {
                let home = random.below(teams);
                let away = (home + 1 + random.below(teams - 1)) % teams;
                matches.push(Match {
                    home,
                    away,
                    result: None,
                });
            }
            let played = matches.len() - pending;
            for m in &mut matches[..played] {
                m.result = Some(RESULTS[random.below(3)]);
            }
            let mut state = State {
                name: format!("small league {at}"),
                teams,
                matches,
                matchday: vec![],
            };
            choose_matchday(&mut state, &mut random);
            state
        })
        .collect()
}

fn check_all(real: &[State], small: &[State]) {
    let real = on_all_cores(real, |s| check(s, &[1, 4, 8]));
    let small = on_all_cores(small, |s| check(s, &(1..=s.teams).collect::<Vec<_>>()));
    println!(
        "{} real and {} small states, {} answers",
        real.len(),
        small.len(),
        real.iter().chain(&small).sum::<usize>()
    );
}

#[test]
fn right_in_every_possible_season() {
    check_all(&real_seasons(6, 2), &small_leagues(6, 400));
}

/// The same with many more and larger states: `mise run test-engine-full`.
#[test]
#[ignore = "takes minutes"]
fn right_in_every_possible_season_full() {
    check_all(&real_seasons(10, 8), &small_leagues(9, 4000));
}
