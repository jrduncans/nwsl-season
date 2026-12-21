//! Scoring trend, Goal distribution, Home advantage, and Scoring table: the
//! league's own numbers in each season, on both bases.

use askama::Template;
use serde::Serialize;

use super::super::archive::Basis;
use super::super::controls::{Column, Segmented};
use super::super::league::{HomeAdvantage, MOST_GOALS, Scoring};
use super::super::text::{POINTS_NOTE, Pair, both, key, non_penalty, on, table_label};
use super::{Panel, Shown, gap, pair, progress, rate};
use crate::build::layout::Layout;

/// The seasons on the basis with every shot, and on the one without penalties.
type Both<'a, T> = [&'a [T]; 2];

const BASES: [Basis; 2] = [Basis::All, Basis::NonPenalty];

const METRIC: Segmented = Segmented::new(
    "Show",
    "metric",
    "",
    &[
        ("compare", "Goals and xG"),
        ("goals", "Goals"),
        ("xg", "xG"),
        ("gap", "Goals − xG"),
    ],
    "compare",
)
.subject();

/// The chart is drawn from the data files, so the page has only its notes.
#[derive(Serialize, Template)]
#[template(path = "explore/scoring_trend.html")]
pub struct Trend {
    has_data: bool,
    active: Pair,
    xg_incomplete: Pair,
}

impl Trend {
    pub fn new(seasons: Both<Scoring>) -> Self {
        let incomplete = "Some seasons have no complete xG average; their goals remain available.";
        let bases = [0, 1].map(|at| (BASES[at], seasons[at]));
        Self {
            has_data: !seasons[0].is_empty(),
            active: pair(seasons, |seasons| {
                let active = seasons.iter().filter(|season| season.active);
                let active = active.map(|season| progress(season.season, season.played));
                active.collect::<Vec<_>>().join("; ")
            }),
            xg_incomplete: pair(bases, |(basis, seasons)| {
                if seasons.iter().any(|season| season.xg.is_none()) {
                    on(basis, incomplete)
                } else {
                    String::new()
                }
            }),
        }
    }
}

impl Panel for Trend {
    fn html(&self, _: &Layout) -> Result<String, askama::Error> {
        self.render()
    }
}

#[derive(Serialize, Template)]
#[template(path = "explore/goal_distribution.html")]
pub struct Distribution {
    /// Newest first on each basis.
    rows: Vec<Bins>,
    table_label: Pair,
}

#[derive(Serialize)]
struct Bins {
    basis: &'static str,
    season: String,
    matches: usize,
    counts: [usize; MOST_GOALS + 1],
}

impl Distribution {
    const BINS: Segmented = Segmented::new(
        "Goals per match",
        "distribution-bin",
        "distribution-controls",
        &[
            ("all", "All"),
            ("0", "0"),
            ("1", "1"),
            ("2", "2"),
            ("3", "3"),
            ("4", "4+"),
        ],
        "all",
    );

    const COLUMNS: [Column; 7] = [
        Column::new("season", "Season", "season").sorted("descending"),
        Column::new("matches", "Matches", "matches played"),
        Column::new("bin-0", "0 goals", "share of matches with 0 goals").by_basis(),
        Column::new("bin-1", "1 goal", "share of matches with 1 goal").by_basis(),
        Column::new("bin-2", "2 goals", "share of matches with 2 goals").by_basis(),
        Column::new("bin-3", "3 goals", "share of matches with 3 goals").by_basis(),
        Column::new("bin-4", "4+ goals", "share of matches with 4+ goals").by_basis(),
    ];

    pub fn new(seasons: Both<Scoring>) -> Self {
        Self {
            rows: newest_first(seasons, |basis, season| Bins {
                basis,
                season: season.season.into(),
                matches: season.played,
                counts: season.bins,
            }),
            table_label: pair(seasons, |seasons| table_label(seasons.len(), "season")),
        }
    }

    fn has_data(&self) -> bool {
        has_data(&self.rows, |row| row.basis)
    }
}

impl Bins {
    #[expect(clippy::cast_precision_loss, reason = "a season is short")]
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "the template has one")]
    fn share(&self, count: &usize) -> String {
        format!("{:.1}%", *count as f64 / self.matches as f64 * 100.0)
    }
}

impl Panel for Distribution {
    fn html(&self, _: &Layout) -> Result<String, askama::Error> {
        self.render()
    }
}

#[derive(Serialize, Template)]
#[template(path = "explore/home_advantage.html")]
pub struct Home {
    /// Newest first on each basis.
    rows: Vec<HomeRow>,
    notes: [Pair; 3],
    table_label: Pair,
}

#[derive(Serialize)]
struct HomeRow {
    basis: &'static str,
    season: String,
    played: usize,
    /// Goals, xG, points, and xPoints.
    gaps: [Shown; 4],
    home_win_share: String,
    /// The share of matches that home teams won, drew, and lost.
    results: String,
}

impl Home {
    const COLUMNS: [Column; 7] = [
        Column::new("season", "Season", "season").sorted("descending"),
        Column::new("matches", "Matches", "matches played"),
        Column::new("goals", "Goals", "goals, home minus away per match").by_basis(),
        Column::new("xg", "xG", "xG, home minus away per match").by_basis(),
        Column::new("points", "Points", "points, home minus away per match"),
        Column::new("xpoints", "xPoints", "xPoints, home minus away per match"),
        Column::new("results", "Home W–D–L", "home win share"),
    ];

    pub fn new(seasons: Both<HomeAdvantage>) -> Self {
        let bases = [0, 1].map(|at| (BASES[at], seasons[at]));
        let missing = |name: &str, seasons: Vec<&str>| {
            if seasons.is_empty() {
                return String::new();
            }
            let seasons = seasons.join(", ");
            format!("{name} is incomplete in {seasons}, so those seasons have no {name} mark.")
        };
        Self {
            rows: newest_first(seasons, home_row),
            notes: [
                pair(bases, |(basis, seasons)| {
                    let without = seasons.iter().filter(|season| season.xg.is_none());
                    let without = without.map(|season| season.season);
                    missing(&on(basis, "xG"), without.collect())
                }),
                pair(seasons, |seasons| {
                    let without = seasons.iter().filter(|season| season.xpoints.is_none());
                    let without = without.map(|season| season.season);
                    missing("xPoints", without.collect())
                }),
                pair(seasons, |seasons| {
                    let active = seasons.iter().filter(|season| season.active);
                    let active = active.map(|season| progress(season.season, season.played));
                    active.collect::<Vec<_>>().join("; ")
                }),
            ],
            table_label: pair(seasons, |seasons| table_label(seasons.len(), "season")),
        }
    }

    fn has_data(&self) -> bool {
        has_data(&self.rows, |row| row.basis)
    }
}

#[expect(clippy::cast_precision_loss, reason = "a season is short")]
fn home_row(basis: &'static str, season: &HomeAdvantage) -> HomeRow {
    let share = |matches: usize| matches as f64 / season.played as f64;
    let [won, drawn, lost] = [season.home_wins, season.draws, season.away_wins].map(share);
    let gaps = [
        Some(season.goals),
        season.xg,
        Some(season.points),
        season.xpoints,
    ];
    HomeRow {
        basis,
        season: season.season.into(),
        played: season.played,
        gaps: gaps.map(|value| Shown::new(value, gap)),
        home_win_share: super::exact(won),
        results: format!(
            "{:.0}% – {:.0}% – {:.0}%",
            won * 100.0,
            drawn * 100.0,
            lost * 100.0
        ),
    }
}

impl Panel for Home {
    fn html(&self, _: &Layout) -> Result<String, askama::Error> {
        self.render()
    }
}

#[derive(Serialize, Template)]
#[template(path = "explore/scoring_table.html")]
pub struct Table {
    /// Oldest first on each basis.
    rows: Vec<Rates>,
}

#[derive(Serialize)]
struct Rates {
    basis: &'static str,
    season: String,
    played: usize,
    goals: Shown,
    xg: Shown,
    gap: Shown,
}

impl Table {
    pub fn new(seasons: Both<Scoring>) -> Self {
        let mut rows = newest_first(seasons, |basis, season| Rates {
            basis,
            season: season.season.into(),
            played: season.played,
            goals: Shown::new(season.goals, rate),
            xg: Shown::new(season.xg, rate),
            gap: Shown::new(season.gap, rate),
        });
        rows.sort_by(|a, b| (a.basis, &a.season).cmp(&(b.basis, &b.season)));
        Self { rows }
    }

    fn has_data(&self) -> bool {
        has_data(&self.rows, |row| row.basis)
    }
}

impl Panel for Table {
    fn html(&self, _: &Layout) -> Result<String, askama::Error> {
        self.render()
    }
}

/// A row for each season with every shot, then for each without penalties.
fn newest_first<T, R>(seasons: Both<T>, row: impl Fn(&'static str, &T) -> R) -> Vec<R> {
    let bases = BASES.into_iter().zip(seasons);
    let rows = bases.flat_map(|(basis, seasons)| {
        let newest_first = seasons.iter().rev();
        newest_first.map(move |season| (key(basis), season))
    });
    rows.map(|(basis, season)| row(basis, season)).collect()
}

/// Whether there is a season with every shot. A page starts on that basis.
fn has_data<R>(rows: &[R], basis: impl Fn(&R) -> &'static str) -> bool {
    rows.iter().any(|row| basis(row) == key(Basis::All))
}
