//! Keeps each part of the publisher free of the parts that use it.

use std::fs;
use std::path::{Path, PathBuf};

/// Every part, each after all that it uses. Those in one list use each other: a record's
/// shots tell its goals.
const PARTS: [&[&str]; 15] = [
    &["hash"],
    &["disk"],
    &["catalog"],
    &["records", "goals"],
    &["seasons"],
    &["venues"],
    &["asa"],
    &["build"],
    &["saved"],
    &["publish"],
    &["sync"],
    &["evaluate"],
    &["preview"],
    &["telemetry"],
    &["pass"],
];

fn sources(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.into()];
    }
    let Ok(entries) = fs::read_dir(path) else {
        return vec![];
    };
    entries
        .flat_map(|entry| sources(&entry.unwrap().path()))
        .collect()
}

#[test]
fn each_part_uses_only_the_parts_before_it() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let library = fs::read_to_string(folder.join("lib.rs")).unwrap();
    let mut listed: Vec<_> = library
        .lines()
        .filter_map(|line| line.strip_prefix("pub mod ")?.strip_suffix(';'))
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
            // Comments can link to any part.
            let code = text
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"));
            for line in code {
                for later in PARTS[at + 1..].concat() {
                    let uses = line.contains(&format!("crate::{later}::"))
                        || line.contains(&format!("crate::{later};"));
                    assert!(!uses, "{} uses {later}: {line}", file.display());
                }
            }
        }
    }
}
