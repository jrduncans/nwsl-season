//! Every Explore view in tab order, with the rules that `explore.js` shares with
//! the pages.

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

use crate::build::layout::document_title;

/// The address of the first view, which the others are below.
pub const ADDRESS: &str = "/explore";

/// A group of views. Its tab opens its first view.
#[derive(Serialize)]
pub struct Group {
    pub key: &'static str,
    #[serde(skip)]
    pub label: &'static str,
    pub views: Vec<View>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub key: &'static str,
    /// Its name in the links to a group's views.
    #[serde(skip)]
    pub label: &'static str,
    /// The view's address is `/explore/<slug>`. The first view has none.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub slug: &'static str,
    /// How many teams its address can name after its slug.
    #[serde(skip_serializing_if = "is_zero")]
    pub team_segments: usize,
    /// Its title for one team, with `{1}` for the team's name.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub team_title: &'static str,
    #[serde(skip)]
    pub team_description: &'static str,
    /// Its title for two teams, with `{2}` for the opponent's name.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub pair_title: &'static str,
    #[serde(skip)]
    pub pair_description: &'static str,
    /// Whether its address can name a season. A team's comes first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub season_segment: bool,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub season_title: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub team_season_title: &'static str,
    #[serde(skip)]
    pub team_season_description: &'static str,
    /// What sorts its table, which stays out of links.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub sort_params: &'static [&'static str],
    /// Its title, which the data file has as the page's `<title>` does.
    #[serde(serialize_with = "with_site_name")]
    pub title: &'static str,
    /// The page's description, for search results.
    #[serde(skip)]
    pub description: &'static str,
    /// The same for one season, with `{1}` for the season.
    #[serde(skip)]
    pub season_description: &'static str,
    /// Compare teams' tabs. The first is the default.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<Display>,
    /// What a blank choice stands for in its rules.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub defaults: BTreeMap<&'static str, &'static str>,
    /// The choices that the basis doesn't change: points, official scores, and passes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points_only: Rule,
    /// The choices that show points beside the non-penalty basis.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points_note: Rule,
    /// The choices that offer Adjust for opponents.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub opponent_adjustment: Rule,
    /// Whether its data has both bases, so switching needs no reload.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub both_bases: bool,
}

impl View {
    pub fn address(&self) -> String {
        match self.slug {
            "" => ADDRESS.into(),
            slug => format!("{ADDRESS}/{slug}"),
        }
    }
}

fn with_site_name<S: Serializer>(title: &str, serializer: S) -> Result<S::Ok, S::Error> {
    document_title(title).serialize(serializer)
}

#[derive(Serialize)]
pub struct Display {
    pub key: &'static str,
    #[serde(skip)]
    pub label: &'static str,
}

/// It matches when any of its alternatives does, and an alternative does when
/// each choice it names, or the view's default for a blank one, is one it allows.
/// An empty alternative always matches.
pub type Rule = Vec<BTreeMap<&'static str, &'static [&'static str]>>;

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn rule<const N: usize>(choices: [(&'static str, &'static [&'static str]); N]) -> Rule {
    vec![choices.into()]
}

/// Every view, in tab order. The first view of the first group is the default.
#[expect(clippy::too_many_lines, reason = "it is one table")]
pub fn groups() -> Vec<Group> {
    vec![
        Group {
            key: "teams",
            label: "Compare teams",
            views: vec![View {
                key: "teams",
                description: "How each NWSL team's goals, points, and goals allowed compare with xG and xPoints in a season, as a chart, gap, outlier plot, or table.",
                season_segment: true,
                season_description: "How each NWSL team's goals, points, and goals allowed compared with xG and xPoints in {1}, as a chart, gap, outlier plot, or table.",
                season_title: "{1} NWSL teams: actual vs expected",
                sort_params: &["team-sort", "team-order"],
                title: "NWSL teams: actual vs expected",
                displays: [
                    ("chart", "Actual vs expected"),
                    ("gap", "Gap to expected"),
                    ("scatter", "Outlier plot"),
                    ("quadrant", "Scored vs allowed"),
                    ("passes", "Passing"),
                    ("table", "Table"),
                ]
                .map(|(key, label)| Display { key, label })
                .into(),
                defaults: [("display", "chart"), ("measure", "difference")].into(),
                points_only: rule([
                    ("display", &["chart", "gap", "scatter"]),
                    ("measure", &["points"]),
                ]),
                points_note: rule([("display", &["table"])]),
                ..View::default()
            }],
        },
        Group {
            key: "profile",
            label: "Team profile",
            views: vec![
                View {
                    key: "team-rankings",
                    label: "Rankings",
                    description: "Where an NWSL team ranked in the league each season, measure by measure.",
                    slug: "rankings",
                    team_segments: 1,
                    team_title: "{1} rankings by season",
                    team_description: "Where {1} ranked in the NWSL each season, measure by measure.",
                    title: "NWSL team rankings",
                    ..View::default()
                },
                View {
                    key: "season-trend",
                    label: "Match by match",
                    description: "An NWSL team's results, goals, and xG match by match through a season, with rolling averages.",
                    slug: "match-by-match",
                    team_segments: 1,
                    team_title: "{1} match by match",
                    team_description: "{1} results, goals, and xG match by match through an NWSL season, with rolling averages.",
                    season_segment: true,
                    team_season_title: "{1} match by match, {2}",
                    team_season_description: "{1} results, goals, and xG match by match through the {2} NWSL season, with rolling averages.",
                    sort_params: &["trend-sort", "trend-order"],
                    title: "NWSL team form match by match",
                    defaults: [("trend-view", "balance"), ("average-series", "goals")].into(),
                    points_only: vec![
                        [("trend-view", &["points", "comebacks", "passes"][..])].into(),
                        [
                            ("trend-view", &["relative"][..]),
                            ("average-series", &["points", "xpoints"]),
                        ]
                        .into(),
                    ],
                    opponent_adjustment: rule([(
                        "trend-view",
                        &["balance", "difference", "points"],
                    )]),
                    ..View::default()
                },
                View {
                    key: "team-history",
                    label: "Season by season",
                    description: "An NWSL team's goals, xG, points, xPoints, and passing season by season.",
                    slug: "season-by-season",
                    team_segments: 1,
                    team_title: "{1} season by season",
                    team_description: "{1} goals, xG, points, xPoints, and passing in every NWSL season.",
                    sort_params: &["history-sort", "history-order"],
                    title: "NWSL team history season by season",
                    points_only: rule([(
                        "measure",
                        &["points", "share", "final-third", "completion"],
                    )]),
                    points_note: rule([]),
                    ..View::default()
                },
                View {
                    key: "head-to-head",
                    label: "Head to head",
                    description: "Every NWSL meeting between two teams, with results, goals, and xG.",
                    slug: "head-to-head",
                    team_segments: 2,
                    team_title: "{1} head-to-head records",
                    team_description: "Every NWSL meeting between {1} and each opponent, with results, goals, and xG.",
                    pair_title: "{1} vs {2} head to head",
                    pair_description: "Every NWSL meeting between {1} and {2}, with results, goals, and xG.",
                    sort_params: &["h2h-sort", "h2h-order"],
                    title: "NWSL head-to-head records",
                    points_only: rule([("h2h-series", &["points"])]),
                    both_bases: true,
                    ..View::default()
                },
            ],
        },
        Group {
            key: "league",
            label: "League trends",
            views: vec![
                league(
                    "trend",
                    "scoring-trend",
                    "Scoring trend",
                    &[],
                    "NWSL scoring trends by season",
                    "Goals and xG per match in every NWSL regular season.",
                ),
                league(
                    "distribution",
                    "goal-distribution",
                    "Goal distribution",
                    &["distribution-sort", "distribution-order"],
                    "NWSL goal distribution by season",
                    "The share of NWSL regular-season matches with 0, 1, 2, 3, or 4+ goals, season by season.",
                ),
                league(
                    "home-advantage",
                    "home-advantage",
                    "Home advantage",
                    &["home-sort", "home-order"],
                    "NWSL home advantage by season",
                    "How much better NWSL home teams do per match in goals, xG, points, and xPoints, season by season.",
                ),
                View {
                    points_only: rule([]),
                    ..league(
                        "parity",
                        "parity",
                        "Parity",
                        &["parity-sort", "parity-order"],
                        "NWSL parity by season",
                        "How evenly matched NWSL teams were each season, measured by the spread of their points.",
                    )
                },
                View {
                    points_only: rule([]),
                    both_bases: true,
                    ..league(
                        "thresholds",
                        "playoff-thresholds",
                        "Shield and playoff thresholds",
                        &["threshold-sort", "threshold-order"],
                        "NWSL points needed for the playoffs and Shield",
                        "How many points it took to win the NWSL Shield, earn a home playoff game or a bye, and make the playoffs each season.",
                    )
                },
                league(
                    "table",
                    "scoring-table",
                    "Scoring table",
                    &["sort", "order"],
                    "NWSL scoring by season",
                    "Goals, xG, and goals minus xG per match for every NWSL regular season.",
                ),
            ],
        },
        Group {
            key: "records",
            label: "Records",
            views: vec![
                View {
                    defaults: [("team-seasons-measure", "points")].into(),
                    points_only: rule([(
                        "team-seasons-measure",
                        &["points", "won-from-behind", "dropped-from-ahead"],
                    )]),
                    both_bases: true,
                    ..league(
                        "team-seasons",
                        "team-seasons",
                        "Team-seasons",
                        &["team-seasons-sort", "team-seasons-order"],
                        "Best and worst NWSL team-seasons",
                        "Every NWSL team-season ranked by points, goals, xG, and more.",
                    )
                },
                View {
                    defaults: [("matches-measure", "edge")].into(),
                    points_only: rule([("matches-measure", &["wins", "goals", "points"])]),
                    both_bases: true,
                    ..league(
                        "matches",
                        "matches",
                        "Matches",
                        &[],
                        "NWSL match records: biggest wins, most goals, and xG",
                        "The NWSL matches with the biggest wins, the most goals and xG, and the results furthest from expected, since 2016 or in one season.",
                    )
                },
            ],
        },
    ]
}

/// A view of the whole league.
fn league(
    key: &'static str,
    slug: &'static str,
    label: &'static str,
    sort_params: &'static [&'static str],
    title: &'static str,
    description: &'static str,
) -> View {
    View {
        key,
        label,
        slug,
        sort_params,
        title,
        description,
        ..View::default()
    }
}
