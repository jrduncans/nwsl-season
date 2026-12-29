//! The bracket, before and after ASA lists its matches.

use super::*;

#[test]
fn the_playoffs_use_only_the_seeds_of_their_teams() {
    type Change = fn(&mut Vec<Match>);
    let site = load_with_playoffs();
    rebuild(&site, "first");
    let portland = r#"<span class="bracket-seed">1</span> <span class="team-name" title="Portland"#;
    assert_eq!(body(&site, BRACKET).matches(portland).count(), 2);
    assert_eq!(body(&site, MATCHES).matches(portland).count(), 2);

    let both: &[&str] = &[FRONT, MATCHES, BRACKET];
    let cases: [(&str, &[&str], Change); 6] = [
        ("playoff score", both, |m| m[0].score = Some([3, 1])),
        ("extra time", both, |m| m[0].extra_time = Some(true)),
        ("shootout", both, |m| {
            m[0].score = Some([1, 1]);
            m[0].penalties = Some(true);
            m[0].shootout = Some([4, 3]);
        }),
        ("minutes", &[MATCHES], |m| m[0].minutes = Some(120)),
        ("playoff matchday", &[MATCHES], |m| {
            m[0].matchday = Some(1);
        }),
        ("playoff stadium", &[], |m| {
            m[0].stadium = Some("another".into());
        }),
    ];
    for (what, pages, edit) in cases {
        change(&site, "2016/playoffs", edit);
        assert_eq!(rebuild(&site, what), pages, "{what}");
    }

    // One more goal doesn't move anyone.
    change(&site, "2016/regular-season", |m| {
        let m = m.iter_mut().find(|m| m.home == PORTLAND).unwrap();
        m.score.as_mut().unwrap()[0] += 1;
    });
    assert_eq!(
        rebuild(&site, "same table"),
        with_data(&[
            &COMPARE,
            &[DISTRIBUTION, HOME, SCORING],
            &[FRONT, STANDINGS, MATCHES, RACE]
        ])
    );
    // Now Portland lost every match.
    change(&site, "2016/regular-season", |m| {
        for m in m {
            if m.home == PORTLAND {
                m.score = Some([0, 9]);
            } else if m.away == PORTLAND {
                m.score = Some([9, 0]);
            }
        }
    });
    assert_eq!(
        rebuild(&site, "another table"),
        with_data(&[
            &COMPARE,
            &[DISTRIBUTION, HOME, SCORING],
            &[EXPLORE_MATCHES, PARITY, THRESHOLDS, TEAM_SEASONS],
            &[FRONT, BRACKET],
            &[FORECAST, STANDINGS, MATCHES, RACE]
        ])
    );
    // No final table, no seeds.
    change(&site, "2016/regular-season", |m| {
        m[0].status = Status::Abandoned;
    });
    rebuild(&site, "no final table");
    assert!(!body(&site, BRACKET).contains("bracket-seed"));
}

/// ASA has had a winner of every knockout match so far.
#[test]
fn a_bracket_shows_that_a_result_is_missing() {
    let site = load_with_playoffs();
    rebuild(&site, "first");
    assert!(body(&site, BRACKET).contains(r#"data-bracket-state="ready""#));

    change(&site, "2016/playoffs", |m| m[0].score = Some([1, 1]));
    rebuild(&site, "level");
    let page = body(&site, BRACKET);
    assert!(page.contains(r#"data-bracket-state="unresolved""#));
    assert!(page.contains("so later rounds show TBD"));
    let end = page.split("<article ").last().unwrap();
    assert!(end.contains("Date TBD"), "{end}");
    assert!(end.contains("Winner of Semifinal 2"), "{end}");
    assert!(end.contains("Portland"), "{end}");

    change(&site, "2016/playoffs", |m| {
        m[0].status = Status::Abandoned;
        m[0].score = None;
    });
    rebuild(&site, "abandoned knockout match");
    let second = body(&site, BRACKET);
    let second = second.split("<article ").nth(2).unwrap();
    assert!(!second.contains("columnheader"), "{second}");
    let list = body(&site, MATCHES);
    assert_eq!(list.matches("<h2>Playoffs <").count(), 2, "{list}");
}

/// This includes a round that ASA has listed part of, and matches that disagree with
/// the seeds.
#[test]
fn the_playoffs_say_they_have_no_matches_until_the_table_is_final() {
    let site = load_before_playoffs_with(PLACES);
    change_season(&site, "2026", |m| {
        m[0].status = Status::PreMatch;
        m[0].score = None;
    });
    rebuild(&site, "underway");
    let page = body(&site, LIVE_BRACKET);
    assert!(page.contains("Playoffs matches have not been loaded yet."));
    assert!(!page.contains("data-bracket-state"));
    // The menu has what can be clinched until the bracket is set.
    assert!(page.contains(">Clinching</a>") && !page.contains(">Playoffs</a>"));
    let redirects = body(&site, "/_redirects");
    let to_page = format!("/seasons/2026/playoffs/fixtures {LIVE_MATCHES} 301\n");
    assert!(redirects.contains(&to_page), "{redirects}");
    assert!(redirects.contains("\n/seasons /seasons/2026/regular-season 303\n"));
    let front = body(&site, FRONT);
    assert!(front.contains("Ranked by points per match"), "{front}");
    assert!(!front.contains("Playoff bracket"));
}

#[test]
fn the_seeds_fill_the_live_bracket_until_asa_lists_its_matches() {
    let site = load_before_playoffs();
    rebuild(&site, "first");
    let page = body(&site, LIVE_BRACKET);
    assert!(page.contains(r#"data-bracket-state="empty""#));
    assert!(page.contains("ASA hasn&#39;t published the playoff schedule yet"));
    assert!(page.contains(r#"<a href="/seasons/2026/regular-season">View final standings</a>"#));
    assert_eq!(page.matches(r#"<div class="fixture-outlook"#).count(), 2);
    let semifinals: Vec<_> = page.split("<article ").skip(1).collect();
    assert!(semifinals[0].contains(r#"<span class="bracket-seed">4</span>"#));
    assert!(!page.contains("data-last-fetched"));
    let list = body(&site, LIVE_MATCHES);
    assert!(!list.contains("<h2>Playoffs <"), "{list}");
    let redirects = body(&site, "/_redirects");
    assert!(
        redirects.contains("/seasons /seasons/2026/playoffs 303"),
        "{redirects}"
    );

    // The second semifinal is listed first.
    list_playoffs(
        &site,
        vec![knockout(
            "two",
            "2026-05-09T20:00:00Z",
            [WASHINGTON, CHICAGO],
            None,
        )],
    );
    let drawn = rebuild(&site, "one semifinal");
    // The sitemap has the Playoffs once they have a match.
    assert_eq!(drawn, [FRONT, LIVE_MATCHES, LIVE_BRACKET, SITEMAP]);
    let page = body(&site, LIVE_BRACKET);
    assert!(page.contains(r#"data-bracket-state="partial""#));
    assert!(page.contains("published the rest of the playoff schedule"));
    let semifinals: Vec<_> = page.split("<article ").skip(1).collect();
    assert!(
        semifinals[0].contains("Western New York"),
        "{}",
        semifinals[0]
    );
    assert!(semifinals[1].contains("matches/two"), "{}", semifinals[1]);
    assert_eq!(page.matches(r#"<div class="fixture-outlook"#).count(), 2);
    assert!(page.contains("data-last-fetched"));
    let list = body(&site, LIVE_MATCHES);
    assert_eq!(list.matches(">Advance <strong>").count(), 2);
    assert!(page.contains(r#"<span role="columnheader">Advance</span>"#));
    assert!(list.contains("Outlooks use regular-season data"));

    // How long a regular-season match took changes no odds.
    change(&site, "2026/regular-season", |m| m[0].minutes = Some(98));
    let drawn = rebuild(&site, "minutes");
    assert!(!drawn.contains(&LIVE_BRACKET.into()), "{drawn:?}");

    // Seeds 1 and 2 can't meet in a semifinal.
    list_playoffs(
        &site,
        vec![knockout(
            "one",
            "2026-05-09T20:00:00Z",
            [PORTLAND, WASHINGTON],
            None,
        )],
    );
    rebuild(&site, "mismatch");
    let page = body(&site, LIVE_BRACKET);
    assert!(page.contains(r#"data-bracket-state="format_mismatch""#));
    assert!(page.contains("Published game one cannot be matched"));
    assert!(!page.contains("fixture-outlook"));
    // The matches as ASA listed them, as in the match list but with no toggle.
    let published = page
        .split(r#"<section aria-label="Published matches">"#)
        .nth(1);
    let published = published.expect("the published matches");
    assert!(published.contains("<h2>Schedule "), "{published}");
    assert!(published.contains(r#"<span class="bracket-seed">2</span>"#));
    assert!(!published.contains("data-fixture-view"));

    // How long a match took isn't in a bracket, but it is in its list.
    list_playoffs(&site, vec![finished_semifinal(Some(98))]);
    rebuild(&site, "a semifinal played");
    assert!(!body(&site, LIVE_BRACKET).contains("Published matches"));
    list_playoffs(&site, vec![finished_semifinal(Some(99))]);
    assert_eq!(rebuild(&site, "minutes"), [LIVE_MATCHES]);
    let mut level = finished_semifinal(Some(99));
    level.score = Some([1, 1]);
    list_playoffs(&site, vec![level.clone()]);
    rebuild(&site, "level");
    assert!(body(&site, LIVE_BRACKET).contains("Published matches"));
    level.minutes = Some(120);
    list_playoffs(&site, vec![level]);
    assert_eq!(
        rebuild(&site, "minutes of a level match"),
        [LIVE_MATCHES, LIVE_BRACKET]
    );
}

#[test]
fn the_live_playoffs_say_when_asa_last_failed() {
    let site = load_before_playoffs();
    rebuild(&site, "first");
    let warning = "Playoff details on this page may be out of date.";
    assert!(!body(&site, LIVE_BRACKET).contains(warning));
    let fail = |failed: bool| {
        let mut checks = site.folder.checks().unwrap();
        let times = checks.entry("2026/playoffs".into()).or_default();
        times.matches_failed = failed.then(|| "2026-05-02T00:00:00Z".parse().unwrap());
        site.folder.save_checks(&checks).unwrap();
    };
    fail(true);
    assert_eq!(rebuild(&site, "failed"), [FRONT, LIVE_BRACKET]);
    assert!(body(&site, LIVE_BRACKET).contains(warning));

    list_playoffs(&site, vec![finished_semifinal(None)]);
    rebuild(&site, "listed");
    assert!(body(&site, LIVE_BRACKET).contains(warning));

    fail(false);
    assert_eq!(rebuild(&site, "answered"), [FRONT, LIVE_BRACKET]);
    assert!(!body(&site, LIVE_BRACKET).contains(warning));
}
