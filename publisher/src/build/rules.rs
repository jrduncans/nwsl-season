//! Headers and redirects, as the rules Cloudflare follows.
//!
//! They are two more files of the site, so a change to one is a change to
//! publish.

use std::collections::BTreeMap;
use std::fmt::Write;

use super::redirects::{Redirects, covers};
use super::{Cache, File, Kind, share};

pub const HEADERS: &str = "/_headers";
pub const REDIRECTS: &str = "/_redirects";

/// <https://developers.cloudflare.com/workers/platform/limits/#static-assets>
const MAX_HEADER_RULES: usize = 100;
const MAX_REDIRECTS: usize = 2_000;
const MAX_WILDCARD_REDIRECTS: usize = 100;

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

/// The headers that a file of this kind has its own value for.
fn differences(kind: Kind, cache: Cache) -> Vec<(&'static str, &'static str)> {
    let cache = match cache {
        Cache::Check => None,
        Cache::Day => Some("public, max-age=86400"),
        Cache::Forever => Some("public, max-age=31536000, immutable"),
    };
    let shared = (kind == Kind::SharedPng).then_some("cross-origin");
    [(CACHE_CONTROL, cache), (RESOURCE_POLICY, shared)]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
}

/// Every header a file is served with, apart from its content type.
pub fn headers(file: &File) -> Vec<(&'static str, &'static str)> {
    let own = differences(file.kind, file.cache);
    EVERYWHERE
        .into_iter()
        .map(|(name, value)| {
            let own = own.iter().find(|(other, _)| *other == name);
            (name, own.map_or(value, |(_, own)| own))
        })
        .collect()
}

/// Cloudflare's rules for a site, as files, from the kind of file at each address.
pub fn files(
    files: &BTreeMap<String, (Kind, Cache)>,
    redirects: &Redirects,
) -> Result<[(String, File); 2], String> {
    let addresses: Vec<_> = files.keys().collect();
    let file = |body: String| File {
        kind: Kind::Text,
        cache: Cache::Check,
        body: body.into_bytes(),
    };
    Ok([
        (HEADERS.into(), file(header_rules(files)?)),
        (
            REDIRECTS.into(),
            file(redirect_rules(redirects, &addresses)?),
        ),
    ])
}

/// Files that last get a rule each, not one for their folder: Cloudflare applies
/// rules to missing files too, and a browser would keep "not found" for a year. The
/// images of link previews are too many for that. They share a rule, which only says
/// that other sites may show them.
fn header_rules(files: &BTreeMap<String, (Kind, Cache)>) -> Result<String, String> {
    let mut text = "/*".to_owned();
    for (name, value) in EVERYWHERE {
        let _ = write!(text, "\n  {name}: {value}");
    }
    let mut rules = 1;
    let mut has_folder = false;
    for (address, (kind, cache)) in files {
        let differences = differences(*kind, *cache);
        if differences.is_empty() {
            continue;
        }
        let mut address = address.clone();
        if address.starts_with(share::FOLDER) {
            address = format!("{}*", share::FOLDER);
            if *cache != Cache::Check {
                return Err(format!("a rule for {address} can't make files last"));
            }
            if has_folder {
                continue;
            }
            has_folder = true;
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
    text.push('\n');
    Ok(text)
}

/// Cloudflare follows the first rule that matches, so exact ones go before
/// wildcards. An address with a slash after it needs a rule of its own. Its own `*`
/// would take in every address below, so a wildcard is a placeholder, which stops
/// at a slash:
/// <https://developers.cloudflare.com/workers/static-assets/redirects/>
fn redirect_rules(redirects: &Redirects, addresses: &[&String]) -> Result<String, String> {
    // It follows a redirect even where there is a file.
    for from in redirects.keys() {
        if let Some(hidden) = addresses.iter().find(|a| **a == from || covers(from, a)) {
            return Err(format!("the redirect from {from} would hide {hidden}"));
        }
    }
    let (mut exact, mut wildcards) = (Vec::new(), Vec::new());
    for (from, redirect) in redirects {
        let rule = |from: &str| format!("{from} {} {}\n", redirect.to, redirect.status.code());
        if let Some(folder) = from.strip_suffix('*') {
            wildcards.push(rule(&format!("{folder}:name")));
            wildcards.push(rule(&format!("{folder}:name/")));
            continue;
        }
        exact.push(rule(from));
        if from != "/" {
            exact.push(rule(&format!("{from}/")));
        }
    }
    if exact.len() > MAX_REDIRECTS || wildcards.len() > MAX_WILDCARD_REDIRECTS {
        return Err(format!(
            "there are {} exact redirects and {} wildcards, and Cloudflare takes {MAX_REDIRECTS} and {MAX_WILDCARD_REDIRECTS}",
            exact.len(),
            wildcards.len()
        ));
    }
    exact.append(&mut wildcards);
    Ok(exact.concat())
}

#[cfg(test)]
mod tests {
    use super::super::redirects::{Redirect, Status};
    use super::*;

    fn files() -> BTreeMap<String, (Kind, Cache)> {
        let file = |kind, cache| (kind, cache);
        [
            ("/last-fetched.json", file(Kind::Json, Cache::Check)),
            ("/static/share.1.png", file(Kind::SharedPng, Cache::Forever)),
            ("/favicon.ico", file(Kind::Icon, Cache::Day)),
        ]
        .map(|(address, file)| (address.to_owned(), file))
        .into()
    }

    #[test]
    fn only_files_that_differ_get_a_rule() {
        let rules = header_rules(&files()).unwrap();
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
"
        );
    }

    #[test]
    fn versioned_data_is_cached_for_good() {
        let mut files = files();
        let data = "/explore/data/shared.0123456789ab.json";
        files.insert(data.into(), (Kind::Json, Cache::Forever));
        let rules = header_rules(&files).unwrap();
        assert!(rules.contains(&format!(
            "{data}\n  ! Cache-Control\n  Cache-Control: public, max-age=31536000, immutable\n"
        )));
    }

    #[test]
    fn link_previews_share_a_rule() {
        let mut files = files();
        for n in 0..200 {
            let address = format!("/share/seasons/2026/teams/{n}.0123456789ab.png");
            files.insert(address, (Kind::SharedPng, Cache::Check));
        }
        let rules = header_rules(&files).unwrap();
        let rule = "\n\n/share/*
  ! Cross-Origin-Resource-Policy
  Cross-Origin-Resource-Policy: cross-origin
\n/static/";
        assert_eq!(rules.matches("/share/").count(), 1);
        assert!(rules.contains(rule), "{rules}");
    }

    #[test]
    fn too_many_rules_is_an_error() {
        let mut files = files();
        let icon = files["/favicon.ico"];
        for n in 0..100 {
            files.insert(format!("/{n}.ico"), icon);
        }
        assert!(header_rules(&files).unwrap_err().contains("103"));
    }

    fn redirects() -> Redirects {
        [
            ("/", "/explore", Status::SeeOther),
            ("/tools/*", "/explore", Status::Temporary),
            ("/tools/old", "/community", Status::SeeOther),
        ]
        .map(|(from, to, status)| {
            let to = to.into();
            (from.into(), Redirect { to, status })
        })
        .into()
    }

    #[test]
    fn exact_redirects_come_first_and_work_with_a_slash() {
        assert_eq!(
            redirect_rules(&redirects(), &[&"/explore".into()]).unwrap(),
            "/ /explore 303\n/tools/old /community 303\n/tools/old/ /community 303\n/tools/:name /explore 307\n/tools/:name/ /explore 307\n"
        );
    }

    #[test]
    fn a_redirect_cannot_hide_a_file() {
        for hidden in ["/tools/new", "/tools/old"] {
            let error = redirect_rules(&redirects(), &[&hidden.into()]).unwrap_err();
            assert!(error.ends_with(&format!("would hide {hidden}")), "{error}");
        }
        assert!(redirect_rules(&redirects(), &[&"/tools/data/old".into()]).is_ok());
    }
}
