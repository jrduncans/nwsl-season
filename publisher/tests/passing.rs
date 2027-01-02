//! Asks a stand-in for ASA for passes. The matches are the 2016 season's, and the passes
//! are made up.

use std::slice::from_ref;
use std::sync::{Arc, Mutex};

use crate::common::{
    MATCHES, PENALTIES, TEAMS, XG, catalog, edit, passing_of, season_2016, shots_of, start,
    third_of,
};
use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::asa::{Client, THIRDS};
use nwsl_publisher::records::{Folder, Match, MatchPassing, Passes, Passing};
use nwsl_publisher::sync::{self, Loading, Report};
use serde_json::{Value, json};
use tempfile::TempDir;

const MINUTE: SignedDuration = SignedDuration::from_mins(1);
const HOUR: SignedDuration = SignedDuration::from_hours(1);
const DAY: SignedDuration = SignedDuration::from_hours(24);

struct State {
    xg: String,
    /// Every match's passes, unless ASA is having trouble with them.
    passing: Option<[String; 3]>,
    /// What each request for passes asked.
    asked: Vec<String>,
}

struct Asa {
    state: Arc<Mutex<State>>,
    client: Client,
    folder: Folder,
    directory: TempDir,
}

impl Asa {
    fn start() -> Self {
        let state = Arc::new(Mutex::new(State {
            xg: XG.into(),
            passing: Some(
                THIRDS.map(|third| passing_of(&format!("pass_origin_third={third}"), MATCHES)),
            ),
            asked: Vec::new(),
        }));
        let shared = Arc::clone(&state);
        let url = start(move |request| {
            let mut state = shared.lock().unwrap();
            let body = match request.path.as_str() {
                "/nwsl/teams" => TEAMS.into(),
                "/nwsl/games" => MATCHES.into(),
                "/nwsl/games/xgoals" => state.xg.clone(),
                "/nwsl/teams/xgoals" => PENALTIES.into(),
                "/nwsl/games/shots" => shots_of(&request.query, MATCHES),
                "/nwsl/teams/xpass" => {
                    state.asked.push(request.query.replace('+', "%20"));
                    match &state.passing {
                        Some(passing) => passing[third_of(&request.query)].clone(),
                        None => return (503, String::new()),
                    }
                }
                other => panic!("unexpected request {other:?}"),
            };
            (200, body)
        });
        let directory = TempDir::new().unwrap();
        Self {
            state,
            client: Client::new(url).without_waiting(),
            folder: Folder::new(directory.path()),
            directory,
        }
    }

    /// Three passes of the program, five minutes apart, which are enough for all that is
    /// due. Returns what went wrong, and what the last one said.
    fn sync(&self, after: SignedDuration) -> (Vec<String>, Report) {
        let mut problems = Vec::new();
        let mut last = None;
        for nth in 0..3 {
            let now = first() + after + MINUTE * (5 * nth);
            let stages = catalog(from_ref(season_2016()));
            let report = sync::run(&self.folder, &self.client, stages, now).unwrap();
            problems.extend(report.problems.iter().cloned());
            last = Some(report);
        }
        (problems, last.unwrap())
    }

    /// Changes the passes that ASA has from each team's own third.
    fn change(&self, change: impl FnOnce(&mut Vec<Value>)) {
        let mut state = self.state.lock().unwrap();
        let [own, ..] = state.passing.as_mut().unwrap();
        *own = edit(own, change);
    }

    /// The requests for passes since the last time.
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().asked)
    }

    fn kept(&self) -> Passing {
        self.folder.passing(season_2016()).unwrap()
    }

    fn matches(&self) -> Vec<Match> {
        self.folder.stage(season_2016()).unwrap().unwrap().matches
    }
}

fn first() -> Timestamp {
    "2026-12-19T12:00:00Z".parse().unwrap()
}

fn current(m: &Match, kept: &Passing) -> bool {
    kept.get(&m.id).is_some_and(|own| own.are_current(m))
}

#[test]
fn a_season_takes_a_request_for_each_third_by_its_dates() {
    let asa = Asa::start();
    let (problems, report) = asa.sync(MINUTE);
    assert_eq!(problems, [""; 0]);
    assert_eq!(report.loading, Loading::Done);
    // A day more than the season on each side.
    let want = "split_by_games=true&stage_name=Regular%20Season\
                &start_date=2016-04-15&end_date=2016-09-27";
    let want = THIRDS.map(|third| format!("{want}&pass_origin_third={third}"));
    assert_eq!(asa.asked(), want);
    let (matches, kept) = (asa.matches(), asa.kept());
    assert_eq!(kept.len(), 100);
    assert!(matches.iter().all(|m| current(m, &kept)));
    let attempted = |m: &Match| kept[&m.id].attempted(m);
    assert!(matches.iter().all(|m| attempted(m) == Some([300, 200])));
    let passes = |[tried, completed]: [u32; 2]| Passes { tried, completed };
    let thirds = [
        [[100, 80], [150, 120], [50, 30]].map(passes),
        [[80, 64], [90, 72], [30, 18]].map(passes),
    ];
    let kept_thirds = |m: &Match| kept[&m.id].thirds(m);
    assert!(matches.iter().all(|m| kept_thirds(m) == Some(thirds)));

    // They are in a file of their own, with a match on each line.
    let file = asa
        .directory
        .path()
        .join("2016/regular-season.passing.json");
    let text = std::fs::read_to_string(file).unwrap();
    assert_eq!(text.lines().count(), 102);
    assert!(text.lines().nth(1).unwrap().contains(r#""attempted": {""#));
}

#[test]
fn teams_that_disagree_hold_up_no_other_match() {
    let cases: [fn(&mut Vec<Value>); 5] = [
        |rows| rows[0]["attempted_passes_for"] = json!(301),
        |rows| rows[0]["team_id"] = json!("another"),
        |rows| drop(rows.remove(0)),
        // Not a whole number of passes.
        |rows| rows[0]["pass_completion_percentage_for"] = json!(0.805),
        |rows| rows[0]["pass_completion_percentage_for"] = json!(null),
    ];
    for (n, change) in cases.into_iter().enumerate() {
        let asa = Asa::start();
        asa.change(change);
        let (problems, report) = asa.sync(MINUTE);
        assert_eq!(problems.len(), 1, "{n}");
        let problem = "2016/regular-season passes of 100: 1 matches' passes don't add up";
        assert!(problems[0].starts_with(problem), "{problems:?}");
        assert_eq!(asa.kept().len(), 99);
        // It was asked for, so nothing is left to load.
        assert_eq!(report.loading, Loading::Done);
        assert_eq!(asa.asked().len(), 3);
        // A past season's wait a month.
        asa.sync(29 * DAY);
        assert_eq!(asa.asked().len(), 0);
        asa.sync(31 * DAY);
        assert_eq!(asa.asked().len(), 3);
    }
}

#[test]
fn an_answer_that_makes_no_sense_is_rejected_and_waits_an_hour() {
    type Change = fn(&mut Vec<Value>);
    let cases: [(&str, Change); 2] = [
        ("are listed twice", |rows| rows.push(rows[0].clone())),
        ("it can't be read", |rows| {
            rows[0]["attempted_passes_for"] = json!(null);
        }),
    ];
    for (reason, change) in cases {
        let asa = Asa::start();
        asa.change(change);
        let (problems, report) = asa.sync(MINUTE);
        assert!(
            problems.len() == 1 && problems[0].contains(reason),
            "{problems:?}"
        );
        assert_eq!(report.loading, Loading::Stuck);
        assert_eq!((asa.kept().len(), asa.asked().len()), (0, 1));
        asa.sync(30 * MINUTE);
        assert_eq!(asa.asked().len(), 0);
        asa.sync(2 * HOUR);
        // It stops at the first answer, which is as bad as before.
        assert_eq!(asa.asked().len(), 1);
    }
}

#[test]
fn passes_are_asked_for_again_only_if_the_match_changes() {
    let asa = Asa::start();
    asa.sync(MINUTE);
    asa.asked();
    // A month later, the matches and xG are looked at again, and are the same.
    asa.sync(31 * DAY);
    assert_eq!(asa.asked().len(), 0);

    let changed = asa.matches()[40].clone();
    let mut state = asa.state.lock().unwrap();
    state.xg = edit(XG, |rows| {
        let row = rows.iter_mut().find(|row| row["game_id"] == *changed.id);
        row.unwrap()["home_team_xgoals"] = json!(4.5);
    });
    drop(state);
    // Others that were played on the same days come with it, and change nothing.
    asa.change(|rows| {
        for row in rows.iter_mut().filter(|row| row["game_id"] != *changed.id) {
            row["attempted_passes_for"] = json!(1);
        }
    });
    let before = asa.kept();
    assert_eq!(asa.sync(62 * DAY).0, [""; 0]);
    let asked = asa.asked();
    assert_eq!(asked.len(), 3);
    let day = changed.kickoff.to_string()[..10].to_owned();
    let date = |name: &str| asked[0].split(name).nth(1).unwrap()[..10].to_owned();
    assert!(date("start_date=") < day && day < date("end_date="));
    let mut after = asa.kept();
    assert_eq!(after[&changed.id].xg[0], 4.5);
    after.insert(changed.id.clone(), before[&changed.id].clone());
    assert_eq!(after, before);
}

#[test]
fn a_later_answer_without_a_match_loses_none_of_its_passes() {
    let asa = Asa::start();
    asa.sync(MINUTE);
    asa.asked();
    let changed = asa.matches()[40].clone();
    asa.state.lock().unwrap().xg = edit(XG, |rows| {
        let row = rows.iter_mut().find(|row| row["game_id"] == *changed.id);
        row.unwrap()["home_team_xgoals"] = json!(4.5);
    });
    asa.change(|rows| rows.retain(|row| row["game_id"] != *changed.id));
    let before = asa.kept();
    asa.sync(31 * DAY);
    assert_ne!(asa.asked(), [] as [std::string::String; 0]);
    assert_eq!(asa.kept(), before);
}

#[test]
fn passes_kept_before_we_asked_by_third_are_asked_for_once_more() {
    let asa = Asa::start();
    asa.sync(MINUTE);
    asa.asked();
    let whole = asa.kept();
    let mut old = whole.clone();
    for own in old.values_mut() {
        own.thirds.clear();
    }
    asa.folder.save_passing(season_2016(), &old).unwrap();
    // Until then, they still give each team's share.
    let (m, kept) = (&asa.matches()[0], asa.kept());
    assert_eq!(kept[&m.id].attempted(m), Some([300, 200]));
    assert_eq!(kept[&m.id].thirds(m), None);

    let (problems, report) = asa.sync(HOUR);
    assert_eq!((problems.len(), report.loading), (0, Loading::Done));
    assert_eq!((asa.asked().len(), asa.kept()), (3, whole));
}

#[test]
fn trouble_with_only_the_passes_holds_up_nothing_else() {
    let asa = Asa::start();
    let passing = asa.state.lock().unwrap().passing.take();
    let (problems, report) = asa.sync(MINUTE);
    assert_eq!(problems, ["ASA /nwsl/teams/xpass: answered HTTP 503"; 2]);
    assert_eq!(report.loading, Loading::Stuck);
    assert!(asa.matches().iter().all(|m| m.xg.is_some()));
    assert_eq!(asa.folder.shots(season_2016()).unwrap().len(), 100);

    asa.state.lock().unwrap().passing = passing;
    let (problems, report) = asa.sync(HOUR);
    assert_eq!((problems.len(), report.loading), (0, Loading::Done));
    assert_eq!(asa.kept().len(), 100);
}

#[test]
fn passes_belong_to_the_teams_that_tried_them() {
    let asa = Asa::start();
    asa.sync(MINUTE);
    let m = asa.matches().remove(0);
    let own: MatchPassing = asa.kept().remove(&m.id).unwrap();
    let swapped = Match {
        home: m.away.clone(),
        away: m.home.clone(),
        ..m.clone()
    };
    assert_eq!(own.attempted(&swapped), Some([200, 300]));
    let other = Match {
        home: "another".into(),
        ..m
    };
    assert_eq!(
        (own.attempted(&other), own.are_current(&other)),
        (None, false)
    );
}
