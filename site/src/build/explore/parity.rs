//! Parity: how far apart teams' points a match were in each season, against
//! what chance alone would give. Go's `history.Parity` and `exploreParity`.

use serde::Serialize;

use super::archive::Summary;
use crate::build::stage::logo;

#[derive(Serialize)]
pub struct Record<'a> {
    pub season: &'a str,
    pub active: bool,
    pub played: usize,
    /// The matches each team played, on average.
    pub matches: f64,
    /// The population standard deviation of teams' points a match.
    pub spread: f64,
    /// What it would be if every team were as good as the others.
    pub chance: f64,
    /// The same of expected points, if every match has them.
    pub xspread: Option<f64>,
    /// The best less the worst.
    pub gap: f64,
    pub q1: f64,
    pub q3: f64,
    pub iqr: f64,
    /// By points a match, most first, then by ID.
    pub teams: Vec<Team<'a>>,
    /// The names of the teams tied at the best and at the worst.
    pub top: Vec<&'a str>,
    pub bottom: Vec<&'a str>,
}

#[derive(Serialize)]
pub struct Team<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub logo: String,
    pub played: usize,
    pub ppg: f64,
    pub xppg: Option<f64>,
}

/// Each season that the league's charts show, oldest first.
pub fn records<'a>(summaries: &[Summary<'a>]) -> Vec<Record<'a>> {
    summaries
        .iter()
        .filter(|summary| summary.is_plotted() && !summary.teams.is_empty())
        .map(record)
        .collect()
}

/// The newest finished season, or the newest season if none is finished.
pub fn default_season<'a>(records: &[Record<'a>]) -> &'a str {
    let finished = records.iter().rev().find(|record| !record.active);
    finished
        .or(records.last())
        .map_or("", |record| record.season)
}

#[expect(clippy::cast_precision_loss, reason = "counts are small")]
fn record<'a>(summary: &Summary<'a>) -> Record<'a> {
    let season = summary.season;
    let name = |id: &'a str| season.names.get(id).copied().unwrap_or(id);
    let mut appearances = 0;
    let mut draws = 0;
    let mut teams: Vec<Team> = summary
        .teams
        .iter()
        .map(|team| {
            let played = team.played as f64;
            let each = team.matches.iter();
            draws += each.filter(|m| m.score[0] == m.score[1]).count();
            appearances += team.played;
            Team {
                id: team.id,
                name: name(team.id),
                logo: logo(team.id),
                played: team.played,
                ppg: f64::from(team.points) / played,
                xppg: team.xpoints.map(|xpoints| xpoints / played),
            }
        })
        .collect();
    teams.sort_by(|a, b| b.ppg.total_cmp(&a.ppg).then(a.id.cmp(b.id)));
    let draw_rate = draws as f64 / appearances as f64;
    let matches = appearances as f64 / teams.len() as f64;
    let ppg: Vec<f64> = teams.iter().map(|team| team.ppg).collect();
    let xppg: Option<Vec<f64>> = teams.iter().map(|team| team.xppg).collect();
    let mut ascending = ppg.clone();
    ascending.sort_by(f64::total_cmp);
    let (best, worst) = (ascending[ascending.len() - 1], ascending[0]);
    let (q1, q3) = (quantile(&ascending, 0.25), quantile(&ascending, 0.75));
    #[expect(clippy::float_cmp, reason = "the values come from the same list")]
    let at = |value: f64| {
        let teams = teams.iter().filter(move |team| team.ppg == value);
        teams.map(|team| team.name).collect()
    };
    Record {
        season: season.year,
        active: summary.in_progress(),
        played: summary.played,
        matches,
        spread: population_sd(&ppg),
        chance: chance_spread(draw_rate, matches),
        xspread: xppg.map(|xppg| population_sd(&xppg)),
        gap: best - worst,
        q1,
        q3,
        iqr: q3 - q1,
        top: at(best),
        bottom: at(worst),
        teams,
    }
}

/// The spread of points a match that teams of equal strength would show after
/// this many matches each, when this share of matches are draws and the rest are
/// as likely won as lost.
fn chance_spread(draw_rate: f64, matches: f64) -> f64 {
    let decisive = 1.0 - draw_rate;
    // Go rounds once for each multiply and add, not twice.
    let mean = 1.5_f64.mul_add(decisive, draw_rate);
    let variance = (-mean).mul_add(mean, 4.5_f64.mul_add(decisive, draw_rate));
    (variance / matches).sqrt()
}

/// Linear between the closest ranks, at (n - 1) × p, as R and `NumPy` do.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a season has few teams"
)]
fn quantile(ascending: &[f64], p: f64) -> f64 {
    let position = (ascending.len() - 1) as f64 * p;
    let lower = position.floor() as usize;
    if lower >= ascending.len() - 1 {
        return ascending[ascending.len() - 1];
    }
    let step = ascending[lower + 1] - ascending[lower];
    (position - lower as f64).mul_add(step, ascending[lower])
}

#[expect(clippy::cast_precision_loss, reason = "a season has few teams")]
fn population_sd(values: &[f64]) -> f64 {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let squares = values.iter().fold(0.0, |squares, value| {
        let apart = value - mean;
        apart.mul_add(apart, squares)
    });
    (squares / n).sqrt()
}
