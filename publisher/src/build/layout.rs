//! What every page has around its own contents.

use super::stage::Phase;
use super::statics;

pub const ORIGIN: &str = "https://nwsl.jrduncans.com";
/// What a title ends with, if it fits.
pub const TITLE_SUFFIX: &str = " · NWSL by the Numbers";

/// About where search results cut a title off.
pub const MAX_TITLE: usize = 60;

pub struct Layout {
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

    /// A link to a script, style or image.
    #[allow(clippy::unused_self)]
    pub fn file(&self, name: &str) -> String {
        statics::address(name)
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

/// A title, with the site's name if both fit.
pub fn document_title(title: &str) -> String {
    let long = format!("{title}{TITLE_SUFFIX}");
    if long.chars().count() <= MAX_TITLE {
        long
    } else {
        title.to_owned()
    }
}
