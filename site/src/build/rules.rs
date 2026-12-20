//! Headers and redirects, as the rules Cloudflare follows.
//!
//! They are two more files of the site, so a change to one is a change to
//! publish.

use std::fmt::Write;

use super::{Cache, File, Kind, NOT_FOUND, Site};

pub const HEADERS: &str = "/_headers";
pub const REDIRECTS: &str = "/_redirects";

/// Search engines are told to skip the site here.
const TEST_HOST: &str = "nwsl-static.jrduncans.com";

/// <https://developers.cloudflare.com/workers/platform/limits/#static-assets>
const MAX_HEADER_RULES: usize = 100;

const CACHE_CONTROL: &str = "Cache-Control";
const RESOURCE_POLICY: &str = "Cross-Origin-Resource-Policy";

/// What every file has, unless [`differences`] says otherwise.
const EVERYWHERE: [(&str, &str); 7] = [
    (CACHE_CONTROL, "public, max-age=0"),
    (
        "Content-Security-Policy",
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; style-src-attr 'unsafe-inline'; img-src 'self' https://american-soccer-analysis-headshots.s3.amazonaws.com; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'; worker-src 'self'",
    ),
    ("Cross-Origin-Opener-Policy", "same-origin"),
    (RESOURCE_POLICY, "same-origin"),
    ("Referrer-Policy", "strict-origin-when-cross-origin"),
    ("X-Content-Type-Options", "nosniff"),
    ("X-Frame-Options", "DENY"),
];

/// The headers that a file has its own value for.
fn differences(file: &File) -> Vec<(&'static str, &'static str)> {
    let cache = match file.cache {
        Cache::Check => None,
        Cache::Day => Some("public, max-age=86400"),
        Cache::Forever => Some("public, max-age=31536000, immutable"),
    };
    let shared = (file.kind == Kind::SharedPng).then_some("cross-origin");
    [(CACHE_CONTROL, cache), (RESOURCE_POLICY, shared)]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
}

/// Every header a file is served with, apart from its content type.
pub fn headers(file: &File) -> Vec<(&'static str, &'static str)> {
    let own = differences(file);
    EVERYWHERE
        .into_iter()
        .map(|(name, value)| {
            let own = own.iter().find(|(other, _)| *other == name);
            (name, own.map_or(value, |(_, own)| own))
        })
        .collect()
}

/// Cloudflare's rules for a site, as files.
pub fn files(site: &Site) -> Result<[(String, File); 2], String> {
    let file = |body: String| File {
        kind: Kind::Rules,
        cache: Cache::Check,
        body: body.into_bytes(),
    };
    Ok([
        (HEADERS.into(), file(header_rules(site)?)),
        (REDIRECTS.into(), file(redirect_rules(site))),
    ])
}

/// Files that last get a rule each, not one for their folder: Cloudflare applies
/// rules to missing files too, and a browser would keep "not found" for a year.
fn header_rules(site: &Site) -> Result<String, String> {
    let mut text = "/*".to_owned();
    for (name, value) in EVERYWHERE {
        let _ = write!(text, "\n  {name}: {value}");
    }
    let mut rules = 2;
    for (address, file) in &site.files {
        let differences = differences(file);
        if differences.is_empty() {
            continue;
        }
        if address == NOT_FOUND {
            return Err("no rule can match the page for unknown addresses".into());
        }
        rules += 1;
        let _ = write!(text, "\n\n{address}");
        // A header that two rules set gets both values, so take the first out.
        for (name, _) in &differences {
            let _ = write!(text, "\n  ! {name}");
        }
        for (name, value) in differences {
            let _ = write!(text, "\n  {name}: {value}");
        }
    }
    if rules > MAX_HEADER_RULES {
        return Err(format!(
            "there are {rules} header rules, and Cloudflare takes {MAX_HEADER_RULES}"
        ));
    }
    let _ = writeln!(text, "\n\nhttps://{TEST_HOST}/*\n  X-Robots-Tag: noindex");
    Ok(text)
}

/// An address with a slash after it needs a rule of its own.
fn redirect_rules(site: &Site) -> String {
    let mut text = String::new();
    for (from, to) in &site.redirects {
        let _ = writeln!(text, "{from} {to} 303");
        if from != "/" {
            let _ = writeln!(text, "{from}/ {to} 303");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> Site {
        let file = |kind, cache| File {
            kind,
            cache,
            body: Vec::new(),
        };
        Site {
            files: [
                ("/explore", file(Kind::Html, Cache::Check)),
                ("/static/share.1.png", file(Kind::SharedPng, Cache::Forever)),
                ("/favicon.ico", file(Kind::Icon, Cache::Day)),
            ]
            .map(|(address, file)| (address.to_owned(), file))
            .into(),
            redirects: [("/", "/explore"), ("/seasons", "/explore")]
                .map(|(from, to)| (from.to_owned(), to.to_owned()))
                .into(),
        }
    }

    #[test]
    fn only_files_that_differ_get_a_rule() {
        let rules = header_rules(&site()).unwrap();
        let (_, own) = rules.split_once("\n\n").unwrap();
        assert_eq!(
            own,
            "/favicon.ico
  ! Cache-Control
  Cache-Control: public, max-age=86400

/static/share.1.png
  ! Cache-Control
  ! Cross-Origin-Resource-Policy
  Cache-Control: public, max-age=31536000, immutable
  Cross-Origin-Resource-Policy: cross-origin

https://nwsl-static.jrduncans.com/*
  X-Robots-Tag: noindex
"
        );
    }

    #[test]
    fn too_many_rules_is_an_error() {
        let mut site = site();
        let icon = site.files["/favicon.ico"].clone();
        for n in 0..100 {
            site.files.insert(format!("/{n}.ico"), icon.clone());
        }
        assert!(header_rules(&site).unwrap_err().contains("104"));
    }

    #[test]
    fn redirects_work_with_a_slash_too() {
        assert_eq!(
            redirect_rules(&site()),
            "/ /explore 303\n/seasons /explore 303\n/seasons/ /explore 303\n"
        );
    }
}
