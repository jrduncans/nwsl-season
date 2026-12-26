//! Tests the forecast models against past seasons, for the model evaluation page.
//!
//! It goes through each season a day at a time. Each model gets what was known before
//! that day, forecasts the day's matches and the final table, and is scored on how
//! both turned out. To compare models, each has the settings in a season that did best in
//! the others, so no season helps to choose what it is scored with. The page's chart has
//! the site's settings instead. "Evaluating the models" in the publisher's README has the
//! rules for using the results.

mod metrics;
pub mod report;

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::Offset;
use nwsl_engine::forecast::{Request, forecast};
use nwsl_engine::forecast_models::{Fitted, Model, Settings, outcomes};
use nwsl_engine::standings::{self, Game, Order, Rules};

use crate::build::forecast_lab;
use crate::build::forecasts;
use crate::build::teams_in;
use crate::catalog::{Catalog, Kind};
use crate::records::{self, Folder, Match, Status, Team};
use metrics::{Sums, divide};
use report::{Audit, LEAST_COVERAGE, Metrics, ModelResult, Report, SeasonResult};

/// A model to evaluate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entrant {
    /// The simplest forecast. The others are compared with it, but it can't be
    /// selected.
    StraightLine,
    Model(Model),
}

impl Entrant {
    fn all() -> impl Iterator<Item = Self> {
        [Self::StraightLine]
            .into_iter()
            .chain(Model::ALL.map(Self::Model))
            .chain(Model::CANDIDATES.map(Self::Model))
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::StraightLine => "straight-line-pace-v1",
            Self::Model(model) => model.id(),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::StraightLine => "Straight-line pace",
            Self::Model(model) => forecast_lab::info(model).0,
        }
    }

    /// Itself with each of the settings to choose from, the site's first.
    fn attempts(self, tune: bool) -> Vec<Attempt> {
        let choices = match self {
            Self::StraightLine => vec![None],
            Self::Model(model) if tune => model.choices().into_iter().map(Some).collect(),
            Self::Model(model) => vec![Some(model.settings())],
        };
        let attempt = |settings| Attempt {
            entrant: self,
            settings,
        };
        choices.into_iter().map(attempt).collect()
    }
}

/// A model with some settings.
#[derive(Clone, Copy, Debug)]
struct Attempt {
    entrant: Entrant,
    /// None if it has nothing to choose.
    settings: Option<Settings>,
}

impl Attempt {
    fn fit(&self, season: &forecasts::Season) -> Fitted {
        match (self.entrant, &self.settings) {
            (Entrant::StraightLine, _) => season.fit_straight_line(),
            (Entrant::Model(model), Some(settings)) => season.fit_with(model, settings),
            (Entrant::Model(model), None) => season.fit(model),
        }
    }
}

/// What to evaluate, and how. The default is what the published evidence needs.
#[derive(Clone, Debug)]
pub struct Protocol {
    pub seasons: BTreeSet<String>,
    /// The IDs of the models to score with the incumbent, or none for all of them. The
    /// report is then incomplete.
    pub models: BTreeSet<String>,
    /// To choose each model's settings. Without it they have the site's, which were chosen
    /// with some of these seasons, so the report is incomplete.
    pub tune: bool,
    /// The model that another has to beat.
    pub incumbent: String,
    /// How many times to play out the season on each day.
    pub iterations: usize,
}

impl Default for Protocol {
    fn default() -> Self {
        let seasons = [
            "2016", "2017", "2018", "2019", "2021", "2022", "2023", "2024", "2025", "2026",
        ];
        Self {
            seasons: seasons.map(Into::into).into(),
            models: BTreeSet::new(),
            tune: true,
            incumbent: Model::DEFAULT.id().into(),
            iterations: 5_000,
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
        if self.iterations == 0 {
            return Err("iterations have to be at least 1".into());
        }
        for id in self.models.iter().chain([&self.incumbent]) {
            if !Entrant::all().any(|entrant| entrant.id() == id) {
                return Err(format!("no model is called {id}"));
            }
        }
        let is_asked = |entrant: &Entrant| {
            let id = entrant.id();
            self.models.is_empty() || self.models.contains(id) || self.incumbent == id
        };
        Ok(Entrant::all().filter(is_asked).collect())
    }
}

/// A past regular season.
struct Season<'a> {
    id: &'a str,
    playoff_places: usize,
    teams: BTreeMap<&'a String, &'a Team>,
    /// In order of kickoff.
    matches: Vec<&'a Match>,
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
    let teams = folder.teams()?;
    let mut loaded = Vec::new();
    for id in &protocol.seasons {
        let mut regular = catalog
            .stages()
            .iter()
            .filter(|s| s.kind == Kind::RegularSeason);
        let stage = regular.find(|stage| stage.season == id);
        let league = stage.and_then(|stage| Some((stage, stage.league.as_ref()?)));
        let (stage, league) = league.ok_or_else(|| format!("{id} has no regular season"))?;
        // A season that isn't over fails its audit.
        loaded.push((id, league.playoff_places(), folder.stage(stage)?));
    }
    let seasons = loaded
        .iter()
        .map(|(id, places, record)| Season::new(id, *places, record.as_ref(), &teams));
    let mut seasons = seasons.collect::<Result<Vec<_>, _>>()?;

    let audits: Vec<_> = seasons.iter().map(Season::audit).collect();
    let mut each = audits.iter();
    seasons.retain(|_| each.next().is_some_and(|audit| audit.included));
    let is_good = |audit: &Audit| audit.included && audit.xg_coverage >= LEAST_COVERAGE;
    // One season has no others to choose its settings with.
    let is_tuned = protocol.tune && seasons.len() > 1;
    let is_complete = is_tuned && protocol.models.is_empty() && audits.iter().all(is_good);

    let attempts = entrants
        .iter()
        .map(|entrant| entrant.attempts(protocol.tune));
    let attempts: Vec<_> = attempts.collect();
    let mut scored = score_all(&attempts.concat(), &seasons, protocol)?.into_iter();
    let models = entrants.iter().zip(&attempts).map(|(entrant, attempts)| {
        let scored: Vec<_> = scored.by_ref().take(attempts.len()).collect();
        result(*entrant, attempts, &scored, &seasons)
    });
    let models: Vec<_> = models.collect();
    Ok(Report::new(
        audits,
        models,
        is_complete,
        protocol,
        generated_at,
        git_commit,
    ))
}

/// How an attempt did in each season, by part of the season.
type Scored<'a> = BTreeMap<(&'a str, &'static str), Sums>;

/// Scores every attempt. The days are shared out among as many threads as the computer
/// can run at once, and added up in order, so the answers don't depend on how many.
fn score_all<'a>(
    attempts: &[Attempt],
    seasons: &[Season<'a>],
    protocol: &Protocol,
) -> Result<Vec<Scored<'a>>, String> {
    let days: Vec<_> = seasons
        .iter()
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
                season.score_day(attempts, *date, seasons, table, protocol),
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

    let mut results: Vec<_> = attempts.iter().map(|_| Scored::new()).collect();
    for (season, date, _) in &days {
        let sums = each
            .remove(&(season.id, *date))
            .expect("every day was scored")?;
        let part = season.part(*date);
        for (result, sums) in results.iter_mut().zip(&sums) {
            for part in [OVERALL, part] {
                result.entry((season.id, part)).or_default().add_all(sums);
            }
        }
    }
    Ok(results)
}

const OVERALL: &str = "overall";
/// Parts of a season, by how many of its matches had been played.
const PARTS: [&str; 5] = ["0-20%", "20-40%", "40-60%", "60-80%", "80-100%"];

/// Scores a model in each season with the settings that did best in the others, and in
/// each part of a season with the site's.
fn result(
    entrant: Entrant,
    attempts: &[Attempt],
    scored: &[Scored],
    seasons: &[Season],
) -> ModelResult {
    // The mean over some seasons of how far off its forecasts of final points were. Each
    // season counts the same, however many days it had.
    let mean = |at: usize, but: Option<&str>| {
        let others = seasons.iter().filter(|season| Some(season.id) != but);
        let each = others.map(|season| scored[at][&(season.id, OVERALL)].points_crps());
        let each: Vec<_> = each.collect();
        divide(each.iter().sum(), each.len())
    };
    // The first of those that did as well, so the site's settings win a tie.
    let best = |but| {
        let each = (0..attempts.len()).map(|at| (at, mean(at, but)));
        let best = each.reduce(|best, next| if next.1 < best.1 { next } else { best });
        best.expect("there is at least one attempt").0
    };
    let chosen = seasons
        .iter()
        .map(|season| (season.id, best(Some(season.id))));
    let chosen: Vec<_> = chosen.collect();
    // The site's settings are the first attempt.
    let part = |part| {
        let each = seasons
            .iter()
            .filter_map(|season| scored[0].get(&(season.id, part)));
        let each: Vec<_> = each.map(Sums::metrics).collect();
        (part, Metrics::over_seasons(&each))
    };
    let season = |(season, at): &(&str, usize)| {
        let result = SeasonResult {
            settings: attempts[*at].settings,
            scores: report::scores(&scored[*at][&(*season, OVERALL)].metrics()),
        };
        ((*season).to_owned(), result)
    };
    ModelResult::new(
        entrant.id(),
        entrant.name(),
        attempts[0].settings,
        attempts[best(None)].settings,
        chosen.iter().map(season).collect(),
        [OVERALL].into_iter().chain(PARTS).map(part).collect(),
    )
}

/// A match's day starts at 10:00 UTC, early morning in North America, so that one evening's
/// matches share a day.
const DAY_STARTS: Offset = Offset::constant(-10);

fn day(m: &Match) -> Date {
    DAY_STARTS.to_datetime(m.kickoff).date()
}

impl<'a> Season<'a> {
    fn new(
        id: &'a str,
        playoff_places: usize,
        record: Option<&'a records::Stage>,
        teams: &'a BTreeMap<String, Team>,
    ) -> Result<Self, String> {
        let mut matches: Vec<_> = record.iter().flat_map(|record| &record.matches).collect();
        matches.sort_by_key(|m| (m.kickoff, &m.id));
        let found = record.map(|record| teams_in(record, teams)).transpose()?;
        Ok(Self {
            id,
            playoff_places,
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

    /// Why the season can't be used, if it can't. The records' types already rule out
    /// some problems, such as a negative score.
    fn problem(&self) -> Option<String> {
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
                Status::PreMatch => return Some(format!("game {id:?} remains PreMatch")),
                Status::FullTime | Status::Abandoned => {}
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

    /// Each team's points and place, in order of ID. They leave out the league's own
    /// decisions, and so do the forecasts that are scored on them: no model could know
    /// of a deduction months ahead, and ASA lacks awarded matches.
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

    /// Scores each attempt's forecast at the start of a day.
    fn score_day(
        &self,
        attempts: &[Attempt],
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
        let score = |attempt: &Attempt| {
            self.score_attempt(*attempt, date, &season, &played, table, protocol)
                .map_err(|error| format!("{} on {date}: {error}", attempt.entrant.id()))
        };
        attempts.iter().map(score).collect()
    }

    /// Scores one, given the season as it was then, and how its matches turned out.
    fn score_attempt(
        &self,
        attempt: Attempt,
        date: Date,
        season: &forecasts::Season,
        played: &[&Match],
        table: &[(i32, usize)],
        protocol: &Protocol,
    ) -> Result<Sums, String> {
        let fitted = attempt.fit(season);
        let matches = season.to_simulate(|at, teams| fitted.expected(at, teams));

        let mut sums = Sums::default();
        for (actual, forecast) in played.iter().zip(&matches) {
            if let (true, Some(score), Some(expected)) =
                (day(actual) == date, actual.score, forecast.expected)
            {
                sums.add_match(&outcomes(expected), score.map(u32::cast_signed));
            }
        }
        // Every attempt draws the same random numbers, so that less of the difference
        // between two is luck.
        let seed = Offset::UTC
            .to_timestamp(date.at(0, 0, 0, 0))
            .map_err(|error| error.to_string())?
            .as_second()
            .cast_unsigned();
        let forecast = forecast(&Request {
            teams: self.teams.len(),
            matches,
            playoff_places: self.playoff_places,
            iterations: protocol.iterations,
            seed,
            bracket: None,
            seed_pairs: Vec::new(),
            deductions: Vec::new(),
            spread: fitted.spread,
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
        // A late match the evening before.
        let before = played("2025-03-08T09:59:59Z");
        assert_eq!(known_before(&before, date), before);
        for kickoff in ["2025-03-08T10:00:00Z", "2025-03-09T03:00:00Z"] {
            let known = known_before(&played(kickoff), date);
            assert_eq!(known.status, Status::PreMatch, "{kickoff}");
            assert!(known.score.is_none() && known.xg.is_none(), "{kickoff}");
        }
    }
}
