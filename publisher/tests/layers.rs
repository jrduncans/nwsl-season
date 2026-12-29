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
    let mut listed: Vec<_> = library
        .lines()
        .filter_map(|line| line.split_once("mod ")?.1.strip_suffix(';'))
        .collect();
    listed.sort_unstable();
    let mut parts = PARTS.concat();
    parts.sort_unstable();
    assert_eq!(listed, parts, "PARTS lists every part in lib.rs");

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
