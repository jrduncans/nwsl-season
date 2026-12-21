//! Every Explore view in tab order, with the rules that `explore.js` shares with
//! the pages: Go's `exploreViewGroups`, as far as its data file has it.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::build::layout::document_title;

/// A group of views. Its tab opens its first view.
#[derive(Serialize)]
pub struct Group {
    pub key: &'static str,
    pub views: Vec<View>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub key: &'static str,
    /// The view's address is `/explore/<slug>`. The first view has none.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub slug: &'static str,
    /// How many teams its address can name after its slug.
    #[serde(skip_serializing_if = "is_zero")]
    pub team_segments: usize,
    /// Its title for one team, with `%[1]s` for the team's name.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub team_title: &'static str,
    /// Its title for two teams, with `%[2]s` for the opponent's name.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub pair_title: &'static str,
    /// Whether its address can name a season.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub season_segment: bool,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub season_title: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub team_season_title: &'static str,
    /// What sorts its table, which stays out of links.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub sort_params: &'static [&'static str],
    /// The page's `<title>`.
    pub title: String,
    /// Compare teams' tabs. The first is the default.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<Display>,
    /// What a blank choice stands for in its rules.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub defaults: BTreeMap<&'static str, &'static str>,
    /// The choices that show only points, which the basis doesn't change.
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

#[derive(Serialize)]
pub struct Display {
    pub key: &'static str,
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
            views: vec![View {
                key: "teams",
                season_segment: true,
                season_title: "%[1]s NWSL teams: actual vs expected",
                sort_params: &["team-sort", "team-order"],
                title: document_title("NWSL teams: actual vs expected"),
                displays: ["chart", "gap", "scatter", "quadrant", "table"]
                    .map(|key| Display { key })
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
            views: vec![
                View {
                    key: "team-rankings",
                    slug: "rankings",
                    team_segments: 1,
                    team_title: "%[1]s rankings by season",
                    title: document_title("NWSL team rankings"),
                    ..View::default()
                },
                View {
                    key: "season-trend",
                    slug: "match-by-match",
                    team_segments: 1,
                    team_title: "%[1]s match by match",
                    season_segment: true,
                    team_season_title: "%[1]s match by match, %[2]s",
                    sort_params: &["trend-sort", "trend-order"],
                    title: document_title("NWSL team form match by match"),
                    defaults: [("trend-view", "balance"), ("average-series", "goals")].into(),
                    points_only: vec![
                        [("trend-view", &["points"][..])].into(),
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
                    slug: "season-by-season",
                    team_segments: 1,
                    team_title: "%[1]s season by season",
                    sort_params: &["history-sort", "history-order"],
                    title: document_title("NWSL team history season by season"),
                    points_only: rule([("measure", &["points"])]),
                    points_note: rule([]),
                    ..View::default()
                },
                View {
                    key: "head-to-head",
                    slug: "head-to-head",
                    team_segments: 2,
                    team_title: "%[1]s head-to-head records",
                    pair_title: "%[1]s vs %[2]s head to head",
                    sort_params: &["h2h-sort", "h2h-order"],
                    title: document_title("NWSL head-to-head records"),
                    points_only: rule([("h2h-series", &["points"])]),
                    both_bases: true,
                    ..View::default()
                },
            ],
        },
        Group {
            key: "league",
            views: vec![
                league(
                    "trend",
                    "scoring-trend",
                    &[],
                    "NWSL scoring trends by season",
                ),
                league(
                    "distribution",
                    "goal-distribution",
                    &["distribution-sort", "distribution-order"],
                    "NWSL goal distribution by season",
                ),
                league(
                    "home-advantage",
                    "home-advantage",
                    &["home-sort", "home-order"],
                    "NWSL home advantage by season",
                ),
                View {
                    points_only: rule([]),
                    ..league(
                        "parity",
                        "parity",
                        &["parity-sort", "parity-order"],
                        "NWSL parity by season",
                    )
                },
                View {
                    points_only: rule([]),
                    both_bases: true,
                    ..league(
                        "thresholds",
                        "playoff-thresholds",
                        &["threshold-sort", "threshold-order"],
                        "NWSL points needed for the playoffs and Shield",
                    )
                },
                View {
                    defaults: [("team-seasons-measure", "points")].into(),
                    points_only: rule([("team-seasons-measure", &["points"])]),
                    both_bases: true,
                    ..league(
                        "team-seasons",
                        "team-seasons",
                        &["team-seasons-sort", "team-seasons-order"],
                        "Best and worst NWSL team-seasons",
                    )
                },
                league(
                    "table",
                    "scoring-table",
                    &["sort", "order"],
                    "NWSL scoring by season",
                ),
            ],
        },
    ]
}

/// A league-wide view.
fn league(
    key: &'static str,
    slug: &'static str,
    sort_params: &'static [&'static str],
    title: &str,
) -> View {
    View {
        key,
        slug,
        sort_params,
        title: document_title(title),
        ..View::default()
    }
}
