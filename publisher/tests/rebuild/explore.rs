//! Explore's views of a team.

use super::*;

#[test]
fn a_match_affects_only_its_teams_views() {
    let site = load();
    rebuild_all(&site, "first");
    let team_views = |what: &str| -> Vec<String> {
        let drawn = rebuild_all(&site, what).into_iter();
        drawn.filter(|page| is_team_view(page)).collect()
    };
    // xPoints have no ranks, and only the two teams' tables show them.
    change_season(&site, "2016", |m| {
        m[0].xg.as_mut().unwrap().points = None;
    });
    let pages = [
        "head-to-head/boston-breakers/washington-spirit",
        "head-to-head/washington-spirit/boston-breakers",
        "match-by-match/boston-breakers",
        "match-by-match/boston-breakers/2016",
        "match-by-match/washington-spirit",
        "match-by-match/washington-spirit/2016",
        "season-by-season/boston-breakers",
        "season-by-season/washington-spirit",
    ];
    assert_eq!(
        team_views("xpoints"),
        pages.map(|page| format!("/explore/{page}"))
    );
}

#[test]
fn a_result_leaves_other_seasons_match_by_match_alone() {
    let site = load_underway();
    rebuild_all(&site, "first");
    let mut record = site.folder.stage(&site.stages[0]).unwrap().unwrap();
    record.matches[0].score = Some([7, 0]);
    site.folder.save_stage(&site.stages[0], &record).unwrap();
    let drawn = rebuild_all(&site, "result");
    let trends = drawn.iter().filter(|page| page.contains("match-by-match/"));
    for page in trends {
        assert!(!page.contains("/202") || page.ends_with("/2026"), "{page}");
    }
    // Match pages link teams that haven't met yet.
    let unmet = body(
        &site,
        "/explore/head-to-head/portland-thorns/washington-spirit",
    );
    assert!(unmet.contains("Portland Thorns FC and Washington Spirit have not met"));
    // Everyone's records and ranks are the league's.
    let history = "/explore/season-by-season/washington-spirit";
    assert!(drawn.iter().any(|page| page == history), "{drawn:?}");
}
