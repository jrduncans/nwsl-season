//! The site's files, and the pages that are drawn into them.

use serde::Serialize;

use crate::hash::fingerprint;

#[derive(Clone, PartialEq, Debug)]
pub struct File {
    pub kind: Kind,
    pub cache: Cache,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Html,
    Css,
    Script,
    Json,
    Svg,
    Png,
    /// An image that other sites show in link previews.
    SharedPng,
    Icon,
    /// `robots.txt`, and the rules that Cloudflare follows rather than serves.
    Text,
    /// `sitemap.xml`.
    Xml,
    /// The season engine, which browsers run.
    Wasm,
}

/// How long a browser may use its copy without asking.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cache {
    /// It asks each time whether its copy is current.
    Check,
    Day,
    /// The name changes with the contents, so a copy never goes stale.
    Forever,
}

impl Kind {
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Html => "text/html; charset=utf-8",
            Self::Css => "text/css; charset=utf-8",
            Self::Script => "text/javascript; charset=utf-8",
            Self::Json => "application/json",
            Self::Svg => "image/svg+xml",
            Self::Png | Self::SharedPng => "image/png",
            Self::Icon => "image/x-icon",
            Self::Text => "text/plain; charset=utf-8",
            Self::Xml => "application/xml; charset=utf-8",
            Self::Wasm => "application/wasm",
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        let kinds = [
            Self::Html,
            Self::Css,
            Self::Script,
            Self::Json,
            Self::Svg,
            Self::Png,
            Self::Icon,
            Self::Text,
            Self::Xml,
            Self::Wasm,
        ];
        kinds.into_iter().find(|kind| kind.extension() == extension)
    }

    /// The ending of its name on disk.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Css => "css",
            Self::Script => "js",
            Self::Json => "json",
            Self::Svg => "svg",
            Self::Png | Self::SharedPng => "png",
            Self::Icon => "ico",
            Self::Text => "txt",
            Self::Xml => "xml",
            Self::Wasm => "wasm",
        }
    }
}

/// A value as JSON, for a page or a data file.
pub(super) fn json(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

/// A page that can be drawn from the facts it was given, and nothing else. So
/// while those and the program stay the same, the page does too. Most are HTML, but
/// a data file drawn from records, such as `team.json`, is one too. Like HTML, the
/// browser checks it each time, so it needs no header rule.
pub struct Page<'a> {
    pub(crate) kind: Kind,
    /// [`Cache::Forever`] puts the fingerprint of its contents in its name, as
    /// [`Page::versioned`] says.
    pub(crate) cache: Cache,
    /// The fingerprint of its facts.
    pub(crate) given: String,
    /// Its address has the fingerprint of everything it is drawn from, the program
    /// included. So it needn't be drawn again for a new program.
    pub(crate) lasts: bool,
    pub(super) draw: Box<dyn FnOnce() -> Result<Vec<u8>, String> + 'a>,
}

impl<'a> Page<'a> {
    /// `draw` is a plain function, so it can't reach for anything but the facts.
    /// Give it only what it uses: anything more draws the page again for nothing.
    pub(super) fn new<F: Serialize + 'a>(facts: F, draw: fn(&F) -> Result<String, String>) -> Self {
        let json = serde_json::to_vec(&facts).expect("facts are plain data");
        Self {
            kind: Kind::Html,
            cache: Cache::Check,
            given: fingerprint(&json),
            lasts: false,
            draw: Box::new(move || draw(&facts).map(String::into_bytes)),
        }
    }

    /// An image that other sites show, at an address that changes with its facts and
    /// with what draws it.
    pub(super) fn image<F: Serialize + 'a>(
        facts: F,
        draw: fn(&F) -> Result<Vec<u8>, String>,
    ) -> Self {
        let json = serde_json::to_vec(&facts).expect("facts are plain data");
        Self {
            kind: Kind::SharedPng,
            cache: Cache::Check,
            given: fingerprint(&json),
            lasts: true,
            draw: Box::new(move || draw(&facts)),
        }
    }

    /// A data file, drawn as [`Page::new`] draws HTML.
    pub(super) fn data<F: Serialize + 'a>(
        facts: F,
        draw: fn(&F) -> Result<String, String>,
    ) -> Self {
        Self {
            kind: Kind::Json,
            ..Self::new(facts, draw)
        }
    }

    /// A data file whose name has the fingerprint of its contents, such as
    /// `/explore/data/common.0123456789ab.json` for `/explore/data/common.json`. A
    /// browser keeps it for good, and pages find its name in another file.
    pub(super) fn versioned<F: Serialize + 'a>(
        facts: F,
        draw: fn(&F) -> Result<String, String>,
    ) -> Self {
        Self {
            cache: Cache::Forever,
            ..Self::data(facts, draw)
        }
    }

    pub(crate) fn draw(self, address: &str) -> Result<File, String> {
        match (self.draw)() {
            Ok(body) => Ok(File {
                kind: self.kind,
                cache: self.cache,
                body,
            }),
            Err(error) => Err(format!("{address}: {error}")),
        }
    }
}

/// Where a page planned at an address is served, once it is drawn into a file
/// with this fingerprint. Only [`Page::versioned`] moves.
pub(super) fn served_at(cache: Cache, address: &str, contents: &str) -> String {
    if cache != Cache::Forever {
        return address.to_owned();
    }
    match address.rsplit_once('.') {
        Some((name, extension)) => format!("{name}.{contents}.{extension}"),
        None => format!("{address}.{contents}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_pages_are_served_under_their_fingerprint() {
        let at = |cache, address| served_at(cache, address, "0123456789ab");
        assert_eq!(
            at(Cache::Forever, "/explore/data/common.json"),
            "/explore/data/common.0123456789ab.json"
        );
        assert_eq!(at(Cache::Forever, "/data"), "/data.0123456789ab");
        assert_eq!(
            at(Cache::Check, "/explore/data/common.json"),
            "/explore/data/common.json"
        );
    }
}
