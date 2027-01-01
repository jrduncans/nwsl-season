//! The standings, the race, and schedule difficulty.

use super::*;

#[test]
fn schedule_difficulty_uses_results_and_not_scores() {
    type Change = fn(&mut Vec<Match>);
    let site = load_underway();
    rebuild(&site, "first");
    let cases: [(&str, &str, bool, Change); 10] = [
        ("score", "2026", false, |m| m[0].score = Some([5, 0])),
        ("result", "2026", true, |m| m[0].score = Some([0, 5])),
        ("minutes", "2026", false, |m| m[0].minutes = Some(99)),
        // The heading says which matchday has all its results.
        ("next matchday", "2026", true, |m| m[2].matchday = Some(9)),
        // Only a match soon after another is harder.
        ("later", "2026", false, |m| {
            m[2].kickoff = "2026-04-25T20:00:00Z".parse().unwrap();
        }),
        ("sooner", "2026", true, |m| {
            m[2].kickoff = "2026-05-07T20:00:00Z".parse().unwrap();
        }),
        ("opponent", "2026", true, |m| {
            m[3].home = WESTERN_NEW_YORK.into();
        }),
        // How often home teams win comes from two seasons before, and no more.
        ("last season", "2025", true, |m| m[0].score = Some([0, 0])),
        ("the one before", "2024", true, |m| {
            m[0].score = Some([0, 0]);
        }),
        ("too long ago", "2023", false, |m| {
            m[0].score = Some([0, 0]);
        }),
    ];
    for (what, season, is_drawn, edit) in cases {
        change_season(&site, season, edit);
        let drawn = rebuild(&site, what);
        assert_eq!(drawn.contains(&DIFFICULTY.into()), is_drawn, "{what}");
    }
}

#[test]
fn live_standings_use_results_and_what_is_left() {
    type Change = fn(&mut Vec<Match>);
    let site = load_underway();
    rebuild(&site, "first");
    let cases: [(&str, &str, bool, Change); 7] = [
        ("score", "2026", true, |m| m[0].score = Some([5, 0])),
        ("minutes", "2026", false, |m| m[0].minutes = Some(99)),
        // The heading says which matchday has all its results.
        ("next matchday", "2026", true, |m| m[2].matchday = Some(9)),
        ("later", "2026", false, |m| {
            m[2].kickoff = "2026-04-25T20:00:00Z".parse().unwrap();
        }),
        ("sooner", "2026", true, |m| {
            m[2].kickoff = "2026-05-07T20:00:00Z".parse().unwrap();
        }),
        ("the one before", "2024", true, |m| {
            m[0].score = Some([0, 0]);
        }),
        ("too long ago", "2023", false, |m| {
            m[0].score = Some([0, 0]);
        }),
    ];
    for (what, season, is_drawn, edit) in cases {
        change_season(&site, season, edit);
        let drawn = rebuild(&site, what);
        assert_eq!(drawn.contains(&LIVE.into()), is_drawn, "{what}");
    }
}

#[test]
fn the_live_table_is_per_match_until_the_season_is_over() {
    let site = load_underway();
    rebuild(&site, "first");
    let page = body(&site, LIVE);
    assert!(page.contains(r#"data-standings-mode="per-game""#));
    assert!(page.contains(" · through\u{a0}Apr\u{a0}1</span>"));
    assert!(page.contains(">SD</button>"));
    assert!(!page.contains("Incomplete schedule"));

    change_season(&site, "2026", |m| m[2].status = Status::Abandoned);
    rebuild(&site, "abandoned");
    assert!(body(&site, LIVE).contains("1 match(es) have a status excluded"));

    change_season(&site, "2026", |m| {
        m[3].status = Status::FullTime;
        m[3].score = Some([0, 0]);
    });
    rebuild(&site, "over");
    let page = body(&site, LIVE);
    assert!(page.contains(r#"data-standings-mode="total""#));
    assert!(!page.contains(">SD</button>"));
    assert!(!page.contains("through"));
}

#[test]
fn schedule_difficulty_lasts_until_the_season_is_over() {
    let site = load_underway();
    rebuild(&site, "first");
    // Only the late-results notice, which has attributes of its own.
    assert!(!body(&site, DIFFICULTY).contains(r#"<p class="data-warning">"#));
    assert!(body(&site, DIFFICULTY).contains("data-results-due-in"));
    let matches_left = "<p class=\"note\">2 remaining matches: 1 home and 1 away.";
    assert!(body(&site, DIFFICULTY).contains(matches_left));

    change_season(&site, "2026", |m| m[2].status = Status::Abandoned);
    rebuild(&site, "abandoned");
    let page = body(&site, DIFFICULTY);
    assert!(page.contains("1 match(es) have a status excluded"));
    assert!(!page.contains(matches_left));

    change_season(&site, "2026", |m| {
        m[3].status = Status::FullTime;
        m[3].score = Some([0, 0]);
    });
    rebuild(&site, "over");
    let built = site.saved.built().unwrap().unwrap();
    assert!(!built.contains_key(DIFFICULTY));
}

/// No regular season has had an abandoned match, or one without a matchday.
#[test]
fn an_abandoned_match_leaves_the_table_open() {
    let site = load_with_playoffs();
    let body = |address: &str| body(&site, address);
    rebuild(&site, "first");
    assert!(body(STANDINGS).contains("2016 Regular Season final standings"));
    assert!(!body(MATCHES).contains("Abandoned"));

    let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
    record.matches[0].status = Status::Abandoned;
    record.matches[0].matchday = None;
    let path = format!("matches/{}", record.matches[0].id);
    site.folder.save_stage(season_2016(), &record).unwrap();
    assert_eq!(
        rebuild(&site, "abandoned"),
        with_data(&[
            &COMPARE,
            &[DISTRIBUTION, HOME, SCORING],
            &[PARITY, THRESHOLDS, TEAM_SEASONS],
            // It takes the seeds away.
            &[BRACKET],
            &[FRONT, FORECAST, STANDINGS, MATCHES, RACE]
        ])
    );
    assert!(body(STANDINGS).contains(">2016 Regular Season standings<"));
    let list = body(MATCHES);
    let row = list.split("<li ").find(|row| row.contains(&path)).unwrap();
    assert!(row.contains(">vs</a></div>"), "{row}");
    assert!(list.contains("<h2>Saturday, April 16 "));
    assert!(row.contains(r#" data-heading-date="2016-04-16">"#), "{row}");
    assert!(
        row.contains(r#"<span class="scheduled">Abandoned</span>"#),
        "{row}"
    );
}

#[test]
fn the_race_has_a_point_for_each_matchday_and_ends_with_the_table() {
    let site = load_clinching(3);
    rebuild(&site, "three played");
    let page = body(&site, LIVE_RACE);
    assert!(page.contains(r#"aria-current="page">Race</a>"#));
    assert_eq!(page.matches("|Matchday ").count(), 3, "{page}");
    let latest = "Latest chances: <strong>Matchday 3, Apr\u{a0}15</strong>";
    assert!(page.contains(latest), "{page}");
    // The latest chances are the forecast's.
    let lab = body(&site, FORECAST);
    let latest = page.split("data-history-value>").skip(1);
    for chance in latest.map(|rest| rest.split('<').next().unwrap()) {
        let chance = chance.replace('>', "&#62;").replace('<', "&#60;");
        assert!(
            lab.contains(&format!("<strong>{chance}</strong>")),
            "{chance}"
        );
    }

    // One of the next two results is in.
    change_season(&site, "2026", |m| {
        m[6].status = Status::FullTime;
        m[6].score = Some([1, 0]);
    });
    rebuild(&site, "a matchday underway");
    let page = body(&site, LIVE_RACE);
    assert!(page.contains("Matchday 4 so far, Apr\u{a0}22"), "{page}");

    change_season(&site, "2026", |m| {
        for m in m.iter_mut().skip(7) {
            m.status = Status::FullTime;
            m.score = Some([1, 0]);
        }
    });
    rebuild(&site, "over");
    let page = body(&site, LIVE_RACE);
    let latest = page.split("data-history-value>").skip(1);
    let latest: Vec<_> = latest.map(|rest| rest.split('<').next().unwrap()).collect();
    assert_eq!(
        latest,
        ["100%", "100%", "100%", "0%", "0%", "0%", "0%", "0%"]
    );

    // Until the next season, the forecast is an early look at it, with last season under
    // each team.
    let page = body(&site, FORECAST);
    assert!(page.contains("<strong>Roster changes aren’t included.</strong>"));
    assert!(page.contains("how each team played in 2026.</p>"), "{page}");
    let notes = page.split(r#"<span class="forecast-note">"#).skip(1);
    let notes: BTreeSet<_> = notes
        .map(|rest| rest.split([',', '<']).next().unwrap())
        .collect();
    let places = ["2026: 1st", "2026: 2nd", "2026: 3rd", "2026: 4th"];
    assert_eq!(notes, places.into(), "{page}");
    assert!(page.contains(r#"href="/seasons/2026/regular-season/race">How 2026 played out"#));
}
