//! Explore's pages: the tabs, and the panel of the view that each is for.

use askama::Template;
use serde::Serialize;

use super::archive::Summary;
use super::panels::Panel;
use super::panels::parity::Parity;
use super::panels::scoring::{Distribution, Home, Table, Trend};
use super::panels::team_seasons::TeamSeasons;
use super::panels::teams::Teams;
use super::panels::thresholds::Thresholds;
use super::views::{self, ADDRESS, Group, View};
use super::{DATA, comparison, league, parity, team_seasons, thresholds};
use crate::build::layout::Layout;
use crate::build::stage::{self, Phase};
use crate::build::{Input, Page, phase};
use crate::catalog;

/// Where each view's panel goes on a page. Go's template has a blank line at each
/// one that it leaves out, and this has the same.
const PANELS: [&str; 12] = [
    "trend",
    "distribution",
    "home-advantage",
    "thresholds",
    "team-seasons",
    "head-to-head",
    "parity",
    "table",
    "teams",
    "team-rankings",
    "team-history",
    "season-trend",
];

#[derive(Serialize)]
struct Facts<P> {
    view: &'static str,
    /// The season that the address names.
    season: Option<&'static str>,
    /// The current regular season's, which the links at the top are for.
    phase: Option<Phase>,
    panel: P,
}

#[derive(Template)]
#[template(path = "explore.html")]
struct Explore {
    layout: Layout,
    /// The view's.
    key: &'static str,
    groups: Vec<Group>,
    /// The address of the file that names the data files.
    versions: String,
    panels: String,
}

impl Explore {
    fn is_open(&self, group: &Group) -> bool {
        group.views.iter().any(|view| view.key == self.key)
    }
}

/// The pages of the league-wide views: Compare teams for each season and for the
/// newest, and the league's trends. The summaries are of every regular season
/// on each basis, oldest first.
pub fn pages<'a>(
    input: &Input,
    all: &[Summary],
    non_penalty: &[Summary],
) -> Vec<(String, Page<'a>)> {
    let current = current();
    let phase = current.and_then(|stage| phase(stage, input.stage(stage)?, input));
    let mut pages = Vec::new();
    if let Some(newest) = comparison::default_season(all) {
        pages.push(page("teams", None, phase, Teams::new(all, newest)));
    }
    for summary in all {
        let year = summary.season.year;
        pages.push(page("teams", Some(year), phase, Teams::new(all, year)));
    }
    let scoring = [league::scoring(all), league::scoring(non_penalty)];
    let scoring = [&scoring[0][..], &scoring[1][..]];
    let home = [
        league::home_advantage(all),
        league::home_advantage(non_penalty),
    ];
    let home = Home::new([&home[0], &home[1]]);
    let parity = Parity::new(&parity::records(all));
    let thresholds = Thresholds::new(&thresholds::records(all));
    let team_seasons = TeamSeasons::new(&team_seasons::team_seasons(all, all));
    pages.extend([
        page("trend", None, phase, Trend::new(scoring)),
        page("distribution", None, phase, Distribution::new(scoring)),
        page("home-advantage", None, phase, home),
        page("parity", None, phase, parity),
        page("thresholds", None, phase, thresholds),
        page("team-seasons", None, phase, team_seasons),
        page("table", None, phase, Table::new(scoring)),
    ]);
    pages
}

fn page<'a, P: Panel + 'a>(
    view: &'static str,
    season: Option<&'static str>,
    phase: Option<Phase>,
    panel: P,
) -> (String, Page<'a>) {
    let facts = Facts {
        view,
        season,
        phase,
        panel,
    };
    let address = address(view_of(&views::groups(), view), season);
    (address, Page::new(facts, draw))
}

fn draw<P: Panel>(facts: &Facts<P>) -> Result<String, String> {
    let groups = views::groups();
    let view = view_of(&groups, facts.view);
    let address = address(view, facts.season);
    let (title, description) = match facts.season {
        Some(season) => (
            view.season_title.replace("%[1]s", season),
            view.season_description.replace("%[1]s", season),
        ),
        None => (view.title.into(), view.description.into()),
    };
    let mut layout = Layout::new(address, title, description);
    layout.script = "explore.js";
    if let (Some(stage), Some(phase)) = (current(), facts.phase) {
        layout.navigation = stage::navigation(stage, "", phase);
        layout.last_fetched = Some(stage.key());
    }
    for item in &mut layout.navigation {
        item.current = item.path == ADDRESS;
    }
    let panel = facts.panel.html(&layout).map_err(|e| e.to_string())?;
    let page = Explore {
        key: facts.view,
        panels: place(facts.view, &panel),
        versions: format!("{DATA}current.json"),
        groups,
        layout,
    };
    page.render().map_err(|e| e.to_string())
}

fn view_of<'g>(groups: &'g [Group], key: &str) -> &'g View {
    let mut views = groups.iter().flat_map(|group| &group.views);
    let view = views.find(|view| view.key == key);
    view.expect("pages are for views that exist")
}

fn address(view: &View, season: Option<&str>) -> String {
    let view = view.address();
    season.map_or(view.clone(), |season| format!("{view}/{season}"))
}

/// A panel in its place.
fn place(view: &str, panel: &str) -> String {
    let slots = PANELS.map(|slot| {
        if slot == view {
            format!("\n{panel}\n")
        } else {
            String::new()
        }
    });
    format!("\n{}\n", slots.join("\n"))
}

/// The regular season that is being played, or that is next or was last.
fn current() -> Option<&'static catalog::Stage> {
    let mut stages = catalog::STAGES.iter();
    stages.find(|stage| stage.is_current() && stage.league.is_some())
}
