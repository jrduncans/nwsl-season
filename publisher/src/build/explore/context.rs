//! What Season by season shows a team against: the league's best and worst in each
//! season, the records, and the playoff line.

use serde::Serialize;

use super::archive::Basis;
use super::comparison::{
    MEASURES, PASS_COMPLETION, SHARE_OF_FINAL_THIRD, SHARE_OF_PASSES, Season, Team,
};
use super::text;

/// The teams on either side of a season's playoff line.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayoffLine {
    pub places: usize,
    pub last_in: String,
    pub first_out: String,
}

/// One measure's two series: goals or points, and xG or xPoints.
#[derive(Serialize)]
pub struct Metric<'s> {
    goals: Series<'s>,
    xg: Series<'s>,
}

#[derive(Serialize)]
pub struct Series<'s> {
    pub label: String,
    pub seasons: Vec<Range<'s>>,
    /// The records, from finished seasons where every team has a value.
    pub low: Option<Extreme<'s>>,
    pub high: Option<Extreme<'s>>,
    /// The first of those seasons.
    pub since: &'s str,
    /// Whether a season was left out because a team has no value.
    partial: bool,
}

/// A season's best and worst.
#[derive(Serialize)]
pub struct Range<'s> {
    pub season: &'s str,
    pub active: bool,
    pub low: Option<Extreme<'s>>,
    pub high: Option<Extreme<'s>>,
    covered: usize,
    pub teams: usize,
    #[serde(rename = "playoffLine", skip_serializing_if = "Option::is_none")]
    playoff_line: Option<Line<'s>>,
}

#[derive(Serialize)]
pub struct Extreme<'s> {
    pub value: f64,
    pub holders: Vec<Holder<'s>>,
}

#[derive(Serialize, Clone, Copy)]
pub struct Holder<'s> {
    id: &'s str,
    pub name: &'s str,
    pub season: &'s str,
    pub played: usize,
}

/// Midway between the points a match of the last team in and the first one out.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Line<'s> {
    value: f64,
    places: usize,
    last_in: Holder<'s>,
    first_out: Holder<'s>,
}

/// Each measure's context, from every season, newest first.
pub fn context<'s>(basis: Basis, seasons: &[Season<'s>]) -> [Metric<'s>; MEASURES] {
    let labels = [
        ["Goals scored", "xG scored"],
        ["Goals allowed", "xG allowed"],
        ["Goal differential", "xG differential"],
        ["Points", "xPoints"],
    ];
    let mut measure = 0;
    let mut metrics = labels.map(|[goals, xg]| {
        let metric = Metric {
            goals: series(seasons, text::on(basis, goals), |team| {
                team.values[measure].get(false)
            }),
            xg: series(seasons, text::on(basis, xg), |team| {
                team.values[measure].get(true)
            }),
        };
        measure += 1;
        metric
    });
    // Points decide who is in, so only they have a line.
    let points = &mut metrics[MEASURES - 1].goals.seasons;
    for (range, season) in points.iter_mut().zip(seasons) {
        range.playoff_line = line(season);
    }
    metrics
}

/// The context of what each team did with its passes, which is the same on both bases.
#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct Passing<'s> {
    share: Series<'s>,
    final_third: Series<'s>,
    completion: Series<'s>,
}

pub fn passing<'s>(seasons: &[Season<'s>]) -> Passing<'s> {
    Passing {
        share: series(seasons, SHARE_OF_PASSES.into(), |team| team.share_of_passes),
        final_third: series(seasons, SHARE_OF_FINAL_THIRD.into(), |team| {
            team.share_of_final_third
        }),
        completion: series(seasons, PASS_COMPLETION.into(), |team| team.pass_completion),
    }
}

/// The series of one value.
pub fn series<'s>(
    seasons: &[Season<'s>],
    label: String,
    value: impl Fn(&Team<'s>) -> Option<f64>,
) -> Series<'s> {
    let mut series = Series {
        label,
        seasons: vec![],
        low: None,
        high: None,
        since: "",
        partial: false,
    };
    for season in seasons {
        let mut range = Range {
            season: season.year,
            active: season.active,
            low: None,
            high: None,
            covered: 0,
            teams: season.teams.len(),
            playoff_line: None,
        };
        for team in &season.teams {
            let Some(value) = value(team) else {
                continue;
            };
            range.covered += 1;
            let holder = holder(season, team);
            add(&mut range.low, value, holder, |value, low| value < low);
            add(&mut range.high, value, holder, |value, high| value > high);
        }
        if range.covered != range.teams {
            (range.low, range.high) = (None, None);
            series.partial = true;
        }
        if let (false, Some(low), Some(high)) = (range.active, &range.low, &range.high) {
            // The seasons are newest first.
            series.since = range.season;
            for holder in &low.holders {
                add(&mut series.low, low.value, *holder, |value, low| {
                    value < low
                });
            }
            for holder in &high.holders {
                add(&mut series.high, high.value, *holder, |value, high| {
                    value > high
                });
            }
        }
        series.seasons.push(range);
    }
    series
}

/// Keeps a value if it's beyond the extreme so far, or its holder if it's level.
#[expect(clippy::float_cmp, reason = "a tie is exact")]
fn add<'s>(
    extreme: &mut Option<Extreme<'s>>,
    value: f64,
    holder: Holder<'s>,
    beyond: fn(f64, f64) -> bool,
) {
    match extreme {
        Some(extreme) if extreme.value == value => extreme.holders.push(holder),
        Some(extreme) if !beyond(value, extreme.value) => {}
        _ => {
            *extreme = Some(Extreme {
                value,
                holders: vec![holder],
            });
        }
    }
}

fn holder<'s>(season: &Season<'s>, team: &Team<'s>) -> Holder<'s> {
    Holder {
        id: team.id,
        name: team.name,
        season: season.year,
        played: team.played,
    }
}

fn line<'s>(season: &Season<'s>) -> Option<Line<'s>> {
    let line = season.playoff_line.as_ref()?;
    let team = |id: &str| season.teams.iter().find(|team| team.id == id);
    let (last_in, first_out) = (team(&line.last_in)?, team(&line.first_out)?);
    // What each earned, without awards or deductions, so that the line is always
    // between the two teams' dots.
    let points = |team: &Team| team.values[MEASURES - 1].actual;
    #[expect(
        clippy::manual_midpoint,
        reason = "`midpoint` gives another last digit for the tiniest numbers"
    )]
    let value = (points(last_in) + points(first_out)) / 2.0;
    Some(Line {
        value,
        places: line.places,
        last_in: holder(season, last_in),
        first_out: holder(season, first_out),
    })
}
