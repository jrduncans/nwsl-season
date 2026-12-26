//! Real season states, and the old Go search's answers about them.
#![allow(dead_code)] // Each test file uses a different part.

pub mod forecasts;

use nwsl_engine::clinching::{Match, Played, Request};
use serde::Deserialize;

/// `tests/testdata/clinching-answers.json`: cutoffs of the 2026 season, and of the
/// same season with its scores dealt to different matches. `engine/README.md`
/// says how it was recorded.
#[derive(Deserialize)]
pub struct Recording {
    pub teams: Vec<String>,
    /// Home and away team, in kickoff order.
    pub matches: Vec<[usize; 2]>,
    pub cutoffs: Vec<Cutoff>,
}

#[derive(Deserialize)]
pub struct Cutoff {
    pub name: String,
    /// `h`, `d` or `a` for each match, or `-` before it is played.
    pub results: String,
    pub matchday: Vec<usize>,
    pub answers: Vec<Answer>,
}

/// Fields that are empty, zero or false are left out.
#[derive(Deserialize, Default, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Answer {
    pub team: usize,
    pub places: usize,
    pub status: String,
    pub method: String,
    /// `guaranteed`, `impossible`, `tiebreak`, or empty for a team that isn't
    /// "not clinched". `stopped` where Go ran out of time.
    pub without_help: String,
    pub wins: usize,
    pub state: String,
    /// Go ran out of time on the matchday search, so the rest is only what it
    /// had proved.
    pub stopped: bool,
    pub clinching_results: u64,
    pub tiebreak_results: u64,
    /// Scenarios with a space between them. Each has a digit for every matchday
    /// match: 1 for a home win, 2 for a draw and 4 for an away win, added up.
    pub clinches: String,
    pub already_eliminated: bool,
    /// Missing unless Go looked for them, which it did for the playoffs.
    pub eliminates: Option<String>,
}

pub fn recording() -> Recording {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/testdata/clinching-answers.json"
    );
    let json = std::fs::read_to_string(path).expect("read the recording");
    serde_json::from_str(&json).expect("parse the recording")
}

impl Recording {
    /// Every match at a cutoff.
    pub fn played(&self, cutoff: &Cutoff) -> Vec<Match> {
        let result = |letter| match letter {
            'h' => Some(Played::HomeWin),
            'd' => Some(Played::Draw),
            'a' => Some(Played::AwayWin),
            _ => None,
        };
        self.matches
            .iter()
            .zip(cutoff.results.chars())
            .map(|(&[home, away], letter)| Match {
                home,
                away,
                result: result(letter),
            })
            .collect()
    }

    pub fn request(&self, cutoff: &Cutoff, answer: &Answer) -> Request {
        Request {
            deductions: vec![],
            teams: self.teams.len(),
            matches: self.played(cutoff),
            team: answer.team,
            places: vec![answer.places],
            eliminations: answer.eliminates.iter().map(|_| answer.places).collect(),
            matchday: cutoff.matchday.clone(),
        }
    }
}

/// Small, fixed random numbers, so a failure can be repeated.
pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 34).unwrap() % n
    }
}

/// Runs a check on every item, on all cores.
pub fn on_all_cores<T: Sync, R: Send>(items: &[T], check: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..cores)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = vec![];
                    while let Some(item) =
                        items.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        done.push(check(item));
                    }
                    done
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("a check failed"))
            .collect()
    })
}
