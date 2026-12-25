//! Brings in the season after the current one from a stand-in for ASA.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use common::{edit, season_2016, start};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::Client;
use nwsl_publisher::build::saved::Saved;
use nwsl_publisher::catalog::{Catalog, Kind, Outcome as Place, Size, Stage};
use nwsl_publisher::pass::Pass;
use nwsl_publisher::records::{Folder, Match, Stage as Record, Status};
use nwsl_publisher::seasons;
use nwsl_publisher::sync::next_season::{self, Asked, Outcome};
use nwsl_publisher::telemetry::{Honeycomb, Trace};
use serde_json::{Value, json};
use tempfile::TempDir;

const TEAMS: [&str; 5] = ["ash", "birch", "cedar", "dogwood", "elm"];

const PLACES: &[Place] = &[Place {
    label: "Playoffs",
    phrase: "a playoff spot",
    places: 4,
}];

/// A season of five teams, where each hosts every other once.
fn season(season: &'static str) -> [Stage; 3] {
    let regular = Stage {
        season,
        size: Size::Even {
            teams: TEAMS.len(),
            matches_each: 8,
            awarded: &[],
        },
        league: Some(nwsl_publisher::catalog::League {
            outcomes: PLACES,
            deductions: &[],
        }),
        ..*season_2016()
    };
    let stage = |kind, size| Stage {
        kind,
        size,
        league: None,
        ..regular
    };
    [
        regular,
        stage(Kind::Playoffs, Size::Filling(3)),
        stage(Kind::CupFinal, Size::Matches(1)),
    ]
}

fn listed(seasons: &[&'static str]) -> &'static [Stage] {
    let stages = seasons.iter().flat_map(|name| season(name));
    stages.collect::<Vec<_>>().leak()
}

/// The regular season's matches, in order of kickoff.
fn schedule(teams: &[&str], year: &str) -> Vec<Value> {
    let pairs = teams
        .iter()
        .flat_map(|home| teams.iter().map(move |away| (home, away)));
    let pairs = pairs.filter(|(home, away)| home != away);
    let first: Timestamp = format!("{year}-03-01T20:00:00Z").parse().unwrap();
    let matches = pairs.zip(0..).map(|((home, away), nth)| {
        json!({
            "game_id": format!("{year}-{home}-{away}"), "status": "PreMatch",
            "date_time_utc": (first + SignedDuration::from_hours(24 * nth)).to_string(),
            "home_team_id": home, "away_team_id": away,
        })
    });
    matches.collect()
}

fn played(id: &str, kickoff: &str, [home, away]: [&str; 2]) -> Match {
    Match {
        id: id.into(),
        kickoff: kickoff.parse().unwrap(),
        matchday: None,
        home: home.into(),
        away: away.into(),
        stadium: None,
        status: Status::FullTime,
        score: Some([1, 0]),
        minutes: None,
        knockout: None,
        extra_time: None,
        penalties: None,
        shootout: None,
        asa_updated: None,
        xg: None,
    }
}

/// ASA, and records in which 2026 is over. Its Challenge Cup was never listed.
struct World {
    answers: Arc<Mutex<BTreeMap<String, (u16, String)>>>,
    /// The seasons and stages that it was asked about.
    asked: Arc<Mutex<Vec<String>>>,
    listed: &'static [Stage],
    url: String,
    directory: TempDir,
    folder: Folder,
}

fn first() -> Timestamp {
    "2026-12-19T12:00:00Z".parse().unwrap()
}

fn hours(n: i64) -> Timestamp {
    first() + SignedDuration::from_hours(n)
}

const DAY: i64 = 24;

impl World {
    fn new(listed: &'static [Stage]) -> Self {
        let answers = Arc::new(Mutex::new(BTreeMap::<String, (u16, String)>::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (shared, log) = (Arc::clone(&answers), Arc::clone(&asked));
        let url = start(move |request| {
            if request.path == "/nwsl/teams" {
                let teams = [&TEAMS[..], &["fir"]].concat();
                let teams = teams
                    .iter()
                    .map(|id| json!({"team_id": id, "team_name": id}));
                return (200, teams.collect::<Value>().to_string());
            }
            let query = request.query.replace("%20", " ");
            let value = |name: &str| {
                let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
                let found = pairs.find(|(n, _)| *n == name);
                found.map_or(String::new(), |(_, value)| value.to_owned())
            };
            let what = format!("{} {}", value("season_name"), value("stage_name"));
            log.lock().unwrap().push(what.clone());
            let answers = shared.lock().unwrap();
            answers.get(&what).cloned().unwrap_or((200, "[]".into()))
        });
        let directory = TempDir::new().unwrap();
        let folder = Folder::new(directory.path().join("records"));
        let teams = TEAMS.map(|id| {
            let team = nwsl_publisher::records::Team {
                name: id.into(),
                short_name: id.into(),
                code: id[..3].into(),
            };
            (id.to_owned(), team)
        });
        folder.save_teams(&teams.into()).unwrap();
        let world = Self {
            answers,
            asked,
            listed,
            url,
            directory,
            folder,
        };
        let [regular, playoffs, _] = season("2026");
        let matches = schedule(&TEAMS, "2026").into_iter().map(|row| {
            let text = |name: &str| row[name].as_str().unwrap().to_owned();
            let teams = [text("home_team_id"), text("away_team_id")];
            let teams = teams.each_ref().map(String::as_str);
            played(&text("game_id"), &text("date_time_utc"), teams)
        });
        world.save(&regular, matches.collect());
        world.save(&playoffs, Self::playoffs());
        world
    }

    fn playoffs() -> Vec<Match> {
        vec![
            played("semi-1", "2026-11-01T20:00:00Z", ["ash", "dogwood"]),
            played("semi-2", "2026-11-02T20:00:00Z", ["birch", "cedar"]),
            played("final", "2026-11-08T20:00:00Z", ["ash", "birch"]),
        ]
    }

    fn save(&self, stage: &Stage, matches: Vec<Match>) {
        let changed = first();
        let record = Record { changed, matches };
        self.folder.save_stage(stage, &record).unwrap();
    }

    fn answer(&self, what: &str, status: u16, body: &impl ToString) {
        let answer = (status, body.to_string());
        self.answers.lock().unwrap().insert(what.into(), answer);
    }

    fn ask(&self, now: Timestamp) -> Option<Asked> {
        let client = Client::new(&self.url).without_waiting();
        next_season::ask(&self.folder, &client, self.listed, now).unwrap()
    }

    /// What came of asking, and how many matches there were.
    fn outcome(&self, now: Timestamp) -> Option<(Outcome, usize)> {
        let found = self.ask(now)?.found.unwrap();
        Some((found.outcome, found.matches))
    }

    fn catalog(&self) -> Catalog {
        seasons::read(&self.folder, self.listed).unwrap()
    }
}

const NEXT: &str = "2027 Regular Season";

fn world() -> World {
    World::new(listed(&["2027", "2026"]))
}

#[test]
fn it_asks_once_a_day_until_asa_has_the_schedule() {
    let world = world();
    assert_eq!(world.catalog().current(), Some("2026"));
    assert_eq!(world.outcome(hours(0)), Some((Outcome::None, 0)));
    assert_eq!(world.outcome(hours(DAY - 1)), None);
    assert_eq!(world.outcome(hours(DAY)), Some((Outcome::None, 0)));
    assert_eq!(world.catalog().current(), Some("2026"));

    world.answer(NEXT, 200, &json!(schedule(&TEAMS, "2027")));
    assert_eq!(world.outcome(hours(2 * DAY - 1)), None);
    let added = Some((Outcome::Added, 20));
    assert_eq!(world.outcome(hours(2 * DAY)), added);
    assert_eq!(world.catalog().current(), Some("2027"));
    // The season after that one isn't due until it is over.
    assert_eq!(world.outcome(hours(9 * DAY)), None);
}

#[test]
fn it_does_not_ask_while_the_season_is_on() {
    let world = world();
    let [regular, playoffs, cup] = season("2026");
    let record = world.folder.stage(&regular).unwrap().unwrap();
    let mut left = record.matches.clone();
    left[3].status = Status::PreMatch;
    left[3].score = None;
    let mut cup_left = vec![played("cup", "2026-12-30T20:00:00Z", ["ash", "elm"])];
    cup_left[0].status = Status::PreMatch;
    for (stage, matches, whole) in [
        (&regular, left, record.matches),
        // ASA lists the final only once its teams are known.
        (
            &playoffs,
            World::playoffs()[..2].to_vec(),
            World::playoffs(),
        ),
        (&cup, cup_left, Vec::new()),
    ] {
        world.save(stage, matches);
        assert!(world.ask(hours(0)).is_none(), "{}", stage.key());
        world.save(stage, whole);
    }
    assert!(world.ask(hours(0)).is_some());
}

#[test]
fn part_of_a_schedule_waits_and_says_once_that_it_is_stuck() {
    let world = world();
    let whole = schedule(&TEAMS, "2027");
    world.answer(NEXT, 200, &json!(whole[..12]));
    let asked = world.ask(hours(0)).unwrap().found.unwrap();
    assert_eq!((asked.outcome, asked.matches), (Outcome::Incomplete, 12));
    assert_eq!(asked.reason.unwrap(), "it has 12 matches, not 20");
    let outcomes = (1..6).map(|day| world.outcome(hours(day * DAY)).unwrap().0);
    let (incomplete, stuck) = (Outcome::Incomplete, Outcome::Stuck);
    assert_eq!(
        outcomes.collect::<Vec<_>>(),
        [incomplete, incomplete, stuck, incomplete, incomplete]
    );
    assert_eq!(world.catalog().current(), Some("2026"));

    // It goes away and comes back, so the three days start again.
    world.answer(NEXT, 200, &"[]");
    assert_eq!(world.outcome(hours(6 * DAY)), Some((Outcome::None, 0)));
    world.answer(NEXT, 200, &json!(whole[..12]));
    let outcomes = (7..11).map(|day| world.outcome(hours(day * DAY)).unwrap().0);
    assert_eq!(
        outcomes.collect::<Vec<_>>(),
        [incomplete, incomplete, incomplete, stuck]
    );
    world.answer(NEXT, 200, &json!(whole));
    assert_eq!(world.outcome(hours(11 * DAY)), Some((Outcome::Added, 20)));
}

#[test]
fn a_failure_waits_an_hour_and_does_not_start_the_day_again() {
    let world = world();
    world.answer(NEXT, 503, &"");
    let asked = world.ask(hours(0)).unwrap();
    assert!(!asked.answered && asked.found.is_err());
    assert!(world.ask(first() + SignedDuration::from_mins(59)).is_none());
    world.answer(NEXT, 200, &"not JSON");
    let asked = world.ask(hours(1)).unwrap();
    assert!(asked.answered && asked.found.is_err());

    // Losing what it knew only means asking again.
    world.answer(NEXT, 200, &json!(schedule(&TEAMS, "2027")[..12]));
    let incomplete = Some((Outcome::Incomplete, 12));
    assert_eq!(world.outcome(hours(2)), incomplete);
    let notes = world.directory.path().join("records/next-season.json");
    std::fs::remove_file(notes).unwrap();
    assert_eq!(world.outcome(hours(3)), incomplete);
}

#[test]
fn a_new_team_is_loaded() {
    let world = world();
    let teams = ["ash", "birch", "cedar", "dogwood", "fir"];
    world.answer(NEXT, 200, &json!(schedule(&teams, "2027")));
    assert_eq!(world.outcome(hours(0)), Some((Outcome::Added, 20)));
    assert!(world.folder.teams().unwrap().contains_key("fir"));

    // ASA doesn't know this one either.
    let world = self::world();
    let teams = ["ash", "birch", "cedar", "dogwood", "ginkgo"];
    world.answer(NEXT, 200, &json!(schedule(&teams, "2027")));
    assert_eq!(world.outcome(hours(0)), Some((Outcome::Incomplete, 20)));
    assert_eq!(world.catalog().current(), Some("2026"));
}

#[allow(clippy::unnecessary_wraps, reason = "a pass's clock can fail")]
fn clock() -> Result<Timestamp, String> {
    Ok(first())
}

/// The site after a pass, and what the pass told Honeycomb.
fn pass(world: &World) -> (BTreeMap<String, String>, String) {
    let saved = Saved::new(world.directory.path().join("site"));
    let pass = Pass {
        folder: world.folder.clone(),
        saved: saved.clone(),
        listed: world.listed,
        asa: Client::new(&world.url).without_waiting(),
        cloudflare: None,
        until_loaded: false,
        program: "one".into(),
    };
    let mut trace = Trace::start("v1");
    assert_eq!(pass.run(clock, &mut trace), Ok(Vec::new()));
    let told = Arc::new(Mutex::new(String::new()));
    let keep = Arc::clone(&told);
    let honeycomb = Honeycomb::new("key").at(start(move |request| {
        *keep.lock().unwrap() = request.body;
        (200, "{}".into())
    }));
    honeycomb.send(trace, None).unwrap();
    let list = saved.built().unwrap().unwrap();
    let files = list.into_iter().map(|(address, name)| {
        let body = saved.read(&name).unwrap();
        (address, String::from_utf8_lossy(&body).into_owned())
    });
    let told = told.lock().unwrap().clone();
    (files.collect(), told)
}

fn mark_as_checked(world: &World) {
    let mut checks = world.folder.checks().unwrap();
    for stage in season("2026") {
        let check = nwsl_publisher::records::StageChecks {
            matches: Some(first()),
            xg: Some(first()),
            ..Default::default()
        };
        checks.insert(stage.key(), check);
    }
    world.folder.save_checks(&checks).unwrap();
}

#[test]
fn a_season_arrives_and_is_built_in_one_pass() {
    let world = world();
    mark_as_checked(&world);
    let (site, told) = pass(&world);
    let home = |site: &BTreeMap<String, String>| {
        let redirects = site["/_redirects"].lines();
        let home = redirects.filter_map(|line| line.strip_prefix("/seasons "));
        home.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(home(&site), ["/seasons/2026/playoffs 303"]);
    assert!(!site.keys().any(|address| address.contains("2027")));
    assert!(told.contains("publisher.next_season") && told.contains(r#""none""#));

    // Another pass, a day later as far as it can tell.
    std::fs::remove_file(world.directory.path().join("records/next-season.json")).unwrap();
    world.answer(NEXT, 200, &json!(schedule(&TEAMS, "2027")));
    world.asked.lock().unwrap().clear();
    let (site, told) = pass(&world);
    for text in [
        "publisher.next_season",
        "nwsl.publisher.next_season.match_count",
        "nwsl.publisher.next_season.outcome",
        r#""added""#,
    ] {
        assert!(told.contains(text), "{text}");
    }
    assert_eq!(home(&site), ["/seasons/2027/regular-season 303"]);
    // The home page looks ahead, and the season before is one of the past ones.
    assert!(site["/"].contains("The 2027 season starts "));
    assert!(site["/"].contains(r#"<a href="/seasons/2026/regular-season">2026</a>"#));
    let overview = &site["/seasons/2027/regular-season"];
    assert!(overview.contains("<h1>2027 standings</h1>"));
    assert!(overview.contains("The season starts "));
    // The season before is a past one, without the Challenge Cup it never had.
    let before = &site["/seasons/2026/regular-season"];
    assert!(before.contains("final standings"));
    assert!(before.contains("/seasons/2027/regular-season"));
    assert!(!before.contains("/seasons/2026/challenge-cup-final"));
    assert!(site["/forecast"].contains("<h1>2027 preseason odds</h1>"));
    assert!(site["/explore"].contains("/seasons/2027/regular-season"));
    // It looks for the new Challenge Cup right away.
    let asked = world.asked.lock().unwrap().clone();
    let cup = "2027 NWSL Challenge Cup Final";
    assert!(asked.iter().any(|what| what == cup), "{asked:?}");
    let again = asked.iter().filter(|what| *what == NEXT).count();
    assert_eq!(again, 1, "{asked:?}");
}

#[test]
fn a_failure_does_not_fail_the_pass() {
    let world = world();
    mark_as_checked(&world);
    world.answer(NEXT, 503, &"");
    let (site, told) = pass(&world);
    assert!(site.contains_key("/seasons/2026/playoffs"));
    assert!(told.contains("upstream_failure"));
}

#[test]
fn a_season_that_nobody_listed_is_worked_out_from_the_one_before() {
    // 2027 is much like 2026, but larger.
    let world = World::new(listed(&["2026"]));
    let teams = ["ash", "birch", "cedar", "dogwood", "elm", "fir"];
    let whole = schedule(&teams, "2027");
    world.answer(NEXT, 200, &json!(whole[..29]));
    assert_eq!(world.outcome(hours(0)), Some((Outcome::Incomplete, 29)));
    world.answer(NEXT, 200, &json!(whole));
    assert_eq!(world.outcome(hours(DAY)), Some((Outcome::Added, 30)));

    let catalog = world.catalog();
    assert_eq!(catalog.current(), Some("2027"));
    let stages: Vec<_> = catalog.season("2027").collect();
    let kinds: Vec<_> = stages
        .iter()
        .map(|stage| (stage.kind, stage.size))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                Kind::RegularSeason,
                Size::Even {
                    teams: 6,
                    matches_each: 10,
                    awarded: &[]
                }
            ),
            (Kind::Playoffs, Size::Filling(3)),
            (Kind::CupFinal, Size::Matches(1)),
        ]
    );
    assert_eq!(stages[0].league.unwrap().playoff_places(), 4);
    // The one before had no Challenge Cup, and its Playoffs are over.
    let before: Vec<_> = catalog.season("2026").map(|stage| stage.size).collect();
    assert_eq!(before[1..], [Size::Matches(3)]);

    // A match that moves to the other team's stadium changes none of that.
    let mut record = world.folder.stage(stages[0]).unwrap().unwrap();
    let Match { home, away, .. } = &mut record.matches[0];
    std::mem::swap(home, away);
    world.folder.save_stage(stages[0], &record).unwrap();
    assert_eq!(world.catalog(), catalog);

    // What a person lists wins.
    let mut stages = [season("2027"), season("2026")].concat();
    stages[1].size = Size::Filling(5);
    let listed = seasons::read(&world.folder, stages.leak()).unwrap();
    let playoffs = listed.season("2027").nth(1).unwrap();
    assert_eq!(playoffs.size, Size::Filling(5));
}

/// Each of a season's matches, as it was before the first.
fn as_new(answer: &str) -> String {
    edit(answer, |rows| {
        for row in rows {
            let names = ["game_id", "date_time_utc", "home_team_id", "away_team_id"];
            let mut new = json!({"status": "PreMatch"});
            for name in names {
                new[name] = row[name].clone();
            }
            *row = new;
        }
    })
}

#[test]
fn an_unlisted_season_has_to_be_home_and_away_against_everyone() {
    // In 2016, every team played 20 matches against 9 others.
    let world = World::new(listed(&["2026"]));
    world.answer(NEXT, 200, &as_new(common::MATCHES));
    assert_eq!(world.outcome(hours(0)), Some((Outcome::Incomplete, 100)));

    // As many matches as there should be, but one twice and one never.
    let mut twice = schedule(&TEAMS, "2027");
    let [home, away] = ["home_team_id", "away_team_id"].map(|name| twice[0][name].clone());
    (twice[0]["home_team_id"], twice[0]["away_team_id"]) = (away, home);
    world.answer(NEXT, 200, &json!(twice));
    let asked = world.ask(hours(DAY)).unwrap().found.unwrap();
    assert_eq!(asked.outcome, Outcome::Incomplete);
    let reason = "not every team hosts every other once";
    assert_eq!(asked.reason.unwrap(), reason);

    // The Playoffs would take everyone.
    world.answer(NEXT, 200, &json!(schedule(&TEAMS[..4], "2027")));
    let asked = world.ask(hours(2 * DAY)).unwrap().found.unwrap();
    assert_eq!(asked.reason.unwrap(), "it has only 4 teams");
}
