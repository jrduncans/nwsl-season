//! What an evaluation found, as JSON for the model evaluation page and as Markdown
//! to read, and which model it recommends.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use jiff::Timestamp;
use nwsl_engine::forecast_models::Settings;
use serde::{Serialize, Serializer};
use serde_json::value::RawValue;

use super::{Entrant, Protocol, divide};

/// Its fields are in the order of the file.
#[derive(Serialize, Debug)]
pub struct Report {
    pub status: Status,
    pub incumbent_model: String,
    pub selected_model: String,
    pub generated_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_commit: Option<String>,
    pub iterations: usize,
    /// Models that are only there to compare with, and can't be selected.
    pub reference_models: Vec<String>,
    pub seasons: Vec<Audit>,
    pub models: Vec<ModelResult>,
    pub comparisons: Vec<Comparison>,
    pub limitations: Vec<&'static str>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Complete,
    Incomplete,
}

/// Whether a season's records are good enough to use.
#[derive(Serialize, Clone, Debug)]
pub struct Audit {
    pub season: String,
    pub included: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusion_reason: Option<String>,
    pub teams: usize,
    pub games: usize,
    pub completed_games: usize,
    pub playoff_places: usize,
    pub xg_available: usize,
    #[serde(serialize_with = "number")]
    pub xg_coverage: f64,
}

/// How much of each season's matches need xG.
pub const LEAST_COVERAGE: f64 = 0.95;

#[derive(Serialize, Clone, Copy, Default, Debug)]
pub struct Score {
    #[serde(serialize_with = "number")]
    pub mean: f64,
    pub count: usize,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Metrics {
    pub match_log_loss: Score,
    pub playoff_brier: Score,
    pub shield_brier: Score,
    pub points_mae: Score,
    pub points_crps: Score,
    pub position_mae: Score,
    pub position_rps: Score,
    /// The share of final points that were in the forecast's 80% range.
    pub in_range: Score,
    /// The chance that the forecast gave its range. It's more than 80%, because points are
    /// whole numbers, so this is what `in_range` should be.
    pub range_chance: Score,
}

impl Metrics {
    /// The mean of some seasons' means, so that a season with more teams and matches
    /// counts no more.
    pub(super) fn over_seasons(seasons: &[Self]) -> Self {
        let mean = |pick: Pick| Score {
            mean: divide(
                seasons.iter().map(|season| pick(season).mean).sum(),
                seasons.len(),
            ),
            count: seasons.iter().map(|season| pick(season).count).sum(),
        };
        Self {
            match_log_loss: mean(|m| m.match_log_loss),
            playoff_brier: mean(|m| m.playoff_brier),
            shield_brier: mean(|m| m.shield_brier),
            points_mae: mean(|m| m.points_mae),
            points_crps: mean(|m| m.points_crps),
            position_mae: mean(|m| m.position_mae),
            position_rps: mean(|m| m.position_rps),
            in_range: mean(|m| m.in_range),
            range_chance: mean(|m| m.range_chance),
        }
    }
}

/// A mean for each of [`SCORES`], by name.
pub type Scores = BTreeMap<&'static str, f64>;

#[derive(Serialize, Debug)]
pub struct ModelResult {
    pub id: String,
    pub name: &'static str,
    /// The site's. None if the model has nothing to choose.
    pub settings: Option<Settings>,
    /// Those that did best over every season. They are what to give the model if it is
    /// changed, but nothing here says how good they are.
    pub best_settings: Option<Settings>,
    /// The mean over the seasons, which count the same, each with the settings that did
    /// best in the others.
    pub scores: Scores,
    pub seasons: BTreeMap<String, SeasonResult>,
    /// With the site's settings, by how much of the season had been played, and one for
    /// all of it. The seasons count the same. Some of them helped to choose those
    /// settings, so these are only to show, and models aren't compared by them.
    pub stages: BTreeMap<&'static str, Metrics>,
}

/// How a model did in one season.
#[derive(Serialize, Debug)]
pub struct SeasonResult {
    /// Those that did best in the other seasons.
    pub settings: Option<Settings>,
    pub scores: Scores,
}

/// A model's scores less the incumbent's.
#[derive(Serialize, Debug)]
pub struct Comparison {
    pub candidate: String,
    pub incumbent: String,
    pub differences: BTreeMap<&'static str, Difference>,
    /// Why the candidate isn't good enough to replace the incumbent. Empty if it is.
    pub failures: Vec<String>,
}

#[derive(Serialize, Clone, Copy, Default, Debug)]
pub struct Difference {
    /// Over the seasons, which count the same.
    #[serde(serialize_with = "number")]
    pub mean: f64,
    /// The mean's standard error, from how much the seasons differ.
    #[serde(serialize_with = "number")]
    pub error: f64,
    /// In how many seasons the candidate was better.
    pub better: usize,
    pub seasons: usize,
}

/// Picks one of the scores.
type Pick = fn(&Metrics) -> Score;

/// The scores in the summary, in the order that Markdown lists them.
const SCORES: [(&str, &str, Pick); 7] = [
    (POINTS_CRPS, "Points CRPS", |m| m.points_crps),
    ("match_log_loss", "Match log loss", |m| m.match_log_loss),
    ("playoff_brier", "Playoff Brier", |m| m.playoff_brier),
    ("shield_brier", "Shield Brier", |m| m.shield_brier),
    ("position_rps", "Position RPS", |m| m.position_rps),
    ("points_mae", "Points MAE", |m| m.points_mae),
    ("position_mae", "Position MAE", |m| m.position_mae),
];
/// The first few are what models are compared by. The rest say much the same as those, in
/// points and places.
const COMPARED: usize = 5;
pub const POINTS_CRPS: &str = "points_crps";
/// How many standard errors better at final points a model has to be. One that is no
/// better would be by luck about one time in twelve.
const LEAST_ERRORS: f64 = 1.5;

pub(super) fn scores(metrics: &Metrics) -> Scores {
    let each = SCORES.into_iter();
    each.map(|(name, _, score)| (name, score(metrics).mean))
        .collect()
}

/// A number in the report's JSON: without ".0", and with an exponent only if it is
/// tiny.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn number<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    let text = if *value != 0.0 && value.abs() < 1e-6 {
        format!("{value:e}")
    } else {
        value.to_string()
    };
    let raw = RawValue::from_string(text).map_err(serde::ser::Error::custom)?;
    raw.serialize(serializer)
}

impl ModelResult {
    pub(super) fn new(
        id: &str,
        name: &'static str,
        settings: Option<Settings>,
        best_settings: Option<Settings>,
        seasons: BTreeMap<String, SeasonResult>,
        stages: BTreeMap<&'static str, Metrics>,
    ) -> Self {
        let mean = |(name, ..): (&'static str, _, _)| {
            let sum = seasons.values().map(|season| season.scores[name]).sum();
            (name, divide(sum, seasons.len()))
        };
        Self {
            id: id.into(),
            name,
            settings,
            best_settings,
            scores: SCORES.map(mean).into(),
            seasons,
            stages,
        }
    }
}

impl Difference {
    #[expect(clippy::cast_precision_loss, reason = "there are few seasons")]
    fn new(each: &[f64]) -> Self {
        let seasons = each.len();
        let mean = divide(each.iter().sum(), seasons);
        let squares = each.iter().map(|difference| (difference - mean).powi(2));
        // One season can't say how much they differ.
        let error = if seasons > 1 {
            (squares.sum::<f64>() / ((seasons - 1) * seasons) as f64).sqrt()
        } else {
            f64::MAX
        };
        Self {
            mean,
            error,
            better: each.iter().filter(|difference| **difference < 0.0).count(),
            seasons,
        }
    }
}

impl Comparison {
    fn new(candidate: &ModelResult, incumbent: &ModelResult) -> Self {
        let difference = |name| {
            // Every model has the same seasons.
            let pairs = candidate.seasons.values().zip(incumbent.seasons.values());
            let each: Vec<_> = pairs
                .map(|(ours, theirs)| ours.scores[name] - theirs.scores[name])
                .collect();
            Difference::new(&each)
        };
        let compared = SCORES.into_iter().take(COMPARED);
        let mut comparison = Self {
            candidate: candidate.id.clone(),
            incumbent: incumbent.id.clone(),
            differences: compared
                .map(|(name, ..)| (name, difference(name)))
                .collect(),
            failures: Vec::new(),
        };
        comparison.failures = comparison.judge();
        comparison
    }

    /// The rule in "Evaluating the models" in the publisher's README.
    fn judge(&self) -> Vec<String> {
        let mut failures = Vec::new();
        if self.candidate == Entrant::StraightLine.id() {
            failures.push("it is only here to compare with".into());
        }
        for (name, label, _) in SCORES.into_iter().take(COMPARED) {
            let Difference { mean, error, .. } = self.differences[name];
            if name == POINTS_CRPS {
                if mean >= 0.0 {
                    failures.push(format!("{label} is no better"));
                } else if -mean <= LEAST_ERRORS * error {
                    failures.push(format!(
                        "{label} is better by no more than {LEAST_ERRORS} times its standard error"
                    ));
                }
            } else if mean > error {
                failures.push(format!("{label} is worse by more than its standard error"));
            }
        }
        failures
    }
}

impl Report {
    pub(super) fn new(
        seasons: Vec<Audit>,
        models: Vec<ModelResult>,
        is_complete: bool,
        protocol: &Protocol,
        generated_at: Timestamp,
        git_commit: Option<String>,
    ) -> Self {
        let incumbent = models.iter().find(|model| model.id == protocol.incumbent);
        let incumbent = incumbent.expect("the protocol was checked");
        let others = models.iter().filter(|model| model.id != protocol.incumbent);
        let comparisons = others.map(|model| Comparison::new(model, incumbent));
        let mut report = Self {
            status: if is_complete {
                Status::Complete
            } else {
                Status::Incomplete
            },
            incumbent_model: protocol.incumbent.clone(),
            selected_model: String::new(),
            generated_at,
            git_commit,
            iterations: protocol.iterations,
            reference_models: vec![Entrant::StraightLine.id().into()],
            seasons,
            comparisons: comparisons.collect(),
            models,
            limitations: vec![
                "Ideas for models came from looking at some of these seasons, which choosing settings season by season can't undo. The more ideas are tried, the likelier it is that one passes by luck.",
                "Settings for a season are chosen with later seasons too. A forecast itself uses only what was known before its day.",
                "ASA's xG and kickoffs are the ones it publishes now, not those it had on the day.",
            ],
        };
        report.selected_model = report.select();
        report
    }

    /// The best at final points of the models that pass, or else the incumbent. An
    /// incomplete report selects nothing new.
    fn select(&self) -> String {
        let mut passed: Vec<_> = self
            .comparisons
            .iter()
            .filter(|comparison| self.status == Status::Complete && comparison.failures.is_empty())
            .collect();
        let mean = |comparison: &Comparison| comparison.differences[POINTS_CRPS].mean;
        passed.sort_by(|a, b| mean(a).total_cmp(&mean(b)));
        let best = passed.first().map(|comparison| &comparison.candidate);
        best.unwrap_or(&self.incumbent_model).clone()
    }

    /// Why this can't be used as evidence. Nothing if it can.
    pub fn problems(&self) -> Vec<String> {
        let problem = |audit: &Audit| {
            let few = "too few of its matches have xG";
            let reason = match &audit.exclusion_reason {
                Some(reason) => reason,
                None if audit.xg_coverage < LEAST_COVERAGE => few,
                None => return None,
            };
            Some(format!("{}: {reason}", audit.season))
        };
        let mut problems: Vec<_> = self.seasons.iter().filter_map(problem).collect();
        if self.status != Status::Complete && problems.is_empty() {
            problems.push("it left out some models, or didn't choose their settings".into());
        }
        problems
    }

    pub fn json(&self) -> String {
        let mut body = serde_json::to_string_pretty(self).expect("a report is plain data");
        body.push('\n');
        body
    }

    pub fn markdown(&self) -> String {
        let mut out = String::new();
        self.write_markdown(&mut out)
            .expect("writing to a string can't fail");
        out
    }

    fn write_markdown(&self, out: &mut String) -> fmt::Result {
        let status = match self.status {
            Status::Complete => "complete",
            Status::Incomplete => "incomplete",
        };
        writeln!(out, "# Model evaluation v2\n")?;
        writeln!(
            out,
            "Status: **{status}**. Current default: `{}`. Recommended: **`{}`**.\n",
            self.incumbent_model, self.selected_model
        )?;
        writeln!(
            out,
            "Generated: {:.0}. Each season is played out {} times from each day.\n",
            self.generated_at,
            thousands(self.iterations)
        )?;
        if let Some(commit) = &self.git_commit {
            writeln!(out, "Git commit: `{commit}`.\n")?;
        }
        out.push_str(
            "To compare the models, each season is scored with the settings that did best in the others. [Evaluating the models](../publisher/README.md#evaluating-the-models) has the method and the rule.\n\n",
        );
        self.write_scores(out)?;
        self.write_comparisons(out)?;
        self.write_site_scores(out)?;
        self.write_ranges(out)?;
        self.write_seasons(out)?;
        self.write_settings(out)?;
        self.write_audits(out)?;
        writeln!(out, "## Limitations\n")?;
        for limitation in &self.limitations {
            writeln!(out, "- {limitation}")?;
        }
        Ok(())
    }

    fn write_scores(&self, out: &mut String) -> fmt::Result {
        out.push_str("## Scores\n\nThe mean over the seasons. Lower is better.\n\n");
        self.write_score_table(out, |model| model.scores.clone())
    }

    fn write_site_scores(&self, out: &mut String) -> fmt::Result {
        out.push_str("## With the site's settings\n\nThe same scores for the models as the site has them, which is what the Model evaluation page shows. Some of these seasons helped to choose those settings, so the rule doesn't use these.\n\n");
        self.write_score_table(out, |model| scores(&model.stages[super::OVERALL]))
    }

    fn write_ranges(&self, out: &mut String) -> fmt::Result {
        out.push_str("## 80% ranges of points\n\nWith the site's settings, how much of the time a team's final points were in its 80% range, by how much of the season had been played. The chance that the forecast gave the range is in parentheses: it's more than 80%, because points are whole numbers. The closer the two, the better.\n\n| Model |");
        let parts = || super::PARTS.into_iter().chain([super::OVERALL]);
        for part in parts() {
            write!(out, " {part} |")?;
        }
        writeln!(out, "\n| --- |{}", " ---: |".repeat(parts().count()))?;
        for model in &self.models {
            write!(out, "| `{}` |", model.id)?;
            for part in parts() {
                let found = &model.stages[part];
                let [was, chance] =
                    [found.in_range, found.range_chance].map(|share| 100.0 * share.mean);
                write!(out, " {was:.1}% ({chance:.1}%) |")?;
            }
            out.push('\n');
        }
        out.push('\n');
        Ok(())
    }

    fn write_score_table(
        &self,
        out: &mut String,
        scores: impl Fn(&ModelResult) -> Scores,
    ) -> fmt::Result {
        out.push_str("| Model |");
        for (_, label, _) in SCORES {
            write!(out, " {label} |")?;
        }
        writeln!(out, "\n| --- |{}", " ---: |".repeat(SCORES.len()))?;
        for model in &self.models {
            write!(out, "| {} (`{}`) |", model.name, model.id)?;
            let scores = scores(model);
            for (name, ..) in SCORES {
                write!(out, " {:.4} |", scores[name])?;
            }
            out.push('\n');
        }
        out.push('\n');
        Ok(())
    }

    fn write_comparisons(&self, out: &mut String) -> fmt::Result {
        writeln!(
            out,
            "## Compared with the default

Each model's score less the default's, so below zero is better, with its standard error over the seasons.

| Model | Score | Difference | Standard error | Better in |
| --- | --- | ---: | ---: | ---: |"
        )?;
        for comparison in &self.comparisons {
            for (name, label, _) in SCORES.into_iter().take(COMPARED) {
                let found = comparison.differences[name];
                writeln!(
                    out,
                    "| `{}` | {label} | {:+.4} | {:.4} | {} of {} |",
                    comparison.candidate, found.mean, found.error, found.better, found.seasons
                )?;
            }
        }
        out.push('\n');
        for comparison in &self.comparisons {
            let candidate = &comparison.candidate;
            if comparison.failures.is_empty() {
                writeln!(out, "- `{candidate}` passes.")?;
            } else {
                let failures = comparison.failures.join("; ");
                writeln!(out, "- `{candidate}` doesn't pass: {failures}.")?;
            }
        }
        out.push('\n');
        Ok(())
    }

    fn write_seasons(&self, out: &mut String) -> fmt::Result {
        out.push_str("## Points CRPS by season\n\n| Model |");
        let included = || self.seasons.iter().filter(|audit| audit.included);
        for audit in included() {
            write!(out, " {} |", audit.season)?;
        }
        writeln!(out, "\n| --- |{}", " ---: |".repeat(included().count()))?;
        for model in &self.models {
            write!(out, "| `{}` |", model.id)?;
            for season in model.seasons.values() {
                write!(out, " {:.3} |", season.scores[POINTS_CRPS])?;
            }
            out.push('\n');
        }
        out.push('\n');
        Ok(())
    }

    fn write_settings(&self, out: &mut String) -> fmt::Result {
        writeln!(
            out,
            "## Settings

What the site has, what did best over every season, and what each season was scored with.

| Model | Site | Best | Scored with |
| --- | --- | --- | --- |"
        )?;
        for model in &self.models {
            let (Some(own), Some(best)) = (&model.settings, &model.best_settings) else {
                continue;
            };
            let mut used: Vec<(String, Vec<&str>)> = Vec::new();
            for (season, result) in &model.seasons {
                let settings = result.settings.as_ref().map_or_default(words);
                match used.iter_mut().find(|(other, _)| *other == settings) {
                    Some((_, seasons)) => seasons.push(season),
                    None => used.push((settings, vec![season])),
                }
            }
            let used = used
                .iter()
                .map(|(settings, seasons)| format!("{settings} ({})", seasons.join(", ")));
            writeln!(
                out,
                "| `{}` | {} | {} | {} |",
                model.id,
                words(own),
                words(best),
                used.collect::<Vec<_>>().join("; ")
            )?;
        }
        out.push('\n');
        Ok(())
    }

    fn write_audits(&self, out: &mut String) -> fmt::Result {
        out.push_str(
            "## Seasons

| Season | Included | Completed | xG coverage | Note |
| --- | --- | ---: | ---: | --- |
",
        );
        for audit in &self.seasons {
            let note = audit.exclusion_reason.as_deref().unwrap_or("—");
            writeln!(
                out,
                "| {} | {} | {} | {:.1}% | {} |",
                audit.season,
                if audit.included { "yes" } else { "no" },
                audit.completed_games,
                100.0 * audit.xg_coverage,
                note.replace('|', "\\|")
            )?;
        }
        out.push('\n');
        Ok(())
    }
}

/// `start 6, load ×2`, for example.
fn words(settings: &Settings) -> String {
    let mut words = format!("start {}", settings.start);
    if let Some(days) = settings.half_life {
        let _ = write!(words, ", half-life {days} days");
    }
    if let Some(times) = settings.load {
        let _ = write!(words, ", load ×{times}");
    }
    if let Some(spread) = settings.spread {
        let _ = write!(words, ", spread {spread}");
    }
    words
}

/// `20,000` for 20000.
fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let groups: Vec<_> = digits.as_bytes().rchunks(3).rev().collect();
    String::from_utf8(groups.join(&b',')).expect("digits are ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_an_exponent_only_if_they_are_tiny() {
        for (value, want) in [
            (0.0, "0"),
            (1.0, "1"),
            (0.25, "0.25"),
            (0.000_001, "0.000001"),
            (-0.000_000_123, "-1.23e-7"),
        ] {
            let score = Score {
                mean: value,
                count: 1,
            };
            let written = serde_json::to_string(&score).unwrap();
            assert_eq!(written, format!(r#"{{"mean":{want},"count":1}}"#));
        }
        assert_eq!(
            [7, 200, 20_000, 1_000_000].map(thousands),
            ["7", "200", "20,000", "1,000,000"]
        );
    }

    /// A model that is off by this much at final points in each season, and by 1 at the
    /// rest.
    fn model(id: &str, points: [f64; 4]) -> ModelResult {
        let season = |(year, points): (u32, f64)| {
            let mut scores: Scores = SCORES.map(|(name, ..)| (name, 1.0)).into();
            scores.insert(POINTS_CRPS, points);
            let result = SeasonResult {
                settings: None,
                scores,
            };
            (year.to_string(), result)
        };
        let seasons = (2020..).zip(points).map(season).collect();
        ModelResult::new(id, "", None, None, seasons, BTreeMap::new())
    }

    fn report(models: Vec<ModelResult>, is_complete: bool) -> Report {
        let protocol = Protocol {
            incumbent: "incumbent".into(),
            ..Protocol::default()
        };
        let mut all = vec![model("incumbent", [3.0; 4])];
        all.extend(models);
        let now = Timestamp::UNIX_EPOCH;
        Report::new(vec![], all, is_complete, &protocol, now, None)
    }

    #[test]
    fn a_difference_has_the_error_of_its_mean() {
        let found = Difference::new(&[-3.0, -1.0, 1.0, -1.0]);
        assert!((found.mean + 1.0).abs() < 1e-12);
        // Their standard deviation is the root of 8/3.
        assert!((found.error - (8.0_f64 / 3.0 / 4.0).sqrt()).abs() < 1e-12);
        assert_eq!((found.better, found.seasons), (3, 4));
    }

    #[test]
    fn the_best_model_that_passes_is_selected() {
        let models = || {
            vec![
                model("a", [2.8, 2.9, 2.8, 2.9]),
                model("b", [2.7, 2.8, 2.7, 2.8]),
                model(Entrant::StraightLine.id(), [1.0; 4]),
            ]
        };
        assert_eq!(report(models(), true).selected_model, "b");
        assert_eq!(report(models(), false).selected_model, "incumbent");
    }

    #[test]
    fn a_model_has_to_be_clearly_better_at_final_points() {
        let failures = |points| {
            report(vec![model("a", points)], true).comparisons[0]
                .failures
                .len()
        };
        assert_eq!(failures([2.8, 2.9, 2.8, 2.9]), 0);
        // Losing a season is all right.
        assert_eq!(failures([2.0, 2.2, 2.1, 3.1]), 0);
        assert_eq!(failures([2.0, 3.5, 2.6, 3.8]), 1);
        // Better by 1.4 standard errors.
        assert_eq!(failures([2.6, 2.8, 2.6, 3.2]), 1);
        assert_eq!(failures([3.0; 4]), 1);
        assert_eq!(failures([3.1; 4]), 1);
    }

    #[test]
    fn a_model_cannot_be_clearly_worse_at_anything_else() {
        for (name, label, _) in SCORES.into_iter().take(COMPARED).skip(1) {
            let judge = |worse: [f64; 4]| {
                let mut a = model("a", [2.8, 2.9, 2.8, 2.9]);
                for (season, worse) in a.seasons.values_mut().zip(worse) {
                    season.scores.insert(name, 1.0 + worse);
                }
                let mut report = report(vec![a], true);
                report.comparisons.remove(0).failures
            };
            assert_eq!(judge([0.3, -0.2, 0.2, -0.2]), Vec::<String>::new());
            let failures = judge([0.1, 0.2, 0.1, 0.2]);
            assert!(
                failures.len() == 1 && failures[0].contains(label),
                "{failures:?}"
            );
        }
    }
}
