//! What every page has around its own contents.

use askama::Template;

use super::statics;

const ORIGIN: &str = "https://nwsl.jrduncans.com";
const SITE_NAME: &str = "NWSL by the Numbers";

/// About where search results cut a title off.
const MAX_TITLE: usize = 60;

pub struct Layout {
    /// The page's address. The page for unknown addresses has none.
    address: Option<String>,
    title: String,
    pub description: String,
    pub canonical: Option<String>,
    pub navigation: Vec<NavigationItem>,
    /// The stage whose last check the footer shows.
    pub last_fetched: Option<String>,
}

pub struct NavigationItem {
    pub label: &'static str,
    pub path: String,
    pub current: bool,
}

impl Layout {
    pub fn new(address: String, title: String, description: String) -> Self {
        Self {
            canonical: Some(format!("{ORIGIN}{address}")),
            address: Some(address),
            title,
            description,
            navigation: Vec::new(),
            last_fetched: None,
        }
    }

    #[must_use]
    pub fn with_stage(mut self, key: String, navigation: Vec<NavigationItem>) -> Self {
        self.last_fetched = Some(key);
        self.navigation = navigation;
        self
    }

    /// The title, with the site's name if both fit.
    pub fn document_title(&self) -> String {
        let long = format!("{} · {SITE_NAME}", self.title);
        if long.chars().count() <= MAX_TITLE {
            long
        } else {
            self.title.clone()
        }
    }

    /// A link from this page to an address on the site.
    pub fn link(&self, to: &str) -> String {
        match &self.address {
            Some(from) => relative(from, to),
            // It is shown at any address, so its links can't depend on where.
            None => to.to_owned(),
        }
    }

    /// A link to a script, style or image.
    pub fn file(&self, name: &str) -> String {
        self.link(&statics::address(name))
    }

    #[allow(clippy::unused_self)]
    pub fn share_image(&self) -> String {
        format!("{ORIGIN}{}", statics::address("share.png"))
    }
}

#[derive(Template)]
#[template(path = "not_found.html")]
struct NotFound {
    layout: Layout,
}

/// The page for addresses that don't exist.
pub fn not_found() -> Result<String, String> {
    let layout = Layout {
        address: None,
        title: "Page not found".into(),
        description:
            "Standings, results, xG, clinching scenarios, and playoff forecasts for the NWSL."
                .into(),
        canonical: None,
        navigation: vec![
            NavigationItem {
                label: "Standings",
                path: "/".into(),
                current: false,
            },
            NavigationItem {
                label: "Explore",
                path: "/explore".into(),
                current: false,
            },
        ],
        last_fetched: None,
    };
    NotFound { layout }
        .render()
        .map_err(|error| error.to_string())
}

fn relative(from: &str, to: &str) -> String {
    fn split(path: &str) -> Vec<&str> {
        path.split('/').filter(|part| !part.is_empty()).collect()
    }
    let mut from = split(from);
    from.pop();
    let to = split(to);
    let mut common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    // ".." alone would be a folder, with a slash at the end, and no page is one.
    // So name the last part again.
    if common > 0 && common == to.len() {
        common -= 1;
    }
    let up = from[common..].iter().map(|_| "..");
    let down = to[common..].iter().copied();
    let parts: Vec<_> = up.chain(down).collect();
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

#[cfg(test)]
mod tests {
    use super::relative;

    #[test]
    fn links_are_relative_and_never_end_at_a_folder() {
        let page = "/seasons/2016/regular-season";
        assert_eq!(relative(page, "/"), "../..");
        assert_eq!(relative(page, page), "regular-season");
        assert_eq!(relative(page, "/seasons/2016/playoffs"), "playoffs");
        assert_eq!(relative(page, "/seasons"), "../../seasons");
        assert_eq!(relative(page, "/static/site.css"), "../../static/site.css");
        assert_eq!(relative("/explore", "/"), ".");
        assert_eq!(
            relative("/seasons/2016/regular-season/fixtures", page),
            "../regular-season"
        );
    }
}
