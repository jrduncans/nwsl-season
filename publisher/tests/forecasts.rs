//! The forecast models give the same answers as Go's, to the last digit.

use nwsl_engine::forecast_models::Model;
use nwsl_publisher::build::Input;
use nwsl_publisher::build::forecasts::Season;
use nwsl_publisher::catalog::{Kind, League, Size, Stage};
use nwsl_publisher::records::{Folder, Match, Penalty, Stage as Record, Status, Team, Xg};
use tempfile::TempDir;

const TEAMS: [&str; 4] = ["ash", "birch", "cedar", "dogwood"];

/// Three made-up seasons of four teams, who play each other twice. The last has been
/// half played. It has a match that was abandoned, one without xG, and one whose xG
/// isn't split.
fn made_up() -> (TempDir, &'static [Stage], Vec<Record>) {
    let seasons = ["2026", "2025", "2024"];
    let stages = seasons.map(|season| Stage {
        season,
        kind: Kind::RegularSeason,
        size: Size::Matches(12),
        league: Some(League {
            outcomes: &[],
            deductions: &[],
        }),
    });
    let records = stages.iter().zip(0..).map(|(stage, nth)| {
        let pairs = (0..4).flat_map(|home| (0..4).map(move |away| (home, away)));
        let pairs = pairs.filter(|(home, away)| home != away);
        // Matches are in order of kickoff, and IDs aren't.
        let matches = pairs.zip(0_u32..).map(|((home, away), at)| {
            let number = 12 * nth + at;
            let xg = |step: u32| f64::from(number * step % 211) / 97.0;
            let all = [xg(89), xg(53)];
            let is_left = nth == 0 && at >= 7;
            Match {
                id: format!("{}-{}", stage.season, at * 5 % 12),
                // The season is short, so teams get tired.
                kickoff: format!(
                    "{}-04-{:02}T{:02}:30:00Z",
                    stage.season,
                    1 + at * 2,
                    12 + at
                )
                .parse()
                .unwrap(),
                matchday: None,
                home: TEAMS[home].into(),
                away: TEAMS[away].into(),
                stadium: None,
                status: match (nth, at) {
                    (0, 3) => Status::Abandoned,
                    _ if is_left => Status::PreMatch,
                    _ => Status::FullTime,
                },
                score: (!is_left && (nth, at) != (0, 3)).then_some([number % 4, number % 3]),
                minutes: None,
                knockout: None,
                extra_time: None,
                penalties: None,
                shootout: None,
                asa_updated: None,
                xg: (!is_left && (nth, at) != (0, 1) && (nth, at) != (0, 3)).then(|| Xg {
                    all,
                    points: None,
                    penalty: ((nth, at) != (0, 2)).then(|| Penalty {
                        xg: all.map(|xg| if at % 3 == 0 { xg / 3.0 } else { 0.0 }),
                        goals: [0, 0],
                    }),
                }),
            }
        });
        Record {
            changed: "2026-04-15T00:00:00Z".parse().unwrap(),
            matches: matches.collect(),
        }
    });
    let records = records.collect();
    (
        TempDir::new().unwrap(),
        Box::leak(Box::new(stages)),
        records,
    )
}

/// Go's answers, recorded from commit d94611a on ARM. They can't be recorded again once
/// its models are gone, so never edit them to make a test pass.
///
/// The seed, the goals expected in the first match left, and the chance that the first
/// team would advance at home to the second, by model.
type Answers = [(u64, [f64; 2], f64); 6];

#[track_caller]
fn check_made_up(change: fn(&mut Vec<Record>), go: &Answers) {
    let (directory, stages, mut records) = made_up();
    change(&mut records);
    let folder = Folder::new(directory.path());
    let team = |id: &str| Team {
        name: id.into(),
        short_name: id.into(),
        code: id.into(),
    };
    let teams = TEAMS.map(|id| (id.to_owned(), team(id)));
    folder.save_teams(&teams.into()).unwrap();
    for (stage, record) in stages.iter().zip(&records) {
        folder.save_stage(stage, record).unwrap();
    }
    let input = Input::read(&folder, stages).unwrap();
    let season = Season::new(&stages[0], &records[0], &input).unwrap();
    let ours = Model::ALL.map(|model| {
        let found = season.forecast(model);
        assert_eq!(found.expected.len(), 5);
        (found.seed, found.expected[0], found.advance[0][1])
    });
    assert_eq!(ours, *go);
}

#[test]
#[allow(clippy::unreadable_literal, reason = "as Go writes them")]
fn forecasts_of_a_made_up_season_match_go() {
    check_made_up(
        |_| {},
        &[
            (
                10841466107214194093,
                [1.6710246275463665, 0.9182122225600485],
                0.5964828222438433,
            ),
            (
                8272184543347805697,
                [1.3805318491032776, 0.6902029572159444],
                0.616222453269418,
            ),
            (
                17326226233653817899,
                [0.8664409181207848, 0.8778133257479748],
                0.564849440915061,
            ),
            (
                7019501481386007678,
                [0.885372996139106, 0.8866348255737576],
                0.5654392287562461,
            ),
            (
                7217272154930796334,
                [0.8664409181207848, 0.8778133257479748],
                0.564849440915061,
            ),
            (
                6351207014176715160,
                [0.8410097140640953, 0.8704382246943663],
                0.5387814247242084,
            ),
        ],
    );
}

#[test]
#[allow(clippy::unreadable_literal, reason = "as Go writes them")]
fn a_split_missing_from_an_earlier_season_matches_go() {
    let change = |records: &mut Vec<Record>| {
        records[2].matches[5].xg.as_mut().unwrap().penalty = None;
    };
    check_made_up(
        change,
        &[
            (
                10841466107214194093,
                [1.6710246275463665, 0.9182122225600485],
                0.5964828222438433,
            ),
            (
                8272184543347805697,
                [1.3805318491032776, 0.6902029572159444],
                0.616222453269418,
            ),
            (
                17326226233653817899,
                [0.8664409181207848, 0.8778133257479748],
                0.564849440915061,
            ),
            (
                7019501481386007678,
                [0.885372996139106, 0.8866348255737576],
                0.5654392287562461,
            ),
            (
                7217272154930796334,
                [0.8664409181207848, 0.8778133257479748],
                0.564849440915061,
            ),
            (
                13781733708051939065,
                [0.8235676461150365, 0.8245088490271082],
                0.5439965947166882,
            ),
        ],
    );
}
