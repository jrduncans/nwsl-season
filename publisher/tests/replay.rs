//! Replays the 2026 season against a stand-in for ASA that behaves as badly as
//! the real one has, and worse. The matches, results and xG are the real ones.
//! When each reached ASA, and what went wrong on the way, are made up, and are
//! the same in every run. At some dates it builds the site too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::common::{
    self, Received, keep_asked_statuses, load, passing, season_2016, shots, start, third_of,
};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::Client;
use nwsl_publisher::build::Input;
use nwsl_publisher::build::snapshot::Snapshot;
use nwsl_publisher::catalog::{Catalog, Kind, League, Size, Stage};
use nwsl_publisher::records::{Folder, Match, Passing, Shots, Status};
use nwsl_publisher::saved::{List, Saved};
use nwsl_publisher::{preview, sync};
use serde_json::{Value, json};
use tempfile::TempDir;

const TEAMS: &str = include_str!("testdata/2026/teams.json");
const MATCHES: &str = include_str!("testdata/2026/matches.json");

/// It ends late enough that a check of each whole stage has seen the last
/// correction.
const START: &str = "2026-02-20T00:00:00Z";
const END: &str = "2027-01-10T00:00:00Z";

/// ASA doesn't answer at all for a night of matches.
const OUTAGE: [&str; 2] = ["2026-08-15T22:00:00Z", "2026-08-16T08:00:00Z"];

/// When ASA lists each round of the playoffs. A match that will never be played
/// is listed with the semifinals, for a while.
const QUARTERFINALS: &str = "2026-11-02T01:30:00Z";
const SEMIFINALS: &str = "2026-11-11T23:00:00Z";
const GHOST_GOES: &str = "2026-11-13T12:00:00Z";
const FINAL: &str = "2026-11-15T23:15:00Z";

/// Everything that has to go wrong at least once.
const FAULTS: [&str; 12] = [
    "corrected",
    "disagreeing penalties",
    "garbage",
    "ghost",
    "moved",
    "no penalties",
    "omitted",
    "outage",
    "relapse",
    "short list",
    "unavailable",
    "undecided",
];

/// A match, and how ASA came to know it.
struct Story {
    stage: String,
    id: String,
    /// As ASA has them in the end.
    row: Value,
    xg: Value,
    penalties: Vec<Value>,
    kickoff: Timestamp,
    listed: Timestamp,
    /// The kickoff it was listed with, and when ASA changed that.
    moved: Option<[Timestamp; 2]>,
    result: Timestamp,
    /// Until then the score is wrong.
    corrected: Timestamp,
    /// In between, ASA says it hasn't been played after all.
    relapse: [Timestamp; 2],
    has_xg: Timestamp,
    /// Until then the xG is wrong.
    xg_corrected: Timestamp,
    /// Until then the two teams' penalties disagree.
    penalties_corrected: Timestamp,
}

struct Asa {
    now: Timestamp,
    stories: Vec<Story>,
    /// Whether anything goes wrong.
    calm: bool,
    /// How many requests there have been, so that each has its own luck.
    asked: u64,
    faults: BTreeSet<&'static str>,
}

fn time(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// As ASA writes it.
fn asa_time(at: Timestamp) -> String {
    at.to_string().replace('T', " ").replace('Z', " UTC")
}

const fn minutes(n: u64) -> SignedDuration {
    SignedDuration::from_mins(n.cast_signed())
}

const fn hours(n: u64) -> SignedDuration {
    minutes(60 * n)
}

/// A number below `sides` that depends only on what it's for.
fn roll(what: &str, number: u64, sides: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in what.bytes().chain(number.to_le_bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    (hash ^ (hash >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15) % 1_000_003 % sides
}

fn stories() -> Vec<Story> {
    let all: Vec<Value> = serde_json::from_str(MATCHES).unwrap();
    let mut playoffs = 0;
    all.into_iter()
        .map(|entry| {
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            let row = entry["match"].clone();
            let (id, stage) = (text(&row["game_id"]), text(&entry["stage"]));
            let kickoff = text(&row["date_time_utc"]).replace(" UTC", "Z");
            let kickoff = time(&kickoff.replace(' ', "T"));
            let roll = |what: &str, sides| roll(&format!("{id} {what}"), 0, sides);

            let mut listed = time(START);
            if stage == "Playoffs" {
                listed = time(match playoffs {
                    0..4 => QUARTERFINALS,
                    4..6 => SEMIFINALS,
                    _ => FINAL,
                });
                playoffs += 1;
            }
            let moved = match roll("moved", 16) {
                _ if stage != "Regular Season" => None,
                // Postponed on the day, with no new date for some time.
                0 => {
                    let first = kickoff - hours(24 * (6 + roll("by", 14)));
                    Some([first, first + hours(10 + roll("told", 90))])
                }
                // Brought forward.
                1 => Some([kickoff + hours(240), kickoff - hours(24 * 10)]),
                _ => None,
            };
            let result = kickoff
                + match roll("result", 20) {
                    0 => hours(4 * 24),
                    _ => minutes(110 + roll("result", 240)),
                };
            let corrected = result
                + match roll("corrected", 20) {
                    0 => hours(20 * 24),
                    1 | 2 => hours(1 + roll("by", 40)),
                    _ => hours(0),
                };
            let relapse = match roll("relapse", 12) {
                0 => [result + hours(1), result + hours(24)],
                _ => [result; 2],
            };
            let has_xg = result
                + match roll("xg", 20) {
                    0 => hours(9 * 24),
                    1 | 2 => hours(60),
                    _ => minutes(roll("xg after", 300)),
                };
            let xg_corrected = has_xg
                + match roll("xg corrected", 20) {
                    0 => hours(20 * 24),
                    1 | 2 => hours(1 + roll("by", 60)),
                    _ => hours(0),
                };
            let penalties_corrected = has_xg
                + match roll("penalties", 10) {
                    0 => hours(1 + roll("by", 30)),
                    _ => hours(0),
                };

            let with_match = |part: &Value| {
                let mut part = part.clone();
                for name in ["game_id", "home_team_id", "away_team_id"] {
                    part[name] = row[name].clone();
                }
                part
            };
            Story {
                xg: with_match(&entry["xg"]),
                penalties: entry["penalties"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(with_match)
                    .collect(),
                stage,
                id,
                row,
                kickoff,
                listed,
                moved,
                result,
                corrected,
                relapse,
                has_xg,
                xg_corrected,
                penalties_corrected,
            }
        })
        .collect()
}

impl Story {
    /// The match as ASA has it now. Notes what is wrong with it.
    fn row(&self, now: Timestamp, faults: &mut BTreeSet<&'static str>) -> Option<Value> {
        let mut row = self.row.clone();
        if let Some([first, told]) = self.moved
            && now < told
        {
            faults.insert("moved");
            row["date_time_utc"] = json!(asa_time(first));
        }
        let relapsed = self.relapse[0] <= now && now < self.relapse[1];
        if now < self.result || relapsed {
            if relapsed {
                faults.insert("relapse");
            }
            let row = row.as_object_mut().unwrap();
            row.insert("status".into(), json!("PreMatch"));
            row.retain(|name, _| {
                !name.contains("score")
                    && !name.contains("penalties")
                    && !["expanded_minutes", "extra_time", "last_updated_utc"]
                        .contains(&name.as_str())
            });
        } else if now < self.corrected {
            faults.insert("corrected");
            row["home_score"] = json!(row["home_score"].as_u64().unwrap() + 1);
            row["last_updated_utc"] = json!(asa_time(self.kickoff + minutes(1)));
        }
        if now >= self.listed {
            return Some(row);
        }
        // The final is listed before its teams are known.
        (self.listed == time(FINAL) && now >= time(QUARTERFINALS)).then(|| {
            faults.insert("undecided");
            row["away_team_id"] = row["home_team_id"].clone();
            row
        })
    }

    fn xg(&self, now: Timestamp, faults: &mut BTreeSet<&'static str>) -> Option<Value> {
        let mut xg = self.xg.clone();
        if now < self.xg_corrected {
            faults.insert("corrected");
            xg["home_team_xgoals"] = json!(xg["home_team_xgoals"].as_f64().unwrap() + 0.5);
        }
        (now >= self.has_xg).then_some(xg)
    }

    fn is_between(&self, first: &str, last: &str) -> bool {
        let date = self.kickoff.to_string()[..10].to_owned();
        (first..=last).contains(&date.as_str())
    }

    /// They come with the xG, and are corrected with it. They always give the right
    /// score, so they don't add up while ASA has a wrong one.
    fn shots(&self, now: Timestamp) -> Vec<Value> {
        if now < self.has_xg {
            return Vec::new();
        }
        let mut shots = shots(&self.row);
        if now < self.xg_corrected {
            shots[0]["shot_xg"] = json!(0.5);
        }
        shots
    }

    /// They come with the xG too.
    fn passing(&self, now: Timestamp, third: usize) -> Vec<Value> {
        let has = now >= self.has_xg;
        has.then(|| passing(&self.row, third))
            .into_iter()
            .flatten()
            .collect()
    }

    fn penalties(&self, now: Timestamp, faults: &mut BTreeSet<&'static str>) -> Vec<Value> {
        if now < self.has_xg {
            return Vec::new();
        }
        let mut rows = self.penalties.clone();
        if now < self.penalties_corrected {
            faults.insert("disagreeing penalties");
            rows[0]["goals_for"] = json!(7);
        }
        rows
    }
}

impl Asa {
    fn answer(&mut self, request: &Received) -> (u16, String) {
        // How often the Challenge Cup is asked about doesn't change the others' luck.
        // Nor does how often the shots and passes are.
        let is_shots = request.path == "/nwsl/games/shots";
        let is_passing = request.path == "/nwsl/teams/xpass";
        if !request.query.contains("Challenge") && !is_shots && !is_passing {
            self.asked += 1;
        }
        let mut luck = {
            let (asked, calm) = (self.asked, self.calm);
            let mut what = 0;
            move |sides| {
                what += 1;
                !calm && roll(&format!("request {what}"), asked, sides) == 0
            }
        };
        let now = self.now;
        if !self.calm && time(OUTAGE[0]) <= now && now < time(OUTAGE[1]) {
            self.faults.insert("outage");
            return (503, String::new());
        }
        if luck(6) {
            self.faults.insert("unavailable");
            return (503, String::new());
        }
        if luck(40) {
            self.faults.insert("garbage");
            return (200, r#"[{"game_id":"#.into());
        }
        if request.path == "/nwsl/teams" {
            return (200, TEAMS.into());
        }

        let query = request.query.replace("%20", " ").replace('+', " ");
        let query = query.replace("%2C", ",");
        let query: BTreeMap<_, _> = query.split('&').filter_map(|p| p.split_once('=')).collect();
        let ids: Option<Vec<_>> = query.get("game_id").map(|ids| ids.split(',').collect());
        let faults = &mut self.faults;
        let mut in_stage: Vec<_> = self.stories.iter().collect();
        if is_shots {
            let ids = ids.expect("it takes only IDs");
            in_stage.retain(|story| ids.contains(&story.id.as_str()));
            let shots = in_stage.iter().flat_map(|story| story.shots(now));
            return (200, Value::from_iter(shots).to_string());
        }
        in_stage.retain(|story| story.stage == query["stage_name"]);

        if is_passing {
            assert!(ids.is_none() && !query.contains_key("season_name"));
            in_stage.retain(|story| story.is_between(query["start_date"], query["end_date"]));
            let third = third_of(&request.query);
            let rows = in_stage.iter().flat_map(|story| story.passing(now, third));
            return (200, Value::from_iter(rows).to_string());
        }
        if request.path == "/nwsl/teams/xgoals" {
            assert_eq!(ids, None, "ASA fails when it's asked about IDs here");
            if luck(10) {
                faults.insert("no penalties");
                return (404, String::new());
            }
            if let Some(first) = query.get("start_date") {
                assert!(!query.contains_key("season_name"));
                in_stage.retain(|story| story.is_between(first, query["end_date"]));
            }
            let rows = in_stage.iter().flat_map(|s| s.penalties(now, faults));
            return (200, Value::from_iter(rows).to_string());
        }

        if let Some(ids) = &ids {
            in_stage.retain(|story| ids.contains(&story.id.as_str()));
        }
        let mut rows: Vec<_> = if request.path == "/nwsl/games" {
            let rows = in_stage.iter().filter_map(|s| s.row(now, faults));
            rows.collect()
        } else {
            let rows = in_stage.iter().filter_map(|s| s.xg(now, faults));
            rows.collect()
        };
        let ghost = time(SEMIFINALS) <= now && now < time(GHOST_GOES);
        if ghost && request.path == "/nwsl/games" && query["stage_name"] == "Playoffs" {
            faults.insert("ghost");
            rows.push(json!({
                "game_id": "ghost", "date_time_utc": "2026-11-16 00:00:00 UTC",
                "status": "PreMatch", "home_team_id": rows[0]["home_team_id"],
                "away_team_id": rows[1]["home_team_id"],
            }));
        }
        if request.path == "/nwsl/games" {
            keep_asked_statuses(&request.query, &mut rows);
        }
        if !rows.is_empty() && luck(if ids.is_some() { 14 } else { 4 }) {
            let gone = roll("gone", self.asked, rows.len() as u64);
            rows.remove(usize::try_from(gone).unwrap());
            faults.insert(if ids.is_some() {
                "omitted"
            } else {
                "short list"
            });
        }
        (200, Value::from(rows).to_string())
    }
}

const SEASON: &str = "2026";

/// The season's stages, as the catalog had them while it was being played.
fn stages() -> Vec<Stage> {
    let stage = |kind, size| Stage {
        season: SEASON,
        kind,
        size,
        league: (kind == Kind::RegularSeason).then(|| League {
            outcomes: common::stage("2026/regular-season")
                .league
                .unwrap()
                .outcomes,
            deductions: &[],
        }),
    };
    let regular_season = Size::Even {
        teams: 16,
        matches_each: 30,
        awarded: &[],
    };
    vec![
        stage(Kind::RegularSeason, regular_season),
        stage(Kind::Playoffs, Size::Filling(7)),
        stage(Kind::CupFinal, Size::Matches(1)),
    ]
}

struct Replay {
    asa: Arc<Mutex<Asa>>,
    client: Client,
    folder: Folder,
    stages: &'static [Stage],
    directory: TempDir,
}

impl Replay {
    fn new(now: Timestamp, calm: bool) -> Self {
        let asa = Arc::new(Mutex::new(Asa {
            now,
            stories: stories(),
            calm,
            asked: 0,
            faults: BTreeSet::new(),
        }));
        let shared = Arc::clone(&asa);
        let url = start(move |request| shared.lock().unwrap().answer(&request));
        let directory = TempDir::new().unwrap();
        Self {
            asa,
            client: Client::new(url).without_waiting(),
            folder: Folder::new(directory.path()),
            stages: Vec::leak(stages()),
            directory,
        }
    }

    fn pass(&self, now: Timestamp) -> sync::Report {
        self.asa.lock().unwrap().now = now;
        sync::run(&self.folder, &self.client, Catalog::new(self.stages), now).unwrap()
    }

    /// Passes at one time until nothing is left to load.
    fn load(&self, now: Timestamp) {
        while self.pass(now).loading == sync::Loading::More {}
    }

    /// Each stage's shots. Every match that has a page and a result has them.
    fn shots(&self) -> Vec<Shots> {
        let shots = self.stages.iter().map(|stage| {
            let shots = self.folder.shots(stage).unwrap();
            let record = self.folder.stage(stage).unwrap().unwrap();
            for m in record.matches.iter().filter(|_| stage.has_match_pages()) {
                let has = shots.get(&m.id).is_some_and(|shots| shots.are_current(m));
                assert!(has || !m.is_final(), "{} has no shots", m.id);
            }
            shots
        });
        shots.collect()
    }

    /// The same for passes, which only the regular season has.
    fn passing(&self) -> Passing {
        let stage = &self.stages[0];
        let passing = self.folder.passing(stage).unwrap();
        for m in self.folder.stage(stage).unwrap().unwrap().matches {
            let has = passing.get(&m.id).is_some_and(|own| own.are_current(&m));
            assert!(has || !m.is_final(), "{} has no passes", m.id);
        }
        passing
    }

    fn matches(&self) -> Vec<Vec<Match>> {
        let read = |stage| self.folder.stage(stage).unwrap();
        self.stages
            .iter()
            .map(|stage| read(stage).map_or_else(Vec::new, |record| record.matches))
            .collect()
    }
}

/// The site at some time in the season.
struct Look {
    at: &'static str,
    /// Which stage `/` leads to.
    home: Kind,
    /// Text that a page must have, by its address below the season's, or the site's.
    says: &'static [(&'static str, &'static str)],
}

const LOOKS: [Look; 10] = [
    Look {
        at: "2026-02-21T00:00:00Z",
        home: Kind::RegularSeason,
        says: &[
            (
                "regular-season",
                "2026 standings</h1><p class=\"title-note\">The season starts",
            ),
            ("playoffs", "Playoffs matches have not been loaded yet."),
        ],
    },
    Look {
        at: "2026-03-16T06:00:00Z",
        home: Kind::RegularSeason,
        says: &[(
            "regular-season",
            "2026 standings</h1><p class=\"title-note\">Through ",
        )],
    },
    // The Challenge Cup is over, and the season isn't.
    Look {
        at: "2026-07-01T00:00:00Z",
        home: Kind::RegularSeason,
        says: &[("challenge-cup", "data-bracket-state=\"ready\"")],
    },
    Look {
        at: "2026-10-26T06:00:00Z",
        home: Kind::RegularSeason,
        says: &[("regular-season/clinching", "Clinched: ")],
    },
    // The last day's matches have kicked off.
    Look {
        at: "2026-11-01T23:00:00Z",
        home: Kind::RegularSeason,
        says: &[("regular-season/clinching", "Can clinch ")],
    },
    // The last result is in: a match was postponed, and ASA took its result back for a day.
    Look {
        at: "2026-11-07T02:30:00Z",
        home: Kind::Playoffs,
        says: &[
            ("regular-season", "final standings"),
            ("playoffs", "Winner of Quarterfinal 1"),
            ("../forecast", "2026 championship odds</h1>"),
        ],
    },
    // ASA lists a match that will never be played.
    Look {
        at: "2026-11-12T06:00:00Z",
        home: Kind::Playoffs,
        says: &[("matches", "matches/ghost\"")],
    },
    // The final is there in its place. A quarterfinal has the wrong score for 20 days,
    // so the results don't make a bracket.
    Look {
        at: "2026-11-16T06:00:00Z",
        home: Kind::Playoffs,
        says: &[
            ("matches", "matches/7vQ7DR9DMD\""),
            ("playoffs", "Bracket format mismatch"),
        ],
    },
    Look {
        at: "2026-11-23T00:00:00Z",
        home: Kind::Playoffs,
        says: &[("matches", "matches/7vQ7DR9DMD\"")],
    },
    // The last corrections are in.
    Look {
        at: "2027-01-05T00:00:00Z",
        home: Kind::Playoffs,
        says: &[
            ("playoffs", "data-bracket-state=\"ready\""),
            ("../forecast", "An early look at 2027</h1>"),
        ],
    },
];

/// The site that the replay's records make, with a past season.
struct Site {
    stages: &'static [Stage],
    saved: Saved,
    /// Built from nothing each time, to compare.
    whole: Saved,
}

impl Site {
    fn new(replay: &Replay) -> Self {
        let past = load();
        let record = past.folder.stage(season_2016()).unwrap().unwrap();
        replay.folder.save_stage(season_2016(), &record).unwrap();
        let teams = past.folder.teams().unwrap();
        replay.folder.save_teams(&teams).unwrap();
        let mut all = stages();
        all.push(Stage {
            season: "2016",
            kind: Kind::RegularSeason,
            size: season_2016().size,
            league: Some(League {
                outcomes: season_2016().league.as_ref().unwrap().outcomes,
                deductions: &[],
            }),
        });
        let saved = |name| Saved::new(replay.directory.path().join(name));
        Self {
            stages: Vec::leak(all),
            saved: saved("site"),
            whole: saved("whole"),
        }
    }

    /// Builds what changed since the last look, and checks what came out.
    fn look(&self, replay: &Replay, look: &Look) {
        let Look { at, home, says } = look;
        let build = |saved: &Saved, program: &str| {
            saved
                .build(&replay.folder, Catalog::new(self.stages), program)
                .unwrap();
            saved.built().unwrap().unwrap()
        };
        let (list, whole) = std::thread::scope(|threads| {
            // A new program draws every page.
            let whole = threads.spawn(|| build(&self.whole, at));
            (build(&self.saved, "program"), whole.join().unwrap())
        });
        assert_eq!(list, whole, "{at}");

        let page = |address: &str| {
            let name = list.get(address);
            let name = name.unwrap_or_else(|| panic!("{at}: no {address}"));
            String::from_utf8(self.saved.read(name).unwrap()).unwrap()
        };
        let season = self.stages[0].season;
        for (address, text) in *says {
            let page = match address.strip_prefix("..") {
                Some(address) => page(address),
                None => page(&format!("/seasons/{season}/{address}")),
            };
            assert!(page.contains(text), "{at}: {address} doesn't say {text:?}");
        }
        let redirects = page("/_redirects");
        let home = self
            .stages
            .iter()
            .find(|stage| stage.kind == *home)
            .unwrap();
        let home = format!("/seasons {} 303\n", home.path());
        assert!(redirects.contains(&home), "{at}: {redirects}");
        for (address, _) in list.iter().filter(|(_, name)| is_page(name)) {
            for link in links(address, &page(address)) {
                let works = is_served(&list, &redirects, &link);
                assert!(works, "{at}: {address} links to {link}");
            }
        }
    }
}

fn is_page(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|end| end == "html")
}

/// Where a page's links, scripts, and images lead on this site.
fn links(address: &str, page: &str) -> BTreeSet<String> {
    let parts = [" href=\"", " src=\""].map(|name| page.split(name).skip(1));
    // The image that links to it show has a whole address.
    let image = r#" property="og:image" content="https://nwsl.jrduncans.com"#;
    let parts = parts.into_iter().flatten().chain(page.split(image).skip(1));
    let links = parts.filter_map(|part| {
        let link = part.split(['"', '#', '?']).next()?;
        if link.is_empty() || link.contains(':') {
            return None;
        }
        let folder = address.rsplit_once('/')?.0;
        let mut to: Vec<_> = if link.starts_with('/') {
            Vec::new()
        } else {
            folder.split('/').skip(1).collect()
        };
        for step in link.split('/') {
            match step {
                "" | "." => {}
                ".." => drop(to.pop()),
                name => to.push(name),
            }
        }
        Some(format!("/{}", to.join("/")))
    });
    links.collect()
}

fn is_served(list: &List, redirects: &str, address: &str) -> bool {
    let mut from = redirects.lines().filter_map(|line| line.split(' ').next());
    list.contains_key(address)
        || from.any(|from| match from.split_once("/:") {
            Some((folder, _)) => address.rsplit_once('/').is_some_and(|(to, _)| to == folder),
            None => from == address,
        })
}

#[test]
fn a_season_comes_out_right_whatever_asa_does() {
    let replay = Replay::new(time(START), false);
    let stories = stories();
    let site = Site::new(&replay);
    let mut looks = LOOKS.iter().peekable();
    let mut now = time(START);
    // When we got each result.
    let mut got: BTreeMap<String, Timestamp> = BTreeMap::new();
    while now < time(END) {
        let report = replay.pass(now);
        if let Some(look) = looks.next_if(|look| time(look.at) <= now) {
            site.look(&replay, look);
        }
        let matches = if report.done.is_empty() {
            Vec::new()
        } else {
            replay.matches()
        };
        let finals: BTreeSet<_> = matches
            .iter()
            .flatten()
            .filter(|m| m.is_final())
            .map(|m| m.id.as_str())
            .collect();
        for id in got.keys().filter(|_| !matches.is_empty()) {
            assert!(finals.contains(id.as_str()), "{now}: lost {id}");
        }
        for id in finals {
            got.entry(id.to_owned()).or_insert(now);
        }
        // Production makes a pass every five minutes. Fewer save time here, and
        // are a harder test.
        let results = hours(2)..hours(7);
        let busy = |story: &Story| results.contains(&now.duration_since(story.kickoff));
        now += if stories.iter().any(busy) {
            minutes(15)
        } else {
            hours(3)
        };
    }

    assert!(looks.next().is_none());

    let faults = replay.asa.lock().unwrap().faults.clone();
    assert_eq!(faults.into_iter().collect::<Vec<_>>(), FAULTS);

    let mut prompt = 0;
    for story in &stories {
        let got = got[&story.id];
        // If ASA took the result back before we saw it, it was news again later.
        let [gone, back] = story.relapse;
        let news = if gone < back && got >= back {
            back
        } else {
            story.result
        };
        let wait = got.duration_since(news);
        assert!(
            wait < hours(15),
            "{} took {wait}: result {}, relapse {gone} to {back}",
            story.id,
            story.result
        );
        prompt += usize::from(wait <= minutes(30));
    }
    assert!(
        prompt * 10 >= stories.len() * 8,
        "only {prompt} were prompt"
    );

    // One load from an ASA that has it all, and has no trouble.
    let calm = Replay::new(time(END), true);
    for _ in 0..2 {
        let report = calm.pass(time(END));
        assert_eq!(report.problems, [""; 0]);
    }
    calm.load(time(END));
    let [ours, want] = [&replay, &calm].map(Replay::shots);
    assert_eq!(ours.iter().map(Shots::len).collect::<Vec<_>>(), [240, 7, 0]);
    assert_eq!(ours, want);
    let [ours, want] = [&replay, &calm].map(Replay::passing);
    assert_eq!((ours.len(), ours == want), (240, true));
    let [ours, want] = [&replay, &calm].map(Replay::matches);
    assert_eq!(want.iter().map(Vec::len).collect::<Vec<_>>(), [240, 7, 1]);
    for (ours, want) in ours.iter().flatten().zip(want.iter().flatten()) {
        assert!(want.xg.as_ref().unwrap().penalty.is_some());
        assert_eq!(ours, want);
    }
    assert_eq!(ours, want);

    // Nothing is left over.
    for (stage, checks) in replay.folder.checks().unwrap() {
        assert_eq!(checks.missing.len(), 0, "{stage}");
        assert_eq!(checks.match_results.len(), 0, "{stage}");
        assert_eq!(checks.match_xg.len(), 0, "{stage}");
    }
}

#[test]
fn a_snapshot_takes_the_season_back() {
    let replay = Replay::new(time(END), true);
    for _ in 0..2 {
        assert_eq!(replay.pass(time(END)).problems, [""; 0]);
    }
    replay.load(time(END));
    let (now, shots) = (replay.matches(), replay.shots());

    // How many matches each stage has, and how many of those have been played: the
    // regular season, the Playoffs, and the Challenge Cup final, which was in June.
    for (name, want) in [
        ("md0", [(240, 0), (0, 0), (1, 0)]),
        ("md18", [(240, 165), (0, 0), (1, 1)]),
        ("md25", [(240, 224), (0, 0), (1, 1)]),
        ("md26", [(240, 232), (0, 0), (1, 1)]),
        ("playoffs", [(240, 240), (4, 0), (1, 1)]),
        ("md27", [(240, 240), (4, 0), (1, 1)]),
        ("md28", [(240, 240), (6, 4), (1, 1)]),
        ("md29", [(240, 240), (7, 6), (1, 1)]),
        ("md30", [(240, 240), (7, 7), (1, 1)]),
    ] {
        let mut input = Input::read(&replay.folder, Catalog::new(replay.stages)).unwrap();
        input.rewind(name.parse().unwrap()).unwrap();
        let mut counts = Vec::new();
        for (stage, now) in replay.stages.iter().zip(&now) {
            let matches = &input.stage(stage).unwrap().matches;
            let (played, left): (Vec<_>, Vec<_>) = matches.iter().partition(|m| m.is_final());
            for m in &played {
                assert!(now.contains(m), "{name} changed {}", m.id);
            }
            for m in left {
                assert_eq!(m.status, Status::PreMatch);
                assert_eq!((m.score, m.minutes, &m.xg), (None, None, &None), "{name}");
                assert_eq!((m.shootout, m.asa_updated), (None, None), "{name}");
            }
            // A match that hasn't been played has no shots or passes.
            if stage.league.is_some() {
                let kept = input.passing(stage).map_or(0, BTreeMap::len);
                assert_eq!(kept, played.len(), "{name}");
            }
            if stage.has_match_pages() {
                let kept = input.shots(stage).unwrap();
                assert_eq!(kept.len(), played.len(), "{name}");
                assert!(played.iter().all(|m| kept.contains_key(&m.id)), "{name}");
            }
            counts.push((matches.len(), played.len()));
        }
        assert_eq!(counts, want, "{name}");
    }

    let page = |name: &str, address: &str| {
        let snapshot = name.parse().unwrap();
        let site =
            preview::build_snapshot(&replay.folder, Catalog::new(replay.stages), snapshot).unwrap();
        let address = format!("/seasons/{}/{address}", replay.stages[0].season);
        String::from_utf8(site.files[&address].body.clone()).unwrap()
    };
    assert!(page("md25", "regular-season/clinching").contains("Can clinch "));
    assert!(page("playoffs", "playoffs").contains("Winner of Quarterfinal 1"));
    // The records are as they were.
    assert_eq!(replay.matches(), now);
    assert_eq!(replay.shots(), shots);
}

#[test]
fn a_snapshot_needs_a_season_that_got_that_far() {
    // During the last day but one of the regular season.
    let now = time("2026-10-25T21:00:00Z");
    let replay = Replay::new(now, true);
    for _ in 0..2 {
        replay.pass(now);
    }
    let rewind = |name: &str| {
        let mut input = Input::read(&replay.folder, Catalog::new(replay.stages)).unwrap();
        input.rewind(name.parse()?)
    };
    assert_eq!(rewind("md24"), Ok(()));
    for (name, error) in [
        ("md26", "the current season hasn't finished matchday 26"),
        ("md40", "the current season hasn't finished matchday 40"),
        ("playoffs", "the current regular season isn't over"),
        (
            "25",
            "\"25\" isn't a snapshot; use one like md25, or playoffs",
        ),
    ] {
        assert_eq!(rewind(name), Err(error.into()));
    }
    assert_eq!("md25".parse(), Ok(Snapshot::Matchday(25)));
}
