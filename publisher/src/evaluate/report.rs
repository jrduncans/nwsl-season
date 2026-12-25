//! What an evaluation found, as JSON for the model evaluation page and as Markdown
//! to read, and which model it recommends. Both keep the form of the evidence before,
//! so that a new report differs only where its results do.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use jiff::Timestamp;
use serde::{Serialize, Serializer};
use serde_json::value::RawValue;

use super::Window;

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
    pub bootstrap_resamples: usize,
    /// Models that are only there to compare with, and can't be selected.
    pub reference_models: Vec<String>,
    /// Empty if every season was scored.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scored_seasons: Vec<String>,
    /// Given only if some seasons weren't scored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison_window: Option<Window>,
    pub seasons: Vec<Audit>,
    pub models: Vec<ModelResult>,
    pub comparisons: Vec<Comparison>,
    pub selection: Selection,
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
    pub window: Window,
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
    pub playoff_calibration: Vec<Bin>,
    pub shield_calibration: Vec<Bin>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Bin {
    #[serde(serialize_with = "number")]
    pub lower: f64,
    #[serde(serialize_with = "number")]
    pub upper: f64,
    #[serde(serialize_with = "number")]
    pub mean_prediction: f64,
    #[serde(serialize_with = "number")]
    pub observed_frequency: f64,
    pub count: usize,
}

#[derive(Serialize, Debug)]
pub struct ModelResult {
    pub id: String,
    pub name: &'static str,
    /// By window, and [`POOLED`] for both.
    pub windows: BTreeMap<&'static str, WindowResult>,
}

pub const POOLED: &str = "all";

#[derive(Serialize, Default, Debug)]
pub struct WindowResult {
    pub metrics: Metrics,
    /// By how much of the season had been played, and one for all of it.
    pub stages: BTreeMap<&'static str, Metrics>,
}

/// A model's scores less the incumbent's, over the same days.
#[derive(Serialize, Debug)]
pub struct Comparison {
    pub candidate: String,
    pub incumbent: String,
    pub metrics: BTreeMap<&'static str, Interval>,
    pub rule: Rule,
    /// The mean difference in each season.
    pub points_crps_by_season: BTreeMap<String, f64>,
}

/// What a model has to do in the final test to replace the incumbent, besides staying
/// within the set margins.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Rule {
    /// Forecast matches better, by more than chance.
    Matches,
    /// Forecast final points better in every season but one, and matches no worse.
    /// Match log loss is too noisy to show a gain of the size that models still make.
    Tables,
}

#[derive(Serialize, Clone, Copy, Default, Debug)]
pub struct Interval {
    #[serde(serialize_with = "number")]
    pub point_estimate: f64,
    #[serde(serialize_with = "number")]
    pub low: f64,
    #[serde(serialize_with = "number")]
    pub high: f64,
    /// How many days were compared.
    pub blocks: usize,
}

#[derive(Serialize, Debug)]
pub struct Selection {
    pub selected_model: String,
    /// Whether every final-test season passed its audit and has enough xG.
    pub coverage_gate: bool,
    /// None if no selection was made.
    pub candidates: Option<Vec<Candidate>>,
    pub reason: String,
}

#[derive(Serialize, PartialEq, Eq, Debug)]
pub struct Candidate {
    pub model: String,
    pub qualified: bool,
    pub reasons: Vec<&'static str>,
}

/// Picks one of the scores.
type Pick = fn(&Metrics) -> Score;

/// The scores that models are compared by, in the order that Markdown lists them.
pub const COMPARED: [(&str, Pick); 5] = [
    (MATCH_LOG_LOSS, |m| m.match_log_loss),
    ("playoff_brier", |m| m.playoff_brier),
    ("shield_brier", |m| m.shield_brier),
    (POINTS_CRPS, |m| m.points_crps),
    ("position_rps", |m| m.position_rps),
];
const MATCH_LOG_LOSS: &str = "match_log_loss";
pub const POINTS_CRPS: &str = "points_crps";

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

impl Report {
    /// Why this can't be used as evidence. Nothing if it can.
    pub fn problems(&self) -> Vec<String> {
        let excluded = self.seasons.iter().filter_map(|audit| {
            let reason = audit.exclusion_reason.as_ref()?;
            Some(format!("{}: {reason}", audit.season))
        });
        let mut problems: Vec<_> = excluded.collect();
        if !self.selection.coverage_gate {
            problems.push("final-test seasons did not all pass the 95% xG coverage gate".into());
        }
        if self.status != Status::Complete && problems.is_empty() {
            problems.push("evaluation did not complete".into());
        }
        problems
    }

    /// Recommends a model by the rule that was set before any results were seen.
    pub(super) fn select(&self, coverage_gate: bool) -> Selection {
        let final_test = |id: &str| {
            let model = self.models.iter().find(|model| model.id == id);
            &model.expect("every model has a result").windows[Window::HeldOut.name()].metrics
        };
        let incumbent = final_test(&self.incumbent_model);
        let mut best: Option<(&str, f64)> = None;
        let mut candidates = Vec::new();
        for comparison in &self.comparisons {
            let id = &comparison.candidate;
            if self.reference_models.contains(id) {
                candidates.push(Candidate {
                    model: id.clone(),
                    qualified: false,
                    reasons: vec!["evaluation-only reference model; excluded from selection"],
                });
                continue;
            }
            let log_loss = comparison.metrics[MATCH_LOG_LOSS];
            let metrics = final_test(id);
            let worse = |score: Pick| score(metrics).mean - score(incumbent).mean;
            let better = comparison.points_crps_by_season.values();
            let better = better.filter(|difference| **difference < 0.0).count();
            let seasons = comparison.points_crps_by_season.len();
            let by_matches = comparison.rule == Rule::Matches;
            let failures = [
                (!coverage_gate, "final-test audit/xG coverage gate failed"),
                (
                    by_matches && (log_loss.blocks == 0 || log_loss.high >= 0.0),
                    "final-test log-loss bootstrap interval was not entirely below zero",
                ),
                (
                    !by_matches && (seasons == 0 || better + 1 < seasons),
                    "points CRPS was not better in all final-test seasons but one",
                ),
                (
                    !by_matches && worse(|m| m.match_log_loss) > 0.0,
                    "final-test match log loss was worse",
                ),
                (
                    worse(|m| m.playoff_brier) > 0.005,
                    "playoff Brier guardrail failed",
                ),
                (
                    worse(|m| m.shield_brier) > 0.002,
                    "Shield Brier guardrail failed",
                ),
                (
                    worse(|m| m.points_crps) > 0.25,
                    "points CRPS guardrail failed",
                ),
                (
                    worse(|m| m.position_rps) > 0.02,
                    "position RPS guardrail failed",
                ),
            ];
            let failures = failures.into_iter().filter(|(failed, _)| *failed);
            let mut reasons: Vec<_> = failures.map(|(_, reason)| reason).collect();
            let qualified = reasons.is_empty();
            if qualified {
                reasons.push("passed its precommitted rule and guardrails");
                let mean = metrics.match_log_loss.mean;
                if best.is_none_or(|(_, lowest)| mean < lowest) {
                    best = Some((id, mean));
                }
            }
            candidates.push(Candidate {
                model: id.clone(),
                qualified,
                reasons,
            });
        }
        let (selected, reason) = match best {
            Some((id, _)) => (
                id,
                format!(
                    "`{id}` met the precommitted replacement rule and had the lowest qualifying final-test match log loss."
                ),
            ),
            None => (
                self.incumbent_model.as_str(),
                format!(
                    "No candidate met the precommitted replacement rule, so `{}` remains selected.",
                    self.incumbent_model
                ),
            ),
        };
        Selection {
            selected_model: selected.into(),
            coverage_gate,
            candidates: Some(candidates),
            reason,
        }
    }

    /// Each model less the incumbent, to read in a terminal while developing one.
    pub fn differences(&self) -> String {
        let mut out = format!("Less {}, with 95% intervals:", self.incumbent_model);
        for comparison in &self.comparisons {
            let model = self.models.iter().find(|m| m.id == comparison.candidate);
            let window = self.comparison_window.unwrap_or(Window::HeldOut).name();
            let metrics = &model.expect("it was scored").windows[window].metrics;
            let _ = write!(out, "\n{}", comparison.candidate);
            for (name, score) in COMPARED {
                if score(metrics).count > 0 {
                    let found = &comparison.metrics[name];
                    let _ = write!(
                        out,
                        "\n  {name:<15}{:+.4} [{:+.4}, {:+.4}]",
                        found.point_estimate, found.low, found.high
                    );
                }
            }
        }
        out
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
        writeln!(out, "# Model evaluation v1\n")?;
        writeln!(
            out,
            "Status: **{status}**. Selected model: **{}**.\n",
            self.selected_model
        )?;
        writeln!(
            out,
            "Generated: {:.0}. Simulations: {} iterations per cutoff; {} paired bootstrap resamples.\n",
            self.generated_at,
            thousands(self.iterations),
            thousands(self.bootstrap_resamples)
        )?;
        if let Some(commit) = &self.git_commit {
            writeln!(out, "Git commit: `{commit}`.\n")?;
        }
        self.write_audits(out)?;
        self.write_protocol(out)?;
        self.write_results(out)?;
        self.write_comparisons(out)?;
        writeln!(out, "## Selection\n\n{}\n", self.selection.reason)?;
        for candidate in self.selection.candidates.iter().flatten() {
            let label = if candidate.qualified {
                "qualified"
            } else {
                "did not qualify"
            };
            let reasons = candidate.reasons.join("; ");
            writeln!(out, "- `{}` {label}: {reasons}.", candidate.model)?;
        }
        writeln!(out, "\n## Limitations\n")?;
        for limitation in &self.limitations {
            writeln!(out, "- {limitation}")?;
        }
        Ok(())
    }

    fn write_audits(&self, out: &mut String) -> fmt::Result {
        out.push_str(
            "## Data audit

| Season | Window | Included | Completed | xG coverage | Note |
| --- | --- | ---: | ---: | ---: | --- |
",
        );
        for audit in &self.seasons {
            let note = audit.exclusion_reason.as_deref().unwrap_or("—");
            writeln!(
                out,
                "| {} | {} | {} | {} | {:.1}% | {} |",
                audit.season,
                audit.window.name(),
                audit.included,
                audit.completed_games,
                100.0 * audit.xg_coverage,
                note.replace('|', "\\|")
            )?;
        }
        out.push('\n');
        Ok(())
    }

    fn write_protocol(&self, out: &mut String) -> fmt::Result {
        writeln!(out, "## Evaluation protocol\n")?;
        if !self.scored_seasons.is_empty() {
            writeln!(
                out,
                "Diagnostic scoring filter: only {} generated model scores; all other audited seasons were chronological forecast history only.\n",
                self.scored_seasons.join(", ")
            )?;
        }
        let seasons = |window| {
            let audits = self.seasons.iter().filter(|audit| audit.window == window);
            let seasons: Vec<_> = audits.map(|audit| audit.season.as_str()).collect();
            if seasons.is_empty() {
                "none".into()
            } else {
                seasons.join(", ")
            }
        };
        writeln!(
            out,
            "Development: {}. These seasons may guide new candidate model versions and their fixed constants.\n",
            seasons(Window::Development)
        )?;
        writeln!(
            out,
            "Final test: {}. These seasons are held out from model design and alone determine the recommendation.\n",
            seasons(Window::HeldOut)
        )?;
        out.push_str(
            "Pooled results combine both windows for descriptive context only; they never determine the recommendation.

A formula, prior, or weight changed after inspecting the final-test results is a new model version and must wait for new untouched seasons before it can claim a final-test result.

",
        );
        Ok(())
    }

    fn write_results(&self, out: &mut String) -> fmt::Result {
        out.push_str("## Summary results\n\nLower is better for every metric.\n\n");
        let (development, held_out) = (Window::Development.name(), Window::HeldOut.name());
        if self.scored_seasons.is_empty() {
            self.write_table(out, "Development results", development)?;
            self.write_table(out, "Final-test results", held_out)?;
            self.write_table(out, "Pooled results (descriptive only)", POOLED)
        } else {
            self.write_table(out, "Scored development results", development)?;
            out.push_str("Final-test results: **not scored**. Pooled development/final-test results are omitted for this diagnostic run.\n\n");
            Ok(())
        }
    }

    fn write_table(&self, out: &mut String, title: &str, window: &str) -> fmt::Result {
        writeln!(
            out,
            "### {title}

| Model | Match log loss | Playoff Brier | Shield Brier | Points MAE | Points CRPS | Position MAE | Position RPS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
        )?;
        for model in &self.models {
            let metrics = &model.windows[window].metrics;
            writeln!(
                out,
                "| {} (`{}`) | {:.4} | {:.4} | {:.4} | {:.3} | {:.3} | {:.3} | {:.4} |",
                model.name,
                model.id,
                metrics.match_log_loss.mean,
                metrics.playoff_brier.mean,
                metrics.shield_brier.mean,
                metrics.points_mae.mean,
                metrics.points_crps.mean,
                metrics.position_mae.mean,
                metrics.position_rps.mean
            )?;
        }
        out.push('\n');
        Ok(())
    }

    fn write_comparisons(&self, out: &mut String) -> fmt::Result {
        let window = match self.comparison_window {
            Some(Window::Development) => "development",
            _ => "final-test",
        };
        writeln!(
            out,
            "## Paired {window} comparisons

Differences are candidate minus incumbent; negative values favor the candidate.

| Candidate | Metric | Difference | 95% interval | Date blocks |
| --- | --- | ---: | ---: | ---: |"
        )?;
        for comparison in &self.comparisons {
            for (name, _) in COMPARED {
                let interval = comparison.metrics[name];
                writeln!(
                    out,
                    "| `{}` | {name} | {:+.4} | [{:+.4}, {:+.4}] | {} |",
                    comparison.candidate,
                    interval.point_estimate,
                    interval.low,
                    interval.high,
                    interval.blocks
                )?;
            }
        }
        out.push_str("\nThe JSON artifact is the machine-readable source for all development/final-test stage buckets and fixed-decile calibration tables.\n\n");
        Ok(())
    }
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

    /// Models with these final-test log losses, each less than the incumbent's 1 for
    /// certain, and a reference model that is better than all of them.
    fn report(log_losses: &[(&str, f64)]) -> Report {
        let result = |(id, mean): &(&str, f64)| {
            let mut windows = BTreeMap::new();
            windows.insert(Window::HeldOut.name(), WindowResult::default());
            let window = windows.get_mut(Window::HeldOut.name()).unwrap();
            window.metrics.match_log_loss.mean = *mean;
            ModelResult {
                id: (*id).into(),
                name: "",
                windows,
            }
        };
        let below_zero = Interval {
            high: -0.01,
            blocks: 10,
            ..Interval::default()
        };
        let all = [("incumbent", 1.0), ("reference", 0.5)];
        let all: Vec<_> = all.iter().chain(log_losses).collect();
        Report {
            status: Status::Complete,
            incumbent_model: "incumbent".into(),
            selected_model: String::new(),
            generated_at: Timestamp::UNIX_EPOCH,
            git_commit: None,
            iterations: 1,
            bootstrap_resamples: 1,
            reference_models: vec!["reference".into()],
            scored_seasons: vec![],
            comparison_window: None,
            seasons: vec![],
            models: all.iter().map(|model| result(model)).collect(),
            comparisons: all[1..]
                .iter()
                .map(|(id, _)| Comparison {
                    candidate: (*id).into(),
                    incumbent: "incumbent".into(),
                    metrics: [(MATCH_LOG_LOSS, below_zero)].into(),
                    rule: Rule::Matches,
                    points_crps_by_season: BTreeMap::new(),
                })
                .collect(),
            selection: Selection {
                selected_model: String::new(),
                coverage_gate: true,
                candidates: None,
                reason: String::new(),
            },
            limitations: vec![],
        }
    }

    #[test]
    fn the_best_model_that_qualifies_is_selected() {
        let selection = report(&[("a", 0.9), ("b", 0.8)]).select(true);
        assert_eq!(selection.selected_model, "b");
        let candidates = selection.candidates.unwrap();
        let qualified: Vec<_> = candidates.iter().map(|c| c.qualified).collect();
        assert_eq!(qualified, [false, true, true]);
        assert!(candidates[0].reasons[0].contains("excluded from selection"));
    }

    #[test]
    fn a_model_can_be_judged_on_final_tables() {
        let qualifies = |log_loss: f64, by_season: &[f64]| {
            let mut report = report(&[("a", log_loss)]);
            let comparison = &mut report.comparisons[1];
            comparison.rule = Rule::Tables;
            // Chance doesn't matter to this rule.
            comparison.metrics.get_mut(MATCH_LOG_LOSS).unwrap().high = 0.01;
            let seasons = (2020..).map(|season| season.to_string());
            comparison.points_crps_by_season = seasons.zip(by_season.iter().copied()).collect();
            report.select(true).selected_model == "a"
        };
        assert!(qualifies(0.99, &[-0.1, -0.1, -0.1]));
        assert!(qualifies(1.0, &[-0.1, 0.2, -0.1]));
        assert!(!qualifies(0.99, &[-0.1, 0.2, 0.0]));
        assert!(!qualifies(1.001, &[-0.1, -0.1, -0.1]));
        assert!(!qualifies(0.99, &[]));
    }

    #[test]
    fn a_model_that_fails_any_part_of_the_rule_is_not_selected() {
        type Fail = fn(&mut Report);
        let failures: [(Fail, &str); 6] = [
            (
                |r| {
                    r.comparisons[1]
                        .metrics
                        .get_mut(MATCH_LOG_LOSS)
                        .unwrap()
                        .high = 0.0;
                },
                "log-loss",
            ),
            (|r| metrics(r).playoff_brier.mean = 0.006, "playoff Brier"),
            (|r| metrics(r).shield_brier.mean = 0.003, "Shield Brier"),
            (|r| metrics(r).points_crps.mean = 0.26, "points CRPS"),
            (|r| metrics(r).position_rps.mean = 0.03, "position RPS"),
            (|_| {}, "coverage gate"),
        ];
        for (fail, reason) in failures {
            let mut report = report(&[("a", 0.9)]);
            fail(&mut report);
            let selection = report.select(reason != "coverage gate");
            assert_eq!(selection.selected_model, "incumbent", "{reason}");
            let reasons = &selection.candidates.as_ref().unwrap()[1].reasons;
            assert!(
                reasons.len() == 1 && reasons[0].contains(reason),
                "{reasons:?}"
            );
        }
    }

    fn metrics(report: &mut Report) -> &mut Metrics {
        let windows = &mut report.models[2].windows;
        &mut windows.get_mut(Window::HeldOut.name()).unwrap().metrics
    }
}
