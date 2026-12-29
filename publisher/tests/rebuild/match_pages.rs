//! Each match's page, and the images that links to pages show.

use super::*;

#[test]
fn a_match_s_shots_draw_only_its_page() {
    let site = load();
    rebuild_all(&site, "first");
    let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
    let mut all = site.folder.shots(season_2016()).unwrap();
    assert_eq!(all.len(), 100);
    let at = record.matches.iter().position(|m| m.score == Some([1, 0]));
    let m = &mut record.matches[at.unwrap()];
    let address = format!("{STANDINGS}/matches/{}", m.id);
    let line = |label: &str| {
        let page = body(&site, &address);
        let line = page.split_once(&format!(r#"data-stat="{label}""#))?.1;
        let value = |side: &str| {
            let (_, rest) = line
                .split_once(&format!(r#"<dd class="stat-{side}">"#))
                .unwrap();
            rest.split_once('<').unwrap().0.to_owned()
        };
        Some([value("home"), value("away")])
    };
    let lines = || ["Shots", "xG per shot", "Quality chances"].map(line);
    let shown = |values: [[&str; 2]; 3]| values.map(|sides| Some(sides.map(str::to_owned)));
    let xg = m.xg.as_ref().unwrap().all;
    let each = |side: usize, shots: f64| format!("{:.2}", xg[side] / shots);

    // The away team has no shots to divide by.
    let home = each(0, 2.0);
    assert_eq!(lines(), shown([["2", "0"], [&home, "—"], ["0", "0"]]));

    // A chance needs 0.15 xG. A penalty is one too.
    let shots = &mut all.get_mut(&m.id).unwrap().shots;
    let mut add = |team: &String, xg, penalty| {
        let mut shot = shots[0].clone();
        (shot.team, shot.xg, shot.penalty) = (team.clone(), xg, penalty);
        shots.insert(0, shot);
    };
    add(&m.home, 0.76, true);
    add(&m.away, 0.15, false);
    add(&m.away, 0.1499, false);
    site.folder.save_shots(season_2016(), &all).unwrap();
    assert_eq!(rebuild_all(&site, "more"), [address.as_str()]);
    let [home, away] = [each(0, 3.0), each(1, 2.0)];
    assert_eq!(lines(), shown([["3", "2"], [&home, &away], ["1", "1"]]));
    let note = "A quality chance is a shot worth 0.15 xG or more.";
    assert!(body(&site, &address).contains(note));
    let timeline = r#"<section class="match-timeline">"#;
    assert!(body(&site, &address).contains(timeline));

    // Shots that no longer give the score show nothing.
    m.score = Some([1, 2]);
    site.folder.save_stage(season_2016(), &record).unwrap();
    rebuild_all(&site, "score");
    assert_eq!(lines(), [None, None, None]);
    assert!(!body(&site, &address).contains(note));
    assert!(!body(&site, &address).contains(timeline));
}

/// The pages of matches that a change to the 2016 regular season draws again.
fn match_pages_drawn(site: &Site, what: &str, change: fn(&mut Vec<Match>)) -> Vec<String> {
    let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
    change(&mut record.matches);
    site.folder.save_stage(season_2016(), &record).unwrap();
    let drawn = rebuild_all(site, what).into_iter();
    let pages = drawn.filter(|page| !is_image(page));
    let pages = pages.filter_map(|page| Some(page.split_once("/matches/")?.1.to_owned()));
    pages.collect()
}

/// The ID of the last match of 2016 to kick off, and of the first.
fn last_and_first(site: &Site) -> [String; 2] {
    let record = site.folder.stage(season_2016()).unwrap().unwrap();
    let mut matches = record.matches.clone();
    matches.sort_by_key(|m| m.kickoff);
    [matches.last().unwrap().id.clone(), matches[0].id.clone()]
}

#[test]
fn a_match_page_uses_only_the_results_before_it() {
    let site = load();
    rebuild_all(&site, "first");
    let [last, first] = last_and_first(&site);
    let drawn = match_pages_drawn(&site, "last score", |matches| {
        let last = matches.iter_mut().max_by_key(|m| m.kickoff).unwrap();
        // Too few goals for another match's records to change.
        last.score = Some([0, 0]);
    });
    assert_eq!(drawn, std::slice::from_ref(&last));
    // The matches on either side of one link to it, wherever it is in the season.
    let page = body(&site, &format!("{STANDINGS}/matches/{last}"));
    assert_eq!(page.matches("‹ Previous match</a>").count(), 2);
    assert!(!page.contains("Next match"));
    let page = body(&site, &format!("{STANDINGS}/matches/{first}"));
    assert_eq!(page.matches("Next match ›</a>").count(), 2);
    assert!(!page.contains("Previous match"));
    let seasons = r#"#season=2016">2016 season</a>"#;
    assert_eq!(page.matches(seasons).count(), 2);
    let drawn = match_pages_drawn(&site, "first score", |matches| {
        let first = matches.iter_mut().min_by_key(|m| m.kickoff).unwrap();
        first.score = Some([7, 7]);
    });
    assert!(drawn.contains(&first) && drawn.contains(&last), "{drawn:?}");
    let drawn = match_pages_drawn(&site, "stadium", |matches| {
        matches[0].stadium = Some("another".into());
    });
    assert_eq!(drawn, [""; 0]);
}

/// What each match's page says of where it ranks since 2016, by ID.
fn record_lines(site: &Site) -> BTreeMap<String, Vec<String>> {
    let record = site.folder.stage(season_2016()).unwrap().unwrap();
    let lines = |id: &String| -> Vec<String> {
        let page = body(site, &format!("{STANDINGS}/matches/{id}"));
        let lines = page.split(r#"<p class="match-board-record">"#).skip(1);
        lines
            .map(|line| line.split_once("</a>").unwrap().0.to_owned())
            .collect()
    };
    let ids = record.matches.into_iter().map(|m| m.id);
    ids.map(|id| (id.clone(), lines(&id))).collect()
}

#[test]
fn a_result_draws_only_the_match_pages_whose_records_change() {
    let site = load();
    rebuild_all(&site, "first");
    let [last, _] = last_and_first(&site);
    let before = record_lines(&site);
    let with_lines = before.values().filter(|lines| !lines.is_empty()).count();
    assert!(with_lines > 0 && with_lines <= 30, "{with_lines}");
    assert!(before.values().all(|lines| lines.len() <= 2));

    let mut drawn = match_pages_drawn(&site, "most goals", |matches| {
        let last = matches.iter_mut().max_by_key(|m| m.kickoff).unwrap();
        last.score = Some([7, 7]);
    });
    let after = record_lines(&site);
    let most = r#"<a href="/explore/matches#matches-measure=goals">Most goals in a regular-season match since 2016"#;
    assert!(after[&last].iter().any(|line| line == most), "{after:?}");
    let mut changed: Vec<_> = after
        .iter()
        .filter(|(id, lines)| **id == last || before[*id] != **lines)
        .map(|(id, _)| id.clone())
        .collect();
    assert!(changed.len() > 1);
    drawn.sort();
    changed.sort();
    assert_eq!(drawn, changed);
}

#[test]
fn a_match_page_compares_the_teams_before_kickoff() {
    let site = load();
    rebuild_all(&site, "first");
    let [last, first] = last_and_first(&site);
    let page = body(&site, &format!("{STANDINGS}/matches/{first}"));
    assert!(page.contains("<span>2016</span><span>· Regular Season</span>"));
    assert!(page.contains(r#"<a href="/seasons/2016/matches" aria-current="true">Matches</a>"#));
    assert!(!page.contains("Season ranks"), "nobody has played yet");
    assert!(page.contains(r#"href="/explore/head-to-head/"#));
    let page = body(&site, &format!("{STANDINGS}/matches/{last}"));
    assert!(page.contains("Before kickoff, among 10 teams."));
    assert!(!page.contains("withheld"));

    match_pages_drawn(&site, "no xg", |matches| matches[0].xg = None);
    let page = body(&site, &format!("{STANDINGS}/matches/{last}"));
    assert!(page.contains("xG ranks are withheld because some matches lack xG."));
}

#[test]
fn a_playoff_match_page_uses_the_regular_season() {
    let site = load_with_playoffs();
    rebuild_all(&site, "first");
    let page = body(&site, "/seasons/2016/playoffs/matches/three");
    assert!(page.contains("<span>Final</span><span>Neutral venue</span>"));
    assert!(page.contains("Regular season, among 10 teams."));
    // Records are of regular seasons.
    assert!(!page.contains("match-board-record"));
    assert!(page.contains(r#"<a href="/seasons/2016/matches" aria-current="true">Matches</a>"#));
    let drawn = match_pages_drawn(&site, "regular season", |matches| {
        matches[0].score = Some([7, 7]);
    });
    let playoffs = drawn
        .iter()
        .filter(|id| ["one", "two", "three"].contains(&id.as_str()));
    assert_eq!(playoffs.count(), 3, "{drawn:?}");
}

#[test]
fn links_to_matches_and_teams_have_their_own_images() {
    let site = load_underway();
    let drawn = rebuild_all(&site, "first");
    let list = site.saved.built().unwrap().unwrap();
    // Ten matches, and four teams in each season.
    assert_eq!(images(&drawn).len(), 10 + 4 * 4);
    for address in list
        .keys()
        .filter(|page| images(&drawn).contains(&page.as_str()))
    {
        let (image, _) = image(&site, address);
        let png = site.saved.read(&list[&image]).unwrap();
        assert!(png.starts_with(b"\x89PNG"), "{address}");
    }
    let (standings, words) = image(&site, LIVE);
    assert!(standings.starts_with("/static/share."), "{standings}");
    assert_eq!(words, "NWSL by the Numbers");
    let headers = body(&site, "/_headers");
    assert_eq!(headers.matches("\n/share/").count(), 1);

    let played = format!("{LIVE}/matches/2026-one");
    let upcoming = format!("{LIVE}/matches/2026-three");
    let [portland, washington, chicago, western_new_york] = [
        "portland-thorns",
        "washington-spirit",
        "chicago-stars",
        "western-new-york-flash",
    ]
    .map(|team| format!("/seasons/2026/teams/{team}"));
    let (before, words) = image(&site, &played);
    assert!(words.contains(" 2, "), "{words}");
    let (_, words) = image(&site, &upcoming);
    assert!(words.contains(" vs ") && !words.contains('%'), "{words}");
    let (_, words) = image(&site, &portland);
    assert!(words.contains("3 points. Playoffs: "), "{words}");
    let (_, words) = image(&site, "/seasons/2025/teams/portland-thorns");
    assert!(words.contains("Points: 3, "), "{words}");

    // An old program's images stay as they are.
    let again = site.saved.build(&site.folder, site.catalog(), "another");
    let again = again.unwrap().drawn;
    assert!(again.len() > 100 && images(&again).is_empty(), "{again:?}");
    site.saved
        .build(&site.folder, site.catalog(), "program")
        .unwrap();

    // Nothing on an image has a match's stadium, or who scored.
    change_season(&site, "2026", |m| m[0].stadium = Some("another".into()));
    assert_eq!(images(&rebuild_all(&site, "stadium")), [""; 0]);

    // A result moves every team's chances, but no other match's image.
    change_season(&site, "2026", |m| m[0].score = Some([1, 3]));
    let drawn = rebuild_all(&site, "score");
    let teams = [&chicago, &portland, &washington, &western_new_york];
    let mut pages = vec![played.as_str()];
    pages.extend(teams.map(String::as_str));
    assert_eq!(images(&drawn), pages);
    let (after, words) = image(&site, &played);
    assert!(words.contains(" 1, ") && words.contains(" 3. "), "{words}");
    // The old image is gone from the site. A release keeps it for a day.
    let list = site.saved.built().unwrap().unwrap();
    assert!(list.contains_key(&after) && !list.contains_key(&before));

    // A match on a new day has a new image. So do the teams, if their rest changes.
    change_season(&site, "2026", |m| {
        m[2].kickoff = "2026-04-21T20:00:00Z".parse().unwrap();
    });
    let drawn = rebuild_all(&site, "moved");
    assert!(images(&drawn).contains(&upcoming.as_str()), "{drawn:?}");
    assert!(!images(&drawn).contains(&played.as_str()), "{drawn:?}");
}

#[test]
fn matches_with_the_same_teams_and_score_have_their_dates_in_their_titles() {
    let site = load_underway();
    let title = |id: &str| {
        let page = body(&site, &format!("/seasons/2026/regular-season/matches/{id}"));
        let (_, title) = page.split_once("<title>").unwrap();
        title.split_once("</title>").unwrap().0.to_owned()
    };
    let teams = "Portland Thorns FC 2–1 Chicago Stars FC";
    rebuild_all(&site, "first");
    assert_eq!(title("2026-one"), format!("{teams}, 2026 NWSL"));

    change_season(&site, "2026", |m| {
        m[2].away = CHICAGO.into();
        m[2].status = Status::FullTime;
        m[2].score = Some([2, 1]);
    });
    rebuild_all(&site, "again");
    assert_eq!(title("2026-one"), format!("{teams}, Apr 1, 2026"));
    assert_eq!(title("2026-three"), format!("{teams}, Apr 20, 2026"));
}

#[test]
fn a_match_page_says_what_the_model_starts_from() {
    let site = load_underway();
    rebuild_all(&site, "first");
    let page = |season| {
        let address = format!("/seasons/{season}/regular-season/matches/{season}-one");
        body(&site, &address)
    };
    assert!(page("2024").contains("team factors lean on last season’s."));
    // The site has nothing before its first season.
    let first = page("2023");
    assert!(!first.contains("last season’s"));
    assert!(first.contains("Team factors are pulled toward 1.00 early in the season."));
}

#[test]
fn a_live_match_page_explains_the_models_outlook() {
    let site = load_underway();
    rebuild_all(&site, "first");
    let upcoming = body(&site, "/seasons/2026/regular-season/matches/2026-three");
    assert!(upcoming.contains(">Match outlook</span>"));
    assert!(upcoming.contains(">Predicted</dt>"));
    assert!(upcoming.contains(r#"<details class="match-model" open>"#));
    // In the menu, and below the outlook.
    let forecast = r#"<a href="/forecast">Forecast</a>"#;
    assert_eq!(upcoming.matches(forecast).count(), 2);
    assert!(!upcoming.contains("× Rest"));
    assert!(!upcoming.contains("Uses only matches before kickoff."));

    let completed = body(&site, "/seasons/2026/regular-season/matches/2026-one");
    assert!(completed.contains("<h2>Before kickoff</h2>"));
    assert!(completed.contains(">Predicted goals</dt>"));
    assert!(completed.contains(r#"<details class="match-model">"#));
    assert!(completed.contains("No matches yet"));
    assert!(completed.contains("Uses only matches before kickoff."));

    // Moving match 3 close to match 4 adds a rest factor to match 4.
    change_season(&site, "2026", |m| {
        m[2].kickoff = "2026-05-07T20:00:00Z".parse().unwrap();
    });
    let drawn = rebuild_all(&site, "short rest");
    assert!(
        drawn.contains(&"/seasons/2026/regular-season/matches/2026-four".into()),
        "{drawn:?}"
    );
    assert!(
        !drawn.contains(&"/seasons/2026/regular-season/matches/2026-one".into()),
        "{drawn:?}"
    );
    let rested = body(&site, "/seasons/2026/regular-season/matches/2026-four");
    assert!(rested.contains(">× Rest<"));
    assert!(rested.contains("on 3 days&#39; rest"));

    // Only the two regular seasons before affect the model's league rates.
    change_season(&site, "2024", |m| {
        m[0].xg = Some(nwsl_publisher::records::Xg {
            all: [3.0, 0.5],
            points: None,
            penalty: None,
        });
    });
    let drawn = rebuild_all(&site, "two seasons ago");
    assert!(
        drawn.contains(&"/seasons/2026/regular-season/matches/2026-three".into()),
        "{drawn:?}"
    );
    change_season(&site, "2023", |m| {
        m[0].xg = Some(nwsl_publisher::records::Xg {
            all: [3.0, 0.5],
            points: None,
            penalty: None,
        });
    });
    let drawn = rebuild_all(&site, "three seasons ago");
    assert!(
        !drawn.contains(&"/seasons/2026/regular-season/matches/2026-three".into()),
        "{drawn:?}"
    );
}

#[test]
fn a_live_playoff_final_page_has_venue_variants() {
    let site = load_before_playoffs();
    let mut final_match = knockout(
        "final",
        "2026-05-16T20:00:00Z",
        [PORTLAND, WASHINGTON],
        None,
    );
    list_playoffs(
        &site,
        vec![
            finished_semifinal(None),
            knockout(
                "two",
                "2026-05-10T20:00:00Z",
                [WASHINGTON, CHICAGO],
                Some([2, 1]),
            ),
            final_match.clone(),
        ],
    );
    rebuild_all(&site, "first");
    let page = body(&site, "/seasons/2026/playoffs/matches/final");
    assert!(page.contains("<span>Final</span><span>Neutral venue</span>"));
    assert!(page.contains(r#"value="neutral" checked data-actual><span>Neutral (actual)</span>"#));
    assert!(page.contains(r#"data-venue-variant="neutral">"#));
    assert!(page.contains(r#"data-venue-variant="home" hidden>"#));
    assert!(page.contains(r#"data-venue-variant="away" hidden>"#));
    assert!(page.contains("League neutral rate"));
    assert!(page.contains("No schedule load in the playoffs.</p>"));

    // Nobody advances from the final.
    let list = body(&site, LIVE_MATCHES);
    let bracket = body(&site, LIVE_BRACKET);
    assert!(page.contains(r#"match-board-advance">Champion <strong>"#));
    assert_eq!(list.matches(">Champion <strong>").count(), 2);
    assert!(bracket.contains(r#"<span role="columnheader">Champion</span>"#));
    for drawn in [&page, &list, &bracket] {
        assert!(drawn.contains("Champion chances: "));
        assert!(!drawn.contains("Advance"));
    }

    // When the away team hosts at its usual home stadium, "away" is selected.
    change(&site, "2026/regular-season", |m| {
        for m in m {
            if m.home == WASHINGTON {
                m.stadium = Some("audi".into());
            }
        }
    });
    final_match.stadium = Some("audi".into());
    final_match.status = Status::FullTime;
    final_match.score = Some([1, 2]);
    list_playoffs(
        &site,
        vec![
            finished_semifinal(None),
            knockout(
                "two",
                "2026-05-10T20:00:00Z",
                [WASHINGTON, CHICAGO],
                Some([2, 1]),
            ),
            final_match,
        ],
    );
    let shot = |order: u32, team: &str, before: [u32; 2]| {
        serde_json::json!({
            "period": 1, "minute": order, "expanded": order, "order": order, "team": team,
            "goal": true, "penalty": false, "xg": 0.25, "before": before,
        })
    };
    let shots = serde_json::json!({"final": {"score": [1, 2], "shots": [
        shot(1, PORTLAND, [0, 0]),
        shot(2, WASHINGTON, [1, 0]),
        shot(3, WASHINGTON, [1, 1]),
    ]}});
    let shots = serde_json::from_value(shots).unwrap();
    site.folder.save_shots(&site.stages[1], &shots).unwrap();
    rebuild_all(&site, "away host");
    let page = body(&site, "/seasons/2026/playoffs/matches/final");
    assert!(page.contains("At Washington Spirit&#39;s stadium"));
    assert!(page.contains(r#"value="away" checked data-actual>"#));
    assert!(page.contains(">If neutral</span>"));
    // The venue changes only what was predicted, so the choice is below the result.
    let (above, before) = page.split_once("<h2>Before kickoff</h2>").unwrap();
    assert!(!above.contains("data-venue-"));
    assert!(before.contains("data-venue-control"));
    assert!(before.contains(r#"data-venue-variant="away">"#));
    assert!(before.contains(">Chance to win the title</dt>"));
    assert!(above.contains("<span>Chance to win the title</span>"));
    assert!(above.contains("Each team’s chance to win the title through the match."));
    assert!(!page.contains("hance to advance"));
}
