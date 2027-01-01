//! A visitor's scenario: a model to compare with, and assumed results.

use crate::web::{Assumed, ScenarioError, parse_assumed};

use super::Request;
use super::lab::Model;

pub struct Scenario<'a> {
    pub model: &'a Model,
    pub comparison: Option<&'a Model>,
    pub assumed: Assumed,
}

impl<'a> Scenario<'a> {
    /// Reads a request's scenario.
    pub fn read(request: &'a Request) -> Result<Self, ScenarioError> {
        let lab = &request.lab;
        let model = lab
            .model(&request.model)
            .ok_or_else(|| ScenarioError::Invalid(format!("no model {:?}", request.model)))?;
        Self::choices(request, model).map_err(ScenarioError::Refused)
    }

    fn choices(request: &'a Request, model: &'a Model) -> Result<Self, String> {
        let lab = &request.lab;
        let comparison = match request.comparison.as_str() {
            "" => None,
            id => Some(
                lab.model(id)
                    .filter(|m| m.id != model.id)
                    .ok_or_else(|| format!("invalid comparison forecast model {id:?}"))?,
            ),
        };
        let assumed = parse_assumed(&lab.matches, &request.assumed)?;
        Ok(Self {
            model,
            comparison,
            assumed,
        })
    }

    /// The page's model, then the one it is compared with.
    pub fn models(&self) -> Vec<&'a Model> {
        [Some(self.model), self.comparison]
            .into_iter()
            .flatten()
            .collect()
    }
}
