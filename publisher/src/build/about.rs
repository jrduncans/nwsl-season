//! The pages that use no records: Community, Privacy, and the one for addresses
//! that don't exist. Also `robots.txt`.

use askama::Template;

use super::layout::{Layout, ORIGIN};
use super::menu::Menu;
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

pub fn community(menu: Menu) -> Page<'static> {
    Page::new(menu, |menu| {
        let layout = Layout::new(
            "/community",
            "Community".into(),
            "Other NWSL analysis sites and the community behind NWSL by the Numbers.".into(),
            menu.clone(),
        );
        Community { layout }.render().map_err(|e| e.to_string())
    })
}

pub fn privacy(menu: Menu) -> Page<'static> {
    Page::new(menu, |menu| {
        let layout = Layout::new(
            "/privacy",
            "Privacy".into(),
            "What NWSL by the Numbers and its providers record about visits, and how long each keeps it.".into(),
            menu.clone(),
        );
        Privacy { layout }.render().map_err(|e| e.to_string())
    })
}

pub fn not_found(menu: Menu) -> Page<'static> {
    Page::new(menu, |menu| {
        let layout = Layout::not_found(menu.clone());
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
