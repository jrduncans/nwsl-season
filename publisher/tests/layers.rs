//! Keeps each part of the publisher free of the parts that use it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Every part, each after all that it uses. Those in one list use each other: a record's
/// shots tell its goals.
const PARTS: [&[&str]; 15] = [
    &["hash"],
    &["telemetry"],
    &["disk"],
    &["catalog"],
    &["records", "goals"],
    &["seasons"],
    &["venues"],
    &["asa"],
    &["sync"],
    &["build"],
    &["saved"],
    &["publish"],
    &["evaluate"],
    &["preview"],
    &["pass"],
];

/// The modules of `build`, each after all that it uses. What `build.rs` shares with them,
/// such as `Input`, isn't checked.
const BUILD: [&str; 46] = [
    // What the pages are made from.
    "numbers",
    "explore_paths",
    "page",
    "postponed",
    "snapshot",
    "statics",
    "table",
    "stage",
    "timing",
    "clinching",
    "clinching_scenarios",
    "clinching_words",
    "playoff_places",
    "forecasts",
    "baseline",
    "input",
    "team_chances",
    "clinching_data",
    "bracket",
    "timeline",
    "simple_table",
    "menu",
    "layout",
    "share",
    // The pages.
    "match_list",
    "bracket_page",
    "cup_standings",
    "race",
    "schedule_difficulty",
    "standings",
    "team_page",
    "forecast_lab",
    "early_forecast",
    "playoffs_lab",
    "evaluation",
    "clinching_team_page",
    "clinching_outlook",
    "clinching_page",
    "explore",
    "highs_lows",
    "match_page",
    "home",
    // Lists of the pages.
    "sitemap",
    "about",
    "redirects",
    "rules",
];

/// The Rust files at a path.
fn sources(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        let rust = path.extension().is_some_and(|kind| kind == "rs");
        return rust.then(|| path.into()).into_iter().collect();
    }
    let Ok(entries) = fs::read_dir(path) else {
        return vec![];
    };
    entries
        .flat_map(|entry| sources(&entry.unwrap().path()))
        .collect()
}

/// Reads one path, or a braced list of them, and gives the text after it.
fn read_path<'a>(text: &'a str, before: &[&'a str], paths: &mut Vec<Vec<&'a str>>) -> &'a str {
    let text = text.trim_start();
    if let Some(mut rest) = text.strip_prefix('{') {
        loop {
            rest = read_path(rest, before, paths);
            // What's left of an item is at most its other name: `as kept`.
            let Some(end) = rest.find([',', '}']) else {
                return "";
            };
            let last = rest[end..].starts_with('}');
            rest = &rest[end + 1..];
            if last {
                return rest;
            }
        }
    }
    let end = text
        .find(|letter: char| !letter.is_alphanumeric() && letter != '_')
        .unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    let mut path = before.to_vec();
    if !name.is_empty() {
        path.push(name);
        if let Some(rest) = rest.strip_prefix("::") {
            return read_path(rest, &path, paths);
        }
    }
    paths.push(path);
    rest
}

/// The paths in a module's code that start at `crate` or `super`, each from the top of the
/// crate. Comments don't count, since they can link to any part.
fn paths(module: &[&str], text: &str) -> BTreeSet<String> {
    let code: String = text
        .lines()
        .map(|line| match line.find("//") {
            // An address in a string isn't a comment.
            Some(at) if !line[..at].ends_with(':') => &line[..at],
            _ => line,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut found = vec![];
    let mut rest = &code[..];
    while let Some(at) = ["crate::", "super::"]
        .iter()
        .filter_map(|root| rest.find(root))
        .min()
    {
        let start = !rest[..at].ends_with(|letter: char| letter.is_alphanumeric() || letter == '_');
        rest = if start {
            read_path(&rest[at..], &[], &mut found)
        } else {
            &rest[at + "crate::".len()..]
        };
    }
    let from_top = |path: Vec<&str>| {
        let mut full = module.to_vec();
        for name in path {
            match name {
                "crate" => full.clear(),
                "super" => drop(full.pop()),
                "self" => {}
                name => full.push(name),
            }
        }
        full.join("::")
    };
    let full = found.into_iter().map(from_top);
    full.filter(|path| !path.is_empty()).collect()
}

/// Whether any of the paths is a module or something in it.
fn uses(paths: &BTreeSet<String>, module: &str) -> bool {
    paths.iter().any(|path| {
        path.strip_prefix(module)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
    })
}

/// A file's code, and the tests inside it.
fn code_and_tests(text: &str) -> (String, String) {
    let mut inside = false;
    let mut code = String::new();
    let mut tests = String::new();
    for line in text.lines() {
        inside |= line.ends_with("mod tests {") && !line.starts_with([' ', '/']);
        let part = if inside { &mut tests } else { &mut code };
        part.push_str(line);
        part.push('\n');
        inside &= line != "}";
    }
    (code, tests)
}

/// The names of a file's module and those it is in, from the top of the crate.
fn module_of<'a>(source: &Path, file: &'a Path) -> Vec<&'a str> {
    let path = file.strip_prefix(source).unwrap();
    path.iter()
        .map(|name| name.to_str().unwrap().trim_end_matches(".rs"))
        .collect()
}

/// The modules that a file declares, in order of name.
fn modules(text: &str) -> Vec<&str> {
    let lines = text.lines().filter(|line| !line.starts_with("//"));
    let mut names: Vec<_> = lines
        .filter_map(|line| line.split_once("mod ")?.1.strip_suffix(';'))
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn paths_are_found_however_they_are_written() {
    let found = |text| {
        paths(&["build", "home"], text)
            .into_iter()
            .collect::<Vec<_>>()
    };
    assert_eq!(found("use crate::saved::Saved;"), ["saved::Saved"]);
    assert_eq!(found("use crate::saved as kept;"), ["saved"]);
    assert_eq!(found("    let a = crate::saved::open();"), ["saved::open"]);
    assert_eq!(
        found("use crate::{\n    build::{File, page::Page},\n    saved as kept,\n};"),
        ["build::File", "build::page::Page", "saved"]
    );
    assert_eq!(
        found("use crate::{{build::{self, race}, saved}};"),
        ["build", "build::race", "saved"]
    );
    assert_eq!(found("use super::race;"), ["build::race"]);
    assert_eq!(found("use super::race::*;"), ["build::race"]);
    assert_eq!(found("use super::super::saved;"), ["saved"]);
    assert_eq!(found("use super::super::build::race;"), ["build::race"]);
    assert_eq!(
        found("use super::{race::History, super::saved};"),
        ["build::race::History", "saved"]
    );
    assert_eq!(
        found("/// See [`crate::saved`].\nrun(); // or crate::saved"),
        [""; 0]
    );
    assert_eq!(
        found("get(\"https://a.test\", crate::saved::NAME)"),
        ["saved::NAME"]
    );
    assert_eq!(found("use other_crate::saved;"), [""; 0]);
}

#[test]
fn tests_are_told_from_the_code_around_them() {
    let (code, tests) = code_and_tests("a();\npub mod tests {\n    b();\n}\nc();\n");
    assert_eq!(code, "a();\nc();\n");
    assert_eq!(tests, "pub mod tests {\n    b();\n}\n");
}

#[test]
fn each_part_uses_only_the_parts_before_it() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let library = fs::read_to_string(folder.join("lib.rs")).unwrap();
    let mut parts = PARTS.concat();
    parts.sort_unstable();
    assert_eq!(modules(&library), parts, "PARTS lists every part in lib.rs");

    for (at, parts) in PARTS.iter().enumerate() {
        let files = parts.iter().flat_map(|part| {
            let mut files = sources(&folder.join(format!("{part}.rs")));
            assert_eq!(files.len(), 1, "{part} has a file");
            files.extend(sources(&folder.join(part)));
            files
        });
        for file in files {
            let text = fs::read_to_string(&file).unwrap();
            let module = module_of(&folder, &file);
            let (code, tests) = code_and_tests(&text);
            let mut used = paths(&module, &code);
            used.extend(paths(&[&module[..], &["tests"]].concat(), &tests));
            for later in PARTS[at + 1..].concat() {
                assert!(!uses(&used, later), "{} uses {later}", file.display());
            }
        }
    }
}

#[test]
fn each_module_of_build_uses_only_those_before_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let build = fs::read_to_string(source.join("build.rs")).unwrap();
    let mut listed = BUILD;
    listed.sort_unstable();
    assert_eq!(modules(&build), listed, "BUILD lists every module");

    let folder = source.join("build");
    for (at, module) in BUILD.iter().enumerate() {
        let mut files = sources(&folder.join(format!("{module}.rs")));
        assert_eq!(files.len(), 1, "{module} has a file");
        files.extend(sources(&folder.join(module)));
        for file in files {
            let text = fs::read_to_string(&file).unwrap();
            let module = module_of(&source, &file);
            // A module's tests can use any other.
            if module.ends_with(&["tests"]) {
                continue;
            }
            let used = paths(&module, &code_and_tests(&text).0);
            for later in &BUILD[at + 1..] {
                let later = format!("build::{later}");
                assert!(!uses(&used, &later), "{} uses {later}", file.display());
            }
        }
    }
}
