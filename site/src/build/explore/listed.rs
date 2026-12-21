//! Which of Explore's pages the sitemap lists: Go's `exploreTeamPages`, after each
//! view's own page. It leaves out the ones that say the least: a team's season that
//! it didn't play in, two teams that haven't met, and the newest season by name,
//! which a view's address without a season already shows.

use std::collections::{BTreeMap, BTreeSet};

use super::archive::Summary;
use super::{head_to_head, views};

/// The summaries are of every regular season, oldest first, and `slugs` are the
/// teams' names in addresses.
pub fn addresses(all: &[Summary], slugs: &BTreeMap<String, String>) -> Vec<String> {
    let groups = views::groups();
    let views = || groups.iter().flat_map(|group| &group.views);
    let slug = |id: &str| slugs.get(id).map(String::as_str);
    let compared: Vec<_> = all.iter().filter(|s| s.compares_teams()).collect();
    // By name, as a team's opponents are listed.
    let named = head_to_head::teams(all);
    let mut teams: Vec<_> = named
        .iter()
        .filter_map(|team| Some((slug(team.id)?, team.id)))
        .collect();
    teams.sort_unstable();
    let earlier = compared
        .split_last()
        .map_or(&[][..], |(_, earlier)| earlier);

    let mut addresses: Vec<_> = views().map(views::View::address).collect();
    for view in views() {
        let address = view.address();
        if view.season_segment && view.team_segments == 0 {
            let seasons = earlier.iter().map(|summary| summary.season.year);
            addresses.extend(seasons.map(|year| format!("{address}/{year}")));
        }
        if view.team_segments == 1 {
            addresses.extend(teams.iter().map(|(team, _)| format!("{address}/{team}")));
        }
        if view.team_segments == 2 {
            for (team, id) in &teams {
                let seasons = compared.iter().flat_map(|summary| &summary.teams);
                let own = seasons.filter(|scoring| scoring.id == *id);
                let met: BTreeSet<_> = own
                    .flat_map(|scoring| scoring.matches.iter().map(|m| m.opponent))
                    .collect();
                let opponents = named.iter().filter(|other| met.contains(other.id));
                let opponents = opponents.filter_map(|other| slug(other.id));
                addresses.extend(opponents.map(|other| format!("{address}/{team}/{other}")));
            }
        }
        if view.season_segment && view.team_segments > 0 {
            for summary in earlier {
                let played = summary.teams.iter().filter_map(|team| slug(team.id));
                let played: BTreeSet<_> = played.collect();
                let year = summary.season.year;
                addresses.extend(played.iter().map(|team| format!("{address}/{team}/{year}")));
            }
        }
    }
    addresses
}
