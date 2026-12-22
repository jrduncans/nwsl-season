//! The pages that use no records: Community, Privacy, and the one for addresses
//! that don't exist. Also `robots.txt`.

use askama::Template;

use super::layout::{Layout, ORIGIN};
use super::{Cache, File, Kind, Page, sitemap};

#[derive(Template)]
#[template(path = "community.html")]
struct Community {
    layout: Layout,
}

#[derive(Template)]
#[template(path = "privacy.html")]
struct Privacy {
    layout: Layout,
}

#[derive(Template)]
#[template(path = "not_found.html")]
struct NotFound {
    layout: Layout,
}

pub fn community() -> Page<'static> {
    Page::new((), |()| {
        let layout = Layout::new(
            "/community".into(),
            "Community".into(),
            "Other NWSL analysis sites and the community behind NWSL by the Numbers.".into(),
        );
        Community { layout }.render().map_err(|e| e.to_string())
    })
}

pub fn privacy() -> Page<'static> {
    Page::new((), |()| {
        let layout = Layout::new(
            "/privacy".into(),
            "Privacy".into(),
            "What NWSL by the Numbers and its providers record about visits, and how long each keeps it.".into(),
        );
        Privacy { layout }.render().map_err(|e| e.to_string())
    })
}

pub fn not_found() -> Page<'static> {
    Page::new((), |()| {
        let layout = Layout::not_found();
        NotFound { layout }.render().map_err(|e| e.to_string())
    })
}

/// Lets search engines crawl every page.
pub fn robots() -> File {
    let body = format!(
        "User-agent: *\nAllow: /\n\nSitemap: {ORIGIN}{}\n",
        sitemap::ADDRESS
    );
    File {
        kind: Kind::Text,
        cache: Cache::Check,
        body: body.into_bytes(),
    }
}
