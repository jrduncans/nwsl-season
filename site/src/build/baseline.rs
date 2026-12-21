//! Forecast Lab's baseline: the default model plays the rest of a regular season and
//! its Playoffs, with no result assumed. The clinching outlooks and Explore's
//! benchmarks use its answer.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use nwsl_engine::forecast::{self, Forecast};
use nwsl_engine::forecast_models::Model;
use serde::{Serialize, Serializer};

use super::Input;
use super::clinching_data::{Data, ITERATIONS};
use super::forecast_lab::{Bracket, bracket};
use super::forecasts::Season;
use crate::catalog::{League, Stage};
use crate::records::{self, Team};

/// The question, and its answer, worked out for the first page that needs it. The
/// question decides the answer, so it's the only fact.
#[derive(Clone)]
pub struct Baseline(Rc<Shared>);

struct Shared {
    question: Question,
    answer: OnceCell<Option<Forecast>>,
}

impl Serialize for Baseline {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.question.serialize(serializer)
    }
}

/// The question as the engine reads it: Go's `forecastRequest` with nothing assumed.
#[derive(Serialize)]
struct Question {
    teams: usize,
    matches: Vec<Match>,
    playoff_places: usize,
    iterations: usize,
    seed: u64,
    bracket: Option<Bracket>,
}

#[derive(Serialize)]
struct Match {
    home: usize,
    away: usize,
    score: Option<[i32; 2]>,
    expected: Option<[f64; 2]>,
}

impl Baseline {
    /// `teams` are those that play in the season. The answer has them in order of ID.
    pub fn new<'a>(
        stage: &'static Stage,
        league: &League,
        record: &'a records::Stage,
        input: &'a Input,
        teams: &BTreeMap<&'a String, &'a Team>,
    ) -> Result<Self, String> {
        let model = Season::new(stage, record, input)?.forecast(Model::DEFAULT);
        let data = Data::new(stage, league, record, teams, input)?.for_engine()?;
        let mut expected = model.expected.iter();
        let matches = data.matches.iter().map(|m| Match {
            home: m.home,
            away: m.away,
            score: m.score,
            expected: if m.score.is_none() {
                expected.next().copied()
            } else {
                None
            },
        });
        let places = league.playoff_places();
        let question = Question {
            teams: teams.len(),
            matches: matches.collect(),
            playoff_places: places,
            iterations: ITERATIONS,
            seed: model.seed,
            bracket: bracket(stage.season, places).map(|(rounds, slots)| Bracket {
                rounds,
                slots,
                advance: model.advance,
            }),
        };
        Ok(Self(Rc::new(Shared {
            question,
            answer: OnceCell::new(),
        })))
    }

    /// None where Go's forecast fails, so pages say that it's unavailable.
    pub fn answer(&self) -> Option<&Forecast> {
        let answer = self.0.answer.get_or_init(|| {
            let json = serde_json::to_vec(&self.0.question).ok()?;
            let request: forecast::Request = serde_json::from_slice(&json).ok()?;
            forecast::forecast(&request).ok()
        });
        answer.as_ref()
    }
}
