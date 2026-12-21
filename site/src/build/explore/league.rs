//! The league's own charts on one basis: Scoring trend and Goal distribution, and
//! Home advantage. Go's `exploreChartRecords` and `history.HomeAdvantage`.
#![expect(clippy::cast_precision_loss, reason = "a season's counts are small")]

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::Serialize;

use super::archive::{Summary, TeamMatch};

/// The last bin has every match with this many goals or more.
pub const MOST_GOALS: usize = 4;

/// A season's goals and xG a match.
#[derive(Serialize)]
pub struct Scoring<'a> {
    pub season: &'a str,
    pub played: usize,
    pub active: bool,
    pub goals: Option<f64>,
    /// Only when every match has it.
    pub xg: Option<f64>,
    pub gap: Option<f64>,
    /// How many matches had no goals, one, and so on.
    pub bins: [usize; MOST_GOALS + 1],
}

/// What home teams got less what away teams did, a match.
#[derive(Serialize)]
pub struct HomeAdvantage<'a> {
    pub season: &'a str,
    pub played: usize,
    pub active: bool,
    pub goals: f64,
    pub xg: Option<f64>,
    pub points: f64,
    pub xpoints: Option<f64>,
    #[serde(rename = "homeWins")]
    pub home_wins: usize,
    pub draws: usize,
    #[serde(rename = "awayWins")]
    pub away_wins: usize,
}

/// Each season that the league's charts show, oldest first.
pub fn scoring<'a>(summaries: &[Summary<'a>]) -> Vec<Scoring<'a>> {
    let plotted = summaries.iter().filter(|summary| summary.is_plotted());
    plotted.map(season_scoring).collect()
}

fn season_scoring<'a>(summary: &Summary<'a>) -> Scoring<'a> {
    // In order of kickoff, as Go adds xG, because another order can change the last
    // digit.
    let teams = summary.teams.iter();
    let matches = teams.flat_map(|team| &team.matches);
    let mut home: Vec<_> = matches.filter(|m| m.home).collect();
    home.sort_by_key(|m| (m.kickoff, m.id));
    let mut bins = [0; MOST_GOALS + 1];
    let mut goals = 0;
    for m in home.iter().filter(|m| m.goals_covered) {
        let both = m.goals[0] + m.goals[1];
        goals += both;
        bins[usize::try_from(both).map_or(MOST_GOALS, |both| both.min(MOST_GOALS))] += 1;
    }
    let goals = (summary.goals_covered > 0).then(|| goals as f64 / summary.goals_covered as f64);
    let xg = home
        .iter()
        .map(|m| m.xg.map(|[home, away]| home + away))
        .sum::<Option<f64>>()
        .map(|xg| xg / summary.played as f64);
    Scoring {
        season: summary.season.year,
        played: summary.played,
        active: summary.in_progress(),
        goals,
        xg,
        gap: goals.zip(xg).map(|(goals, xg)| goals - xg),
        bins,
    }
}

/// Each season that the league's charts show, oldest first.
pub fn home_advantage<'a>(summaries: &[Summary<'a>]) -> Vec<HomeAdvantage<'a>> {
    let plotted = summaries.iter().filter(|summary| summary.is_plotted());
    plotted.map(season_advantage).collect()
}

fn season_advantage<'a>(summary: &Summary<'a>) -> HomeAdvantage<'a> {
    let home = side(summary, true);
    let away = side(summary, false);
    let (mut goals, mut points) = (0, 0);
    let [mut home_wins, mut draws, mut away_wins] = [0; 3];
    for m in home.values() {
        goals += m.goals[0] - m.goals[1];
        match m.score[0].cmp(&m.score[1]) {
            Ordering::Greater => {
                home_wins += 1;
                points += 3;
            }
            Ordering::Equal => draws += 1,
            Ordering::Less => {
                away_wins += 1;
                points -= 3;
            }
        }
    }
    let played = summary.played as f64;
    let xg = home.values().map(|m| m.xg.map(|[home, away]| home - away));
    let xpoints = home.iter().map(|(id, m)| {
        let away = away.get(id).and_then(|away| away.xpoints);
        m.xpoints.zip(away).map(|(home, away)| home - away)
    });
    HomeAdvantage {
        season: summary.season.year,
        played: summary.played,
        active: summary.in_progress(),
        goals: goals as f64 / played,
        xg: xg.sum::<Option<f64>>().map(|xg| xg / played),
        points: f64::from(points) / played,
        xpoints: xpoints.sum::<Option<f64>>().map(|xpoints| xpoints / played),
        home_wins,
        draws,
        away_wins,
    }
}

/// Every match from its home side, or its away side, by ID.
fn side<'a>(summary: &Summary<'a>, home: bool) -> BTreeMap<&'a str, TeamMatch<'a>> {
    let matches = summary.teams.iter().flat_map(|team| &team.matches);
    let matches = matches.filter(|m| m.home == home);
    matches.map(|m| (m.id, *m)).collect()
}
