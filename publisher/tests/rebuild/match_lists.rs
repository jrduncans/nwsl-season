//! Each season's matches.

use super::*;

#[test]
fn live_match_lists_use_what_changes_the_odds() {
    type Change = fn(&mut Vec<Match>);
    let site = load_underway();
    rebuild(&site, "first");
    let cases: [(&str, &str, bool, Change); 6] = [
        ("score", "2026", true, |m| m[0].score = Some([5, 0])),
        ("minutes", "2026", false, |m| m[0].minutes = Some(99)),
        ("next matchday", "2026", true, |m| m[2].matchday = Some(9)),
        // Recent matches weigh on a team.
        ("sooner", "2026", true, |m| {
            m[2].kickoff = "2026-05-07T20:00:00Z".parse().unwrap();
        }),
        // The default model uses xG, which these seasons haven't.
        ("last season", "2025", false, |m| m[0].score = Some([0, 0])),
        ("too long ago", "2023", false, |m| {
            m[0].score = Some([0, 0]);
        }),
    ];
    for (what, season, is_drawn, edit) in cases {
        change_season(&site, season, edit);
        let drawn = rebuild(&site, what);
        assert_eq!(drawn.contains(&LIVE_MATCHES.into()), is_drawn, "{what}");
    }
}

#[test]
fn a_live_match_list_shows_odds_until_the_season_is_over() {
    let site = load_underway();
    change_season(&site, "2026", |m| {
        m[2].matchday = Some(2);
        m[3].matchday = Some(3);
    });
    rebuild(&site, "first");
    let page = body(&site, LIVE_MATCHES);
    assert!(page.contains("<h1>2026 matches</h1>"));
    assert!(page.contains("data-fixture-view-toggle"));
    assert_eq!(page.matches(r#"<div class="fixture-outlook""#).count(), 2);
    assert!(page.contains(r#"<a href="/forecast">Explore the season forecast</a>"#));
    assert!(!page.contains("Incomplete schedule"));

    change_season(&site, "2026", |m| m[2].status = Status::Abandoned);
    rebuild(&site, "abandoned");
    let page = body(&site, LIVE_MATCHES);
    assert!(page.contains("1 match(es) have a status excluded"));
    assert!(page.contains(r#"<span class="scheduled">Abandoned</span>"#));
    assert_eq!(page.matches(r#"<div class="fixture-outlook""#).count(), 1);
    assert!(page.contains("<h2>Matchday 2 <"));

    change_season(&site, "2026", |m| {
        m[3].status = Status::FullTime;
        m[3].score = Some([0, 0]);
    });
    rebuild(&site, "over");
    let page = body(&site, LIVE_MATCHES);
    assert!(!page.contains("fixture-outlook"));
    assert!(!page.contains("data-fixture-view-toggle"));
    assert!(!page.contains("Incomplete schedule"));
}

/// Each heading of a match list, and the matches under it.
fn headings(page: &str) -> Vec<(String, Vec<&str>)> {
    let sections = page.split("data-fixture-group-start").skip(1);
    let heading = |section: &str| {
        let text = section.split("<h2>").nth(1).unwrap();
        let (label, status) = text.split_once(" <span").unwrap();
        let in_progress = status
            .split("</h2>")
            .next()
            .unwrap()
            .contains("In progress");
        format!("{label}{}", if in_progress { ", in progress" } else { "" })
    };
    let matches = |section| {
        let links = str::split(section, "/matches/2026-").skip(1);
        links.map(|link| link.split('"').next().unwrap()).collect()
    };
    sections.map(|s| (heading(s), matches(s))).collect()
}

/// In 2024, matches of two matchdays were played weeks after the rest.
#[test]
fn a_rescheduled_match_is_listed_by_its_new_date() {
    let site = load_underway();
    let list = |what: &str| {
        rebuild(&site, what);
        body(&site, LIVE_MATCHES)
    };
    let expect = |page: &str, results: &[(&str, &[&str])], upcoming: &[(&str, &[&str])]| {
        let (before, after) = page.split_once(r#"data-fixture-view="upcoming""#).unwrap();
        for (part, expected) in [(before, results), (after, upcoming)] {
            let expected = expected
                .iter()
                .map(|(label, ids)| (String::from(*label), ids.to_vec()));
            assert_eq!(headings(part), expected.collect::<Vec<_>>());
        }
    };

    // Matchday 1 has two results. Its last match is after matchday 2.
    change_season(&site, "2026", |m| {
        m[2].matchday = Some(2);
        m[3].matchday = Some(1);
    });
    expect(
        &list("rescheduled"),
        &[("Matchday 1", &["one", "two"])],
        &[("Matchday 2", &["three"]), ("Matchday 1", &["four"])],
    );

    // Once it's played, it's the newest result.
    change_season(&site, "2026", |m| {
        m[3].status = Status::FullTime;
        m[3].score = Some([0, 0]);
    });
    expect(
        &list("played"),
        &[("Matchday 1", &["four"]), ("Matchday 1", &["one", "two"])],
        &[("Matchday 2", &["three"])],
    );

    // A match in the days after the others is still part of the matchday.
    change_season(&site, "2026", |m| {
        m[2].matchday = Some(1);
        m[2].kickoff = "2026-04-05T20:00:00Z".parse().unwrap();
        m[3].status = Status::PreMatch;
        m[3].score = None;
    });
    expect(
        &list("in progress"),
        &[("Matchday 1, in progress", &["one", "two", "three"])],
        &[("Matchday 1", &["four"])],
    );

    // Once the league has passed its date, one without a new date is still to come, after
    // the others.
    change_season(&site, "2026", |m| {
        m[1].status = Status::PreMatch;
        m[1].score = None;
        m[2].status = Status::FullTime;
        m[2].score = Some([0, 0]);
    });
    let page = list("postponed");
    expect(
        &page,
        &[("Matchday 1", &["one", "three"])],
        &[("Matchday 1", &["four"]), ("Matchday 1", &["two"])],
    );
    let tag = r#"<span class="fixture-meta-tag">Postponed</span>"#;
    assert_eq!(page.matches(tag).count(), 1);
    // The script leaves it there, though its listed date has passed.
    let (_, postponed) = page.split_once(" data-fixture-postponed>").unwrap();
    assert!(postponed.contains("matches/2026-two\"") && postponed.contains(tag));
}

/// In 2020, there was only the Challenge Cup, and in 2021 it was beside the season.
#[test]
fn the_challenge_cup_is_a_tab_of_the_matches_unless_it_was_all_there_was() {
    let site = load_with_cups();
    rebuild(&site, "first");
    let page = body(&site, "/seasons/2020/challenge-cup-group-stage");
    assert!(page.contains("<h1>2020 Challenge Cup standings</h1>"));
    assert!(!page.contains(">Race</a>"), "{page}");
    // Level on everything that the matches tell, Chicago had fewer cards.
    let place = |team: &str| page.find(&format!(r#"title="{team}""#)).unwrap();
    assert!(place("Chicago Stars FC") < place("Washington Spirit"));
    let page = body(&site, "/seasons/2020/matches");
    let (knockout, groups) = page.split_once(r#"datetime="2020-06"#).unwrap();
    assert!(knockout.contains("<h2>Knockout round <"), "{knockout}");
    assert!(!groups.contains(r#"datetime="2020-07"#), "{groups}");
    assert!(!page.contains(r#"aria-label="Competitions""#));
    let page = body(&site, "/seasons/2020/challenge-cup-knockout-round");
    assert!(page.contains("<h1>2020 Challenge Cup playoffs</h1>"));

    let cup = "/seasons/2021/challenge-cup";
    let page = body(&site, cup);
    assert!(page.contains(r#"" aria-current="page">Challenge Cup</a>"#));
    assert!(page.contains("<h2>Group stage</h2>"), "{page}");
    // 2020 has no tab, so its matches stand in.
    let to_2020 = r#"<a href="/seasons/2020/matches" data-season-destination="2020""#;
    assert!(page.contains(to_2020), "{page}");
    let page = body(&site, "/seasons/2021/matches");
    assert!(page.contains(&format!(r#"<a href="{cup}">Challenge Cup</a>"#)));
    assert!(!page.contains(r#"datetime="2021-06"#));
    // Without a race in 2020, the picker leads to its standings.
    let page = body(&site, "/seasons/2021/regular-season/race");
    let to_2020 = r#"<a href="/seasons/2020/challenge-cup-group-stage" data-season-destination"#;
    assert!(page.contains(to_2020), "{page}");

    let redirects = body(&site, "/_redirects");
    for line in [
        "/seasons/2020/challenge-cup-group-stage/fixtures /seasons/2020/matches 301",
        "/seasons/2021/challenge-cup-group-stage /seasons/2021/challenge-cup 301",
        "/seasons/2021/challenge-cup-knockout-round/fixtures /seasons/2021/challenge-cup 301",
        "/seasons/2021/regular-season/fixtures /seasons/2021/matches 301",
    ] {
        assert!(
            redirects.contains(&format!("{line}\n")),
            "{line}: {redirects}"
        );
    }
}
