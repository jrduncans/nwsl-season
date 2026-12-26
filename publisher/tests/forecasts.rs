//! The forecast models give the same answers as Go's, to the last digit.

use nwsl_engine::forecast_models::Model;
use nwsl_publisher::build::Input;
use nwsl_publisher::build::forecasts::{Forecast, Season};
use nwsl_publisher::catalog::{Catalog, Kind, League, Size, Stage};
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

/// Go's answers, recorded from commit d94611a on ARM. They can't be recorded again,
/// because its models are gone, so never edit them to make a test pass.
///
/// The goals expected in the first match left, and the chance that the first
/// team would advance at home to the second, by model.
type Answers = [([f64; 2], f64); 3];

fn forecasts(change: fn(&mut Vec<Record>)) -> [Forecast; 4] {
    in_season(change, |season, _| {
        Model::ALL.map(|model| season.forecast(model))
    })
}

/// What `ask` finds in the newest made-up season, after a change, given its matches too.
fn in_season<T>(change: fn(&mut Vec<Record>), ask: impl Fn(&Season, &[Match]) -> T) -> T {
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
    let input = Input::read(&folder, Catalog::new(stages)).unwrap();
    let season = Season::new(&stages[0], &records[0], &input).unwrap();
    ask(&season, &records[0].matches)
}

#[track_caller]
fn check_made_up(change: fn(&mut Vec<Record>), go: &Answers) {
    // Go never had the last one.
    let [ours @ .., _] = forecasts(change);
    let ours = ours.map(|found| {
        assert_eq!(found.expected.len(), 5);
        (found.expected[0], found.advance[0][1])
    });
    assert_eq!(ours, *go);
}

/// The models whose seed a change to the made-up seasons changes.
fn reseeded(change: fn(&mut Vec<Record>)) -> Vec<Model> {
    let each = forecasts(|_| {}).into_iter().zip(forecasts(change));
    let each = Model::ALL.into_iter().zip(each);
    each.filter(|(_, (before, after))| before.seed != after.seed)
        .map(|(model, _)| model)
        .collect()
}

#[test]
fn a_seed_changes_only_with_what_its_model_counts() {
    let same = reseeded(|records| {
        records[0].changed = "2026-04-16T00:00:00Z".parse().unwrap();
        for m in &mut records[0].matches {
            m.stadium = Some("Elsewhere".into());
            m.minutes = Some(97);
        }
    });
    assert_eq!(same, []);

    let score = reseeded(|records| records[0].matches[0].score = Some([5, 0]));
    assert_eq!(score, Model::ALL);

    let xg = reseeded(|records| {
        records[0].matches[0].xg.as_mut().unwrap().all[0] += 0.1;
    });
    assert_eq!(
        xg,
        [Model::RecentForm, Model::ScheduleLoad, Model::CarryOver]
    );

    // The league's averages stay the same.
    let last_season = reseeded(|records| {
        for m in &mut records[1].matches {
            for id in [&mut m.home, &mut m.away] {
                if let Some(at) = TEAMS[..2].iter().position(|team| team == id) {
                    *id = TEAMS[1 - at].into();
                }
            }
        }
    });
    assert_eq!(last_season, [Model::CarryOver]);

    let moved = reseeded(|records| {
        let matches = &mut records[0].matches;
        matches[7].kickoff = "2026-06-01T19:00:00Z".parse().unwrap();
        matches.sort_by_key(|m| m.kickoff);
    });
    assert_eq!(moved, [Model::ScheduleLoad, Model::CarryOver]);
}

#[test]
fn a_model_that_is_unsure_of_its_teams_has_what_a_simulation_needs() {
    let [.., sure, unsure] = forecasts(|_| {});
    assert!(sure.spread.is_empty() && sure.strengths.is_none());
    assert_eq!(unsure.spread.len(), TEAMS.len());
    assert!(unsure.advance.is_empty() && unsure.strengths.is_some());
    let question = in_season(
        |_| {},
        |season, _| season.question(Model::CarryOver, 2, None),
    );
    assert_eq!(question.spread, unsure.spread);
}

#[test]
#[allow(clippy::unreadable_literal, reason = "as Go writes them")]
fn forecasts_of_a_made_up_season_match_go() {
    check_made_up(
        |_| {},
        &[
            ([1.3805318491032776, 0.6902029572159444], 0.616222453269418),
            ([0.885372996139106, 0.8866348255737576], 0.5654392287562461),
            ([0.8664409181207848, 0.8778133257479748], 0.564849440915061),
        ],
    );
}

/// A match that was postponed days before another, and has no new date, tires nobody in
/// it, even though little had been played by then.
#[test]
fn a_played_match_ignores_one_postponed_just_before_it() {
    let loads = |change| {
        in_season(change, |season, matches| {
            let target = &matches[2];
            let model = season.fitted_before(Model::DEFAULT, Some(target.kickoff));
            let (_, factors) = model.outlook(target).unwrap();
            factors.map(|side| side.load)
        })
    };
    let postponed = loads(|records| {
        let m = &mut records[0].matches[1];
        (m.status, m.score, m.xg) = (Status::PreMatch, None, None);
    });
    let gone = loads(|records| records[0].matches[1].status = Status::Abandoned);
    assert_eq!(postponed, gone);
    assert_ne!(postponed, loads(|_| {}));
}
