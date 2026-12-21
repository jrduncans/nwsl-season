//! What every page has around its own contents.

use super::stage::Phase;
use super::statics;

pub const ORIGIN: &str = "https://nwsl.jrduncans.com";
/// What a title ends with, if it fits.
pub const TITLE_SUFFIX: &str = " · NWSL by the Numbers";

/// About where search results cut a title off.
pub const MAX_TITLE: usize = 60;

pub struct Layout {
    /// The page's address. The page for unknown addresses has none.
    address: Option<String>,
    title: String,
    pub description: String,
    pub canonical: Option<String>,
    pub navigation: Vec<NavigationItem>,
    /// The stage whose last check the footer shows.
    pub last_fetched: Option<String>,
    /// The stage whose unplayed matches the late-results notice watches.
    pub results_due: Option<String>,
    /// The page's own script.
    pub script: &'static str,
}

pub struct NavigationItem {
    pub label: &'static str,
    pub path: String,
    pub current: bool,
    /// The page is below this one, as a match is below its match list.
    pub section: bool,
}

impl Layout {
    pub fn new(address: String, title: String, description: String) -> Self {
        Self {
            canonical: Some(format!("{ORIGIN}{address}")),
            address: Some(address),
            title,
            description,
            navigation: site_navigation(),
            last_fetched: None,
            results_due: None,
            script: "standings.js",
        }
    }

    /// The layout of the page for addresses that don't exist.
    pub fn not_found() -> Self {
        Self {
            address: None,
            title: "Page not found".into(),
            description:
                "Standings, results, xG, clinching scenarios, and playoff forecasts for the NWSL."
                    .into(),
            canonical: None,
            navigation: site_navigation(),
            last_fetched: None,
            results_due: None,
            script: "standings.js",
        }
    }

    /// Adds what the pages of a stage have. Until it's over, that includes the
    /// late-results notice, which `last-fetched.js` shows if a match that should
    /// have finished hasn't.
    #[must_use]
    pub fn with_stage(
        mut self,
        key: String,
        phase: Phase,
        navigation: Vec<NavigationItem>,
    ) -> Self {
        let has_matches_left = matches!(phase, Phase::Upcoming | Phase::Underway);
        self.results_due = has_matches_left.then(|| key.clone());
        self.last_fetched = Some(key);
        self.navigation = navigation;
        self
    }

    /// The title, with the site's name if both fit.
    pub fn document_title(&self) -> String {
        document_title(&self.title)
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

/// The links at the top of a page that isn't about a stage.
fn site_navigation() -> Vec<NavigationItem> {
    [("Standings", "/"), ("Explore", "/explore")]
        .map(|(label, path)| NavigationItem {
            label,
            path: path.into(),
            current: false,
            section: false,
        })
        .into()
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

/// A title, with the site's name if both fit.
pub fn document_title(title: &str) -> String {
    let long = format!("{title}{TITLE_SUFFIX}");
    if long.chars().count() <= MAX_TITLE {
        long
    } else {
        title.to_owned()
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
