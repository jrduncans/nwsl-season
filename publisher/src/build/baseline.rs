//! Forecast Lab's baseline: the default model plays the rest of a regular season and
//! its Playoffs, with no result assumed. The clinching outlooks and Explore's
//! benchmarks use its answer.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use nwsl_engine::forecast::{self, BracketRequest, Forecast, Match, Request};
use nwsl_engine::forecast_models::Model;
use serde::{Serialize, Serializer};

use super::Input;
use super::clinching_data::{self, ITERATIONS};
use super::forecast_lab::bracket;
use super::forecasts::Season;
use crate::catalog::{League, Stage};
use crate::records::{self, Team};

/// The question, and its answer, worked out for the first page that needs it. The
/// question decides the answer, so it's the only fact.
#[derive(Clone)]
pub struct Baseline(Rc<Shared>);

struct Shared {
    question: Request,
    answer: OnceCell<Option<Forecast>>,
}

impl Serialize for Baseline {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.question.serialize(serializer)
    }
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
        let data = clinching_data::new(stage, league, record, teams, input)?;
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
            assumed: None,
        });
        let places = league.playoff_places();
        let question = Request {
            teams: teams.len(),
            matches: matches.collect(),
            playoff_places: places,
            iterations: ITERATIONS,
            seed: model.seed,
            bracket: bracket(input.catalog, stage.season, places).map(|(rounds, slots)| {
                BracketRequest {
                    rounds,
                    slots,
                    advance: model.advance,
                    progress: None,
                }
            }),
            seed_pairs: vec![],
        };
        Ok(Self(Rc::new(Shared {
            question,
            answer: OnceCell::new(),
        })))
    }

    /// None if the engine refuses the question, so pages say that it's unavailable.
    pub fn answer(&self) -> Option<&Forecast> {
        let answer = &self.0.answer;
        let answer = answer.get_or_init(|| forecast::forecast(&self.0.question).ok());
        answer.as_ref()
    }
}
