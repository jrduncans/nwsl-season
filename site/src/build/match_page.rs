//! A match's page, such as `/seasons/2016/regular-season/matches/N6MmLzjwQE`: how
//! the two teams compare before kickoff, or in the Playoffs, over the regular season.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use askama::Template;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::layout::Layout;
use super::match_list::Statistic;
use super::numbers::{decimal, signed};
use super::stage::{self, Phase, TeamText};
use super::{Input, Page as Planned, bracket, explore_paths, teams_in};
use crate::catalog::{Kind, Stage};
use crate::records::{self, Match, Penalty, Status, Team};

#[derive(Template)]
#[template(path = "match.html")]
struct Page<'a> {
    layout: Layout,
    season: &'static str,
    stage: &'static str,
    kickoff: Timestamp,
    kickoff_text: String,
    round: Option<&'static str>,
    venue: Option<String>,
    rest: Option<&'a str>,
    home: TeamText,
    away: TeamText,
    score: Option<String>,
    statistics: Vec<Statistic>,
    tags: Vec<String>,
    ranks: Option<&'a Ranks>,
    head_to_head: Option<String>,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // Compiled in, so only a new program changes it.
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    id: &'a String,
    kickoff: Timestamp,
    /// Home first.
    teams: [(&'a String, &'a Team); 2],
    /// Only a finished match has one.
    score: Option<[u32; 2]>,
    shootout: Option<[u32; 2]>,
    extra_time: bool,
    xg: Option<[f64; 2]>,
    penalty_xg: Option<[f64; 2]>,
    /// The round of a playoff match.
    round: Option<&'static str>,
    /// Where the final is played.
    venue: Option<Venue>,
    /// How tired either team might be, in the regular season.
    rest: Option<String>,
    ranks: Option<Ranks>,
    /// Explore's names for the two teams, if both have played a regular season.
    head_to_head: Option<[String; 2]>,
}

#[derive(Serialize, Clone, Copy)]
enum Venue {
    Neutral,
    /// At the stadium of a finalist, home being 0.
    Stadium(usize),
}

/// How the two teams rank in the league, in goals and xG a match.
#[derive(Serialize)]
pub struct Ranks {
    scope: String,
    /// Some team's xG isn't known for every match, so no xG is ranked.
    missing_xg: bool,
    codes: [String; 2],
    /// Scored, allowed, and the difference, each in xG and then goals.
    groups: [(&'static str, [Row; 2]); 3],
}

#[derive(Serialize)]
pub struct Row {
    label: &'static str,
    /// Home first.
    cells: [Cell; 2],
    /// The side that ranks higher, if either does.
    better: Option<usize>,
}

#[derive(Serialize)]
pub struct Cell {
    value: String,
    rank: Option<String>,
}

impl Row {
    fn class(&self) -> &'static str {
        if self.label == "xG" { "xg" } else { "goals" }
    }

    fn is_better(&self, side: usize) -> bool {
        self.better == Some(side)
    }
}

/// Plans the page of each match in a stage. `played` has the teams with a result
/// in any regular season.
pub fn pages<'a>(
    stage: &'static Stage,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
    played: &BTreeSet<&String>,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let teams = teams_in(record, &input.teams)?;
    let slugs = explore_paths::slugs(&teams);
    let regular = match stage.kind {
        Kind::Playoffs => input.regular_season(stage.season).map(|(_, record)| record),
        _ => Some(record),
    };
    let regular = regular.ok_or("the regular season hasn't been loaded")?;
    let rounds = bracket::rounds(stage, record, input);
    let ranked_teams = teams_in(regular, &input.teams)?;
    let mut pages = Vec::new();
    for m in &record.matches {
        let Some(path) = stage::match_path(stage, &m.id) else {
            continue;
        };
        let xg = m.xg.as_ref();
        let round = rounds.get(&m.id).copied();
        let is_final = round.is_some_and(|(_, is_final)| is_final);
        let venue = is_final.then(|| {
            let host = bracket::host(&regular.matches, m.stadium.as_ref(), [&m.home, &m.away]);
            host.map_or(Venue::Neutral, |host| {
                Venue::Stadium(usize::from(host == &m.away))
            })
        });
        let ranks = if stage.kind == Kind::Playoffs {
            let results = regular.matches.iter().filter(|other| is_result(other));
            let scope = |teams| format!("Regular season, among {teams} teams");
            ranks(m, &ranked_teams, results, scope)
        } else {
            let scope = |teams| format!("Before kickoff, among {teams} teams");
            ranks(m, &ranked_teams, before(m, &record.matches), scope)
        };
        let facts = Facts {
            stage,
            phase,
            id: &m.id,
            kickoff: m.kickoff,
            teams: [&m.home, &m.away].map(|id| (id, teams[id])),
            score: m.score.filter(|_| m.status == Status::FullTime),
            shootout: m.shootout,
            extra_time: m.extra_time == Some(true),
            xg: xg.map(|xg| xg.all),
            penalty_xg: xg
                .and_then(|xg| xg.penalty.as_ref())
                .map(|Penalty { xg, .. }| *xg),
            round: round.map(|(label, _)| label),
            venue,
            rest: (stage.kind == Kind::RegularSeason)
                .then(|| rest(m, &record.matches, &teams))
                .flatten(),
            ranks,
            head_to_head: (played.contains(&m.home) && played.contains(&m.away))
                .then(|| [slugs[&m.home].clone(), slugs[&m.away].clone()]),
        };
        pages.push((path, Planned::new(facts, draw)));
    }
    Ok(pages)
}

fn is_result(m: &Match) -> bool {
    m.status == Status::FullTime && m.score.is_some()
}

/// The results before a match. If it has a result, that means those of matches that
/// kicked off before it, as Go's `matchTrainingGames` has them.
fn before<'a>(target: &'a Match, matches: &'a [Match]) -> impl Iterator<Item = &'a Match> {
    let played = is_result(target);
    matches.iter().filter(move |m| {
        is_result(m) && m.id != target.id && !(played && m.kickoff >= target.kickoff)
    })
}

/// A team's results, as far as they count toward the ranks.
#[derive(Clone, Copy, Default)]
struct Totals {
    played: u32,
    with_xg: u32,
    goals: [u32; 2],
    xg: [f64; 2],
}

impl Totals {
    /// Goals scored, allowed and the difference, then the same in xG, a match. The
    /// xG is missing unless every match has it.
    fn per_match(&self) -> [Option<f64>; 6] {
        let n = f64::from(self.played);
        let [scored, allowed] = self.goals;
        let difference = i64::from(scored) - i64::from(allowed);
        #[expect(clippy::cast_precision_loss, reason = "a season's goals are few")]
        let goals = [
            Some(f64::from(scored) / n),
            Some(f64::from(allowed) / n),
            Some(difference as f64 / n),
        ];
        let [xg_scored, xg_allowed] = self.xg;
        let xg = [xg_scored / n, xg_allowed / n, (xg_scored - xg_allowed) / n];
        let complete = self.with_xg == self.played;
        let xg = xg.map(|value| complete.then_some(value));
        [goals[0], goals[1], goals[2], xg[0], xg[1], xg[2]]
    }
}

/// The ranks of the two teams in a match, among the teams with a result, in the
/// ways Explore's Rankings rank them. None until both have a result.
fn ranks<'a>(
    m: &Match,
    teams: &BTreeMap<&String, &Team>,
    results: impl Iterator<Item = &'a Match>,
    scope: impl Fn(usize) -> String,
) -> Option<Ranks> {
    // In order of kickoff, as Go adds them.
    let mut results: Vec<_> = results.collect();
    results.sort_by(|a, b| (a.kickoff, &a.id).cmp(&(b.kickoff, &b.id)));
    let mut totals: BTreeMap<&String, Totals> = BTreeMap::new();
    for result in results {
        let goals = result.score?;
        let xg = result.xg.as_ref().map(|xg| xg.all);
        for (side, team) in [&result.home, &result.away].into_iter().enumerate() {
            let total = totals.entry(team).or_default();
            total.played += 1;
            total.goals[0] += goals[side];
            total.goals[1] += goals[1 - side];
            if let Some(xg) = xg {
                total.with_xg += 1;
                total.xg[0] += xg[side];
                total.xg[1] += xg[1 - side];
            }
        }
    }
    let sides = [&m.home, &m.away];
    if sides.iter().any(|id| !totals.contains_key(id)) {
        return None;
    }
    let values: BTreeMap<_, _> = totals.iter().map(|(id, t)| (*id, t.per_match())).collect();
    let complete = values.values().all(|value| value[3].is_some());
    let cell = |id: &String, measure: usize| {
        let Some(value) = values[id][measure] else {
            return (
                Cell {
                    value: "—".into(),
                    rank: None,
                },
                None,
            );
        };
        let text = if measure % 3 == 2 {
            signed(&decimal(value))
        } else {
            decimal(value)
        };
        if measure >= 3 && !complete {
            return (
                Cell {
                    value: text,
                    rank: None,
                },
                None,
            );
        }
        let lower_is_better = measure % 3 == 1;
        let others = values.iter().filter(|(other, _)| **other != id);
        let others: Vec<f64> = others.filter_map(|(_, values)| values[measure]).collect();
        let is_ahead = |other: &f64| {
            if lower_is_better {
                *other < value
            } else {
                *other > value
            }
        };
        let tied = others.contains(&value);
        let place = 1 + others.iter().filter(|other| is_ahead(other)).count();
        let rank = ordinal(place);
        let rank = if tied { format!("Tied {rank}") } else { rank };
        (
            Cell {
                value: text,
                rank: Some(rank),
            },
            Some(place),
        )
    };
    let row = |label, measure| {
        let [(home, home_place), (away, away_place)] = sides.map(|id| cell(id, measure));
        let better = match (home_place, away_place) {
            (Some(home), Some(away)) if home < away => Some(0),
            (Some(home), Some(away)) if away < home => Some(1),
            _ => None,
        };
        Row {
            label,
            cells: [home, away],
            better,
        }
    };
    let group = |label, measure| (label, [row("xG", measure + 3), row("Goals", measure)]);
    Some(Ranks {
        scope: scope(totals.len()),
        missing_xg: !complete,
        codes: sides.map(|id| teams[id].code.clone()),
        groups: [
            group("Scored", 0),
            group("Allowed", 1),
            group("Differential", 2),
        ],
    })
}

fn ordinal(place: usize) -> String {
    let suffix = match (place % 10, place % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{place}{suffix}")
}

const DAY: i64 = 24 * 60 * 60;

/// Says which team comes into a match short of rest, or with its third match in nine
/// days, as Go's `restDetail` does. None if neither does, or if a team has two
/// matches at once, which Go's schedule load refuses.
fn rest(target: &Match, matches: &[Match], teams: &BTreeMap<&String, &Team>) -> Option<String> {
    let counted = |m: &&Match| m.status != Status::Abandoned;
    if !counted(&target) {
        return None;
    }
    let mut kickoffs: BTreeMap<&String, Vec<Timestamp>> = BTreeMap::new();
    for m in matches.iter().filter(counted) {
        for team in [&m.home, &m.away] {
            kickoffs.entry(team).or_default().push(m.kickoff);
        }
    }
    for times in kickoffs.values_mut() {
        times.sort();
        if times.windows(2).any(|pair| pair[0] == pair[1]) {
            return None;
        }
    }
    let describe = |team: &String| {
        let times = &kickoffs[team];
        let earlier: Vec<_> = times
            .iter()
            .filter(|time| **time < target.kickoff)
            .collect();
        let since = |back: usize| {
            let time = earlier.len().checked_sub(back).map(|at| earlier[at])?;
            Some(target.kickoff.as_second() - time.as_second())
        };
        let short = since(1).filter(|rest| *rest < 6 * DAY);
        let third = since(2).is_some_and(|span| span <= 9 * DAY);
        if short.is_none() && !third {
            return None;
        }
        let mut text = teams[team].code.clone();
        if let Some(rest) = short {
            match rest / DAY {
                1 => text.push_str(" on 1 day's rest"),
                days => {
                    let _ = write!(text, " on {days} days' rest");
                }
            }
            if third {
                text.push(',');
            }
        }
        if third {
            text.push_str(" third match in 9 days");
        }
        Some(text)
    };
    let parts: Vec<_> = [&target.home, &target.away]
        .into_iter()
        .filter_map(describe)
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let [home, away] = facts.teams.map(|(id, team)| TeamText::new(id, team));
    let address = stage::match_path(stage, facts.id).ok_or("a match without a page")?;
    let (title, description) = meta(facts, [&home.name, &away.name]);
    let list = format!("{}{}", stage.path(), stage::MATCH_LIST);
    let mut navigation = stage::navigation(stage, "/matches", facts.phase);
    for item in &mut navigation {
        item.section = item.path == list;
    }
    let layout =
        Layout::new(address, title, description).with_stage(stage.key(), facts.phase, navigation);
    let kickoff = facts.kickoff.to_zoned_datetime(TimeZone::UTC);
    let head_to_head = facts
        .head_to_head
        .as_ref()
        .map(|[home, away]| layout.link(&format!("/explore/head-to-head/{home}/{away}")));
    let venue = facts.venue.map(|venue| match venue {
        Venue::Stadium(side) => format!("At {}'s stadium", [&home.name, &away.name][side]),
        Venue::Neutral => "Neutral venue".into(),
    });
    let page = Page {
        layout,
        season: stage.season,
        stage: stage.asa_name(),
        kickoff: facts.kickoff,
        kickoff_text: kickoff.strftime("%a %b %-d, %-I:%M %p UTC").to_string(),
        round: facts.round,
        venue,
        rest: facts.rest.as_deref(),
        home,
        away,
        score: facts.score.map(|[home, away]| format!("{home}–{away}")),
        statistics: statistics(facts),
        tags: [
            facts.extra_time.then(|| stage::AFTER_EXTRA_TIME.into()),
            facts.shootout.map(stage::shootout_text),
        ]
        .into_iter()
        .flatten()
        .collect(),
        ranks: facts.ranks.as_ref(),
        head_to_head,
    };
    page.render().map_err(|error| error.to_string())
}

/// The xG under the score, and without penalties if there were any.
fn statistics(facts: &Facts) -> Vec<Statistic> {
    let (Some(_), Some(all)) = (facts.score, facts.xg) else {
        return Vec::new();
    };
    let statistic = |label, title, [home, away]: [f64; 2]| Statistic {
        label,
        title,
        home: format!("{home:.2}"),
        away: format!("{away:.2}"),
    };
    let mut lines = vec![statistic("xG", None, all)];
    if let Some(penalty) = facts.penalty_xg.filter(|xg| xg.iter().any(|xg| *xg > 0.0)) {
        let rest = [0, 1].map(|side| (all[side] - penalty[side]).max(0.0));
        lines.push(statistic("npxG", Some("Non-penalty expected goals"), rest));
    }
    lines
}

/// The title and description, as Go's `matchMeta` has them.
fn meta(facts: &Facts, [home, away]: [&str; 2]) -> (String, String) {
    let stage = facts.stage;
    let season = stage.season;
    let (competition, noun) = match stage.kind {
        Kind::Playoffs => (
            format!("{season} NWSL playoffs"),
            format!("the {season} NWSL playoffs"),
        ),
        _ => (
            format!("{season} NWSL"),
            format!("the {season} NWSL regular season"),
        ),
    };
    let kickoff = facts.kickoff.to_zoned_datetime(TimeZone::UTC);
    let day = kickoff.strftime("%b %-d");
    let Some(score) = facts.score else {
        let title = format!("{home} vs {away}, {}", kickoff.strftime("%b %-d, %Y"));
        let description = format!("{home} vs {away} in {noun} on {day}: how the teams compare.");
        return (title, description);
    };
    let [home_goals, away_goals] = score;
    let title = format!("{home} {home_goals}–{away_goals} {away}, {competition}");
    let winner = stage::winner(score, facts.shootout);
    let result = match winner {
        _ if home_goals == away_goals => match winner {
            Some(0) => {
                format!("{home} beat {away} on penalties after a {home_goals}–{away_goals} draw")
            }
            Some(_) => {
                format!("{away} beat {home} on penalties after a {home_goals}–{away_goals} draw")
            }
            None => format!("{home} and {away} drew {home_goals}–{away_goals}"),
        },
        Some(1) => format!("{away} won {away_goals}–{home_goals} at {home}"),
        _ => format!("{home} beat {away} {home_goals}–{away_goals}"),
    };
    let xg = match facts.xg {
        Some([home, away]) if winner == Some(1) => format!(" (xG {away:.2}–{home:.2})"),
        Some([home, away]) => format!(" (xG {home:.2}–{away:.2})"),
        None => String::new(),
    };
    (title, format!("{result} in {noun} on {day}{xg}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_have_english_endings() {
        let found: Vec<_> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 101, 111]
            .map(ordinal)
            .into();
        assert_eq!(
            found,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st",
                "111th"
            ]
        );
    }
}
