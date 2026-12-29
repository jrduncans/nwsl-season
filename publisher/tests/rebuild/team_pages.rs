//! Each team's page.

use super::*;

#[test]
fn a_result_draws_the_pages_of_the_teams_it_affects() {
    let site = load();
    let drawn = rebuild_all(&site, "first");
    assert_eq!(team_pages(&drawn, "2016").len(), 10);

    let page = body(&site, "/seasons/2016/teams/portland-thorns");
    assert!(page.contains("2016 regular season</h2>"));
    assert!(page.contains("<strong>1st</strong>of 10"));
    assert!(page.contains(r#"href="/explore/match-by-match/portland-thorns#season=2016""#));
    // Only a season with matches left has these.
    assert!(!page.contains("Next match"));
    assert!(!page.contains("Forecast</h2>"));
    assert_eq!(page.matches("<li data-fixture-home-team").count(), 20);
    let table = body(&site, STANDINGS);
    assert!(table.contains(r#"<a class="team-link" href="/seasons/2016/teams/portland-thorns">"#));

    // Nobody's place changes without the match's xG.
    change(&site, "2016/regular-season", |m| m[0].xg = None);
    let drawn = rebuild_all(&site, "no xg");
    assert_eq!(team_pages(&drawn, "2016").len(), 2, "{drawn:?}");
}

#[test]
fn a_live_team_page_has_what_is_next_and_what_it_can_win() {
    let site = load_underway();
    rebuild_all(&site, "first");
    let address = "/seasons/2026/teams/portland-thorns";
    let page = body(&site, address);
    let (before, next) = page.split_once("Next match</h2>").unwrap();
    assert!(before.contains("2026 regular season · through"));
    let (next, later) = next.split_once("Later matches</h2>").unwrap();
    assert!(next.contains("matches/2026-three\""));
    assert!(next.contains(">Playoffs</th>"));
    let (later, results) = later.split_once("Results</h2>").unwrap();
    assert!(later.contains("matches/2026-four\""));
    assert!(results.contains("matches/2026-one\""));
    assert!(results.contains(r#"<span class="fixture-meta-tag">Win</span>"#));
    let chicago = body(&site, "/seasons/2026/teams/chicago-stars");
    assert!(chicago.contains(r#"<span class="fixture-meta-tag">Loss</span>"#));
    // The season picker leads to the team's other seasons.
    assert!(page.contains(r#"href="/seasons/2025/teams/portland-thorns""#));

    // ASA lists a postponed match on its old date until it has a new one.
    change_season(&site, "2026", |m| {
        m[3].status = Status::FullTime;
        m[3].score = Some([0, 0]);
    });
    rebuild_all(&site, "postponed");
    let page = body(&site, address);
    assert!(!page.contains("Next match</h2>"));
    let (_, later) = page.split_once("Later matches</h2>").unwrap();
    let (later, results) = later.split_once("Results</h2>").unwrap();
    assert!(later.contains("matches/2026-three\""));
    assert!(later.contains(r#"<span class="fixture-meta-tag">Postponed</span>"#));
    assert!(results.contains(r#"<span class="fixture-meta-tag">Draw</span>"#));
}

#[test]
fn a_match_that_the_league_has_passed_is_not_a_teams_next() {
    let site = load_underway();
    // Portland's match on April 20 has no result, and others have played since. Portland
    // hasn't.
    change_season(&site, "2026", |m| {
        m[3].away = WESTERN_NEW_YORK.into();
        m[3].status = Status::FullTime;
        m[3].score = Some([0, 0]);
    });
    rebuild_all(&site, "postponed");
    let page = body(&site, "/seasons/2026/teams/portland-thorns");
    assert!(!page.contains("Next match</h2>"));
    let (_, later) = page.split_once("Later matches</h2>").unwrap();
    assert!(later.contains("matches/2026-three\""));

    // Its own page says so, and those of the others don't.
    let has_tag = ["one", "two", "three", "four"].map(|id| {
        let page = body(
            &site,
            &format!("/seasons/2026/regular-season/matches/2026-{id}"),
        );
        page.contains(r#"<span class="fixture-meta-tag">Postponed</span>"#)
    });
    assert_eq!(has_tag, [false, false, true, false]);
}

#[test]
fn a_team_page_has_its_playoff_matches() {
    let site = load_with_playoffs();
    rebuild_all(&site, "first");
    let page = body(&site, "/seasons/2016/teams/portland-thorns");
    let (_, playoffs) = page.split_once("<h3>Playoffs</h3>").unwrap();
    let (playoffs, regular) = playoffs.split_once("<h3>Regular Season</h3>").unwrap();
    assert_eq!(playoffs.matches("<li data-fixture-home-team").count(), 2);
    assert_eq!(regular.matches("<li data-fixture-home-team").count(), 20);
    assert!(page.contains(r#"<a href="/seasons/2016/playoffs">Playoff bracket</a>"#));

    // The home team won the final.
    let champion = |team| {
        let page = body(&site, &format!("/seasons/2016/teams/{team}"));
        let line =
            r#"<a href="/seasons/2016/playoffs/matches/three">Won the 2016 championship</a>"#;
        let is_said = page.contains(line);
        let words = page.contains(" Won the championship");
        assert_eq!(words, is_said, "{team}");
        assert_eq!(page.contains("won the 2016 NWSL championship"), is_said);
        is_said
    };
    assert!(champion("washington-spirit"));
    assert!(!champion("portland-thorns"));

    change(&site, "2016/playoffs", |m| m[0].score = Some([3, 1]));
    let drawn = rebuild_all(&site, "a playoff score");
    let teams = ["chicago-stars", "washington-spirit"];
    assert_eq!(team_pages(&drawn, "2016"), teams);
}
