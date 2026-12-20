//! The standings page of a finished season, such as `/seasons/2016/regular-season`.

use std::collections::BTreeMap;

use askama::Template;
use nwsl_engine::standings::{Game, Order, Place, Record, rank_through_2021, records};
use serde::Serialize;

use super::Page as Planned;
use super::layout::{Layout, NavigationItem};
use crate::catalog::{self, Kind, League, Outcome, Stage};
use crate::records::{self, Status, Team, Teams};

const TIES: &str = "Ties: head-to-head, goal difference, goals scored, then away and home records.";
const LEVEL: &str = "Official order unresolved: coin toss or drawing of lots is not available from cached game data";

#[derive(Template)]
#[template(path = "standings.html")]
struct Page {
    layout: Layout,
    season: &'static str,
    seasons: Vec<Choice>,
    stages: Vec<Choice>,
    playoffs: String,
    ties: &'static str,
    xg_warning: Option<String>,
    rows: Vec<Row>,
}

/// An entry in the season or competition picker.
struct Choice {
    value: &'static str,
    label: &'static str,
    path: String,
    current: bool,
}

struct Row {
    id: String,
    name: String,
    code: String,
    logo: String,
    position: usize,
    position_per_match: usize,
    playoff_line: bool,
    playoff_line_per_match: bool,
    badge: Option<Badge>,
    /// The rules couldn't separate it from a neighbor.
    level: bool,
    record: Record,
    goals_for_per_match: String,
    goals_against_per_match: String,
    goal_difference: String,
    goal_difference_per_match: String,
    points_per_match: String,
    xg: XgText,
}

/// The best thing a place earned, with a title that lists them all.
struct Badge {
    label: &'static str,
    title: String,
}

struct XgText {
    for_against: String,
    for_against_per_match: String,
    difference: String,
    difference_per_match: String,
    points: String,
    points_per_match: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // These two are compiled in, so only a new program changes them.
    #[serde(skip)]
    stage: &'static Stage,
    #[serde(skip)]
    league: &'static League,
    teams: BTreeMap<&'a String, &'a Team>,
    /// In order of kickoff, because adding xG in another order can change the
    /// last digit.
    played: Vec<Played<'a>>,
}

/// A finished match.
#[derive(Serialize)]
struct Played<'a> {
    home: &'a String,
    away: &'a String,
    score: [u32; 2],
    xg: Option<[f64; 2]>,
    xg_points: Option<[f64; 2]>,
}

/// Plans a regular season's page from its record.
pub fn page<'a>(
    stage: &'static Stage,
    league: &'static League,
    record: &'a records::Stage,
    teams: &'a Teams,
) -> Result<Planned<'a>, String> {
    if stage.season >= "2022" {
        return Err("the tiebreaks since 2022 aren't here yet".into());
    }
    if record.matches.iter().any(|m| !m.is_final()) {
        return Err("a season in progress can't be drawn yet".into());
    }
    let facts = Facts {
        stage,
        league,
        teams: record
            .matches
            .iter()
            .flat_map(|m| [&m.home, &m.away])
            .map(|id| match teams.get(id) {
                Some(team) => Ok((id, team)),
                None => Err(format!("team {id:?} isn't in the team list")),
            })
            .collect::<Result<_, _>>()?,
        played: record
            .matches
            .iter()
            .filter(|m| m.status == Status::FullTime)
            .filter_map(|m| {
                Some(Played {
                    home: &m.home,
                    away: &m.away,
                    score: m.score?,
                    xg: m.xg.as_ref().map(|xg| xg.all),
                    xg_points: m.xg.as_ref().and_then(|xg| xg.points),
                })
            })
            .collect(),
    };
    Ok(Planned::new(facts, draw))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let rows = rows(facts);
    let address = stage.path();
    let layout = Layout::new(
        address.clone(),
        format!("{} NWSL standings", stage.season),
        format!(
            "{} NWSL regular-season table with points, goal difference, and expected goals for all {} teams.",
            stage.season,
            rows.len()
        ),
    )
    .with_stage(
        stage.key(),
        vec![
            NavigationItem {
                label: "Standings",
                path: address.clone(),
                current: true,
            },
            NavigationItem {
                label: "Matches",
                path: format!("{address}/fixtures"),
                current: false,
            },
            NavigationItem {
                label: "Explore",
                path: "/explore".into(),
                current: false,
            },
        ],
    );
    let playoffs = catalog::season(stage.season)
        .find(|other| other.kind == Kind::Playoffs)
        .ok_or("it has no playoffs to link to")?;
    let page = Page {
        layout,
        season: stage.season,
        seasons: catalog::seasons()
            .map(|first| {
                let current = first.season == stage.season;
                Choice {
                    value: first.season,
                    label: first.season,
                    path: if current { stage } else { first }.path(),
                    current,
                }
            })
            .collect(),
        stages: catalog::season(stage.season)
            .map(|other| Choice {
                value: other.slug(),
                label: other.label(),
                path: other.path(),
                current: other == stage,
            })
            .collect(),
        playoffs: playoffs.path(),
        ties: TIES,
        xg_warning: xg_warning(&facts.played),
        rows,
    };
    page.render().map_err(|error| error.to_string())
}

fn xg_warning(played: &[Played]) -> Option<String> {
    let missing = played.iter().filter(|m| m.xg.is_none()).count();
    (missing > 0).then(|| {
        format!(
            "xG is unavailable for {missing} of {} completed matches, so the xG columns are incomplete.",
            played.len()
        )
    })
}

fn rows(facts: &Facts) -> Vec<Row> {
    let Facts {
        league,
        teams,
        played,
        ..
    } = facts;
    let mut ids: Vec<&String> = teams.keys().copied().collect();
    // Teams that are level are listed by name.
    ids.sort_by_key(|id| (&teams[*id].name, *id));

    let number: BTreeMap<_, _> = ids.iter().enumerate().map(|(n, id)| (*id, n)).collect();
    let games: Vec<_> = played
        .iter()
        .map(|m| Game {
            home: number[m.home],
            away: number[m.away],
            goals: m.score.map(u32::cast_signed),
        })
        .collect();
    let records = records(ids.len(), &games);
    let per_match = rank_through_2021(ids.len(), &games, Order::PerMatch);
    let total = rank_through_2021(ids.len(), &games, Order::Total);
    let xg = xg_totals(played);

    total
        .iter()
        .enumerate()
        .map(|(at, place)| {
            let id = ids[place.team];
            let team = &teams[id];
            let record = records[place.team];
            let at_per_match = per_match
                .iter()
                .position(|other| other.team == place.team)
                .expect("both tables have every team");
            Row {
                id: id.clone(),
                name: team.name.clone(),
                code: team.code.clone(),
                logo: format!(
                    "https://american-soccer-analysis-headshots.s3.amazonaws.com/club_logos/{id}.png"
                ),
                position: at + 1,
                position_per_match: at_per_match + 1,
                playoff_line: at + 1 == league.playoff_places(),
                playoff_line_per_match: at_per_match + 1 == league.playoff_places(),
                badge: badge(league.outcomes, at + 1, *place),
                level: per_match[at_per_match].level,
                goals_for_per_match: decimal(per(record.goals_for, record.played)),
                goals_against_per_match: decimal(per(record.goals_against, record.played)),
                goal_difference: signed(&record.goal_difference().to_string()),
                goal_difference_per_match: signed(&decimal(per(
                    record.goal_difference(),
                    record.played,
                ))),
                points_per_match: decimal(per(record.points(), record.played)),
                record,
                xg: xg_text(xg.get(id)),
            }
        })
        .collect()
}

/// Places the rules couldn't settle earn no badge.
fn badge(outcomes: &[Outcome], position: usize, place: Place) -> Option<Badge> {
    let earned: Vec<_> = outcomes
        .iter()
        .filter(|outcome| !place.level && position <= outcome.places)
        .collect();
    let phrases: Vec<_> = earned.iter().map(|outcome| outcome.phrase).collect();
    Some(Badge {
        label: earned.first()?.label,
        title: format!("Earned {}.", list(&phrases)),
    })
}

/// Joins phrases as a sentence would.
fn list(phrases: &[&str]) -> String {
    match phrases {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [first, second] => format!("{first} and {second}"),
        [most @ .., last] => format!("{}, and {last}", most.join(", ")),
    }
}

#[derive(Default)]
struct XgTotal {
    matches: i32,
    scored: f64,
    allowed: f64,
    points: f64,
    matches_with_points: i32,
}

/// Each team's xG over the matches that have it.
fn xg_totals<'a>(played: &[Played<'a>]) -> BTreeMap<&'a String, XgTotal> {
    let mut totals: BTreeMap<_, XgTotal> = BTreeMap::new();
    for m in played {
        let Some(xg) = m.xg else { continue };
        for (side, team) in [m.home, m.away].into_iter().enumerate() {
            let total = totals.entry(team).or_default();
            total.matches += 1;
            total.scored += xg[side];
            total.allowed += xg[1 - side];
            if let Some(points) = m.xg_points {
                total.points += points[side];
                total.matches_with_points += 1;
            }
        }
    }
    totals
}

fn xg_text(total: Option<&XgTotal>) -> XgText {
    let unknown = || "—".to_owned();
    let Some(total) = total else {
        return XgText {
            for_against: unknown(),
            for_against_per_match: unknown(),
            difference: unknown(),
            difference_per_match: unknown(),
            points: unknown(),
            points_per_match: unknown(),
        };
    };
    let matches = f64::from(total.matches);
    let difference = total.scored - total.allowed;
    // A total that left out matches would look like a whole one.
    let has_points = total.matches_with_points == total.matches;
    let points = |points: f64| {
        if has_points {
            decimal(points)
        } else {
            unknown()
        }
    };
    XgText {
        for_against: format!("{:.2}/{:.2}", total.scored, total.allowed),
        for_against_per_match: format!(
            "{:.2}/{:.2}",
            total.scored / matches,
            total.allowed / matches
        ),
        difference: signed(&decimal(difference)),
        difference_per_match: signed(&decimal(difference / matches)),
        points: points(total.points),
        points_per_match: points(total.points / matches),
    }
}

fn per(total: i32, matches: i32) -> f64 {
    if matches == 0 {
        0.0
    } else {
        f64::from(total) / f64::from(matches)
    }
}

fn decimal(value: f64) -> String {
    format!("{value:.2}")
}

/// Puts a plus or a true minus sign on a number, and none on zero.
fn signed(number: &str) -> String {
    let (digits, sign) = match number.strip_prefix('-') {
        Some(digits) => (digits, '−'),
        None => (number, '+'),
    };
    if digits.chars().all(|c| c == '0' || c == '.') {
        return digits.to_owned();
    }
    format!("{sign}{digits}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_true_signs_and_zero_has_none() {
        for (number, text) in [
            ("3", "+3"),
            ("-3", "−3"),
            ("0", "0"),
            ("-0.00", "0.00"),
            ("0.05", "+0.05"),
        ] {
            assert_eq!(signed(number), text);
        }
    }

    #[test]
    fn a_place_shows_the_best_it_earned() {
        let (_, league) = catalog::drawn().find(|(s, _)| s.season == "2016").unwrap();
        let badge = |position, level| {
            badge(league.outcomes, position, Place { team: 0, level })
                .map(|badge| (badge.label, badge.title))
        };
        let earned = |label, title: &str| Some((label, title.to_owned()));
        assert_eq!(
            badge(1, false),
            earned(
                "Shield",
                "Earned the Shield, a home playoff game, and a playoff spot."
            )
        );
        assert_eq!(
            badge(2, false),
            earned(
                "Home playoff game",
                "Earned a home playoff game and a playoff spot."
            )
        );
        assert_eq!(
            badge(4, false),
            earned("Playoffs", "Earned a playoff spot.")
        );
        assert_eq!(badge(5, false), None);
        assert_eq!(badge(4, true), None);
    }
}
