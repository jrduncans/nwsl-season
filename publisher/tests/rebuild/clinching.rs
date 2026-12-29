//! The clinching page, and each contender's.

use super::*;

/// Which changes draw the page again.
#[test]
fn the_clinching_page_uses_the_answers_and_the_matches_they_name() {
    type Change = fn(&mut Vec<Match>);
    let site = load_clinching(3);
    rebuild(&site, "first");
    let page = body(&site, CLINCHING);
    assert!(page.contains("<h1>2026 clinching scenarios</h1>"));
    assert!(page.contains(
        r#"<a href="/seasons/2026/regular-season/clinching" aria-current="page">Clinching</a>"#
    ));
    assert!(page.contains("Can clinch the Shield"), "{page}");
    assert!(
        page.contains(r#"data-path="/seasons/2026/regular-season/clinching/portland-thorns""#),
        "{page}"
    );
    let cases: [(&str, bool, Change); 5] = [
        ("score", true, |m| m[1].score = Some([0, 3])),
        // The next matchday's kickoffs date it, and order its matches.
        ("next kickoff", true, |m| {
            m[6].kickoff = "2026-04-22T17:00:00Z".parse().unwrap();
        }),
        ("stadium", false, |m| m[6].stadium = Some("another".into())),
        ("update time", false, |m| m[0].asa_updated = None),
        ("minutes", false, |m| m[0].minutes = Some(97)),
    ];
    for (what, is_drawn, edit) in cases {
        change_season(&site, "2026", edit);
        let drawn = rebuild(&site, what);
        assert_eq!(drawn.contains(&CLINCHING.into()), is_drawn, "{what}");
    }
}

/// No regular season has an abandoned match, so this makes one
/// up. There are no answers about the matchday then.
#[test]
fn an_abandoned_match_leaves_the_clinching_page_without_answers() {
    let site = load_clinching(3);
    change_season(&site, "2026", |m| m[6].status = Status::Abandoned);
    rebuild(&site, "abandoned");
    let page = body(&site, CLINCHING);
    assert!(page.contains(r#"<p class="data-warning">No answers about the next matchday: the schedule is incomplete, or a match was abandoned.</p>"#));
    assert!(!page.contains("Can clinch"));
}

/// On decision day, the page answers through the season engine, and it ends with
/// the season.
#[test]
fn the_clinching_page_answers_decision_day_and_ends_with_the_season() {
    type Change = fn(&mut Vec<Match>);
    let site = load_clinching(5);
    rebuild(&site, "decision day");
    let page = body(&site, CLINCHING);
    assert!(page.contains(">Can clinch a playoff spot</h4>"));
    assert!(page.contains(">Can be eliminated from the playoffs</h4>"));
    let cases: [(&str, bool, Change); 3] = [
        // Its kickoff is in the engine's data, for the team pages.
        ("last kickoff", true, |m| {
            m[11].kickoff = "2026-05-06T20:00:00Z".parse().unwrap();
        }),
        ("stadium", false, |m| m[10].stadium = Some("another".into())),
        ("update time", false, |m| m[0].asa_updated = None),
    ];
    for (what, is_drawn, edit) in cases {
        change_season(&site, "2026", edit);
        let drawn = rebuild(&site, what);
        assert_eq!(drawn.contains(&CLINCHING.into()), is_drawn, "{what}");
    }
    change_season(&site, "2026", |m| {
        for m in m.iter_mut().skip(10) {
            m.status = Status::FullTime;
            m.score = Some([0, 0]);
        }
    });
    rebuild(&site, "over");
    let built = site.saved.built().unwrap().unwrap();
    assert!(!built.contains_key(CLINCHING));
}

const TEAM_PAGE: &str = "/seasons/2026/regular-season/clinching/portland-thorns";
const TEAM_DATA: &str = "/seasons/2026/regular-season/clinching/data/team.json";

/// Before the last two matchdays, each contender's page is an outlook: a line per
/// outcome, with the chance from the forecast's simulation.
#[test]
fn team_outlooks_come_before_the_last_two_matchdays() {
    type Change = fn(&mut Vec<Match>);
    let site = load_clinching(3);
    let drawn = rebuild(&site, "three played");
    assert!(drawn.contains(&TEAM_PAGE.into()), "{drawn:?}");
    let built = site.saved.built().unwrap().unwrap();
    assert!(!built.contains_key(TEAM_DATA));
    let page = body(&site, TEAM_PAGE);
    assert!(
        page.contains("<h1>How Portland Thorns FC can finish</h1>"),
        "{page}"
    );
    assert!(page.contains("<h2>Shield <span class=\"clinching-answer-chance\">"));
    assert!(
        page.contains("Chances come from the xG Poisson (schedule load + last season) forecast.")
    );
    assert!(
        page.contains(r#"<a href="/seasons/2026/regular-season/clinching" aria-current="true">"#)
    );
    assert!(!page.contains("data-scenario-root"));

    let cases: [(&str, bool, Change); 2] = [
        ("score", true, |m| m[0].score = Some([2, 0])),
        ("stadium", false, |m| m[10].stadium = Some("another".into())),
    ];
    for (what, is_drawn, edit) in cases {
        change_season(&site, "2026", edit);
        let drawn = rebuild(&site, what);
        assert_eq!(drawn.contains(&TEAM_PAGE.into()), is_drawn, "{what}");
    }
}

/// Once two matchdays are left, each contender has a page that the season engine
/// draws from `team.json`, which the browser reads too. This covers when
/// they appear, and which changes draw them again.
#[test]
fn team_pages_come_with_the_last_two_matchdays() {
    type Change = fn(&mut Vec<Match>);
    let site = load_clinching(3);
    rebuild(&site, "three played");
    let built = site.saved.built().unwrap().unwrap();
    assert!(!body(&site, TEAM_PAGE).contains("data-scenario-root"));
    assert!(!built.contains_key(TEAM_DATA));

    change_season(&site, "2026", |m| {
        for m in &mut m[6..8] {
            m.status = Status::FullTime;
            m.score = Some([1, 1]);
        }
    });
    let drawn = rebuild(&site, "four played");
    assert!(drawn.contains(&TEAM_PAGE.into()), "{drawn:?}");
    assert!(drawn.contains(&TEAM_DATA.into()), "{drawn:?}");
    let page = body(&site, TEAM_PAGE);
    assert!(
        page.contains("<h1>How Portland Thorns FC can finish</h1>"),
        "{page}"
    );
    assert!(
        page.contains(
            r#"data-scenario-data="/seasons/2026/regular-season/clinching/data/team.json""#
        )
    );
    assert!(
        page.contains(r#"<a href="/seasons/2026/regular-season/clinching" aria-current="true">"#)
    );
    let data: serde_json::Value = serde_json::from_str(&body(&site, TEAM_DATA)).unwrap();
    assert_eq!(data["fixtures"].as_array().unwrap().len(), 4);
    // The catalog's Playoffs have eight places, and this season two, so there is no
    // forecast for it.
    assert!(data.get("forecast").is_none());

    let cases: [(&str, bool, Change); 3] = [
        ("score", true, |m| m[0].score = Some([2, 0])),
        // The data has the kickoffs of the matches left.
        ("kickoff", true, |m| {
            m[11].kickoff = "2026-05-06T20:00:00Z".parse().unwrap();
        }),
        ("stadium", false, |m| m[10].stadium = Some("another".into())),
    ];
    for (what, is_drawn, edit) in cases {
        change_season(&site, "2026", edit);
        let drawn = rebuild(&site, what);
        for address in [TEAM_PAGE, TEAM_DATA] {
            assert_eq!(
                drawn.contains(&address.into()),
                is_drawn,
                "{what}: {address}"
            );
        }
    }

    change_season(&site, "2026", |m| {
        for m in m.iter_mut().skip(8) {
            m.status = Status::FullTime;
            m.score = Some([0, 0]);
        }
    });
    rebuild(&site, "over");
    let built = site.saved.built().unwrap().unwrap();
    assert!(!built.contains_key(TEAM_PAGE));
    assert!(!built.contains_key(TEAM_DATA));
}
