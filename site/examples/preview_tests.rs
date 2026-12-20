//! Serves the season that the tests use, as `site preview` would, on a free port.
//! The browser tests run it (`mise run test-site-e2e`).

#[path = "../tests/common/mod.rs"]
mod common;

use nwsl_site::preview;

fn main() {
    let site = common::load();
    preview::serve(preview::build(&site.folder, site.stages).unwrap(), 0).unwrap();
}
