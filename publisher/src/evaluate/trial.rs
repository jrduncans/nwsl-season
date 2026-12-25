//! The rival model's trial in 2027. The rival and the default were both locked before the
//! season's first match, and each forecasts every day from what was known before it, as in
//! an [`evaluation`](super::evaluate). So nothing has to be saved during the season: the
//! same records give the same forecasts whenever this runs.
//!
//! "The rival model in 2027" in the publisher's README has the rule for switching, which
//! can't change once the season has started.

use std::fmt;

use super::report::{COMPARED, Comparison, MATCH_LOG_LOSS, Metrics, POINTS_CRPS};
use super::{
    Entrant, Loaded, Protocol, Season, Window, comparisons, divide, forecast_lab, score_all,
};
use crate::catalog::Catalog;
use crate::records::Folder;
use nwsl_engine::forecast_models::Model;

/// The default when the trial was set up. It stays, whatever the default is later.
const DEFAULT: Model = Model::ScheduleLoad;
const RIVAL: Model = Model::CarryOver;

/// The rival may be worse than this at none of the scores that it doesn't have to win.
const MOST_WORSE: f64 = 0.005;
/// How much of a season's matches need xG, as in an evaluation.
const LEAST_COVERAGE: f64 = 0.95;

/// What to try the rival on. The default is the trial that counts.
#[derive(Clone, Debug)]
pub struct Trial {
    pub season: String,
    /// The two regular seasons before.
    pub before: [String; 2],
    /// How many times to play out the season on each day.
    pub iterations: usize,
}

impl Default for Trial {
    fn default() -> Self {
        Self {
            season: "2027".into(),
            before: ["2025", "2026"].map(Into::into),
            iterations: Protocol::default().iterations,
        }
    }
}

/// How the trial is going, or how it went. It reads as text for a terminal.
#[derive(Debug)]
pub struct Standing {
    pub season: String,
    pub played: usize,
    pub left: usize,
    /// The share of played matches with xG.
    pub coverage: f64,
    /// Only the forecasts of matches are scored until the season is over.
    pub default: Metrics,
    pub rival: Metrics,
    pub comparison: Comparison,
}

impl Trial {
    /// Scores both models on the season so far.
    pub fn run(&self, folder: &Folder, catalog: Catalog) -> Result<Standing, String> {
        let [first, second] = &self.before;
        let loaded = [first, second, &self.season].map(|id| {
            let loaded = Loaded::read(folder, catalog, id)?;
            if loaded.record.is_none() {
                return Err(format!("{id}: these records don't have it"));
            }
            Ok::<_, String>((id, loaded))
        });
        let loaded = loaded.into_iter().collect::<Result<Vec<_>, _>>()?;
        let teams = folder.teams()?;
        let mut seasons = Vec::new();
        for (id, loaded) in &loaded {
            let is_tried = *id == &self.season;
            // Only the season on trial is scored.
            let window = if is_tried {
                Window::HeldOut
            } else {
                Window::Development
            };
            let season = Season::new(id, window, loaded, &teams)?;
            let problem = if !is_tried {
                season.problem()
            } else if season.finished().next().is_none() {
                Some("none of its matches has been played".into())
            } else {
                season.flaw()
            };
            if let Some(problem) = problem {
                return Err(format!("{id}: {problem}"));
            }
            let coverage = coverage(&season);
            if !is_tried && coverage < LEAST_COVERAGE {
                return Err(format!("{id}: too few of its matches have xG"));
            }
            seasons.push(season);
        }
        let season = seasons.last().expect("the season on trial is last");
        let left = season.left().count();

        let entrants = [DEFAULT, RIVAL].map(Entrant::Lab);
        let protocol = Protocol {
            // Both models then draw the same random numbers, so less of the difference
            // between them is luck.
            score_seasons: [self.season.clone()].into(),
            only_matches: left > 0,
            incumbent: DEFAULT.id().into(),
            iterations: self.iterations,
            ..Protocol::default()
        };
        let results = score_all(&entrants, &seasons, &protocol)?;
        let metrics = |at: usize| {
            let mut windows = results[at].report(entrants[at]).windows;
            let window = windows.remove(Window::HeldOut.name());
            window.expect("every window is reported").metrics
        };
        let mut comparisons = comparisons(&entrants, &results, &protocol, Window::HeldOut);
        Ok(Standing {
            season: self.season.clone(),
            played: season.finished().count(),
            left,
            coverage: coverage(season),
            default: metrics(0),
            rival: metrics(1),
            comparison: comparisons.remove(0),
        })
    }
}

#[expect(clippy::cast_precision_loss, reason = "a season is short")]
fn coverage(season: &Season) -> f64 {
    let with_xg = season.finished().filter(|m| m.xg.is_some()).count();
    divide(with_xg as f64, season.finished().count())
}

impl Standing {
    /// Why the rival doesn't replace the default, which is nothing if it does. None until
    /// the season is over.
    pub fn failures(&self) -> Option<Vec<String>> {
        if self.left > 0 {
            return None;
        }
        let mut failures = Vec::new();
        if self.coverage < LEAST_COVERAGE {
            failures.push("too few matches have xG to tell".into());
        }
        for (name, score) in COMPARED {
            let worse = score(&self.rival).mean - score(&self.default).mean;
            let label = label(name);
            if name == POINTS_CRPS {
                if worse >= 0.0 {
                    failures.push(format!("{label}: it was no better"));
                }
            } else if name == MATCH_LOG_LOSS {
                if worse > 0.0 {
                    failures.push(format!("{label}: it was worse"));
                }
            } else if worse > MOST_WORSE {
                failures.push(format!("{label}: it was worse by more than {MOST_WORSE}"));
            }
        }
        Some(failures)
    }
}

fn label(score: &'static str) -> &'static str {
    match score {
        MATCH_LOG_LOSS => "Match results",
        POINTS_CRPS => "Final points",
        "playoff_brier" => "Who makes the Playoffs",
        "shield_brier" => "Who wins the Shield",
        "position_rps" => "Final places",
        other => other,
    }
}

impl fmt::Display for Standing {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [default, rival] = [DEFAULT, RIVAL].map(|model| forecast_lab::info(model).0);
        writeln!(
            f,
            "{}: {} matches played, {} left\n\nDefault: {default}\nRival:   {rival}\n",
            self.season, self.played, self.left
        )?;
        writeln!(
            f,
            "{:<24}{:>9}{:>9}{:>12}",
            "Lower is better", "Default", "Rival", "Difference"
        )?;
        for (name, score) in COMPARED {
            let [default, rival] = [&self.default, &self.rival].map(score);
            if default.count == 0 {
                continue;
            }
            write!(
                f,
                "{:<24}{:>9.4}{:>9.4}{:>+12.4}",
                label(name),
                default.mean,
                rival.mean,
                rival.mean - default.mean
            )?;
            // Forecasts of the final table hardly change from day to day, so days say
            // nothing about how sure their differences are.
            if name == MATCH_LOG_LOSS {
                let interval = self.comparison.metrics[name];
                write!(
                    f,
                    "  (95% interval {:+.4} to {:+.4})",
                    interval.low, interval.high
                )?;
            }
            writeln!(f)?;
        }
        writeln!(f)?;
        match self.failures() {
            None => write!(
                f,
                "Nothing is decided until the season is over, when final tables are scored too."
            ),
            Some(failures) if failures.is_empty() => {
                write!(f, "The rival passed, and can replace the default.")
            }
            Some(failures) => {
                write!(f, "The default stays, because the rival didn't pass:")?;
                failures
                    .iter()
                    .try_for_each(|failure| write!(f, "\n- {failure}"))
            }
        }
    }
}
