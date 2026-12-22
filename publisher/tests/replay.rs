//! Replays the 2026 season against a stand-in for ASA that behaves as badly as
//! the real one has, and worse. The matches, results and xG are the real ones.
//! When each reached ASA, and what went wrong on the way, are made up, and are
//! the same in every run.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use common::{Received, keep_asked_statuses, start};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::Client;
use nwsl_publisher::catalog::{Kind, STAGES, Size, Stage};
use nwsl_publisher::records::{Folder, Match};
use nwsl_publisher::sync;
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
        self.asked += 1;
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
        in_stage.retain(|story| story.stage == query["stage_name"]);

        if request.path == "/nwsl/teams/xgoals" {
            assert_eq!(ids, None, "ASA fails when it's asked about IDs here");
            if luck(10) {
                faults.insert("no penalties");
                return (404, String::new());
            }
            if let Some(first) = query.get("start_date") {
                assert!(!query.contains_key("season_name"));
                in_stage.retain(|story| {
                    let date = story.kickoff.to_string()[..10].to_owned();
                    (*first..=query["end_date"]).contains(&date.as_str())
                });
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

/// The season's stages, as the catalog had them while it was being played.
fn stages() -> &'static [Stage] {
    let stage = |kind, size| Stage {
        // Whichever season is the current one.
        season: STAGES[0].season,
        kind,
        size,
        league: None,
    };
    let regular_season = Size::Even {
        teams: 16,
        matches_each: 30,
        awarded: &[],
    };
    Vec::leak(vec![
        stage(Kind::RegularSeason, regular_season),
        stage(Kind::Playoffs, Size::Filling(7)),
        stage(Kind::CupFinal, Size::Matches(1)),
    ])
}

struct Replay {
    asa: Arc<Mutex<Asa>>,
    client: Client,
    folder: Folder,
    stages: &'static [Stage],
    _directory: TempDir,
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
            stages: stages(),
            _directory: directory,
        }
    }

    fn pass(&self, now: Timestamp) -> sync::Report {
        self.asa.lock().unwrap().now = now;
        sync::run(&self.folder, &self.client, self.stages, now).unwrap()
    }

    fn matches(&self) -> Vec<Vec<Match>> {
        let read = |stage| self.folder.stage(stage).unwrap();
        self.stages
            .iter()
            .map(|stage| read(stage).map_or_else(Vec::new, |record| record.matches))
            .collect()
    }
}

#[test]
fn a_season_comes_out_right_whatever_asa_does() {
    let replay = Replay::new(time(START), false);
    let stories = stories();
    let mut now = time(START);
    // When we got each result.
    let mut got: BTreeMap<String, Timestamp> = BTreeMap::new();
    while now < time(END) {
        let report = replay.pass(now);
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
