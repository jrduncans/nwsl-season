//! Explore's pages: the tabs, and the panel of the view that each is for. One more
//! file has every view's panel, which `explore.js` adds to a page when someone picks
//! another view.

use std::collections::{BTreeMap, BTreeSet};

use askama::Template;
use serde::Serialize;

use super::archive::{Basis, Summary};
use super::head_to_head::TeamName;
use super::panels::head_to_head::HeadToHead;
use super::panels::matches::Matches;
use super::panels::parity::Parity;
use super::panels::scoring::{Distribution, Home, Table, Trend};
use super::panels::season_trend::SeasonTrend;
use super::panels::team_history::TeamHistory;
use super::panels::team_rankings::TeamRankings;
use super::panels::team_seasons::TeamSeasons;
use super::panels::teams::Teams;
use super::panels::thresholds::Thresholds;
use super::panels::{Club, Panel};
use super::views::{self, Group, View};
use super::{
    DATA, VERSIONS, comparison, default_team, head_to_head, league, matches, parity, payload,
    team_seasons, thresholds,
};
use crate::build::layout::Layout;
use crate::build::menu::{Menu, Section};
use crate::build::{Input, Page};
use crate::catalog::Stage;

/// Where each view's panel goes on a page. The template has a blank line at
/// each one that a page leaves out.
const PANELS: [&str; 13] = [
    "trend",
    "distribution",
    "home-advantage",
    "thresholds",
    "team-seasons",
    "matches",
    "head-to-head",
    "parity",
    "table",
    "teams",
    "team-rankings",
    "team-history",
    "season-trend",
];

/// A team that an address names.
#[derive(Serialize, Clone)]
struct Named {
    name: String,
    slug: String,
}

/// What an address names after the view, in its order.
#[derive(Serialize, Clone, Default)]
struct Subject {
    team: Option<Named>,
    opponent: Option<Named>,
    season: Option<&'static str>,
}

#[derive(Serialize)]
struct Facts<P> {
    view: &'static str,
    subject: Subject,
    current: Current,
    panel: P,
}

/// What every page has around its panel.
#[derive(Serialize, Clone)]
struct Current {
    /// The regular season that the footer is about. It's from the catalog, and a change
    /// to that draws every page again.
    #[serde(skip)]
    stage: Option<&'static Stage>,
    menu: Menu,
}

#[derive(Template)]
#[template(path = "explore.html")]
struct Explore {
    layout: Layout,
    /// The view's.
    key: &'static str,
    /// The team that the page names, which its links to the other team views name too.
    team: Option<Named>,
    groups: Vec<Group>,
    /// The address of the file that names the data files.
    versions: String,
    panels: String,
}

impl Explore {
    fn is_open(&self, group: &Group) -> bool {
        group.views.iter().any(|view| view.key == self.key)
    }

    fn address(&self, view: &View) -> String {
        let subject = Subject {
            team: self.team.clone().filter(|_| view.team_segments > 0),
            ..Subject::default()
        };
        address(view, &subject)
    }
}

/// Every view as its own page first has it, for the file of all of them.
#[derive(Serialize)]
struct Every {
    trend: Trend,
    distribution: Distribution,
    home: Home,
    thresholds: Thresholds,
    team_seasons: TeamSeasons,
    matches: Matches,
    head_to_head: HeadToHead,
    parity: Parity,
    table: Table,
    teams: Teams,
    team_rankings: TeamRankings,
    team_history: TeamHistory,
    season_trend: SeasonTrend,
}

/// Every view's pages, and the file of their panels. Compare teams has one for each
/// season, and each team view one for each team. Match by match also has one for each
/// team in each season, and Head to head one for each two teams with a match in any
/// stage, played or not, because match pages link it before they have met. A team
/// view's own page shows the default team. The summaries are of every regular season
/// on each basis, oldest first, and `slugs` are the teams' names in addresses.
pub fn pages<'a>(
    input: &Input,
    all: &[Summary],
    non_penalty: &[Summary],
    slugs: &BTreeMap<String, String>,
) -> Vec<(String, Page<'a>)> {
    let current = &current(input);
    let scoring = [league::scoring(all), league::scoring(non_penalty)];
    let scoring = [&scoring[0][..], &scoring[1][..]];
    let home = [
        league::home_advantage(all),
        league::home_advantage(non_penalty),
    ];
    let home = || Home::new([&home[0], &home[1]]);
    let parity = parity::records(all);
    let thresholds = thresholds::records(all);
    let best = team_seasons::team_seasons(all, all);
    let ranked = matches::matches(all);
    let matches = || Matches::new(all, &ranked);
    let newest = comparison::default_season(all).unwrap_or_default();

    let places = head_to_head::places(all);
    let seasons = comparison::compared(Basis::All, all, &places);
    let teams = head_to_head::teams(all);
    let default = default_team(&teams).map_or_default(club);
    let by_team = ByTeam {
        clubs: teams.iter().map(club).collect(),
        seasons,
        newest,
    };

    let every = Every {
        trend: Trend::new(scoring),
        distribution: Distribution::new(scoring),
        home: home(),
        thresholds: Thresholds::new(&thresholds),
        team_seasons: TeamSeasons::new(&best),
        matches: matches(),
        head_to_head: by_team.meetings(&default, None),
        parity: Parity::new(&parity).shared(),
        table: Table::new(scoring),
        teams: Teams::new(all, newest),
        team_rankings: by_team.rankings(&default),
        team_history: by_team.history(&default),
        season_trend: by_team.trend(&default, newest),
    };
    let league = Subject::default;
    let mut pages = vec![
        (
            format!("{DATA}views.json"),
            Page::versioned(every, draw_every),
        ),
        page("trend", league(), current, Trend::new(scoring)),
        page(
            "distribution",
            league(),
            current,
            Distribution::new(scoring),
        ),
        page("home-advantage", league(), current, home()),
        page("parity", league(), current, Parity::new(&parity)),
        page(
            "thresholds",
            league(),
            current,
            Thresholds::new(&thresholds),
        ),
        page("team-seasons", league(), current, TeamSeasons::new(&best)),
        page("matches", league(), current, matches()),
        page("table", league(), current, Table::new(scoring)),
        page("teams", league(), current, Teams::new(all, newest)),
        page(
            "team-rankings",
            league(),
            current,
            by_team.rankings(&default),
        ),
        page("team-history", league(), current, by_team.history(&default)),
        page(
            "season-trend",
            league(),
            current,
            by_team.trend(&default, newest),
        ),
        page(
            "head-to-head",
            league(),
            current,
            by_team.meetings(&default, None),
        ),
    ];
    for summary in all {
        let year = summary.season.year;
        let subject = Subject {
            season: Some(year),
            ..league()
        };
        pages.push(page("teams", subject, current, Teams::new(all, year)));
    }
    let matches = input.stages.iter().flat_map(|(_, record)| &record.matches);
    let pairs = matches
        .map(|m| [m.home.as_str(), m.away.as_str()])
        .collect();
    pages.extend(by_team.pages(slugs, &pairs, current));
    pages
}

fn club(team: &TeamName) -> Club {
    Club {
        id: team.id.into(),
        name: team.name.into(),
        logo: team.logo_url.clone(),
    }
}

/// What the team views are drawn from.
struct ByTeam<'s> {
    /// Newest first.
    seasons: Vec<comparison::Season<'s>>,
    clubs: Vec<Club>,
    /// The season that a page shows when its address names none.
    newest: &'static str,
}

impl ByTeam<'_> {
    fn rankings(&self, team: &Club) -> TeamRankings {
        TeamRankings::new(&self.seasons, &self.clubs, team, self.newest)
    }

    fn history(&self, team: &Club) -> TeamHistory {
        TeamHistory::new(&self.seasons, &self.clubs, team)
    }

    fn trend(&self, team: &Club, year: &str) -> SeasonTrend {
        SeasonTrend::new(&self.seasons, &self.clubs, team, year)
    }

    fn meetings(&self, team: &Club, opponent: Option<&Club>) -> HeadToHead {
        HeadToHead::new(&self.seasons, &self.clubs, team, opponent)
    }

    /// The pages whose addresses name a team. `pairs` are the two teams of each match.
    fn pages<'a>(
        &self,
        slugs: &BTreeMap<String, String>,
        pairs: &BTreeSet<[&str; 2]>,
        current: &Current,
    ) -> Vec<(String, Page<'a>)> {
        let named = |club: &Club| {
            Some(Named {
                name: club.name.clone(),
                slug: slugs.get(&club.id)?.clone(),
            })
        };
        let mut pages = Vec::new();
        for team in &self.clubs {
            let own = || Subject {
                team: named(team),
                ..Subject::default()
            };
            pages.extend([
                page("team-rankings", own(), current, self.rankings(team)),
                page("team-history", own(), current, self.history(team)),
                page(
                    "season-trend",
                    own(),
                    current,
                    self.trend(team, self.newest),
                ),
                page("head-to-head", own(), current, self.meetings(team, None)),
            ]);
            // Changing the team keeps the season, so there's a page for one that the
            // team didn't play in.
            for season in &self.seasons {
                let subject = Subject {
                    season: Some(season.year),
                    ..own()
                };
                let panel = self.trend(team, season.year);
                pages.push(page("season-trend", subject, current, panel));
            }
            let opponents = self.clubs.iter().filter(|other| {
                let pair = [&*team.id, &*other.id];
                pairs.contains(&pair) || pairs.contains(&[pair[1], pair[0]])
            });
            for other in opponents {
                let subject = Subject {
                    opponent: named(other),
                    ..own()
                };
                let panel = self.meetings(team, Some(other));
                pages.push(page("head-to-head", subject, current, panel));
            }
        }
        pages
    }
}

fn page<'a, P: Panel + 'a>(
    view: &'static str,
    subject: Subject,
    current: &Current,
    panel: P,
) -> (String, Page<'a>) {
    let address = address(view_of(&views::groups(), view), &subject);
    let facts = Facts {
        view,
        subject,
        current: current.clone(),
        panel,
    };
    (address, Page::new(facts, draw))
}

/// The file of every view's panel: one string of HTML, in JSON. Its links work from
/// [`ADDRESS`].
fn draw_every(every: &Every) -> Result<String, String> {
    let panels = || {
        Ok::<_, askama::Error>([
            ("trend", every.trend.html()?),
            ("distribution", every.distribution.html()?),
            ("home-advantage", every.home.html()?),
            ("thresholds", every.thresholds.html()?),
            ("team-seasons", every.team_seasons.html()?),
            ("matches", every.matches.html()?),
            ("head-to-head", every.head_to_head.html()?),
            ("parity", every.parity.html()?),
            ("table", every.table.html()?),
            ("teams", every.teams.html()?),
            ("team-rankings", every.team_rankings.html()?),
            ("team-history", every.team_history.html()?),
            ("season-trend", every.season_trend.html()?),
        ])
    };
    let panels = panels().map_err(|e| e.to_string())?;
    Ok(payload::json(&place(&panels)))
}

/// A page's title and description.
fn words(view: &View, subject: &Subject) -> (String, String) {
    let (title, description, names) = match (&subject.team, &subject.opponent, subject.season) {
        (Some(team), _, Some(season)) => (
            view.team_season_title,
            view.team_season_description,
            [team.name.as_str(), season],
        ),
        (None, _, Some(season)) => (view.season_title, view.season_description, [season, ""]),
        (Some(team), Some(other), None) => (
            view.pair_title,
            view.pair_description,
            [team.name.as_str(), other.name.as_str()],
        ),
        (Some(team), None, None) => (
            view.team_title,
            view.team_description,
            [team.name.as_str(), ""],
        ),
        (None, _, None) => (view.title, view.description, ["", ""]),
    };
    let fill = |text: &str| text.replace("{1}", names[0]).replace("{2}", names[1]);
    (fill(title), fill(description))
}

fn draw<P: Panel>(facts: &Facts<P>) -> Result<String, String> {
    let groups = views::groups();
    let view = view_of(&groups, facts.view);
    let (title, description) = words(view, &facts.subject);
    let address = address(view, &facts.subject);
    let mut layout = Layout::new(&address, title, description, facts.current.menu.clone());
    layout.script = "explore.js";
    layout.last_fetched = facts.current.stage.map(Stage::key);
    let panel = facts.panel.html().map_err(|e| e.to_string())?;
    let page = Explore {
        key: facts.view,
        team: facts.subject.team.clone(),
        panels: place(&[(facts.view, panel)]),
        versions: VERSIONS.into(),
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

fn address(view: &View, subject: &Subject) -> String {
    let slug = |named: &Option<Named>| named.as_ref().map(|named| named.slug.clone());
    let season = subject.season.map(str::to_owned);
    let names = [slug(&subject.team), slug(&subject.opponent), season];
    let names = names.into_iter().flatten();
    names.fold(view.address(), |address, name| format!("{address}/{name}"))
}

/// Panels in their places.
fn place(panels: &[(&str, String)]) -> String {
    let slots = PANELS.map(|slot| {
        let mut panels = panels.iter();
        let panel = panels.find(|(view, _)| *view == slot);
        panel.map_or(String::new(), |(_, panel)| format!("\n{panel}\n"))
    });
    format!("\n{}\n", slots.join("\n"))
}

/// The menu, and the regular season that is being played, or that is next or was last.
fn current(input: &Input) -> Current {
    let season = input.catalog.current();
    let stage = season.and_then(|season| {
        let mut stages = input.catalog.season(season);
        stages.find(|stage| stage.league.is_some())
    });
    Current {
        stage: stage.filter(|stage| {
            let record = input.stage(stage);
            record.is_some_and(|record| !record.matches.is_empty())
        }),
        menu: Menu::of_site(input, Section::Explore),
    }
}
