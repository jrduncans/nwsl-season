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
    pub image: Image,
}

/// The image that links to a page show.
pub struct Image {
    pub address: String,
    /// What it shows, for people who can't see it.
    pub alt: String,
}

impl Image {
    /// The one for a page without its own.
    fn of_site() -> Self {
        Self {
            address: statics::address("share.png"),
            alt: "NWSL by the Numbers".into(),
        }
    }
}

pub struct NavigationItem {
    pub label: &'static str,
    pub path: String,
    pub current: bool,
    /// The page is below this one, as a match is below its match list.
    pub section: bool,
}

impl Layout {
    pub fn new(address: &str, title: String, description: String) -> Self {
        Self {
            canonical: Some(format!("{ORIGIN}{address}")),
            title,
            description,
            navigation: site_navigation(),
            last_fetched: None,
            results_due: None,
            script: "standings.js",
            image: Image::of_site(),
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
            image: Image::of_site(),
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

    #[must_use]
    pub fn with_image(self, image: Image) -> Self {
        Self { image, ..self }
    }

    /// Other sites ask for it, so it needs its whole address.
    pub fn share_image(&self) -> String {
        format!("{ORIGIN}{}", self.image.address)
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
