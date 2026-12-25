//! The `nwsl-publisher` command. See README.md.

use std::fmt::Display;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::str::FromStr;
use std::{env, fs};

use jiff::Timestamp;
use nwsl_publisher::backup::GitHub;
use nwsl_publisher::build::fingerprint;
use nwsl_publisher::build::saved::Saved;
use nwsl_publisher::catalog::Catalog;
use nwsl_publisher::evaluate::{self, Protocol};
use nwsl_publisher::pass::Pass;
use nwsl_publisher::preview::Syncing;
use nwsl_publisher::publish::Cloudflare;
use nwsl_publisher::records::Folder;
use nwsl_publisher::telemetry::{Honeycomb, Trace};
use nwsl_publisher::{asa, catalog, disk, preview, seasons};

const USAGE: &str = "\
Usage:
  nwsl-publisher run --records <folder> --site <folder> [--until-loaded]
           [--account <id> --worker <name> --credentials <file>]
           [--honeycomb <file>] [--backup-to <owner/name> --backup-key <file>]
      Make one pass: ask ASA for what is due, build what changed, and publish it.
      Without the options for Cloudflare, say what would be published.
      With --honeycomb, a file with a HONEYCOMB_API_KEY line, report the pass there.
      With --backup-to, copy the records to that private GitHub repository once a week,
      if the file has a GITHUB_BACKUP_TOKEN line.
      With --until-loaded, keep asking until every stage has been loaded.
  nwsl-publisher preview --records <folder> --port <port> [--sync | --snapshot <name>]
      Serve the site on a local address. With --sync, ask ASA for what is due, at the
      start and then every hour. With --snapshot, take the current season back to the
      end of a matchday, such as md25, or to the start of the playoffs.
  nwsl-publisher evaluate --records <folder> --json <file> --markdown <file>
           [--allow-incomplete]
           [--score-seasons <list> [--candidates <list> [--only-candidates]]
           [--only-matches]]
           [--seasons <list>] [--development <list>] [--held-out <list>]
           [--incumbent <model>] [--iterations <n>] [--bootstrap-resamples <n>]
           [--bootstrap-seed <n>] [--generated-at <time>]
      Test the forecast models against past seasons, and write what it found. It
      refuses if a season's records aren't good enough, unless --allow-incomplete.
      A list is like 2017,2019. For trying a model quickly, --only-candidates leaves
      out the others except the incumbent, and --only-matches scores only the
      forecasts of matches, not of final tables.";

/// The commit this was built from, if the build was told.
const VERSION: Option<&str> = option_env!("NWSL_PUBLISHER_VERSION");

fn main() -> ExitCode {
    let mut arguments = env::args().skip(1);
    let command = arguments.next().unwrap_or_default();
    let result = Options::read(arguments).and_then(|options| match command.as_str() {
        "run" => run(options),
        "preview" => serve(options),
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
    let honeycomb = options.optional("--honeycomb");
    let honeycomb = honeycomb.map(|file| disk::key(&file, "HONEYCOMB_API_KEY"));
    let honeycomb = honeycomb.transpose()?.map(|key| Honeycomb::new(&key));
    let github = github(&mut options)?;
    let until_loaded = options.flag(UNTIL_LOADED);
    options.finish()?;

    let program = env::current_exe()
        .and_then(fs::read)
        .map_err(|error| format!("read this program: {error}"))?;
    let pass = Pass {
        folder,
        saved,
        listed: catalog::STAGES,
        asa: asa::Client::new(asa::URL),
        cloudflare,
        github,
        until_loaded,
        program: fingerprint(&program),
    };
    let version = VERSION.unwrap_or(&pass.program);
    println!("pass: {}, version {version}", clock()?);
    let mut trace = Trace::start(version);
    let result = pass.run(clock, &mut trace);
    if let Some(honeycomb) = honeycomb {
        let error = match &result {
            Ok(problems) if problems.is_empty() => None,
            Ok(problems) => Some(problems.join("; ")),
            Err(error) => Some(error.clone()),
        };
        // The site is no worse for it, so the pass hasn't failed.
        if let Err(problem) = honeycomb.send(trace, error.as_deref()) {
            eprintln!("report: {problem}");
        }
    }
    Ok(result?.is_empty())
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
            let token = disk::key(&credentials, "CLOUDFLARE_API_TOKEN")?;
            Ok(Some(Cloudflare::new(&account, &worker, &token)))
        }
        _ => Err("publishing needs --account, --worker and --credentials".into()),
    }
}

/// Without its token, nothing is backed up, and the rest of the pass goes on. So the job
/// can be deployed before there is one.
fn github(options: &mut Options) -> Result<Option<GitHub>, String> {
    let given = ["--backup-to", "--backup-key"].map(|name| options.optional(name));
    match given {
        [None, None] => Ok(None),
        [Some(repository), Some(file)] => {
            let token = disk::optional_key(&file, "GITHUB_BACKUP_TOKEN")?;
            if token.is_none() {
                println!("backup: off, because the keys have no GITHUB_BACKUP_TOKEN");
            }
            Ok(token.map(|token| GitHub::new(&repository, &token)))
        }
        _ => Err("a backup needs --backup-to and --backup-key".into()),
    }
}

fn serve(mut options: Options) -> Result<bool, String> {
    let folder = Folder::new(options.required("--records")?);
    let port = options.required("--port")?;
    let port = port
        .parse()
        .map_err(|_| format!("--port: {port:?} isn't a port"))?;
    let snapshot = options.optional("--snapshot");
    let snapshot = snapshot.map(|name| name.parse()).transpose()?;
    let sync = options.flag(SYNC);
    options.finish()?;
    let listed = catalog::STAGES;
    match (snapshot, sync) {
        (Some(_), true) => return Err(format!("a snapshot can't use {SYNC}")),
        (Some(snapshot), false) => {
            preview::serve(
                preview::build_snapshot(&folder, seasons::read(&folder, listed)?, snapshot)?,
                port,
            )?;
        }
        (None, true) => {
            let syncing = Syncing::new(folder, listed, asa::Client::new(asa::URL))?;
            preview::serve_and_sync(syncing, clock, port)?;
        }
        (None, false) => preview::serve(
            preview::build(&folder, seasons::read(&folder, listed)?)?,
            port,
        )?,
    }
    Ok(true)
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
    protocol.only_candidates = options.flag(ONLY_CANDIDATES);
    protocol.only_matches = options.flag(ONLY_MATCHES);
    options.finish()?;

    let catalog = Catalog::new(catalog::STAGES);
    let report = evaluate::evaluate(&folder, catalog, &protocol, generated_at, git_commit())?;
    let problems = report.problems();
    if !problems.is_empty() && !allow_incomplete {
        return Err(format!(
            "evaluation data is incomplete ({}); load it with `nwsl-publisher run --until-loaded` and retry, or use {ALLOW_INCOMPLETE} to write an incomplete diagnostic report",
            problems.join("; ")
        ));
    }
    disk::replace(&json, report.json().as_bytes())?;
    disk::replace(&markdown, report.markdown().as_bytes())?;
    if !protocol.score_seasons.is_empty() {
        println!("{}", report.differences());
    }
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

/// The options without a value.
const UNTIL_LOADED: &str = "--until-loaded";
const ALLOW_INCOMPLETE: &str = "--allow-incomplete";
const ONLY_CANDIDATES: &str = "--only-candidates";
const ONLY_MATCHES: &str = "--only-matches";
const SYNC: &str = "--sync";

const FLAGS: [&str; 5] = [
    UNTIL_LOADED,
    ALLOW_INCOMPLETE,
    ONLY_CANDIDATES,
    ONLY_MATCHES,
    SYNC,
];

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
            if FLAGS.contains(&argument.as_str()) {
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

    fn finish(self) -> Result<(), String> {
        let unknown = self.named.into_iter().map(|(name, _)| name);
        match unknown.chain(self.flags).chain(self.others).next() {
            Some(unknown) => Err(format!("{unknown:?} isn't expected\n\n{USAGE}")),
            None => Ok(()),
        }
    }
}
