//! Addresses that send visitors elsewhere.

use std::collections::BTreeMap;

use nwsl_engine::forecast_models::Model;

use super::forecast_lab::data_address;
use super::stage::{self, CLINCHING, FORECAST, RACE, SCHEDULE_DIFFICULTY};
use crate::catalog::{Kind, Stage};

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
    /// It has moved for good, so search engines should list the new address.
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
            Self::Permanent => 301,
        }
    }
}

/// Models that the forecast no longer has. Links to them may still be around.
const RETIRED_MODELS: [&str; 4] = [
    "xg-poisson-schedule-load-carry-over-v1",
    "current-pace-v1",
    "xg-poisson-home-two-seasons-v1",
    "xg-poisson-npxg-strength-v1",
];

/// The only season whose forecast was at its own stages' addresses. Later ones never had
/// pages at any of the old addresses.
const LAST_WITH_OLD_ADDRESSES: &str = "2026";

/// Where the pages of a stage were before the menu had one page for each season's matches
/// and one address for the forecast. `has_cup` is whether the season's Challenge Cup is a
/// tab of its matches.
pub fn moved(stage: &Stage, has_cup: bool) -> Vec<(String, Redirect)> {
    if stage.season > LAST_WITH_OLD_ADDRESSES {
        return Vec::new();
    }
    let path = stage.path();
    let matches = stage::matches(stage.season);
    let old_list = format!("{path}/fixtures");
    let mut moved = match stage.kind {
        Kind::RegularSeason => vec![
            (old_list, matches),
            (format!("{path}/forecast-history"), format!("{path}{RACE}")),
        ],
        Kind::CupGroups | Kind::CupKnockout | Kind::CupFinal if has_cup => {
            let cup = stage::challenge_cup(stage.season);
            vec![(old_list, cup.clone()), (path.clone(), cup)]
        }
        _ => vec![(old_list, matches)],
    };
    let is_season = matches!(stage.kind, Kind::RegularSeason | Kind::Playoffs);
    if is_season && stage.season == LAST_WITH_OLD_ADDRESSES {
        let old = |below: &str| format!("{path}{FORECAST}{below}");
        moved.push((old(""), FORECAST.into()));
        // For pages that were open when it moved.
        moved.push((old("/data/lab.json"), data_address(stage)));
        moved.extend(models().map(|id| (old(&format!("/{id}")), format!("{FORECAST}/{id}"))));
    }
    let moved = moved.into_iter().map(|(from, to)| {
        let status = Status::Permanent;
        (from, Redirect { to, status })
    });
    moved.collect()
}

/// Every model that the forecast has or had.
fn models() -> impl Iterator<Item = &'static str> {
    let models = Model::ALL.into_iter().map(Model::id);
    models.chain(RETIRED_MODELS)
}

/// The tools of a decided stage have nothing left to answer, so they lead to its
/// page. Only a regular season has schedule difficulty and clinching. That isn't for good, because a corrected result can reopen a stage.
pub fn decided(stage: &Stage) -> impl Iterator<Item = (String, Redirect)> {
    let page = stage.path();
    let mut tools: Vec<String> = if stage.league.is_some() {
        [SCHEDULE_DIFFICULTY, CLINCHING, "/clinching/*"]
            .map(str::to_owned)
            .into()
    } else {
        Vec::new()
    };
    if stage.season < LAST_WITH_OLD_ADDRESSES {
        tools.push(FORECAST.into());
        tools.extend(models().map(|id| format!("{FORECAST}/{id}")));
    }
    tools.into_iter().map(move |tool| {
        let redirect = Redirect {
            to: page.clone(),
            status: Status::Temporary,
        };
        (format!("{page}{tool}"), redirect)
    })
}

/// Before the first result there is no schedule difficulty to compare.
pub fn before(stage: &Stage) -> (String, Redirect) {
    let redirect = Redirect {
        to: stage.path(),
        status: Status::Temporary,
    };
    (format!("{}{SCHEDULE_DIFFICULTY}", stage.path()), redirect)
}

/// The default model has the forecast's own address, which also stands in for the retired
/// models. Between seasons, it stands in for every model.
pub fn to_forecast(has_models: bool) -> impl Iterator<Item = (String, Redirect)> {
    models().filter_map(move |id| {
        let is_gone = id == Model::DEFAULT.id() || RETIRED_MODELS.contains(&id);
        let status = if is_gone {
            Status::SeeOther
        } else {
            Status::Temporary
        };
        let to = FORECAST.into();
        (is_gone || !has_models).then(|| (format!("{FORECAST}/{id}"), Redirect { to, status }))
    })
}

/// The seasons' address leads to the stage that visitors most want.
pub fn seasons(stage: &Stage) -> (String, Redirect) {
    let redirect = Redirect {
        to: stage.path(),
        status: Status::SeeOther,
    };
    ("/seasons".into(), redirect)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::STAGES;

    #[test]
    fn decided_playoffs_redirect_only_their_old_forecasts() {
        let playoffs = STAGES
            .iter()
            .find(|stage| stage.kind == Kind::Playoffs && stage.season == "2025")
            .expect("2025 playoffs");
        let addresses: Vec<_> = decided(playoffs).map(|(from, _)| from).collect();
        let forecast = "/seasons/2025/playoffs/forecast";
        let each = models().map(|id| format!("{forecast}/{id}"));
        let expected: Vec<_> = [forecast.to_owned()].into_iter().chain(each).collect();
        assert_eq!(addresses, expected);
    }
}
