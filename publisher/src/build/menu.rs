//! The menu at the top of every page: a season's own pages, then those that aren't
//! about one season. The season picker beside it leads to the same page of another
//! season.

use serde::Serialize;

use super::stage::{self, CLINCHING, FORECAST, Phase, RACE};
use super::{Input, phase};
use crate::catalog::{Kind, Stage};

/// Which of the site's pages a page is, or is below.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Standings,
    /// A tab of the standings.
    ScheduleDifficulty,
    Race,
    Matches,
    /// A tab of the matches.
    ChallengeCup,
    Clinching,
    Playoffs,
    Forecast,
    Explore,
    /// It isn't in the menu.
    Other,
}

/// It is part of a page's facts, because the current season's pages change over time.
#[derive(Serialize, Clone)]
pub struct Menu {
    /// Newest first.
    pub seasons: Vec<Season>,
    /// The pages of the season that the picker shows.
    pub of_season: Vec<Item>,
    /// The pages that aren't about one season.
    pub of_site: Vec<Item>,
}

#[derive(Serialize, Clone)]
pub struct Season {
    pub name: &'static str,
    /// Where the picker leads.
    pub path: String,
    pub current: bool,
}

#[derive(Serialize, Clone)]
pub struct Item {
    pub label: &'static str,
    pub path: String,
    pub mark: Mark,
}

/// How an item relates to the page that the menu is on.
#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Elsewhere,
    /// The page is below it, as a match is below the season's matches.
    Above,
    Here,
}

impl Mark {
    /// The `aria-current` of its link.
    pub fn aria_current(self) -> Option<&'static str> {
        match self {
            Self::Elsewhere => None,
            Self::Above => Some("true"),
            Self::Here => Some("page"),
        }
    }
}

impl Menu {
    /// The menu on a season's page.
    pub fn new(input: &Input, season: &str, section: Section) -> Self {
        let shown = Pages { input, season };
        let marked = |item: Section| match section {
            _ if item == section => Mark::Here,
            Section::ScheduleDifficulty if item == Section::Standings => Mark::Above,
            Section::ChallengeCup if item == Section::Matches => Mark::Above,
            _ => Mark::Elsewhere,
        };
        let (last, last_label) = if shown.has_playoffs() {
            (Section::Playoffs, "Playoffs")
        } else {
            (Section::Clinching, "Clinching")
        };
        let of_season = [
            (Section::Standings, "Standings"),
            (Section::Race, "Race"),
            (Section::Matches, "Matches"),
            (last, last_label),
        ];
        let of_season = of_season.into_iter().filter_map(|(item, label)| {
            Some(Item {
                label,
                path: shown.path(item)?,
                mark: marked(item),
            })
        });
        let of_site = [
            (Section::Forecast, "Forecast", FORECAST),
            (Section::Explore, "Explore", "/explore"),
        ];
        Self {
            seasons: seasons(input, season, section),
            of_season: of_season.collect(),
            of_site: of_site
                .map(|(item, label, path)| Item {
                    label,
                    path: path.into(),
                    mark: marked(item),
                })
                .into(),
        }
    }

    /// The menu on a page that isn't about one season. It has the newest season's pages.
    pub fn of_site(input: &Input, section: Section) -> Self {
        Self::new(input, newest(input), section)
    }

    /// The same, on a page below the one it is for.
    #[must_use]
    pub fn below(mut self) -> Self {
        let items = self.of_season.iter_mut().chain(&mut self.of_site);
        for item in items.filter(|item| item.mark == Mark::Here) {
            item.mark = Mark::Above;
        }
        self
    }
}

/// The newest season with a regular season that has matches.
fn newest(input: &Input) -> &'static str {
    let mut stages = input.stages.iter();
    let newest =
        stages.find(|(stage, record)| stage.league.is_some() && !record.matches.is_empty());
    let newest = newest.or(input.stages.first());
    newest.map_or("", |(stage, _)| stage.season)
}

/// Each season, with the page that is most like this one: a tab leads to its page if
/// the season has no such tab, and the rest to the standings.
fn seasons(input: &Input, current: &str, section: Section) -> Vec<Season> {
    let seasons = input.catalog.seasons().map(|first| {
        let season = Pages {
            input,
            season: first.season,
        };
        let path = match section {
            Section::ChallengeCup => season.path(section).or(season.path(Section::Matches)),
            Section::Clinching | Section::Playoffs if season.has_playoffs() => {
                season.path(Section::Playoffs)
            }
            Section::Clinching | Section::Playoffs => season.path(Section::Clinching),
            Section::Race | Section::Matches => season.path(section),
            _ => None,
        };
        let path = path.or(season.path(Section::Standings));
        Season {
            name: first.season,
            path: path.unwrap_or_else(|| "/".into()),
            current: first.season == current,
        }
    });
    seasons.collect()
}

/// Which pages a season has.
struct Pages<'a> {
    input: &'a Input,
    season: &'a str,
}

impl Pages<'_> {
    fn stage(&self, kind: Kind) -> Option<&'static Stage> {
        let mut stages = self.input.catalog.season(self.season);
        stages.find(|stage| stage.kind == kind)
    }

    fn phase(&self, kind: Kind) -> Option<Phase> {
        let stage = self.stage(kind)?;
        phase(stage, self.input.stage(stage)?, self.input)
    }

    /// Whether the season's knockout matches have a page worth a visit: once the bracket
    /// is known, or nothing is left that leads to it.
    fn has_playoffs(&self) -> bool {
        match self.stage(Kind::Playoffs) {
            Some(playoffs) => {
                self.input.shows(playoffs) || self.phase(Kind::RegularSeason) == Some(Phase::Over)
            }
            None => self.stage(Kind::RegularSeason).is_none(),
        }
    }

    fn path(&self, section: Section) -> Option<String> {
        let regular = self
            .stage(Kind::RegularSeason)
            .filter(|_| self.phase(Kind::RegularSeason).is_some());
        // 2020 had only the Challenge Cup.
        let only_cup = self.stage(Kind::RegularSeason).is_none();
        match section {
            Section::Standings => regular
                .or_else(|| self.stage(Kind::CupGroups).filter(|_| only_cup))
                .map(Stage::path),
            Section::Race => regular.map(|stage| format!("{}{RACE}", stage.path())),
            Section::Clinching => regular.map(|stage| format!("{}{CLINCHING}", stage.path())),
            Section::Matches => {
                (regular.is_some() || only_cup).then(|| stage::matches(self.season))
            }
            Section::ChallengeCup => {
                challenge_cup(self.input, self.season).map(|_| stage::challenge_cup(self.season))
            }
            Section::Playoffs if only_cup => self.stage(Kind::CupKnockout).map(Stage::path),
            Section::Playoffs => self.stage(Kind::Playoffs).map(Stage::path),
            Section::ScheduleDifficulty | Section::Forecast | Section::Explore | Section::Other => {
                None
            }
        }
    }
}

/// The knockout matches of a season's Challenge Cup, if it was played beside a regular
/// season and has a match.
pub fn challenge_cup(input: &Input, season: &str) -> Option<&'static Stage> {
    let mut stages = input.catalog.season(season);
    let mut all = input.catalog.season(season);
    all.find(|stage| stage.kind == Kind::RegularSeason)?;
    let cup = stages.find(|stage| matches!(stage.kind, Kind::CupKnockout | Kind::CupFinal))?;
    let record = input.stage(cup)?;
    (!record.matches.is_empty()).then_some(cup)
}

/// One of the pages that share a heading.
#[derive(Serialize, Clone)]
pub struct Tab {
    pub label: &'static str,
    pub path: String,
    pub current: bool,
}

/// The tabs of a season's standings, while it has matches left to compare.
pub fn standings_tabs(stage: &Stage, phase: Phase, section: Section) -> Vec<Tab> {
    if phase != Phase::Underway {
        return Vec::new();
    }
    let difficulty = format!("{}{}", stage.path(), stage::SCHEDULE_DIFFICULTY);
    vec![
        Tab {
            label: "Table",
            path: stage.path(),
            current: section == Section::Standings,
        },
        Tab {
            label: "Schedule difficulty",
            path: difficulty,
            current: section == Section::ScheduleDifficulty,
        },
    ]
}

/// The tabs of a season's matches, if it had a Challenge Cup beside them.
pub fn match_tabs(input: &Input, season: &str, section: Section) -> Vec<Tab> {
    if challenge_cup(input, season).is_none() {
        return Vec::new();
    }
    vec![
        Tab {
            label: "Season",
            path: stage::matches(season),
            current: section == Section::Matches,
        },
        Tab {
            label: "Challenge Cup",
            path: stage::challenge_cup(season),
            current: section == Section::ChallengeCup,
        },
    ]
}
