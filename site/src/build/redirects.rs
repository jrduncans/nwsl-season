//! Addresses that send visitors elsewhere.

use std::collections::BTreeMap;

use nwsl_engine::forecast_models::Model;

use super::stage::{CLINCHING, FORECAST, MATCH_LIST, SCHEDULE_DIFFICULTY};
use super::{evaluation, forecast_lab};
use crate::catalog::{RETIRED_MODELS, STAGES, Stage};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Redirect {
    pub to: String,
    pub status: Status,
}

/// What a redirect tells browsers and search engines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Look at another page instead.
    SeeOther,
    /// It's there for now.
    Temporary,
    /// It moved for good. A browser may never ask again.
    Permanent,
}

/// By address. One that ends in `/*` covers each address one name below it, but none
/// deeper: `clinching/data/team.json` stays for a while after the season's clinching
/// pages lead elsewhere, for visitors who still have one open.
pub type Redirects = BTreeMap<String, Redirect>;

impl Status {
    pub fn code(self) -> u16 {
        match self {
            Self::SeeOther => 303,
            Self::Temporary => 307,
            Self::Permanent => 308,
        }
    }
}

/// The tools of a decided stage have nothing left to answer, so they lead to its
/// page. That isn't for good, because a corrected result can reopen a stage.
pub fn decided(stage: &Stage) -> impl Iterator<Item = (String, Redirect)> {
    let page = stage.path();
    let tools = [SCHEDULE_DIFFICULTY, CLINCHING, "/clinching/*", FORECAST];
    let tools = tools.map(str::to_owned).into_iter();
    let models = Model::ALL.into_iter().map(Model::id).chain(RETIRED_MODELS);
    let models = models.map(|id| format!("{FORECAST}/{id}"));
    tools.chain(models).map(move |tool| {
        let redirect = Redirect {
            to: page.clone(),
            status: Status::Temporary,
        };
        (format!("{page}{tool}"), redirect)
    })
}

/// Forecast Lab's default model has the lab's own address, and a retired model's
/// address leads to the model that replaced it, as in Go's `forecastPathModel`.
pub fn models(stage: &Stage) -> impl Iterator<Item = (String, Redirect)> {
    let lab = format!("{}{FORECAST}", stage.path());
    let replaced = [
        (Model::DEFAULT.id(), Model::DEFAULT),
        (RETIRED_MODELS[0], Model::Results),
        (RETIRED_MODELS[1], Model::Xg),
    ];
    replaced
        .map(move |(id, model)| {
            let redirect = Redirect {
                to: forecast_lab::address(stage, model),
                status: Status::SeeOther,
            };
            (format!("{lab}/{id}"), redirect)
        })
        .into_iter()
}

/// During the Playoffs, the regular season's Forecast Lab leads to theirs, model by
/// model, as Go's `forecast` handler does. The default and retired models'
/// addresses keep the redirects of [`models`].
pub fn to_playoffs(regular: &Stage, playoffs: &Stage) -> impl Iterator<Item = (String, Redirect)> {
    let lab = format!("{}{FORECAST}", regular.path());
    let to = |model| Redirect {
        to: forecast_lab::address(playoffs, model),
        status: Status::Temporary,
    };
    let others = Model::ALL
        .into_iter()
        .filter(|model| *model != Model::DEFAULT);
    let first = (lab.clone(), to(Model::DEFAULT));
    let others = others.map(move |model| (format!("{lab}/{}", model.id()), to(model)));
    [first].into_iter().chain(others)
}

/// The site's own address leads to the stage that visitors most want.
pub fn home(stage: &Stage) -> [(String, Redirect); 2] {
    ["/", "/seasons"].map(|from| {
        let redirect = Redirect {
            to: stage.path(),
            status: Status::SeeOther,
        };
        (from.into(), redirect)
    })
}

/// Every stage's matches have an address, even if its own page lists them.
pub fn match_list(stage: &Stage) -> (String, Redirect) {
    let redirect = Redirect {
        to: stage.path(),
        status: Status::SeeOther,
    };
    (format!("{}{MATCH_LIST}", stage.path()), redirect)
}

/// Model evaluation was once a page of each stage.
pub fn model_evaluation() -> impl Iterator<Item = (String, Redirect)> {
    STAGES.iter().map(|stage| {
        let redirect = Redirect {
            to: evaluation::ADDRESS.into(),
            status: Status::Permanent,
        };
        (format!("{}{}", stage.path(), evaluation::ADDRESS), redirect)
    })
}

/// The redirect an address follows. An exact one comes before a wildcard.
pub fn find<'a>(redirects: &'a Redirects, address: &str) -> Option<&'a Redirect> {
    redirects.get(address).or_else(|| {
        redirects
            .iter()
            .find(|(from, _)| covers(from, address))
            .map(|(_, redirect)| redirect)
    })
}

/// Whether `from` is a wildcard that takes in an address.
pub fn covers(from: &str, address: &str) -> bool {
    let name = from
        .strip_suffix('*')
        .and_then(|folder| address.strip_prefix(folder));
    name.is_some_and(|name| !name.is_empty() && !name.contains('/'))
}
