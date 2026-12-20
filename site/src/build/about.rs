//! The pages that use no records: Community, Privacy, and the one for addresses
//! that don't exist.

use askama::Template;

use super::Page;
use super::layout::Layout;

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
