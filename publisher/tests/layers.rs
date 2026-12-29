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
const BUILD: [&str; 45] = [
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
    "share",
    "simple_table",
    "menu",
    "layout",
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

/// What a file names directly under `root`, such as `crate`, whether in a path or in a
/// braced list. Comments don't count, since they can link to any part.
fn names_under(root: &str, text: &str) -> BTreeSet<String> {
    let code: String = text
        .lines()
        .map(|line| match line.find("//") {
            // An address in a string isn't a comment.
            Some(at) if !line[..at].ends_with(':') => &line[..at],
            _ => line,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let name = |text: &str| -> String {
        text.trim_start()
            .chars()
            .take_while(|letter| letter.is_alphanumeric() || *letter == '_')
            .collect()
    };
    let mut names = BTreeSet::new();
    for (at, found) in code.match_indices(&format!("{root}::")) {
        let whole = !code[..at].ends_with(|letter: char| letter.is_alphanumeric() || letter == '_');
        if !whole {
            continue;
        }
        let after = code[at + found.len()..].trim_start();
        let Some(list) = after.strip_prefix('{') else {
            names.insert(name(after));
            continue;
        };
        let mut depth = 0;
        let mut item = 0;
        for (at, letter) in list.char_indices() {
            match letter {
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                ',' | '}' if depth == 0 => {
                    names.insert(name(&list[item..at]));
                    item = at + 1;
                    if letter == '}' {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    names.remove("");
    names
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
fn names_are_found_however_they_are_written() {
    let found = |root, text| names_under(root, text).into_iter().collect::<Vec<_>>();
    assert_eq!(found("crate", "use crate::saved::Saved;"), ["saved"]);
    assert_eq!(found("crate", "use crate::saved;"), ["saved"]);
    assert_eq!(found("crate", "use crate::saved as kept;"), ["saved"]);
    assert_eq!(
        found("crate", "    let a = crate::saved::open();"),
        ["saved"]
    );
    assert_eq!(
        found(
            "crate",
            "use crate::{\n    build::{File, page::Page},\n    saved,\n};"
        ),
        ["build", "saved"]
    );
    assert_eq!(found("super", "use super::saved;"), ["saved"]);
    assert_eq!(
        found(
            "crate",
            "/// See [`crate::saved`].\nrun(); // or crate::saved"
        ),
        [""; 0]
    );
    assert_eq!(
        found("crate", "get(\"https://a.test\", crate::saved::NAME)"),
        ["saved"]
    );
    assert_eq!(found("crate", "use other_crate::saved;"), [""; 0]);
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
            let mut names = names_under("crate", &text);
            // The parts are also one step up from a part's own file, except in its tests.
            if file.parent() == Some(&folder) {
                let own = text.split("\nmod tests").next().unwrap();
                names.extend(names_under("super", own));
            }
            for later in PARTS[at + 1..].concat() {
                assert!(!names.contains(later), "{} uses {later}", file.display());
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
            // A module's tests can use any other.
            let own = text.split("\nmod tests").next().unwrap();
            let depth = file.strip_prefix(&folder).unwrap().components().count();
            let mut names = names_under("crate::build", own);
            names.extend(names_under(&vec!["super"; depth].join("::"), own));
            for later in &BUILD[at + 1..] {
                assert!(!names.contains(*later), "{} uses {later}", file.display());
            }
        }
    }
}
