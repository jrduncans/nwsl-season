//! One pass: ask ASA for what is due, build what changed, publish it, and back up the
//! records if that is due.

use std::time::Duration;

use jiff::Timestamp;

use crate::asa;
use crate::backup::{self, GitHub};
use crate::build::saved::{List, Saved, differences};
use crate::catalog::{Catalog, Stage};
use crate::publish::{self, Cloudflare};
use crate::records::Folder;
use crate::seasons;
use crate::sync::next_season::{self, Asked};
use crate::sync::{self, Checked, Loading, Report};
use crate::telemetry::{Problem, Span, Trace};

/// How many addresses to name before giving only a count.
const NAMED: usize = 10;

/// The wait between passes that load stages, to go easy on ASA.
const PAUSE: Duration = Duration::from_secs(5);

pub struct Pass {
    pub folder: Folder,
    pub saved: Saved,
    /// Every season in the program's list. The newest may not have arrived.
    pub listed: &'static [Stage],
    pub asa: asa::Client,
    /// Without it, the pass says what it would publish.
    pub cloudflare: Option<Cloudflare>,
    /// Where to back up the records, if anywhere.
    pub github: Option<GitHub>,
    /// Keep asking until every stage has been loaded.
    pub until_loaded: bool,
    /// The program's fingerprint. A new one draws every page again.
    pub program: String,
}

impl Pass {
    /// Makes the pass. Returns what went wrong that the next pass will try again,
    /// if anything. An error stops the pass.
    pub fn run(
        &self,
        clock: fn() -> Result<Timestamp, String>,
        trace: &mut Trace,
    ) -> Result<Vec<String>, String> {
        let _lock = self.folder.lock()?;
        let mut catalog = self.look_for_next_season(clock, trace)?;
        let mut problems = self.sync(catalog, clock, trace)?;
        if self.until_loaded {
            // Only now is it known whether the season before is over.
            let later = self.look_for_next_season(clock, trace)?;
            if later != catalog {
                catalog = later;
                problems.extend(self.sync(catalog, clock, trace)?);
            }
        }
        trace.step("publisher.build", Problem::Other, |span| {
            self.build(catalog, span)
        })?;
        self.publish(clock, trace)?;
        problems.extend(self.back_up(clock()?, trace)?);
        Ok(problems)
    }

    /// Asks ASA for the season after the current one, if that is due. Returns the
    /// seasons there are now.
    fn look_for_next_season(
        &self,
        clock: fn() -> Result<Timestamp, String>,
        trace: &mut Trace,
    ) -> Result<Catalog, String> {
        let asked = next_season::ask(&self.folder, &self.asa, self.listed, clock()?)?;
        if let Some(asked) = asked {
            asked.log();
            trace.add(looked(&asked));
        }
        seasons::read(&self.folder, self.listed)
    }

    /// Asks ASA for what is due.
    fn sync(
        &self,
        catalog: Catalog,
        clock: fn() -> Result<Timestamp, String>,
        trace: &mut Trace,
    ) -> Result<Vec<String>, String> {
        let mut problems = Vec::new();
        let mut each = |report: &Report| {
            report.log();
            for check in &report.checks {
                trace.add(checked(check));
            }
            problems.extend_from_slice(&report.problems);
        };
        let (folder, asa) = (&self.folder, &self.asa);
        if self.until_loaded {
            let loading = sync::run_until_loaded(folder, asa, catalog, PAUSE, clock, &mut each)?;
            if loading != Loading::Done {
                let problem = "some stages aren't loaded; run it again later";
                eprintln!("sync: {problem}");
                problems.push(problem.into());
            }
        } else {
            each(&sync::run(folder, asa, catalog, clock()?)?);
        }
        Ok(problems)
    }

    fn build(&self, catalog: Catalog, span: &mut Span) -> Result<(), String> {
        let built = self.saved.build(&self.folder, catalog, &self.program)?;
        span.count("nwsl.publisher.build.page_count", built.drawn.len());
        span.count(
            "nwsl.publisher.build.changed_file_count",
            built.changed.len(),
        );
        if let Some(names) = names(&built.changed) {
            span.text("nwsl.publisher.build.changed_files", names);
        }
        println!(
            "build: {} pages drawn, {}",
            built.drawn.len(),
            describe(&built.changed)
        );
        Ok(())
    }

    fn publish(
        &self,
        clock: fn() -> Result<Timestamp, String>,
        trace: &mut Trace,
    ) -> Result<(), String> {
        let published = self.saved.published()?;
        // Not so if it went to another Worker, or the owner has put back an older
        // version since.
        let is_live = match &self.cloudflare {
            Some(cloudflare) => {
                let live = self.saved.live()?;
                live.is_some_and(|live| live.worker == cloudflare.worker())
            }
            None => published.is_some(),
        };
        let release = publish::next_release(&self.saved, is_live, clock()?)?;
        let unpublished = differences(published.as_ref().unwrap_or(&List::new()), &release.site);
        if unpublished.is_empty() && is_live {
            println!("publish: nothing to do");
            return Ok(());
        }
        let Some(cloudflare) = &self.cloudflare else {
            println!("publish: not asked to, {}", describe(&unpublished));
            return Ok(());
        };
        trace.step("publisher.publish", Problem::Upstream, |span| {
            span.text("nwsl.publisher.publish.worker", cloudflare.worker());
            span.count(
                "nwsl.publisher.publish.changed_file_count",
                unpublished.len(),
            );
            span.flag(
                "nwsl.publisher.publish.in_two_parts",
                release.first.is_some(),
            );
            let message = format!("{} files changed", unpublished.len());
            let published = cloudflare.publish(&self.saved, &release, &message)?;
            span.count(
                "nwsl.publisher.publish.uploaded_file_count",
                published.uploaded,
            );
            span.text("nwsl.publisher.publish.version", &published.version);
            println!(
                "publish: {} is live, {} files uploaded",
                published.version, published.uploaded
            );
            Ok(())
        })
    }

    /// Backs up the records, if that is due. The site is no worse for a failure, so it is
    /// a problem only once copies have failed for days.
    fn back_up(&self, now: Timestamp, trace: &mut Trace) -> Result<Option<String>, String> {
        let Some(github) = &self.github else {
            return Ok(None);
        };
        if backup::is_due(&self.folder, github, now)? {
            let copied = trace.step("publisher.backup", Problem::Upstream, |span| {
                let copied = backup::back_up(&self.folder, github, now)?;
                span.count("nwsl.publisher.backup.file_count", copied.files);
                if let Some(commit) = &copied.commit {
                    span.text("nwsl.publisher.backup.commit", commit);
                }
                Ok(copied)
            });
            match copied {
                Ok(copied) => {
                    let commit = copied.commit.map(|commit| format!("commit {commit}"));
                    let commit = commit.unwrap_or_else(|| "nothing changed".into());
                    println!("backup: {} files, {commit}", copied.files);
                }
                Err(error) => eprintln!("backup: {error}"),
            }
        }
        backup::problem(&self.folder, github, now)
    }
}

fn looked(asked: &Asked) -> Span {
    let mut span = Span::new("publisher.next_season", asked.started, asked.took);
    span.text("nwsl.season.name", asked.season);
    match &asked.found {
        Ok(found) => {
            span.count("nwsl.publisher.next_season.match_count", found.matches);
            span.text("nwsl.publisher.next_season.outcome", found.outcome.name());
        }
        Err(problem) => {
            let kind = if asked.answered {
                Problem::Invalid
            } else {
                Problem::Upstream
            };
            span.fail(kind, problem);
        }
    }
    span
}

fn checked(check: &Checked) -> Span {
    let mut span = Span::new("publisher.check", check.started, check.took);
    span.text("nwsl.season.name", check.stage.season);
    span.text("nwsl.stage", check.stage.asa_name());
    span.text("nwsl.publisher.check.subject", check.subject);
    span.count("nwsl.publisher.check.requested_match_count", check.asked);
    if let Some(changed) = check.changed {
        span.count("nwsl.publisher.check.changed_match_count", changed);
    }
    if !check.problems.is_empty() {
        let problem = if check.answered {
            Problem::Invalid
        } else {
            Problem::Upstream
        };
        span.fail(problem, check.problems.join("; "));
    }
    span
}

/// The addresses, unless there are none or too many to read.
fn names(addresses: &[String]) -> Option<String> {
    (1..=NAMED)
        .contains(&addresses.len())
        .then(|| addresses.join(", "))
}

fn describe(addresses: &[String]) -> String {
    let count = format!("{} files changed", addresses.len());
    match names(addresses) {
        Some(names) => format!("{count}: {names}"),
        None => count,
    }
}
