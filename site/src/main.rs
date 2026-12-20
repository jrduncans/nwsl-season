//! The `site` command. See README.md.

use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs};

use jiff::Timestamp;
use nwsl_site::build::fingerprint;
use nwsl_site::build::saved::{List, Saved, differences};
use nwsl_site::publish::{self, Cloudflare};
use nwsl_site::records::Folder;
use nwsl_site::{asa, check, preview, sync};

const USAGE: &str = "\
Usage:
  site run --records <folder> --site <folder>
           [--account <id> --worker <name> --credentials <file>]
      Make one pass: ask ASA for what is due, build what changed, and publish it.
      Without the last three options, say what would be published.
  site preview --records <folder> --port <port>
      Serve the site on a local address.
  site check --records <folder> <copy>
      List how the site differs from a copy that Go's `site save` made.";

/// How many addresses to name before giving only a count.
const NAMED: usize = 10;

fn main() -> ExitCode {
    let mut arguments = env::args().skip(1);
    let command = arguments.next().unwrap_or_default();
    let result = Options::read(arguments).and_then(|options| match command.as_str() {
        "run" => run(options),
        "preview" => serve(options),
        "check" => compare(options),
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
    options.finish()?;

    let _lock = folder.lock()?;
    // Whole seconds are plenty, and easier to read.
    let now = Timestamp::from_second(Timestamp::now().as_second())
        .map_err(|error| format!("read the clock: {error}"))?;
    let synced = sync::run(&folder, &asa::Client::new(asa::URL), now)?;
    for line in &synced.done {
        println!("sync: {line}");
    }
    for problem in &synced.problems {
        eprintln!("sync: {problem}");
    }
    if synced.done.is_empty() && synced.problems.is_empty() {
        println!("sync: nothing is due");
    }

    let program = env::current_exe()
        .and_then(fs::read)
        .map_err(|error| format!("read this program: {error}"))?;
    let built = saved.build(&folder, &fingerprint(&program))?;
    let what = if built.pages { "pages" } else { "check times" };
    println!("build: {what}, {}", named(&built.changed));

    let list = saved.built()?.unwrap_or_default();
    let published = saved.published()?;
    let unpublished = differences(published.as_ref().unwrap_or(&List::new()), &list);
    if unpublished.is_empty() && published.is_some() {
        println!("publish: nothing to do");
    } else if let Some(cloudflare) = cloudflare {
        let message = format!("{} files changed", unpublished.len());
        let published = cloudflare.publish(&saved, &message)?;
        println!(
            "publish: {} is live, {} files uploaded",
            published.version, published.uploaded
        );
    } else {
        println!("publish: not asked to, {}", named(&unpublished));
    }
    Ok(synced.problems.is_empty())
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
    preview::serve(preview::build(&folder)?, port)?;
    Ok(true)
}

/// It is false if the two differ.
fn compare(mut options: Options) -> Result<bool, String> {
    let folder = Folder::new(options.required("--records")?);
    let copy = PathBuf::from(options.rest("the copy to compare with")?);
    options.finish()?;
    let comparison = check::compare(&preview::build(&folder)?, &copy)?;
    for line in &comparison.different {
        println!("{line}");
    }
    println!(
        "{} the same, {} different, and {} only there",
        comparison.same,
        comparison.different.len(),
        comparison.missing.len()
    );
    Ok(comparison.different.is_empty())
}

fn named(addresses: &[String]) -> String {
    let mut text = format!("{} files changed", addresses.len());
    if (1..=NAMED).contains(&addresses.len()) {
        text = format!("{text}: {}", addresses.join(", "));
    }
    text
}

/// The arguments after the command, as `--name value`, with others in order.
struct Options {
    named: Vec<(String, String)>,
    others: Vec<String>,
}

impl Options {
    fn read(mut arguments: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            named: Vec::new(),
            others: Vec::new(),
        };
        while let Some(argument) = arguments.next() {
            if argument.starts_with("--") {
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

    fn optional(&mut self, name: &str) -> Option<String> {
        let at = self.named.iter().position(|(given, _)| given == name)?;
        Some(self.named.remove(at).1)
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
        match unknown.chain(self.others).next() {
            Some(unknown) => Err(format!("{unknown:?} isn't expected\n\n{USAGE}")),
            None => Ok(()),
        }
    }
}
