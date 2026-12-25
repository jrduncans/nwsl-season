//! Forecast Lab's baseline: the default model plays the rest of a regular season and
//! its Playoffs, with no result assumed. The clinching outlooks, the
//! teams' pages, and Explore's benchmarks use its answer.

use std::cell::OnceCell;
use std::rc::Rc;

use nwsl_engine::forecast::{self, Forecast, Request};
use nwsl_engine::forecast_models::Model;
use serde::{Serialize, Serializer};

use super::Input;
use super::forecast_lab::bracket_request;
use super::forecasts::Season;
use crate::catalog::{League, Stage};
use crate::records;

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
    /// The answer has the season's teams in order of ID.
    pub fn new<'a>(
        stage: &'static Stage,
        league: &League,
        record: &'a records::Stage,
        input: &'a Input,
    ) -> Result<Self, String> {
        let places = league.playoff_places();
        let bracket = bracket_request(input.catalog, stage.season, places);
        let season = Season::new(stage, record, input)?;
        let question = season.question(Model::DEFAULT, places, bracket);
        Ok(Self(Rc::new(Shared {
            question,
            answer: OnceCell::new(),
        })))
    }

    /// Whether it plays out the Playoffs too.
    pub fn has_bracket(&self) -> bool {
        self.0.question.bracket.is_some()
    }

    /// None if the engine refuses the question, so pages say that it's unavailable.
    pub fn answer(&self) -> Option<&Forecast> {
        let answer = &self.0.answer;
        let answer = answer.get_or_init(|| forecast::forecast(&self.0.question).ok());
        answer.as_ref()
    }
}
