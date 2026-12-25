//! Tests the forecast models against past seasons, for the model evaluation page.
//!
//! It goes through each season a day at a time. Each model gets what was known before
//! that day, forecasts the day's matches and the final table, and is scored on how
//! both turned out. "Evaluating the models" in the publisher's README has the
//! rules for using the results.

mod metrics;
pub mod report;
pub mod trial;

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::Offset;
use nwsl_engine::forecast::{Random, Request, forecast};
use nwsl_engine::forecast_models::{Fitted, Model, outcomes};
use nwsl_engine::standings::{self, Game, Order, Rules};
use serde::Serialize;

use crate::build::forecast_lab;
use crate::build::forecasts;
use crate::build::teams_in;
use crate::catalog::{Catalog, Kind};
use crate::records::{self, Folder, Match, Status, Team};
use metrics::{Sums, divide};
use report::{
    Audit, COMPARED, Comparison, Interval, ModelResult, POINTS_CRPS, POOLED, Report, Score,
    WindowResult,
};

/// What a season is used for.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Window {
    /// Models may be designed and tuned to do well in it.
    Development,
    /// It alone decides which model is recommended, so no model may be tuned to it.
    HeldOut,
}

impl Window {
    pub fn name(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::HeldOut => "held_out",
        }
    }
}

/// A model to evaluate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entrant {
    /// The simplest forecast. The others are compared with it, but it can't be
    /// selected.
    StraightLine,
    /// One that Forecast Lab has.
    Lab(Model),
}

/// Models being developed. They are scored only when asked for, and only in
/// development seasons. One joins [`Entrant::standard`] once its final test is
/// approved.
const CANDIDATES: [Entrant; 0] = [];

impl Entrant {
    fn standard() -> impl Iterator<Item = Self> {
        [Self::StraightLine]
            .into_iter()
            .chain(Model::ALL.map(Self::Lab))
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::StraightLine => "straight-line-pace-v1",
            Self::Lab(model) => model.id(),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::StraightLine => "Straight-line pace",
            Self::Lab(model) => forecast_lab::info(model).0,
        }
    }

    fn fit(self, season: &forecasts::Season) -> Fitted {
        match self {
            Self::StraightLine => season.fit_straight_line(),
            Self::Lab(model) => season.fit(model),
        }
    }
}

/// What to evaluate, and how. The default is what the published evidence needs.
#[derive(Clone, Debug)]
pub struct Protocol {
    pub seasons: BTreeSet<String>,
    pub development: BTreeSet<String>,
    pub held_out: BTreeSet<String>,
    /// To score only these development seasons, while the rest still count as history.
    /// Empty to score them all. The report is then incomplete, and selects nothing.
    pub score_seasons: BTreeSet<String>,
    /// The IDs of models being tried, which may be in development.
    pub candidates: BTreeSet<String>,
    /// To leave out the models that are neither candidates nor the incumbent.
    pub only_candidates: bool,
    /// To score only the forecasts of matches, without playing out any seasons, which is
    /// what takes the time. Every other score is then missing.
    pub only_matches: bool,
    /// The model that another has to beat.
    pub incumbent: String,
    /// How many times to play out the season on each day.
    pub iterations: usize,
    pub bootstrap_resamples: usize,
    pub bootstrap_seed: u64,
}

impl Default for Protocol {
    fn default() -> Self {
        let set = |seasons: &[&str]| seasons.iter().map(|&season| season.into()).collect();
        let development = set(&["2017", "2019", "2022", "2024"]);
        let held_out = set(&["2016", "2018", "2021", "2023", "2025", "2026"]);
        Self {
            seasons: &development | &held_out,
            development,
            held_out,
            score_seasons: BTreeSet::new(),
            candidates: BTreeSet::new(),
            only_candidates: false,
            only_matches: false,
            incumbent: Model::DEFAULT.id().into(),
            iterations: 20_000,
            bootstrap_resamples: 10_000,
            bootstrap_seed: 20_251_109,
        }
    }
}

/// Reads a list such as `2017,2019`.
pub fn list(text: &str) -> Result<BTreeSet<String>, String> {
    let mut items = BTreeSet::new();
    for item in text.split(',').map(str::trim) {
        if item.is_empty() {
            return Err(format!("{text:?} has an empty item"));
        }
        if !items.insert(item.into()) {
            return Err(format!("{text:?} has {item} twice"));
        }
    }
    Ok(items)
}

impl Protocol {
    /// The models to score, or what is wrong with the protocol.
    fn entrants(&self) -> Result<Vec<Entrant>, String> {
        if self.iterations == 0 || self.bootstrap_resamples == 0 {
            return Err("iterations and bootstrap resamples have to be at least 1".into());
        }
        if let Some(season) = self.development.intersection(&self.held_out).next() {
            return Err(format!("season {season} is in both windows"));
        }
        if !self.candidates.is_empty() && self.score_seasons.is_empty() {
            return Err("candidates need score seasons".into());
        }
        if (self.only_candidates || self.only_matches) && self.score_seasons.is_empty() {
            return Err("a quicker run needs score seasons, since it can't be evidence".into());
        }
        for season in &self.score_seasons {
            if !self.development.contains(season) {
                return Err(format!(
                    "only development seasons can be scored alone, not {season}"
                ));
            }
            if !self.seasons.contains(season) {
                return Err(format!("score season {season} isn't one of the seasons"));
            }
        }
        for id in &self.candidates {
            let mut known = Entrant::standard().chain(CANDIDATES);
            if !known.any(|entrant| entrant.id() == id) {
                return Err(format!("no model in development is called {id}"));
            }
        }
        let asked = CANDIDATES
            .into_iter()
            .filter(|entrant| self.candidates.contains(entrant.id()));
        let entrants: Vec<_> = Entrant::standard().chain(asked).collect();
        if !entrants
            .iter()
            .any(|entrant| entrant.id() == self.incumbent)
        {
            return Err(format!("no model is called {}", self.incumbent));
        }
        let mut entrants = entrants;
        if self.only_candidates {
            entrants.retain(|entrant| {
                entrant.id() == self.incumbent || self.candidates.contains(entrant.id())
            });
        }
        Ok(entrants)
    }

    fn window(&self, season: &str) -> Result<Window, String> {
        if self.development.contains(season) {
            Ok(Window::Development)
        } else if self.held_out.contains(season) {
            Ok(Window::HeldOut)
        } else {
            Err(format!("season {season} isn't in a window"))
        }
    }

    /// Whether to score a season, not only use it as history.
    fn scores(&self, season: &str) -> bool {
        self.score_seasons.is_empty() || self.score_seasons.contains(season)
    }
}

/// A past regular season.
struct Season<'a> {
    id: &'a str,
    window: Window,
    playoff_places: usize,
    teams: BTreeMap<&'a String, &'a Team>,
    /// In order of kickoff.
    matches: Vec<&'a Match>,
}

/// What a [`Season`] is made from.
struct Loaded {
    playoff_places: usize,
    /// None if the season hasn't arrived.
    record: Option<records::Stage>,
}

impl Loaded {
    fn read(folder: &Folder, catalog: Catalog, id: &str) -> Result<Self, String> {
        let mut regular = catalog
            .stages()
            .iter()
            .filter(|s| s.kind == Kind::RegularSeason);
        let stage = regular.find(|stage| stage.season == id);
        let league = stage.and_then(|stage| Some((stage, stage.league.as_ref()?)));
        let (stage, league) = league.ok_or_else(|| format!("{id} has no regular season"))?;
        Ok(Self {
            playoff_places: league.playoff_places(),
            record: folder.stage(stage)?,
        })
    }
}

/// Evaluates the models on the records in a folder. A season that fails its audit is
/// left out, and the report says why.
pub fn evaluate(
    folder: &Folder,
    catalog: Catalog,
    protocol: &Protocol,
    generated_at: Timestamp,
    git_commit: Option<String>,
) -> Result<Report, String> {
    let entrants = protocol.entrants()?;
    let mut loaded = Vec::new();
    for id in &protocol.seasons {
        let window = protocol.window(id)?;
        loaded.push((id, window, Loaded::read(folder, catalog, id)?));
    }
    let teams = folder.teams()?;
    let seasons = loaded
        .iter()
        .map(|(id, window, loaded)| Season::new(id, *window, loaded, &teams));
    let mut seasons = seasons.collect::<Result<Vec<_>, _>>()?;

    let audits: Vec<_> = seasons.iter().map(Season::audit).collect();
    let mut each = audits.iter();
    seasons.retain(|_| each.next().is_some_and(|audit| audit.included));
    let mut held_out = audits
        .iter()
        .filter(|audit| audit.window == Window::HeldOut)
        .peekable();
    let is_filtered = !protocol.score_seasons.is_empty();
    let coverage_gate = !is_filtered
        && held_out.peek().is_some()
        && held_out.all(|audit| audit.included && audit.xg_coverage >= 0.95);

    let results = score_all(&entrants, &seasons, protocol)?;
    let scored_window = if is_filtered {
        Window::Development
    } else {
        Window::HeldOut
    };
    let models = entrants.iter().zip(&results);
    let models = models.map(|(entrant, result)| result.report(*entrant));
    let is_complete = coverage_gate && audits.iter().all(|audit| audit.included);
    let mut limitations = vec![
        "Historical ASA xG contains currently published or corrected values, not a reconstruction of when each value was first available.",
        "Historical kickoffs use the currently cached or corrected schedule, not an as-of reconstruction; a retrospective reschedule can reveal schedule knowledge that was unavailable at the cutoff.",
        "Daily UTC cutoffs prevent games on the same date from training one another.",
    ];
    if is_filtered {
        limitations.push("Diagnostic scoring filter: only explicitly selected target seasons were scored; unscored seasons remained available solely as chronological forecast history.");
    }
    let mut report = Report {
        status: if is_complete {
            report::Status::Complete
        } else {
            report::Status::Incomplete
        },
        incumbent_model: protocol.incumbent.clone(),
        selected_model: protocol.incumbent.clone(),
        generated_at,
        git_commit,
        iterations: protocol.iterations,
        bootstrap_resamples: protocol.bootstrap_resamples,
        reference_models: vec![Entrant::StraightLine.id().into()],
        scored_seasons: protocol.score_seasons.iter().cloned().collect(),
        comparison_window: is_filtered.then_some(Window::Development),
        seasons: audits,
        models: models.collect(),
        comparisons: comparisons(&entrants, &results, protocol, scored_window),
        selection: report::Selection {
            selected_model: protocol.incumbent.clone(),
            coverage_gate: false,
            candidates: None,
            reason: "Selection was not run: development-only diagnostics cannot replace the final-test model recommendation.".into(),
        },
        limitations,
    };
    if !is_filtered {
        report.selection = report.select(coverage_gate);
        report
            .selected_model
            .clone_from(&report.selection.selected_model);
    }
    Ok(report)
}

/// Scores every model. The days are shared out among as many threads as the computer
/// can run at once, and added up in order, so the answers don't depend on how many.
fn score_all(
    entrants: &[Entrant],
    seasons: &[Season],
    protocol: &Protocol,
) -> Result<Vec<Scored>, String> {
    let scored = seasons.iter().filter(|season| protocol.scores(season.id));
    let days: Vec<_> = scored
        .flat_map(|season| {
            let dates: BTreeSet<_> = season.finished().map(day).collect();
            let table = season.final_table();
            dates
                .into_iter()
                .map(move |date| (season, date, table.clone()))
        })
        .collect();
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some((season, date, table)) = days.get(next.fetch_add(1, Ordering::Relaxed)) {
            done.push((
                (season.id, *date),
                season.score_day(entrants, *date, seasons, table, protocol),
            ));
        }
        done
    };
    let threads = thread::available_parallelism().map_or(1, NonZero::get);
    let mut each: BTreeMap<_, _> = thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        let done = threads.into_iter();
        done.flat_map(|thread| thread.join().expect("scoring doesn't panic"))
            .collect()
    });

    let mut results: Vec<_> = entrants.iter().map(|_| Scored::default()).collect();
    for (season, date, _) in &days {
        let sums = each
            .remove(&(season.id, *date))
            .expect("every day was scored")?;
        for (result, sums) in results.iter_mut().zip(&sums) {
            result.add(season, *date, sums);
        }
    }
    Ok(results)
}

const OVERALL: &str = "overall";
/// Parts of a season, by how many of its matches had been played.
const PARTS: [&str; 5] = ["0-20%", "20-40%", "40-60%", "60-80%", "80-100%"];

/// How one model did.
#[derive(Default)]
struct Scored {
    /// By window, or [`POOLED`], and part of the season.
    sums: BTreeMap<(&'static str, &'static str), Sums>,
    /// Its scores in each of [`COMPARED`] on each day, by window, season, and date.
    days: BTreeMap<(&'static str, String, Date), [Score; COMPARED.len()]>,
}

impl Scored {
    fn add(&mut self, season: &Season, date: Date, sums: &Sums) {
        for window in [season.window.name(), POOLED] {
            for part in [OVERALL, season.part(date)] {
                self.sums.entry((window, part)).or_default().add_all(sums);
            }
        }
        let metrics = sums.metrics();
        self.days.insert(
            (season.window.name(), season.id.into(), date),
            COMPARED.map(|(_, score)| score(&metrics)),
        );
    }

    fn report(&self, entrant: Entrant) -> ModelResult {
        let windows = [Window::Development.name(), Window::HeldOut.name(), POOLED];
        let window = |window| {
            let metrics = |part| {
                let sums = self.sums.get(&(window, part));
                sums.cloned().unwrap_or_default().metrics()
            };
            let parts = [OVERALL].into_iter().chain(PARTS);
            let result = WindowResult {
                metrics: metrics(OVERALL),
                stages: parts.map(|part| (part, metrics(part))).collect(),
            };
            (window, result)
        };
        ModelResult {
            id: entrant.id().into(),
            name: entrant.name(),
            windows: windows.map(window).into(),
        }
    }
}

/// Every other model against the incumbent, in one window.
fn comparisons(
    entrants: &[Entrant],
    results: &[Scored],
    protocol: &Protocol,
    window: Window,
) -> Vec<Comparison> {
    let in_window = |result: &Scored| -> Vec<[Score; COMPARED.len()]> {
        let days = result.days.iter();
        let days = days.filter(|((name, ..), _)| *name == window.name());
        days.map(|(_, scores)| *scores).collect()
    };
    let all = || entrants.iter().zip(results);
    let mut incumbent = all().filter(|(entrant, _)| entrant.id() == protocol.incumbent);
    let (_, incumbent) = incumbent.next().expect("the protocol was checked");
    // Every model has the same days.
    let incumbent_days = &incumbent.days;
    let incumbent = in_window(incumbent);
    let points_crps = COMPARED.iter().position(|(name, _)| *name == POINTS_CRPS);
    let points_crps = points_crps.expect("it is compared");
    let by_season = |result: &Scored| {
        let mut seasons: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for (key, ours) in &result.days {
            let (name, season, _) = key;
            if *name == window.name() {
                let difference = ours[points_crps].mean - incumbent_days[key][points_crps].mean;
                seasons.entry(season.clone()).or_default().push(difference);
            }
        }
        let mean = |days: Vec<f64>| divide(days.iter().sum(), days.len());
        seasons
            .into_iter()
            .map(|(season, days)| (season, mean(days)))
            .collect()
    };
    all()
        .filter(|(entrant, _)| entrant.id() != protocol.incumbent)
        .map(|(entrant, result)| {
            let candidate = in_window(result);
            let interval = |(at, (name, _)): (usize, &(&'static str, _))| {
                let days = candidate.iter().zip(&incumbent);
                let difference = |(ours, theirs): (&[Score; _], &[Score; _])| Score {
                    mean: ours[at].mean - theirs[at].mean,
                    count: ours[at].count,
                };
                let differences: Vec<_> = days.map(difference).collect();
                let seed = protocol.bootstrap_seed + at as u64;
                let resamples = protocol.bootstrap_resamples;
                (*name, interval(&differences, resamples, seed))
            };
            Comparison {
                candidate: entrant.id().into(),
                incumbent: protocol.incumbent.clone(),
                metrics: COMPARED.iter().enumerate().map(interval).collect(),
                points_crps_by_season: by_season(result),
            }
        })
        .collect()
}

/// The mean difference, and the range that 95% of means fall in when the days are drawn
/// again at random (a paired bootstrap). A day counts for as many matches, or teams, as it
/// has, so that the mean is the difference between the models' own means.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "there are far fewer than 2^53"
)]
fn interval(differences: &[Score], resamples: usize, seed: u64) -> Interval {
    let days = differences.len();
    if days == 0 {
        return Interval::default();
    }
    let mean = |drawn: &mut dyn Iterator<Item = &Score>| {
        let (total, count) = drawn.fold((0.0, 0), |(total, count), day| {
            (day.mean.mul_add(day.count as f64, total), count + day.count)
        });
        divide(total, count)
    };
    let mut random = Random::new(seed);
    let mut means: Vec<_> = (0..resamples)
        .map(|_| mean(&mut (0..days).map(|_| &differences[random.below(days)])))
        .collect();
    means.sort_by(f64::total_cmp);
    Interval {
        point_estimate: mean(&mut differences.iter()),
        low: means[(0.025 * resamples as f64) as usize],
        high: means[(0.975 * (resamples - 1) as f64) as usize],
        blocks: days,
    }
}

fn day(m: &Match) -> Date {
    Offset::UTC.to_datetime(m.kickoff).date()
}

impl<'a> Season<'a> {
    fn new(
        id: &'a str,
        window: Window,
        loaded: &'a Loaded,
        teams: &'a BTreeMap<String, Team>,
    ) -> Result<Self, String> {
        let record = loaded.record.as_ref();
        let mut matches: Vec<_> = record.iter().flat_map(|record| &record.matches).collect();
        matches.sort_by_key(|m| (m.kickoff, &m.id));
        let found = record.map(|record| teams_in(record, teams)).transpose()?;
        Ok(Self {
            id,
            window,
            playoff_places: loaded.playoff_places,
            teams: found.unwrap_or_default(),
            matches,
        })
    }

    fn finished(&self) -> impl Iterator<Item = &'a Match> {
        let matches = self.matches.iter().copied();
        matches.filter(|m| m.status == Status::FullTime)
    }

    fn audit(&self) -> Audit {
        let with_xg = self.finished().filter(|m| m.xg.is_some()).count();
        let reason = self.problem();
        let counted = |count| if reason.is_none() { count } else { 0 };
        let (completed_games, xg_available) = (counted(self.finished().count()), counted(with_xg));
        #[expect(clippy::cast_precision_loss, reason = "a season is short")]
        let xg_available_f64 = xg_available as f64;
        Audit {
            season: self.id.into(),
            window: self.window,
            included: reason.is_none(),
            exclusion_reason: reason,
            teams: self.teams.len(),
            games: self.matches.len(),
            completed_games,
            playoff_places: self.playoff_places,
            xg_available,
            xg_coverage: divide(xg_available_f64, completed_games),
        }
    }

    /// Why the season can't be used, if it can't.
    fn problem(&self) -> Option<String> {
        // A season has to be over.
        let left = self.left().next();
        left.map(|m| format!("game {:?} remains PreMatch", m.id))
            .or_else(|| self.flaw())
    }

    fn left(&self) -> impl Iterator<Item = &'a Match> {
        let matches = self.matches.iter().copied();
        matches.filter(|m| m.status == Status::PreMatch)
    }

    /// What is wrong with the season so far, if anything is. The records' types already
    /// rule out some problems, such as a negative score.
    fn flaw(&self) -> Option<String> {
        if self.teams.len() < 2 || !(1..self.teams.len()).contains(&self.playoff_places) {
            return Some("invalid team or playoff-place count".into());
        }
        let mut ids = BTreeSet::new();
        for m in &self.matches {
            let id = &m.id;
            if id.is_empty() || !ids.insert(id) {
                return Some(format!("empty or duplicate game ID {id:?}"));
            }
            if m.home == m.away {
                return Some(format!("game {id:?} has invalid team references"));
            }
            match m.status {
                Status::FullTime if m.score.is_none() => {
                    return Some(format!("completed game {id:?} has an invalid score"));
                }
                Status::PreMatch | Status::FullTime | Status::Abandoned => {}
            }
        }
        let is_valid = |xg: &f64| xg.is_finite() && *xg >= 0.0;
        for m in self.finished() {
            if m.xg.as_ref().is_some_and(|xg| !xg.all.iter().all(is_valid)) {
                return Some(format!("xG row {:?} has invalid values", m.id));
            }
        }
        if self.finished().next().is_none() {
            return Some("season has no completed games".into());
        }
        // The models count the days since a team's last match.
        let mut busy = BTreeSet::new();
        let played = self.matches.iter().filter(|m| m.status == Status::FullTime);
        for m in played {
            for team in [&m.home, &m.away] {
                if !busy.insert((team, m.kickoff)) {
                    return Some(format!("team {team:?} has two matches at {}", m.kickoff));
                }
            }
        }
        None
    }

    /// Each team's points and place, in order of ID.
    fn final_table(&self) -> Vec<(i32, usize)> {
        // Teams that the rules can't separate go by name.
        let mut named: Vec<_> = self.teams.iter().enumerate().collect();
        named.sort_by_key(|(_, (id, team))| (&team.name, **id));
        let number = |id: &String| named.iter().position(|(_, (other, _))| **other == id);
        let game = |m: &Match| {
            Some(Game {
                home: number(&m.home)?,
                away: number(&m.away)?,
                goals: m.score?.map(u32::cast_signed),
            })
        };
        let games: Vec<_> = self.finished().filter_map(game).collect();
        let records = standings::records(named.len(), &games);
        let table = standings::rank(Rules::Since2022, Order::Total, &records, &games);
        let mut each = vec![(0, 0); named.len()];
        for (place, row) in (1..).zip(table) {
            each[named[row.team].0] = (records[row.team].points(), place);
        }
        each
    }

    /// The part of the season that a day is in.
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a season is short"
    )]
    fn part(&self, date: Date) -> &'static str {
        let before = self.finished().filter(|m| day(m) < date).count();
        let all = self.finished().count();
        PARTS[((5.0 * before as f64 / all as f64) as usize).min(PARTS.len() - 1)]
    }

    /// Scores each model's forecast at the start of a day.
    fn score_day(
        &self,
        entrants: &[Entrant],
        date: Date,
        seasons: &[Season<'a>],
        table: &[(i32, usize)],
        protocol: &Protocol,
    ) -> Result<Vec<Sums>, String> {
        let mut by_id = self.matches.clone();
        by_id.sort_by_key(|m| &m.id);
        let known: Vec<_> = by_id.iter().map(|m| known_before(m, date)).collect();
        let earlier = self.earlier(date, seasons);
        let season = forecasts::Season::in_the_past(self.teams.clone(), &known, &earlier);
        let played: Vec<_> = by_id
            .into_iter()
            .filter(|m| m.status != Status::Abandoned)
            .collect();
        let score = |entrant: &Entrant| {
            self.score_model(*entrant, date, &season, &played, table, protocol)
                .map_err(|error| format!("{} on {date}: {error}", entrant.id()))
        };
        entrants.iter().map(score).collect()
    }

    /// Scores one, given the season as it was then, and how its matches turned out.
    fn score_model(
        &self,
        entrant: Entrant,
        date: Date,
        season: &forecasts::Season,
        played: &[&Match],
        table: &[(i32, usize)],
        protocol: &Protocol,
    ) -> Result<Sums, String> {
        let fitted = entrant.fit(season);
        let matches = season.to_simulate(|at, teams| fitted.expected(at, teams));

        let mut sums = Sums::default();
        for (actual, forecast) in played.iter().zip(&matches) {
            if let (true, Some(score), Some(expected)) =
                (day(actual) == date, actual.score, forecast.expected)
            {
                sums.add_match(&outcomes(expected), score.map(u32::cast_signed));
            }
        }
        if protocol.only_matches {
            return Ok(sums);
        }
        let seed = if protocol.score_seasons.is_empty() {
            season.seed(entrant.id(), &fitted, &())
        } else {
            // While models are being developed, all of them draw the same random numbers,
            // so that less of the difference between two is luck.
            Offset::UTC
                .to_timestamp(date.at(0, 0, 0, 0))
                .map_err(|error| error.to_string())?
                .as_second()
                .cast_unsigned()
        };
        let forecast = forecast(&Request {
            teams: self.teams.len(),
            matches,
            playoff_places: self.playoff_places,
            iterations: protocol.iterations,
            seed,
            bracket: None,
            seed_pairs: Vec::new(),
        })?;
        for (team, (points, place)) in forecast.teams.iter().zip(table) {
            sums.add_team(team, *points, *place, self.playoff_places);
        }
        Ok(sums)
    }

    /// The matches so far in each of the two latest seasons before a day.
    fn earlier(&self, date: Date, seasons: &[Season<'a>]) -> Vec<Vec<&'a Match>> {
        let others = seasons.iter().filter(|other| other.id != self.id);
        let mut earlier: Vec<_> = others
            .map(|other| {
                let matches = other.finished().filter(|m| day(m) < date);
                (other.id, matches.collect::<Vec<_>>())
            })
            .filter(|(_, matches)| !matches.is_empty())
            .collect();
        earlier.sort_by_key(|(id, matches)| (matches.last().map(|m| m.kickoff), *id));
        let latest = earlier.split_off(earlier.len().saturating_sub(2));
        latest.into_iter().map(|(_, matches)| matches).collect()
    }
}

/// A match as it was known at the start of a day.
fn known_before(m: &Match, date: Date) -> Match {
    let mut known = m.clone();
    if m.status == Status::FullTime && day(m) >= date {
        known.status = Status::PreMatch;
        known.score = None;
        known.xg = None;
    }
    known
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::Xg;

    #[test]
    fn a_day_is_forecast_without_its_own_results() {
        let played = |kickoff: &str| Match {
            id: "a".into(),
            kickoff: kickoff.parse().unwrap(),
            matchday: None,
            home: "ash".into(),
            away: "birch".into(),
            stadium: None,
            status: Status::FullTime,
            score: Some([2, 1]),
            minutes: None,
            knockout: None,
            extra_time: None,
            penalties: None,
            shootout: None,
            asa_updated: None,
            xg: Some(Xg {
                all: [1.5, 0.5],
                points: None,
                penalty: None,
            }),
        };
        let date = "2025-03-08".parse().unwrap();
        let before = played("2025-03-07T23:59:59Z");
        assert_eq!(known_before(&before, date), before);
        for kickoff in ["2025-03-08T00:00:00Z", "2025-03-09T18:00:00Z"] {
            let known = known_before(&played(kickoff), date);
            assert_eq!(known.status, Status::PreMatch, "{kickoff}");
            assert!(known.score.is_none() && known.xg.is_none(), "{kickoff}");
        }
    }

    #[test]
    fn a_range_covers_most_of_the_resampled_means() {
        let day = |mean, count| Score { mean, count };
        let days = [1.0, 2.0, 3.0, 4.0].map(|mean| day(mean, 1));
        let found = interval(&days, 1000, 1);
        assert!((found.point_estimate - 2.5).abs() < 1e-12);
        assert!((1.0..2.0).contains(&found.low) && (3.0..4.0).contains(&found.high));
        assert_eq!(found.blocks, 4);
        assert_eq!(interval(&[], 1000, 1).blocks, 0);
        // A day of three matches counts three times as much.
        let uneven = interval(&[day(1.0, 3), day(5.0, 1)], 1000, 1);
        assert!((uneven.point_estimate - 2.0).abs() < 1e-12);
    }
}
