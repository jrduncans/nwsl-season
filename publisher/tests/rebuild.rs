//! Changes records and draws only the pages that the change affects, which has to
//! give the same site as drawing all of them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::common::{Site, load, season_2016, stage};
use nwsl_publisher::build::saved::Saved;
use nwsl_publisher::catalog::{self, Kind, STAGES, Size};
use nwsl_publisher::records::{Match, Stadium, Stage, Status, Teams, Xg};

/// Explore's data from every regular season, planned at these addresses. Every
/// result changes all four.
const EXPLORE_DATA: [&str; 4] = [
    "/explore/data/all.json",
    "/explore/data/common.json",
    "/explore/data/matches.json",
    "/explore/data/non-penalty.json",
];
/// Every view's panel, as the views' own pages have them.
const PANELS: &str = "/explore/data/views.json";
/// The views of a team, which have tests of their own.
const TEAM_VIEWS: [&str; 4] = [
    "/explore/head-to-head",
    "/explore/match-by-match",
    "/explore/rankings",
    "/explore/season-by-season",
];
/// Compare teams, for the newest season and for 2016.
const COMPARE: [&str; 2] = ["/explore", "/explore/2016"];
const DISTRIBUTION: &str = "/explore/goal-distribution";
const HOME: &str = "/explore/home-advantage";
const EXPLORE_MATCHES: &str = "/explore/matches";
const PARITY: &str = "/explore/parity";
const THRESHOLDS: &str = "/explore/playoff-thresholds";
const SCORING: &str = "/explore/scoring-table";
const TREND: &str = "/explore/scoring-trend";
const TEAM_SEASONS: &str = "/explore/team-seasons";

/// The site's home page. [`HOME`] is about home teams.
const FRONT: &str = "/";
const SITEMAP: &str = "/sitemap.xml";

const STANDINGS: &str = "/seasons/2016/regular-season";
const MATCHES: &str = "/seasons/2016/matches";

const RACE: &str = "/seasons/2016/regular-season/race";

const FORECAST: &str = "/forecast";
const BRACKET: &str = "/seasons/2016/playoffs";

const LIVE: &str = "/seasons/2026/regular-season";
const DIFFICULTY: &str = "/seasons/2026/regular-season/schedule-difficulty";
const LIVE_MATCHES: &str = "/seasons/2026/matches";

const LIVE_RACE: &str = "/seasons/2026/regular-season/race";
const LIVE_BRACKET: &str = "/seasons/2026/playoffs";

const PORTLAND: &str = "Pk5LeeNqOW";
const WASHINGTON: &str = "aDQ0lzvQEv";
const CHICAGO: &str = "KPqjw8PQ6v";
const WESTERN_NEW_YORK: &str = "xW5pwDBMg1";

/// Explore's data files and these pages, in order of address. Every view's panel
/// is one of the files.
fn with_data(groups: &[&[&'static str]]) -> Vec<&'static str> {
    let mut pages = groups.concat();
    pages.extend(EXPLORE_DATA);
    pages.push(PANELS);
    pages.sort_unstable();
    pages
}

/// The season with Playoffs after it, with made-up scores.
fn load_with_playoffs() -> Site {
    let mut site = load();
    let playoffs = STAGES.iter().position(|s| s.key() == "2016/playoffs");
    let playoffs = playoffs.unwrap();
    // The one before it is the regular season.
    site.stages = &STAGES[playoffs - 1..=playoffs];
    let matches = [
        ("one", "2016-10-02T21:00:00Z", WASHINGTON, CHICAGO),
        ("two", "2016-10-03T00:00:00Z", PORTLAND, WESTERN_NEW_YORK),
        ("three", "2016-10-09T21:00:00Z", WASHINGTON, PORTLAND),
    ];
    let matches = matches.map(|(id, kickoff, home, away)| Match {
        id: id.into(),
        kickoff: kickoff.parse().unwrap(),
        matchday: None,
        home: home.into(),
        away: away.into(),
        stadium: None,
        status: Status::FullTime,
        score: Some([2, 1]),
        minutes: Some(95),
        knockout: Some(true),
        extra_time: None,
        penalties: None,
        shootout: None,
        asa_updated: None,
        xg: None,
    });
    let record = Stage {
        changed: "2016-10-10T00:00:00Z".parse().unwrap(),
        matches: matches.into(),
    };
    let stage = &STAGES[playoffs];
    site.folder.save_stage(stage, &record).unwrap();
    site
}

/// 2021 and 2020, with a match or two in each stage.
fn load_with_cups() -> Site {
    let mut site = load();
    let at = |season| STAGES.iter().position(|stage| stage.season == season);
    let last = STAGES.iter().rposition(|stage| stage.season == "2020");
    site.stages = &STAGES[at("2021").unwrap()..=last.unwrap()];
    // Its ID comes before Chicago's.
    let mut teams = site.folder.teams().unwrap();
    let team = teams[WASHINGTON].clone();
    teams.insert("0".into(), team);
    site.folder.save_teams(&teams).unwrap();
    for stage in site.stages {
        let season = stage.season;
        let (name, month) = match stage.kind {
            Kind::RegularSeason => ("regular", "09"),
            Kind::Playoffs => ("playoffs", "11"),
            Kind::CupGroups => ("group", "06"),
            Kind::CupKnockout | Kind::CupFinal => ("final", "07"),
        };
        let kickoff = |day| format!("{season}-{month}-{day}T20:00:00Z");
        let mut one = knockout(
            &format!("{season}-{name}"),
            &kickoff("01"),
            [CHICAGO, PORTLAND],
            Some([1, 0]),
        );
        let mut two = knockout(
            &format!("{season}-{name}-2"),
            &kickoff("02"),
            ["0", WESTERN_NEW_YORK],
            Some([1, 0]),
        );
        one.matchday = Some(1);
        two.matchday = Some(1);
        let is_knockout = matches!(stage.kind, Kind::CupKnockout | Kind::CupFinal);
        let matches = if is_knockout {
            vec![one]
        } else {
            vec![one, two]
        };
        let changed = "2021-12-10T00:00:00Z".parse().unwrap();
        site.folder
            .save_stage(stage, &Stage { changed, matches })
            .unwrap();
    }
    site
}

/// Four made-up regular seasons of the same two matches. The newest has two more,
/// left to play.
fn load_underway() -> Site {
    let mut site = load();
    let seasons = ["2026", "2025", "2024", "2023"];
    let stages = seasons.map(|season| catalog::Stage {
        season,
        kind: Kind::RegularSeason,
        size: Size::Matches(2),
        league: Some(catalog::League {
            outcomes: &[catalog::Outcome {
                label: "Playoffs",
                phrase: "a playoff spot",
                places: 2,
            }],
            deductions: &[],
        }),
    });
    site.stages = Box::leak(Box::new(stages));
    for stage in site.stages {
        let season = stage.season;
        let matches = [
            ("one", "04-01", PORTLAND, CHICAGO),
            ("two", "04-01", WASHINGTON, WESTERN_NEW_YORK),
            ("three", "04-20", PORTLAND, WASHINGTON),
            ("four", "05-10", CHICAGO, PORTLAND),
        ];
        let matches = matches.map(|(id, date, home, away)| {
            let is_played = date == "04-01";
            Match {
                id: format!("{season}-{id}"),
                kickoff: format!("{season}-{date}T20:00:00Z").parse().unwrap(),
                matchday: Some(1),
                home: home.into(),
                away: away.into(),
                stadium: None,
                status: if is_played {
                    Status::FullTime
                } else {
                    Status::PreMatch
                },
                score: is_played.then_some([2, 1]),
                minutes: None,
                knockout: None,
                extra_time: None,
                penalties: None,
                shootout: None,
                asa_updated: None,
                xg: None,
            }
        });
        let listed = if site.catalog().is_current(stage) {
            4
        } else {
            2
        };
        let record = Stage {
            changed: "2026-04-02T00:00:00Z".parse().unwrap(),
            matches: matches[..listed].into(),
        };
        site.folder.save_stage(stage, &record).unwrap();
    }
    site
}

/// A made-up current season of four teams whose regular season is over, before its
/// Playoffs. Each team beat every team after it in `TEAMS`.
fn load_before_playoffs() -> Site {
    load_before_playoffs_with(&[])
}

/// Every team in the regular season makes the Playoffs.
const PLACES: &[catalog::Outcome] = &[catalog::Outcome {
    label: "Playoffs",
    phrase: "a playoff spot",
    places: 4,
}];

/// The same, with these outcomes in the regular season.
fn load_before_playoffs_with(outcomes: &'static [catalog::Outcome]) -> Site {
    let mut site = load();
    let stages = [
        catalog::Stage {
            season: "2026",
            kind: Kind::RegularSeason,
            size: Size::Matches(6),
            league: Some(catalog::League {
                outcomes,
                deductions: &[],
            }),
        },
        catalog::Stage {
            season: "2026",
            kind: Kind::Playoffs,
            size: Size::Filling(3),
            league: None,
        },
    ];
    site.stages = Box::leak(Box::new(stages));
    let mut matches = Vec::new();
    for (at, home) in TEAMS.iter().enumerate() {
        for away in &TEAMS[at + 1..] {
            let day = matches.len() + 1;
            matches.push(knockout(
                &format!("{home}-{away}"),
                &format!("2026-04-{day:02}T20:00:00Z"),
                [home, away],
                Some([2, 1]),
            ));
        }
    }
    let record = Stage {
        changed: "2026-05-01T00:00:00Z".parse().unwrap(),
        matches,
    };
    site.folder.save_stage(&site.stages[0], &record).unwrap();
    site
}

/// In seed order, in [`load_before_playoffs`].
const TEAMS: [&str; 4] = [PORTLAND, WASHINGTON, CHICAGO, WESTERN_NEW_YORK];

fn knockout(id: &str, kickoff: &str, [home, away]: [&str; 2], score: Option<[u32; 2]>) -> Match {
    Match {
        id: id.into(),
        kickoff: kickoff.parse().unwrap(),
        matchday: None,
        home: home.into(),
        away: away.into(),
        stadium: None,
        status: if score.is_some() {
            Status::FullTime
        } else {
            Status::PreMatch
        },
        score,
        minutes: None,
        knockout: None,
        extra_time: None,
        penalties: None,
        shootout: None,
        asa_updated: None,
        xg: None,
    }
}

/// Lists the current Playoffs' matches.
fn list_playoffs(site: &Site, matches: Vec<Match>) {
    let record = Stage {
        changed: "2026-05-10T00:00:00Z".parse().unwrap(),
        matches,
    };
    site.folder.save_stage(&site.stages[1], &record).unwrap();
}

/// Changes a stage's matches.
fn change(site: &Site, key: &str, change: fn(&mut Vec<Match>)) {
    let stage = stage(key);
    let mut record = site.folder.stage(stage).unwrap().unwrap();
    change(&mut record.matches);
    site.folder.save_stage(stage, &record).unwrap();
}

fn change_season(site: &Site, season: &str, edit: fn(&mut Vec<Match>)) {
    change(site, &format!("{season}/regular-season"), edit);
}

fn body(site: &Site, address: &str) -> String {
    let name = site.saved.built().unwrap().unwrap()[address].clone();
    String::from_utf8(site.saved.read(&name).unwrap()).unwrap()
}

/// Draws what is affected, checks it against a whole build, and returns the
/// pages that were drawn, except match pages, team pages, and the views of a team,
/// which have tests of their own.
fn rebuild(site: &Site, what: &str) -> Vec<String> {
    let drawn = rebuild_all(site, what).into_iter();
    drawn
        .filter(|page| {
            !page.contains("/matches/") && !page.contains("/teams/") && !is_team_view(page)
        })
        .collect()
}

/// The addresses in the sitemap, each with its date.
fn sitemap(site: &Site) -> Vec<(String, Option<String>)> {
    let sitemap = body(site, SITEMAP);
    let urls = sitemap
        .split("<url><loc>https://nwsl.jrduncans.com")
        .skip(1);
    urls.map(|url| {
        let (address, rest) = url.split_once("</loc>").unwrap();
        let date = rest.strip_prefix("<lastmod>");
        let date = date.map(|date| date.split_once('<').unwrap().0.to_owned());
        (address.to_owned(), date)
    })
    .collect()
}

fn is_team_view(page: &str) -> bool {
    TEAM_VIEWS.iter().any(|view| page.starts_with(view))
}

/// Whether an address has the image of a link preview.
fn is_image(address: &str) -> bool {
    address.starts_with("/share/")
}

/// The pages whose images are among these.
fn images(drawn: &[String]) -> Vec<&str> {
    let images = drawn.iter().filter_map(|page| page.strip_prefix("/share"));
    let pages = images.map(|image| image.rsplitn(3, '.').last().unwrap());
    pages.collect()
}

/// The address of the image that links to a page show, and its description.
fn image(site: &Site, page: &str) -> (String, String) {
    let page = body(site, page);
    let value = |name: &str| {
        let (_, rest) = page
            .split_once(&format!(r#"<meta property="og:image{name}" content=""#))
            .unwrap();
        rest.split_once('"').unwrap().0.to_owned()
    };
    let address = value("");
    let address = address.strip_prefix("https://nwsl.jrduncans.com").unwrap();
    (address.to_owned(), value(":alt"))
}

/// The slugs of the team pages among these, all of one season.
fn team_pages(drawn: &[String], season: &str) -> Vec<String> {
    let start = format!("/seasons/{season}/teams/");
    let slugs = drawn.iter().filter_map(|page| page.strip_prefix(&start));
    slugs.map(Into::into).collect()
}

/// How many programs [`rebuild_all`] has pretended to be.
static PROGRAMS: AtomicUsize = AtomicUsize::new(0);

/// The same, with those.
fn rebuild_all(site: &Site, what: &str) -> Vec<String> {
    let built = site
        .saved
        .build(&site.folder, site.catalog(), "program")
        .unwrap();
    // A new program draws every page, except images at the same address. Sharing a folder
    // saves writing the same files each time.
    let program = PROGRAMS.fetch_add(1, Ordering::Relaxed).to_string();
    let whole = Saved::new(site.directory.path().join("whole"));
    whole.build(&site.folder, site.catalog(), &program).unwrap();
    // A file's name comes from its contents.
    assert_eq!(site.saved.built(), whole.built(), "{what}");
    let list = site.saved.built().unwrap().unwrap();
    for name in list.values() {
        site.saved.read(name).unwrap();
    }
    for (address, _) in sitemap(site) {
        // Some made-up seasons have no playoff places, so nothing to forecast.
        let is_made_up = address == LAB;
        assert!(
            list.contains_key(&address) || is_made_up,
            "{what}: no {address}"
        );
    }
    built.drawn
}

#[test]
fn only_affected_pages_are_drawn_and_the_site_is_whole() {
    type Change = fn(&mut Vec<Match>);
    let site = load_with_playoffs();
    rebuild(&site, "first");
    assert_eq!(rebuild(&site, "nothing"), [""; 0]);

    // Scoring trend's page has only its notes, which few changes reach.
    let goals = [DISTRIBUTION, HOME, SCORING];
    let season = [STANDINGS, MATCHES];
    let cases: [(&str, Vec<&str>, Change); 10] = [
        // Without one match's penalties, the season isn't on that basis.
        (
            "penalties",
            with_data(&[&[DISTRIBUTION, HOME, SCORING, MATCHES]]),
            |m| {
                m[1].xg.as_mut().unwrap().penalty = None;
            },
        ),
        // The same team won, so nobody's points change. The forecast is an early look at the
        // next season, from places and xG.
        (
            "score",
            with_data(&[&COMPARE, &goals, &season, &[FRONT, RACE]]),
            |m| {
                m[0].score = Some([9, 0]);
            },
        ),
        (
            "xg",
            with_data(&[
                &COMPARE,
                &[HOME, SCORING],
                &season,
                &[FRONT, FORECAST, RACE],
            ]),
            |m| {
                m[0].xg.as_mut().unwrap().all = [4.5, 0.25];
            },
        ),
        (
            "xg points",
            with_data(&[&COMPARE, &[HOME, PARITY, TEAM_SEASONS], &[STANDINGS]]),
            |m| {
                m[0].xg.as_mut().unwrap().points = None;
            },
        ),
        (
            "no xg",
            with_data(&[
                &COMPARE,
                &[HOME, EXPLORE_MATCHES, SCORING, TREND],
                &season,
                &[FRONT, FORECAST, RACE],
            ]),
            |m| m[0].xg = None,
        ),
        (
            "teams",
            // The home team did as well as before, and the match has no xG by now.
            with_data(&[
                &COMPARE,
                &[PARITY, THRESHOLDS, TEAM_SEASONS],
                &season,
                &[FRONT, RACE],
            ]),
            |m| {
                let Match { home, away, .. } = &mut m[0];
                std::mem::swap(home, away);
            },
        ),
        // Explore dates a match where it was played. Nobody's default page has it. The
        // home page charts the race, so it is drawn whenever that is.
        (
            "kickoff",
            [&[FRONT], &EXPLORE_DATA[..], &[MATCHES, RACE]].concat(),
            |m| {
                m[0].kickoff = "2016-04-16T17:00:00Z".parse().unwrap();
            },
        ),
        ("matchday", vec![FRONT, MATCHES, RACE], |m| {
            m[0].matchday = Some(99);
        }),
        // A stadium that nothing is known about has the home team's usual time zone.
        ("stadium", vec![], |m| m[0].stadium = Some("another".into())),
        // Nothing uses this.
        ("update time", vec![], |m| m[0].asa_updated = None),
    ];
    for (what, pages, change) in cases {
        let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
        change(&mut record.matches);
        site.folder.save_stage(season_2016(), &record).unwrap();
        assert_eq!(rebuild(&site, what), pages, "{what}");
    }
}

#[test]
fn a_match_at_a_new_stadium_is_dated_by_what_is_known_about_it() {
    let site = load();
    let bring_up_to_date = |program: &str| {
        let built = site.saved.build(&site.folder, site.catalog(), program);
        built.unwrap()
    };
    let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
    // It was 11:30 p.m. in Kansas City.
    let m = record.matches.iter_mut().find(|m| m.id == "e7MzRogPMr");
    m.unwrap().kickoff = "2016-04-17T04:30:00Z".parse().unwrap();
    site.folder.save_stage(season_2016(), &record).unwrap();
    assert_eq!(bring_up_to_date("same").unsure_zones, [""; 0]);

    let m = record.matches.iter_mut().find(|m| m.id == "e7MzRogPMr");
    m.unwrap().stadium = Some("new".into());
    site.folder.save_stage(season_2016(), &record).unwrap();
    let built = bring_up_to_date("same");
    let guess = "stadium new (America/Chicago, from the home team)";
    assert_eq!(built.unsure_zones, [guess]);
    assert_eq!(built.drawn, [""; 0], "the date is the same");

    let stadium = Stadium {
        name: "New".into(),
        state: "Rhode Island".into(),
        asked: record.changed,
    };
    let stadiums = [("new".to_owned(), stadium)].into();
    site.folder.save_stadiums(&stadiums).unwrap();
    let built = bring_up_to_date("same");
    assert_eq!(built.unsure_zones, [""; 0]);
    let shared = built
        .drawn
        .iter()
        .filter(|page| !page.contains("/matches/"));
    assert!(shared.filter(|page| !is_team_view(page)).eq(&EXPLORE_DATA));
    // It gives the same site as building it from nothing.
    assert_eq!(bring_up_to_date("another").changed, [""; 0]);
}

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

#[test]
fn a_renamed_team_affects_only_the_pages_that_show_it() {
    let site = load_with_playoffs();
    rebuild(&site, "first");
    let rename = |change: fn(&mut Teams)| {
        let mut teams = site.folder.teams().unwrap();
        change(&mut teams);
        site.folder.save_teams(&teams).unwrap();
    };
    rename(|teams| teams.get_mut("aDQ0lzvQEv").unwrap().name = "Spirit".into());
    assert_eq!(
        rebuild(&site, "renamed"),
        with_data(&[
            &COMPARE,
            &[EXPLORE_MATCHES, PARITY, THRESHOLDS, TEAM_SEASONS],
            &[BRACKET, FORECAST],
            &[FRONT, STANDINGS, MATCHES, RACE]
        ])
    );
    rename(|teams| {
        let team = teams["aDQ0lzvQEv"].clone();
        teams.insert("new".into(), team);
    });
    assert_eq!(rebuild(&site, "added"), [""; 0]);
}

#[test]
fn a_build_that_stopped_partway_is_made_right() {
    let site = load();
    let score = |goals| {
        let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
        record.matches[0].score = Some([goals, 0]);
        site.folder.save_stage(season_2016(), &record).unwrap();
    };
    let drawn = site.directory.path().join("site/drawn.json");
    score(1);
    rebuild(&site, "one");
    let before = std::fs::read(&drawn).unwrap();
    let list = site.saved.built().unwrap().unwrap();
    let pages: Vec<_> = list
        .values()
        .map(|name| (name, site.saved.read(name).unwrap()))
        .collect();
    score(9);
    rebuild(&site, "nine");
    // As if it had stopped before saving what the pages were drawn from, and
    // before removing the old pages. Then the score went back.
    std::fs::write(&drawn, before).unwrap();
    for (name, body) in pages {
        std::fs::write(site.directory.path().join("site/files").join(name), body).unwrap();
    }
    score(1);
    assert_eq!(rebuild_all(&site, "one again"), [""; 0]);
}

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

#[test]
fn the_live_table_is_per_match_until_the_season_is_over() {
    let site = load_underway();
    rebuild(&site, "first");
    let page = body(&site, LIVE);
    assert!(page.contains(r#"data-standings-mode="per-game""#));
    assert!(page.contains(" · through\u{a0}Apr\u{a0}1</span>"));
    assert!(page.contains(">SD</th>"));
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
    assert!(!page.contains(">SD</th>"));
    assert!(!page.contains("through"));
}

#[test]
fn a_season_before_its_first_result_has_every_page() {
    let site = load_underway();
    change_season(&site, "2026", |m| {
        for m in m {
            m.status = Status::PreMatch;
            m.score = None;
        }
    });
    rebuild(&site, "first");
    let page = body(&site, LIVE);
    assert!(page.contains("<h1>2026 standings</h1>"));
    let starts = r#"<p class="title-note">The season starts April\u{a0}1.</p>"#;
    let starts = starts.replace("\\u{a0}", " ");
    assert!(page.contains(&starts), "{page}");
    // By name, and none has a place.
    let teams: Vec<_> = page.split(r#"title=""#).skip(1).collect();
    let teams: Vec<_> = teams
        .iter()
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    let teams: Vec<_> = teams
        .into_iter()
        .filter(|title| !title.contains("Git") && !title.starts_with("Goals"))
        .collect();
    assert!(teams.is_sorted(), "{teams:?}");
    assert_eq!(page.matches("<tr><td>–</td>").count(), 4);
    assert!(!page.contains("Schedule difficulty"));
    let built = site.saved.built().unwrap().unwrap();
    assert!(!built.contains_key(DIFFICULTY));
    let redirects = body(&site, "/_redirects");
    let line = format!("{DIFFICULTY} {LIVE} 307\n");
    assert!(redirects.contains(&line), "{redirects}");

    let page = body(&site, LIVE_RACE);
    assert!(page.contains(&starts), "{page}");
    assert!(page.contains("Latest chances: <strong>Preseason</strong>"));
    assert_eq!(page.matches("data-history-value>").count(), 8);
    assert!(!page.contains("<polyline"));

    let page = body(&site, CLINCHING);
    assert!(page.contains(&starts), "{page}");
    assert!(page.contains("After the first matches, this page shows"));
    let menu = r#"aria-current="page">Clinching</a>"#;
    assert!(page.contains(menu), "{page}");
    let forecast = body(&site, LAB);
    assert!(forecast.contains("<h1>2026 preseason odds</h1>"));
    assert!(forecast.contains(&starts), "{forecast}");
    assert!(
        forecast.contains("how each team played in 2025.</p>"),
        "{forecast}"
    );
    // The other models start every team as average.
    assert!(!body(&site, RESULTS_MODEL).contains("Roster changes"));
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
fn the_home_page_follows_the_season() {
    let site = load_before_playoffs();
    rebuild(&site, "before the playoffs");
    let page = body(&site, FRONT);
    assert!(page.contains(r#"<link rel="canonical" href="https://nwsl.jrduncans.com/">"#));
    assert!(page.contains("<h2>Playoff bracket</h2>"));
    assert!(page.contains("Final regular-season standings"));
    assert!(page.contains(r#"<h3 class="bracket-slot-label">Semifinal 1</h3>"#));
    assert!(!page.contains("won the championship"));

    // Matches that don't fit the bracket leave it out, and lead to the list.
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
    let page = body(&site, FRONT);
    assert!(page.contains("no bracket here yet"));
    assert!(page.contains(&format!(r#"<a href="{LIVE_MATCHES}">"#)));
    assert!(!page.contains("data-bracket-node"));

    let mut other = finished_semifinal(None);
    other.id = "two".into();
    other.home = WASHINGTON.into();
    other.away = CHICAGO.into();
    let mut last = finished_semifinal(None);
    last.id = "final".into();
    last.kickoff = "2026-05-16T20:00:00Z".parse().unwrap();
    last.away = WASHINGTON.into();
    list_playoffs(&site, vec![finished_semifinal(None), other, last]);
    rebuild(&site, "over");
    let page = body(&site, FRONT);
    assert!(page.contains("The 2026 season is over. Portland Thorns FC won the championship"));
    assert!(page.contains("2026 final standings"));
    assert!(!page.contains("data-bracket-node"));
    assert!(page.contains("matches/final"));
}

#[test]
fn the_sitemap_dates_each_page_by_what_changed() {
    let site = load_underway();
    rebuild(&site, "first");
    let date = |address: &str| {
        let listed = sitemap(&site);
        let found = listed.into_iter().find(|(other, _)| other == address);
        found.unwrap_or_else(|| panic!("no {address}")).1
    };
    // A past season's is the day of its last match, whenever it was loaded.
    let past = "/seasons/2025/regular-season";
    assert_eq!(date(past).unwrap(), "2025-04-01");
    assert_eq!(date(&format!("{past}/matches/2025-one")), date(past));
    for address in [
        LIVE,
        LIVE_MATCHES,
        DIFFICULTY,
        "/explore",
        "/explore/parity",
    ] {
        assert_eq!(date(address).unwrap(), "2026-04-02T00:00:00Z", "{address}");
    }
    assert_eq!(date("/model-evaluation"), None);

    let mut record = site.folder.stage(&site.stages[0]).unwrap().unwrap();
    record.changed = "2026-04-21T00:00:00Z".parse().unwrap();
    site.folder.save_stage(&site.stages[0], &record).unwrap();
    assert_eq!(rebuild(&site, "changed"), [SITEMAP]);
    assert_eq!(date(LIVE).unwrap(), "2026-04-21T00:00:00Z");
    assert_eq!(date(past).unwrap(), "2025-04-01");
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

/// Seeds 1 and 4, in the first semifinal.
fn finished_semifinal(minutes: Option<u32>) -> Match {
    let mut m = knockout(
        "one",
        "2026-05-09T20:00:00Z",
        [PORTLAND, WESTERN_NEW_YORK],
        Some([2, 1]),
    );
    m.knockout = Some(true);
    m.minutes = minutes;
    m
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

const CLINCHING: &str = "/seasons/2026/regular-season/clinching";

/// A made-up current season of four teams that play each other twice, a
/// matchday a week, with the first `played` matchdays played. Portland won all
/// three of its matches, and the rest were draws.
fn load_clinching(played: usize) -> Site {
    let mut site = load();
    let stages = [catalog::Stage {
        season: "2026",
        kind: Kind::RegularSeason,
        size: Size::Even {
            teams: 4,
            matches_each: 6,
            awarded: &[],
        },
        league: Some(catalog::League {
            outcomes: &[
                catalog::Outcome {
                    label: "Shield",
                    phrase: "the Shield",
                    places: 1,
                },
                catalog::Outcome {
                    label: "Playoffs",
                    phrase: "a playoff spot",
                    places: 2,
                },
            ],
            deductions: &[],
        }),
    }];
    site.stages = Box::leak(Box::new(stages));
    // A week apart, from April 1.
    let kickoff = |round: usize, at: usize| {
        let (month, day) = match 1 + 7 * round {
            day if day > 30 => (5, day - 30),
            day => (4, day),
        };
        format!("2026-{month:02}-{day:02}T{:02}:00:00Z", 18 + at % 2)
    };
    let rounds = [[(0, 1), (2, 3)], [(0, 2), (1, 3)], [(0, 3), (1, 2)]];
    let reversed = rounds.map(|round| round.map(|(home, away)| (away, home)));
    let pairs = rounds.iter().chain(&reversed).flatten();
    let matches = pairs.zip(0_usize..).map(|(&(home, away), at)| {
        let round = at / 2;
        let score = (round < played).then_some(if home == 0 { [1, 0] } else { [1, 1] });
        Match {
            matchday: Some(u32::try_from(round + 1).unwrap()),
            ..knockout(
                &format!("m{at:02}"),
                &kickoff(round, at),
                [TEAMS[home], TEAMS[away]],
                score,
            )
        }
    });
    let record = Stage {
        changed: "2026-05-01T00:00:00Z".parse().unwrap(),
        matches: matches.collect(),
    };
    site.folder.save_stage(&site.stages[0], &record).unwrap();
    site
}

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

const LAB: &str = "/forecast";
const LAB_DATA: &str = "/forecast/data/2026-regular-season.json";
const RESULTS_MODEL: &str = "/forecast/results-poisson-home-two-seasons-v1";
const RECENT_FORM: &str = "/forecast/xg-poisson-recent-form-v1";

/// A regular season in progress has a forecast page for each model, which the
/// season engine draws from its data file, as the browser does. This
/// covers which changes draw them again, and that they end with the season.
#[test]
fn the_forecast_has_a_page_for_each_model_until_the_season_is_over() {
    type Change = fn(&mut Vec<Match>);
    let site = load_clinching(3);
    let drawn = rebuild(&site, "three played");
    for address in [LAB, LAB_DATA, RESULTS_MODEL, RECENT_FORM] {
        assert!(drawn.contains(&address.into()), "{address}: {drawn:?}");
    }
    let page = body(&site, LAB);
    assert!(page.contains("<h1>2026 playoff and Shield odds</h1>"));
    assert!(page.contains(r#"<a href="/forecast" aria-current="page">Forecast</a>"#));
    assert!(page.contains(r#"data-scenario-data="/forecast/data/2026-regular-season.json""#));
    assert!(page.contains(r#"data-scenario-model="xg-poisson-schedule-load-carry-over-v2""#));
    let page = body(&site, RESULTS_MODEL);
    assert!(page.contains(r#"<a href="/forecast" aria-current="true">Forecast</a>"#));
    assert!(page.contains(r#"data-scenario-data="/forecast/data/2026-regular-season.json""#));
    let redirects = body(&site, "/_redirects");
    // The default model's address, and those that the lab no longer has.
    for model in [
        "xg-poisson-schedule-load-carry-over-v2",
        "xg-poisson-schedule-load-carry-over-v1",
        "current-pace-v1",
    ] {
        let line = format!("{LAB}/{model} {LAB} 303");
        assert!(redirects.contains(&line), "{line}: {redirects}");
    }
    // Where they were before.
    let below = |address: &str| address.trim_start_matches(LAB).to_owned();
    for (old, new) in [
        (below(LAB), LAB),
        (below(RESULTS_MODEL), RESULTS_MODEL),
        ("/data/lab.json".into(), LAB_DATA),
    ] {
        let line = format!("{LIVE}/forecast{old} {new} 301\n");
        assert!(redirects.contains(&line), "{line}: {redirects}");
    }

    // A page has only its own model's numbers, so xG doesn't draw the pages of
    // the models that use only results.
    let cases: [(&str, &[&str], &[&str], Change); 3] = [
        (
            "score",
            &[LAB, LAB_DATA, RESULTS_MODEL, RECENT_FORM],
            &[],
            |m| {
                m[0].score = Some([2, 0]);
            },
        ),
        ("xg", &[LAB, LAB_DATA, RECENT_FORM], &[RESULTS_MODEL], |m| {
            m[0].xg = Some(Xg {
                all: [1.5, 0.5],
                points: None,
                penalty: None,
            });
        }),
        ("stadium", &[], &[LAB, LAB_DATA, RESULTS_MODEL], |m| {
            m[10].stadium = Some("another".into());
        }),
    ];
    for (what, redrawn, kept, edit) in cases {
        change_season(&site, "2026", edit);
        let drawn = rebuild(&site, what);
        for address in redrawn {
            assert!(drawn.contains(&(*address).into()), "{what}: {address}");
        }
        for address in kept {
            assert!(!drawn.contains(&(*address).into()), "{what}: {address}");
        }
    }

    change_season(&site, "2026", |m| {
        for m in m.iter_mut().skip(6) {
            m.status = Status::FullTime;
            m.score = Some([0, 0]);
        }
    });
    rebuild(&site, "over");
    let built = site.saved.built().unwrap().unwrap();
    for address in [LAB_DATA, RESULTS_MODEL] {
        assert!(!built.contains_key(address), "{address}");
    }
    // This season has no Playoffs, so nothing is left to forecast.
    assert!(body(&site, LAB).contains("<h1>An early look at 2027</h1>"));
    let redirects = body(&site, "/_redirects");
    let line = format!("{RESULTS_MODEL} {LAB} 307\n");
    assert!(redirects.contains(&line), "{line}: {redirects}");
}

const PLAYOFFS_LAB_DATA: &str = "/forecast/data/2026-playoffs.json";

/// The current Playoffs have a forecast from the moment the regular season's
/// table is final until they are over, at the same address as the regular season's.
/// This covers which changes draw them again, the odds being withheld, and the end.
#[test]
fn the_playoffs_have_a_forecast_until_they_are_over() {
    let site = load_before_playoffs_with(PLACES);
    let drawn = rebuild(&site, "first");
    for address in [LAB, PLAYOFFS_LAB_DATA, RESULTS_MODEL] {
        assert!(drawn.contains(&address.into()), "{address}: {drawn:?}");
    }
    let page = body(&site, LAB);
    assert!(
        page.contains("<title>2026 NWSL championship forecast"),
        "{page}"
    );
    assert!(page.contains(r#"<a href="/forecast" aria-current="page">Forecast</a>"#));
    assert!(page.contains("<h1>2026 championship odds</h1>"));
    assert!(
        page.contains("Four teams left. The semifinals are next."),
        "{page}"
    );
    assert!(page.contains(r#"data-scenario-kind="playoffs""#));
    let lab: serde_json::Value = serde_json::from_str(&body(&site, PLAYOFFS_LAB_DATA)).unwrap();
    // Teams are numbered in order of ID.
    assert_eq!(lab["seeds"], serde_json::json!([1, 2, 0, 3]), "{lab}");
    assert!(lab.get("warning").is_none(), "{lab}");
    let redirects = body(&site, "/_redirects");
    for line in [
        "/seasons/2026/regular-season/forecast /forecast 301",
        "/seasons/2026/playoffs/forecast /forecast 301",
        "/seasons/2026/playoffs/forecast/data/lab.json /forecast/data/2026-playoffs.json 301",
        "/forecast/xg-poisson-schedule-load-carry-over-v2 /forecast 303",
        "/forecast/xg-poisson-schedule-load-carry-over-v1 /forecast 303",
        "/forecast/current-pace-v1 /forecast 303",
        "/seasons/2026/regular-season/schedule-difficulty /seasons/2026/regular-season 307",
    ] {
        assert!(redirects.contains(line), "{line}: {redirects}");
    }

    // When ASA's last answer about the Playoffs couldn't be used, so are the odds.
    let fail = |failed: bool| {
        let mut checks = site.folder.checks().unwrap();
        let times = checks.entry("2026/playoffs".into()).or_default();
        times.matches_failed = failed.then(|| "2026-05-02T00:00:00Z".parse().unwrap());
        site.folder.save_checks(&checks).unwrap();
    };
    fail(true);
    rebuild(&site, "failed");
    let lab: serde_json::Value = serde_json::from_str(&body(&site, PLAYOFFS_LAB_DATA)).unwrap();
    let warning = lab["warning"].as_str().unwrap_or_default();
    assert!(warning.contains("may be out of date"), "{lab}");
    fail(false);

    // Each model's seed hashes the match in each slot, so a listed match draws every
    // page again.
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
    for address in [LAB, PLAYOFFS_LAB_DATA, RESULTS_MODEL] {
        assert!(drawn.contains(&address.into()), "{address}: {drawn:?}");
    }

    // A level match without a shootout leaves the odds withheld.
    let mut level = finished_semifinal(None);
    level.score = Some([1, 1]);
    list_playoffs(&site, vec![level]);
    rebuild(&site, "level");
    let lab: serde_json::Value = serde_json::from_str(&body(&site, PLAYOFFS_LAB_DATA)).unwrap();
    let warning = lab["warning"].as_str().unwrap_or_default();
    assert!(
        warning.contains("disagree with the verified bracket"),
        "{lab}"
    );
    assert!(lab["models"][0].get("advance").is_none(), "{lab}");
    assert!(body(&site, LAB).contains("Championship odds are withheld"));

    let mut finished = finished_semifinal(None);
    finished.score = Some([2, 1]);
    let final_match = knockout(
        "three",
        "2026-05-16T20:00:00Z",
        [PORTLAND, WASHINGTON],
        Some([1, 0]),
    );
    let second = knockout(
        "two",
        "2026-05-09T20:00:00Z",
        [WASHINGTON, CHICAGO],
        Some([2, 1]),
    );
    list_playoffs(&site, vec![finished, second, final_match]);
    rebuild(&site, "over");
    let built = site.saved.built().unwrap().unwrap();
    for address in [PLAYOFFS_LAB_DATA, RESULTS_MODEL] {
        assert!(!built.contains_key(address), "{address}");
    }
    // The same address has an early look at the next season until its schedule is out.
    let page = body(&site, LAB);
    assert!(page.contains("<h1>An early look at 2027</h1>"), "{page}");
    assert!(page.contains("The full forecast starts when the schedule is out."));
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
    let lab = body(&site, LAB);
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
