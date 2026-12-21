//! The `site` command. See README.md.

use std::fmt::Display;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::str::FromStr;
use std::time::Duration;
use std::{env, fs};

use jiff::Timestamp;
use nwsl_site::build::fingerprint;
use nwsl_site::build::saved::{List, Saved, differences};
use nwsl_site::evaluate::{self, Protocol};
use nwsl_site::publish::{self, Cloudflare};
use nwsl_site::records::Folder;
use nwsl_site::sync::{self, Loading};
use nwsl_site::{asa, catalog, check, disk, preview};

const USAGE: &str = "\
Usage:
  site run --records <folder> --site <folder> [--until-loaded]
           [--account <id> --worker <name> --credentials <file>]
      Make one pass: ask ASA for what is due, build what changed, and publish it.
      Without the last three options, say what would be published.
      With --until-loaded, keep asking until every stage has been loaded.
  site preview --records <folder> --port <port>
      Serve the site on a local address.
  site check --records <folder> <copy>
      List how the site differs from a copy that Go's `site save` made.
  site evaluate --records <folder> --json <file> --markdown <file>
           [--allow-incomplete] [--score-seasons <list> [--candidates <list>]]
           [--seasons <list>] [--development <list>] [--held-out <list>]
           [--incumbent <model>] [--iterations <n>] [--bootstrap-resamples <n>]
           [--bootstrap-seed <n>] [--generated-at <time>]
      Test the forecast models against past seasons, and write what it found. It
      refuses if a season's records aren't good enough, unless --allow-incomplete.
      A list is like 2017,2019.";

/// How many addresses to name before giving only a count.
const NAMED: usize = 10;

/// The wait between passes that load stages, to go easy on ASA.
const PAUSE: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    let mut arguments = env::args().skip(1);
    let command = arguments.next().unwrap_or_default();
    let result = Options::read(arguments).and_then(|options| match command.as_str() {
        "run" => run(options),
        "preview" => serve(options),
        "check" => compare(options),
        "evaluate" => evaluate(options),
        _ => Err(USAGE.into()),
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// One pass. It is false if something went wrong that the next pass will try
/// again.
fn run(mut options: Options) -> Result<bool, String> {
    let folder = Folder::new(options.required("--records")?);
    let saved = Saved::new(options.required("--site")?);
    let cloudflare = cloudflare(&mut options)?;
    let until_loaded = options.flag(UNTIL_LOADED);
    options.finish()?;

    let _lock = folder.lock()?;
    let synced = sync(&folder, until_loaded)?;

    let program = env::current_exe()
        .and_then(fs::read)
        .map_err(|error| format!("read this program: {error}"))?;
    let built = saved.build(&folder, catalog::STAGES, &fingerprint(&program))?;
    println!(
        "build: {} pages drawn, {}",
        built.drawn.len(),
        named(&built.changed)
    );

    let release = publish::next_release(&saved, clock()?)?;
    let published = saved.published()?;
    let unpublished = differences(published.as_ref().unwrap_or(&List::new()), &release.site);
    if unpublished.is_empty() && published.is_some() {
        println!("publish: nothing to do");
    } else if let Some(cloudflare) = cloudflare {
        let message = format!("{} files changed", unpublished.len());
        let published = cloudflare.publish(&saved, &release, &message)?;
        println!(
            "publish: {} is live, {} files uploaded",
            published.version, published.uploaded
        );
    } else {
        println!("publish: not asked to, {}", named(&unpublished));
    }
    Ok(synced)
}

/// Asks ASA for what is due. It is false if something went wrong.
fn sync(folder: &Folder, until_loaded: bool) -> Result<bool, String> {
    let asa = asa::Client::new(asa::URL);
    let mut good = true;
    let mut print = |report: &sync::Report| {
        for line in &report.done {
            println!("sync: {line}");
        }
        for problem in &report.problems {
            eprintln!("sync: {problem}");
        }
        if report.done.is_empty() && report.problems.is_empty() {
            println!("sync: nothing is due");
        }
        good &= report.problems.is_empty();
    };
    if until_loaded {
        let loading =
            sync::run_until_loaded(folder, &asa, catalog::STAGES, PAUSE, clock, &mut print)?;
        if loading != Loading::Done {
            eprintln!("sync: some stages aren't loaded; run it again later");
            good = false;
        }
    } else {
        print(&sync::run(folder, &asa, catalog::STAGES, clock()?)?);
    }
    Ok(good)
}

/// The time in whole seconds, which are plenty, and easier to read.
fn clock() -> Result<Timestamp, String> {
    Timestamp::from_second(Timestamp::now().as_second())
        .map_err(|error| format!("read the clock: {error}"))
}

fn cloudflare(options: &mut Options) -> Result<Option<Cloudflare>, String> {
    let given = ["--account", "--worker", "--credentials"].map(|name| options.optional(name));
    match given {
        [None, None, None] => Ok(None),
        [Some(account), Some(worker), Some(credentials)] => {
            let text = fs::read_to_string(&credentials)
                .map_err(|error| format!("read {credentials}: {error}"))?;
            let token = publish::token(&text)
                .ok_or_else(|| format!("{credentials} has no CLOUDFLARE_API_TOKEN line"))?;
            Ok(Some(Cloudflare::new(&account, &worker, token)))
        }
        _ => Err("publishing needs --account, --worker and --credentials".into()),
    }
}

fn serve(mut options: Options) -> Result<bool, String> {
    let folder = Folder::new(options.required("--records")?);
    let port = options.required("--port")?;
    let port = port
        .parse()
        .map_err(|_| format!("--port: {port:?} isn't a port"))?;
    options.finish()?;
    preview::serve(preview::build(&folder, catalog::STAGES)?, port)?;
    Ok(true)
}

/// It is false if the two differ.
fn compare(mut options: Options) -> Result<bool, String> {
    let folder = Folder::new(options.required("--records")?);
    let copy = PathBuf::from(options.rest("the copy to compare with")?);
    options.finish()?;
    let comparison = check::compare(&preview::build(&folder, catalog::STAGES)?, &copy)?;
    for line in &comparison.different {
        println!("{line}");
    }
    println!(
        "{} the same, and {} different",
        comparison.same,
        comparison.different.len()
    );
    Ok(comparison.different.is_empty())
}

fn evaluate(mut options: Options) -> Result<bool, String> {
    let folder = Folder::new(options.required("--records")?);
    let [json, markdown] = ["--json", "--markdown"].map(|name| options.required(name));
    let (json, markdown) = (PathBuf::from(json?), PathBuf::from(markdown?));
    let mut protocol = Protocol::default();
    for (name, seasons) in [
        ("--seasons", &mut protocol.seasons),
        ("--development", &mut protocol.development),
        ("--held-out", &mut protocol.held_out),
        ("--score-seasons", &mut protocol.score_seasons),
        ("--candidates", &mut protocol.candidates),
    ] {
        if let Some(text) = options.optional(name) {
            *seasons = evaluate::list(&text).map_err(|error| format!("{name}: {error}"))?;
        }
    }
    options.parse("--incumbent", &mut protocol.incumbent)?;
    options.parse("--iterations", &mut protocol.iterations)?;
    options.parse("--bootstrap-resamples", &mut protocol.bootstrap_resamples)?;
    options.parse("--bootstrap-seed", &mut protocol.bootstrap_seed)?;
    let mut generated_at = clock()?;
    options.parse("--generated-at", &mut generated_at)?;
    let allow_incomplete = options.flag(ALLOW_INCOMPLETE);
    options.finish()?;

    let stages = catalog::STAGES;
    let report = evaluate::evaluate(&folder, stages, &protocol, generated_at, git_commit())?;
    let problems = report.problems();
    if !problems.is_empty() && !allow_incomplete {
        return Err(format!(
            "evaluation data is incomplete ({}); load it with `site run --until-loaded` and retry, or use {ALLOW_INCOMPLETE} to write an incomplete diagnostic report",
            problems.join("; ")
        ));
    }
    disk::replace(&json, report.json().as_bytes())?;
    disk::replace(&markdown, report.markdown().as_bytes())?;
    println!(
        "Evaluated {} seasons; selected {}.\nWrote {} and {}.",
        report.seasons.len(),
        report.selected_model,
        json.display(),
        markdown.display()
    );
    Ok(true)
}

/// The commit that is checked out, if this runs in a repository.
fn git_commit() -> Option<String> {
    let output = Command::new("git").args(["rev-parse", "HEAD"]).output();
    let output = output.ok().filter(|output| output.status.success())?;
    Some(String::from_utf8(output.stdout).ok()?.trim().into())
}

fn named(addresses: &[String]) -> String {
    let mut text = format!("{} files changed", addresses.len());
    if (1..=NAMED).contains(&addresses.len()) {
        text = format!("{text}: {}", addresses.join(", "));
    }
    text
}

/// The options without a value.
const UNTIL_LOADED: &str = "--until-loaded";
const ALLOW_INCOMPLETE: &str = "--allow-incomplete";

/// The arguments after the command, as `--name value`, with others in order.
struct Options {
    flags: Vec<String>,
    named: Vec<(String, String)>,
    others: Vec<String>,
}

impl Options {
    fn read(mut arguments: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            flags: Vec::new(),
            named: Vec::new(),
            others: Vec::new(),
        };
        while let Some(argument) = arguments.next() {
            if [UNTIL_LOADED, ALLOW_INCOMPLETE].contains(&argument.as_str()) {
                options.flags.push(argument);
            } else if argument.starts_with("--") {
                let value = arguments
                    .next()
                    .ok_or_else(|| format!("{argument} needs a value"))?;
                options.named.push((argument, value));
            } else {
                options.others.push(argument);
            }
        }
        Ok(options)
    }

    fn flag(&mut self, name: &str) -> bool {
        let given = self.flags.iter().any(|flag| flag == name);
        self.flags.retain(|flag| flag != name);
        given
    }

    fn optional(&mut self, name: &str) -> Option<String> {
        let at = self.named.iter().position(|(given, _)| given == name)?;
        Some(self.named.remove(at).1)
    }

    /// Reads an option into `value`, or leaves that as it is.
    fn parse<T: FromStr<Err: Display>>(&mut self, name: &str, value: &mut T) -> Result<(), String> {
        if let Some(text) = self.optional(name) {
            *value = text
                .parse()
                .map_err(|error| format!("{name}: {text:?}: {error}"))?;
        }
        Ok(())
    }

    fn required(&mut self, name: &str) -> Result<String, String> {
        self.optional(name)
            .ok_or_else(|| format!("{name} is needed\n\n{USAGE}"))
    }

    fn rest(&mut self, what: &str) -> Result<String, String> {
        if self.others.is_empty() {
            return Err(format!("{what} is needed\n\n{USAGE}"));
        }
        Ok(self.others.remove(0))
    }

    fn finish(self) -> Result<(), String> {
        let unknown = self.named.into_iter().map(|(name, _)| name);
        match unknown.chain(self.flags).chain(self.others).next() {
            Some(unknown) => Err(format!("{unknown:?} isn't expected\n\n{USAGE}")),
            None => Ok(()),
        }
    }
}
