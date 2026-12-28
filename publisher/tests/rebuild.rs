//! Changes records and draws only the pages that the change affects, which has to
//! give the same site as drawing all of them.
//!
//! The seasons and helpers that every area's tests use are here, with the tests of the
//! whole site. The rest are by area, in `rebuild/`.

mod clinching;
mod explore;
mod forecasts;
mod match_lists;
mod match_pages;
mod playoffs;
mod regular_season;
mod team_pages;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::common::{Site, load, scheduled, season_2016, stage};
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
const RESULTS_MODEL: &str = "/forecast/results-poisson-home-two-seasons-v1";
const BRACKET: &str = "/seasons/2016/playoffs";

const LIVE: &str = "/seasons/2026/regular-season";
const DIFFICULTY: &str = "/seasons/2026/regular-season/schedule-difficulty";
const LIVE_MATCHES: &str = "/seasons/2026/matches";

const LIVE_RACE: &str = "/seasons/2026/regular-season/race";
const LIVE_BRACKET: &str = "/seasons/2026/playoffs";
const CLINCHING: &str = "/seasons/2026/regular-season/clinching";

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
        status: Status::FullTime,
        score: Some([2, 1]),
        minutes: Some(95),
        knockout: Some(true),
        ..scheduled(id, kickoff.parse().unwrap(), [home, away])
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
                matchday: Some(1),
                status: if is_played {
                    Status::FullTime
                } else {
                    Status::PreMatch
                },
                score: is_played.then_some([2, 1]),
                ..scheduled(
                    &format!("{season}-{id}"),
                    format!("{season}-{date}T20:00:00Z").parse().unwrap(),
                    [home, away],
                )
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

/// In seed order, in [`load_before_playoffs`].
const TEAMS: [&str; 4] = [PORTLAND, WASHINGTON, CHICAGO, WESTERN_NEW_YORK];

fn knockout(id: &str, kickoff: &str, [home, away]: [&str; 2], score: Option<[u32; 2]>) -> Match {
    Match {
        status: if score.is_some() {
            Status::FullTime
        } else {
            Status::PreMatch
        },
        score,
        ..scheduled(id, kickoff.parse().unwrap(), [home, away])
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
        let is_made_up = address == FORECAST;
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
    let forecast = body(&site, FORECAST);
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
