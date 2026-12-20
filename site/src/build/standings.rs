//! The standings page of a finished season, such as `/seasons/2016/regular-season`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use askama::Template;
use nwsl_engine::standings::{Game, Order, Place, Record, Rules, rank, records};
use serde::Serialize;

use super::layout::Layout;
use super::stage::{self, Pickers, TeamText};
use super::{Input, Page as Planned, teams_in};
use crate::catalog::{self, Kind, League, Outcome, Stage};
use crate::records::{self, Status, Team};

#[derive(Template)]
#[template(path = "standings.html")]
struct Page<'a> {
    layout: Layout,
    season: &'static str,
    pickers: &'a Pickers,
    playoffs: Option<&'a String>,
    /// " final", if the table is.
    last: &'static str,
    /// Why the rules couldn't separate two teams.
    level: &'static str,
    note: String,
    xg_warning: Option<String>,
    rows: Vec<Row>,
}

struct Row {
    team: TeamText,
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
    pickers: Pickers,
    /// The address of the bracket, which needs a final table.
    playoffs: Option<String>,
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

/// Plans a finished regular season's page from its record.
pub fn page<'a>(
    stage: &'static Stage,
    league: &'static League,
    record: &'a records::Stage,
    input: &'a Input,
) -> Result<Planned<'a>, String> {
    let playoffs = catalog::season(stage.season)
        .find(|other| other.kind == Kind::Playoffs)
        .ok_or("it has no playoffs to link to")?;
    let facts = Facts {
        stage,
        league,
        pickers: Pickers::new(input, stage, ""),
        playoffs: record.has_final_table().then(|| playoffs.path()),
        teams: teams_in(record, &input.teams)?,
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
    let layout = Layout::new(
        stage.path(),
        format!("{} NWSL standings", stage.season),
        format!(
            "{} NWSL regular-season table with points, goal difference, and expected goals for all {} teams.",
            stage.season,
            rows.len()
        ),
    )
    .with_stage(stage.key(), stage::navigation(stage, ""));
    let page = Page {
        layout,
        season: stage.season,
        pickers: &facts.pickers,
        playoffs: facts.playoffs.as_ref(),
        last: if facts.playoffs.is_some() {
            " final"
        } else {
            ""
        },
        level: match rules(stage) {
            Rules::Through2021 => {
                "coin toss or drawing of lots is not available from cached game data"
            }
            Rules::Since2022 => "disciplinary points are not available from cached game data",
        },
        note: note(stage, facts.league),
        xg_warning: xg_warning(&facts.played),
        rows,
    };
    page.render().map_err(|error| error.to_string())
}

fn rules(stage: &Stage) -> Rules {
    if stage.season < "2022" {
        Rules::Through2021
    } else {
        Rules::Since2022
    }
}

/// How the table is worked out.
fn note(stage: &Stage, league: &League) -> String {
    let mut note = match rules(stage) {
        Rules::Through2021 => {
            "Ties: head-to-head, goal difference, goals scored, then away and home records."
        }
        Rules::Since2022 => {
            "Ties: goal difference, wins, goals scored, head-to-head points, then head-to-head goals scored."
        }
    }
    .to_owned();
    if !stage.awarded().is_empty() {
        note += " Official records include awarded 3–0 forfeits; xG includes played matches only.";
    }
    for deduction in league.deductions {
        let points = deduction.points;
        let _ = write!(
            note,
            " Official points include a {points}-point disciplinary deduction."
        );
    }
    note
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
        stage,
        league,
        teams,
        played,
        ..
    } = facts;
    let mut ids: Vec<&String> = teams.keys().copied().collect();
    // Teams that are level are listed by name.
    ids.sort_by_key(|id| (&teams[*id].name, *id));

    let played_games = played.iter().map(|m| (m.home, m.away, m.score));
    let (records, games) = results(stage, league, &ids, played_games);
    let per_match = rank(rules(stage), Order::PerMatch, &records, &games);
    let total = rank(rules(stage), Order::Total, &records, &games);
    let xg = xg_totals(played);

    total
        .iter()
        .enumerate()
        .map(|(at, place)| {
            let id = ids[place.team];
            let team = teams[id];
            let record = records[place.team];
            let at_per_match = per_match
                .iter()
                .position(|other| other.team == place.team)
                .expect("both tables have every team");
            Row {
                team: TeamText::new(id, team),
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

/// Each team's record, and the matches behind them, with the teams numbered as in
/// `ids`. They include the league's own decisions.
fn results<'a>(
    stage: &Stage,
    league: &League,
    ids: &[&String],
    played: impl Iterator<Item = (&'a String, &'a String, [u32; 2])>,
) -> (Vec<Record>, Vec<Game>) {
    let number = |team: &str| ids.iter().position(|id| *id == team);
    let awarded = stage.awarded().iter().map(|m| (m.home, m.away, m.score));
    let games: Vec<_> = played
        .map(|(home, away, score)| (home.as_str(), away.as_str(), score))
        .chain(awarded)
        .filter_map(|(home, away, score)| {
            Some(Game {
                home: number(home)?,
                away: number(away)?,
                goals: score.map(u32::cast_signed),
            })
        })
        .collect();
    let mut records = records(ids.len(), &games);
    for deduction in league.deductions {
        if let Some(team) = number(deduction.team) {
            records[team].deducted += deduction.points.cast_signed();
        }
    }
    (records, games)
}

/// Each team's place in a final table. One that the rules couldn't separate from
/// another has none, and nor does any team until the table is final.
pub fn places<'a>(
    stage: &Stage,
    league: &League,
    record: &'a records::Stage,
) -> BTreeMap<&'a String, usize> {
    if !record.has_final_table() {
        return BTreeMap::new();
    }
    let ids: BTreeSet<_> = record
        .matches
        .iter()
        .flat_map(|m| [&m.home, &m.away])
        .collect();
    let ids: Vec<_> = ids.into_iter().collect();
    let played = record.matches.iter();
    let played = played.filter_map(|m| Some((&m.home, &m.away, m.score?)));
    let (records, games) = results(stage, league, &ids, played);
    rank(rules(stage), Order::Total, &records, &games)
        .iter()
        .enumerate()
        .filter(|(_, place)| !place.level)
        .map(|(at, place)| (ids[place.team], at + 1))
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
        let outcomes = |season| {
            let mut stages = catalog::season(season);
            stages.find_map(|s| s.league.as_ref()).unwrap().outcomes
        };
        let in_season = |season, position, level| {
            badge(outcomes(season), position, Place { team: 0, level })
                .map(|badge| (badge.label, badge.title))
        };
        let badge = |position, level| in_season("2016", position, level);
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
        assert_eq!(
            in_season("2023", 2, false),
            earned(
                "Playoff bye",
                "Earned a playoff bye, a home playoff game, and a playoff spot."
            )
        );
        assert_eq!(badge(4, true), None);
    }
}
