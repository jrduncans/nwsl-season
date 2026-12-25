//! The home page: the newest season as it stands, and ways into the others. What it
//! leads with changes over the year. Until the regular season is over, that is the
//! table with each team's odds, then the bracket while the Playoffs are on, and then
//! the final table and how each trophy was won.

use std::collections::BTreeMap;

use askama::Template;
use jiff::civil::Date;
use serde::Serialize;

use super::bracket::{self, Bracket, Card};
use super::forecast_history::{History, Runner};
use super::layout::{Layout, NavigationItem};
use super::match_list::{self, Group, Listed};
use super::playoffs_lab::Championship;
use super::stage::{CLINCHING, FORECAST, MATCH_LIST, Phase, TeamText};
use super::standings::Summary;
use super::team_chances::Chances;
use super::team_page::{self, Standings};
use super::{Input, Page as Planned, phase, teams_in};
use crate::catalog::{Kind, League, Stage};
use crate::records::{self, Team};

pub const ADDRESS: &str = "/";

const HEADING: &str = "NWSL standings, playoff odds, and stats";

/// How many teams the Shield chart has room for.
const RUNNERS: usize = 3;

#[derive(Template)]
#[template(path = "home.html")]
struct Page<'a> {
    layout: Layout,
    heading: &'static str,
    /// Where the season is, in a sentence or two.
    status: String,
    season: &'static str,
    /// The addresses of the regular season and the Playoffs.
    regular: String,
    playoffs: String,
    table: Table,
    title: Option<Title>,
    knockout: Option<Knockout>,
    next: Option<(String, Group)>,
    shield: Option<Shield>,
    oldest: &'static str,
    past: &'a [Link],
}

struct Table {
    heading: String,
    rows: Vec<Row>,
    kind: TableKind,
    /// How many places make the playoffs.
    places: usize,
    has_xg: bool,
    note: String,
}

#[derive(Clone, Copy, PartialEq)]
enum TableKind {
    /// Nothing has been played, so there are only odds.
    Preseason,
    Underway,
    Final,
}

struct Row {
    place: usize,
    team: TeamText,
    address: String,
    summary: Option<SummaryText>,
    odds: Vec<Odds>,
}

/// Where a team stands: only what the page shows, because more would draw it again for
/// nothing.
#[derive(Serialize, Clone)]
struct SummaryText {
    /// Its place, and whether the rules couldn't separate it from a neighbor.
    place: usize,
    level: bool,
    points: i32,
    points_per_match: String,
    played: i32,
    record: [i32; 3],
    goal_difference: String,
    xg_difference: String,
    /// The best thing it earned, and a sentence about all of them.
    earned: Option<(String, String)>,
}

/// A chance, and how strong its tint is, in percent.
struct Odds {
    text: String,
    tint: String,
}

/// How the title was won: the final, then the matches before it.
struct Title {
    heading: String,
    cards: Vec<Card>,
}

/// The Playoffs, while they are on.
struct Knockout {
    out_of_date: bool,
    /// Results are missing, or don't fit, so there's no bracket to show.
    is_broken: bool,
    rounds: Vec<bracket::Round>,
    /// The position of the round being played in `rounds`.
    current: usize,
    /// Empty if Forecast Lab has none.
    contenders: Vec<Contender>,
    note: String,
}

struct Contender {
    team: TeamText,
    address: String,
    chance: String,
    width: String,
}

impl Knockout {
    fn round(&self) -> &bracket::Round {
        &self.rounds[self.current]
    }

    /// The rounds before the current one, the latest first.
    fn results(&self) -> impl Iterator<Item = &bracket::Round> {
        self.rounds[..self.current].iter().rev()
    }
}

struct Shield {
    heading: String,
    /// Each with its name, the likeliest winner first.
    runners: Vec<(String, Runner)>,
    is_over: bool,
    last_matchday: u32,
}

#[derive(Serialize)]
struct Link {
    label: String,
    path: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // These two are compiled in, so only a new program changes them.
    #[serde(skip)]
    stage: &'static Stage,
    #[serde(skip)]
    league: &'static League,
    /// The regular season's phase.
    phase: Phase,
    teams: BTreeMap<&'a String, &'a Team>,
    addresses: BTreeMap<&'a String, String>,
    summaries: BTreeMap<String, SummaryText>,
    chances: BTreeMap<&'a String, Chances>,
    through: Option<Date>,
    /// The day of the first match.
    first: Option<Date>,
    /// Every result has xG, so the totals can be compared.
    has_xg: bool,
    /// While the regular season has matches left.
    listed: Option<Listed<'a>>,
    history: History<'a>,
    playoffs: Option<Playoffs<'a>>,
    oldest: &'static str,
    past: Vec<Link>,
}

/// The Playoffs, once they have a bracket.
#[derive(Serialize)]
struct Playoffs<'a> {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    bracket: Bracket<'a>,
    /// The day of each match, by its ID.
    days: BTreeMap<&'a String, Date>,
    championship: Option<Championship>,
    champion: Option<&'a String>,
    out_of_date: bool,
}

/// Plans the page from the newest regular season. It also gives the stage that visitors
/// most want: the Playoffs, once they have a bracket.
pub fn page<'a>(
    stage: &'static Stage,
    league: &'static League,
    phase: Phase,
    record: &'a records::Stage,
    history: History<'a>,
    input: &'a Input,
) -> Result<(Planned<'a>, &'static Stage), String> {
    let teams = teams_in(record, &input.teams)?;
    let Standings {
        summaries,
        through,
        chances,
    } = Standings::new(stage, league, phase, record, input)?;
    let listed = (phase != Phase::Over)
        .then(|| match_list::with_chances(stage, phase, record, input))
        .transpose()?;
    let mut results = record.matches.iter().filter(|m| m.score.is_some());
    let first = record.matches.iter().min_by_key(|m| m.kickoff);
    let playoffs = playoffs(stage, input)?;
    let seasons = input.catalog.seasons();
    let past = seasons.filter(|first| first.season != stage.season);
    let main = playoffs.as_ref().map_or(stage, |playoffs| playoffs.stage);
    let facts = Facts {
        stage,
        league,
        phase,
        addresses: team_page::addresses(stage, &teams),
        teams,
        summaries: summaries.into_iter().map(lean).collect(),
        chances,
        through,
        first: first.map(|m| input.zones.day(m)),
        has_xg: results.all(|m| m.xg.is_some()),
        listed,
        history,
        playoffs,
        oldest: input.catalog.seasons().last().unwrap_or(stage).season,
        past: past.map(past_season).collect(),
    };
    Ok((Planned::new(facts, draw), main))
}

/// A season's link. 2020 had no regular season.
fn past_season(first: &'static Stage) -> Link {
    let season = first.season;
    let label = match first.kind {
        Kind::RegularSeason => season.into(),
        _ => format!("{season} Challenge Cup"),
    };
    Link {
        label,
        path: first.path(),
    }
}

fn playoffs<'a>(regular: &Stage, input: &'a Input) -> Result<Option<Playoffs<'a>>, String> {
    let mut stages = input.stages.iter();
    let found = stages
        .find(|(stage, _)| stage.season == regular.season && stage.kind == Kind::Playoffs)
        .and_then(|(stage, record)| {
            Some((
                *stage,
                record,
                phase(stage, record, input)?,
                stage.bracket()?,
            ))
        });
    let Some((stage, record, phase, slots)) = found else {
        return Ok(None);
    };
    let championship = (phase != Phase::Over)
        .then(|| Championship::new(stage, record, input))
        .transpose()?;
    let days = record.matches.iter();
    Ok(Some(Playoffs {
        stage,
        phase,
        bracket: Bracket::new(stage, slots, record, input)?,
        days: days.map(|m| (&m.id, input.zones.day(m))).collect(),
        championship: championship.flatten(),
        champion: team_page::champion(stage.season, input).map(|(id, _)| id),
        out_of_date: input.is_out_of_date(stage),
    }))
}

fn draw(facts: &Facts) -> Result<String, String> {
    let Facts { stage, phase, .. } = facts;
    let season = stage.season;
    let playoffs = facts.playoffs.as_ref();
    let knockout = playoffs.filter(|playoffs| playoffs.phase != Phase::Over);
    let is_over = *phase == Phase::Over;
    let knockout = knockout.map(|playoffs| draw_knockout(facts, playoffs));
    let status = match (playoffs, &knockout) {
        (Some(playoffs), Some(knockout)) => playoffs_status(season, playoffs, knockout),
        _ if is_over => over_status(facts),
        _ => underway_status(facts),
    };
    let (checked, checked_phase) = match playoffs {
        Some(playoffs) => (playoffs.stage, playoffs.phase),
        None => (*stage, *phase),
    };
    let description = format!(
        "{season} NWSL standings, playoff odds, xG, and results, with charts of every season since {}.",
        facts.oldest
    );
    let next = facts.listed.as_ref().and_then(match_list::next);
    let next = next.map(|group| {
        let heading = if *phase == Phase::Upcoming {
            "The first matches".into()
        } else {
            format!("Next: {}", group.label)
        };
        (heading, group)
    });
    let page = Page {
        layout: Layout::new(ADDRESS, HEADING.into(), description).with_stage(
            checked.key(),
            checked_phase,
            navigation(facts),
        ),
        heading: HEADING,
        status,
        season,
        regular: stage.path(),
        playoffs: playoffs.map_or_else(String::new, |playoffs| playoffs.stage.path()),
        table: table(facts, knockout.is_some()),
        title: playoffs
            .filter(|_| knockout.is_none())
            .and_then(|playoffs| title(facts, playoffs)),
        shield: shield(facts, knockout.is_some())?,
        knockout,
        next,
        oldest: facts.oldest,
        past: &facts.past,
    };
    page.render().map_err(|error| error.to_string())
}

/// The links at the top, the page that visitors most want first.
fn navigation(facts: &Facts) -> Vec<NavigationItem> {
    let regular = |below: &str| format!("{}{below}", facts.stage.path());
    let mut links = match &facts.playoffs {
        Some(Playoffs { stage, phase, .. }) => {
            let playoffs = |below: &str| format!("{}{below}", stage.path());
            let standings = ("Standings", regular(""));
            let bracket = ("Playoffs", playoffs(""));
            let matches = ("Matches", playoffs(MATCH_LIST));
            if *phase == Phase::Over {
                vec![standings, bracket, matches]
            } else {
                let forecast = ("Forecast", playoffs(FORECAST));
                vec![bracket, matches, forecast, standings]
            }
        }
        None => match facts.phase {
            Phase::Upcoming => vec![
                ("Schedule", regular(MATCH_LIST)),
                ("Forecast", regular(FORECAST)),
            ],
            Phase::Over => vec![("Standings", regular("")), ("Matches", regular(MATCH_LIST))],
            _ => vec![
                ("Standings", regular("")),
                ("Matches", regular(MATCH_LIST)),
                ("Forecast", regular(FORECAST)),
                ("Clinching", regular(CLINCHING)),
            ],
        },
    };
    links.push(("Explore", "/explore".into()));
    let links = links.into_iter().map(|(label, path)| NavigationItem {
        label,
        path,
        current: false,
        section: false,
    });
    links.collect()
}

fn underway_status(facts: &Facts) -> String {
    let season = facts.stage.season;
    if facts.phase == Phase::Upcoming {
        return match facts.first {
            Some(first) => format!("The {season} season starts {}.", month_day(first)),
            None => format!("The {season} season hasn't started."),
        };
    }
    let Some(through) = facts.through.map(month_day) else {
        return format!("The {season} season is underway.");
    };
    match facts.history.latest() {
        Some((matchday, false)) => {
            format!("{season} season through Matchday {matchday}, {through}.")
        }
        _ => format!("{season} season through {through}."),
    }
}

/// Who won what.
fn over_status(facts: &Facts) -> String {
    let season = facts.stage.season;
    let playoffs = facts.playoffs.as_ref();
    let name = |id: &String| facts.teams.get(id).map(|team| team.name.as_str());
    let champion = playoffs.and_then(|playoffs| playoffs.champion);
    let winner = shield_winner(facts);
    let won = match (champion, winner) {
        (Some(champion), Some(winner)) if champion == winner => {
            name(champion).map(|name| format!("{name} won the championship and the Shield."))
        }
        (Some(champion), Some(winner)) => name(champion)
            .zip(name(winner))
            .map(|(a, b)| format!("{a} won the championship, and {b} won the Shield.")),
        (Some(champion), None) => {
            name(champion).map(|name| format!("{name} won the championship."))
        }
        (None, Some(winner)) => name(winner).map(|name| format!("{name} won the Shield.")),
        (None, None) => None,
    };
    let over = if playoffs.is_some() {
        format!("The {season} season is over.")
    } else {
        format!("The {season} regular season is over.")
    };
    won.map_or(over.clone(), |won| format!("{over} {won}"))
}

/// The team that finished first, if the rules could tell.
fn shield_winner<'a>(facts: &'a Facts) -> Option<&'a String> {
    let mut summaries = facts.summaries.iter();
    let is_first = |summary: &SummaryText| summary.place == 1 && !summary.level;
    let (id, _) = summaries.find(|(_, summary)| is_first(summary))?;
    (facts.phase == Phase::Over).then_some(id)
}

/// The round being played, and when.
fn playoffs_status(season: &str, playoffs: &Playoffs, knockout: &Knockout) -> String {
    if knockout.is_broken {
        return format!("The {season} playoffs are underway.");
    }
    let round = knockout.round();
    let left: Vec<_> = round
        .cards
        .iter()
        .filter(|card| !card.has_score())
        .collect();
    let days: Option<Vec<Date>> = left
        .iter()
        .map(|card| playoffs.days.get(&card.details.as_ref()?.match_id).copied())
        .collect();
    let name = round.label.to_lowercase();
    let started = left.len() < round.cards.len();
    let (what, verb) = match (round.cards.len(), left.len()) {
        (1, _) => (format!("the {name}"), "is"),
        (_, 1) => (format!("the last {}", name.trim_end_matches('s')), "is"),
        _ if started => (format!("the remaining {name}"), "are"),
        _ => (format!("the {name}"), "are"),
    };
    let when = days.map_or("next".into(), dates);
    format!("{season} playoffs: {what} {verb} {when}.")
}

fn month_day(day: Date) -> String {
    day.strftime("%B %-d").to_string()
}

/// Days in a list, such as "November 14 and 15".
fn dates(mut days: Vec<Date>) -> String {
    days.sort_unstable();
    days.dedup();
    let mut month = None;
    let texts = days.into_iter().map(|day| {
        let same = month.replace(day.month()) == Some(day.month());
        if same {
            day.day().to_string()
        } else {
            month_day(day)
        }
    });
    let texts: Vec<_> = texts.collect();
    match texts.as_slice() {
        [] => "next".into(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

fn table(facts: &Facts, in_playoffs: bool) -> Table {
    let kind = match facts.phase {
        Phase::Over => TableKind::Final,
        Phase::Underway => TableKind::Underway,
        Phase::Upcoming | Phase::Unlisted => TableKind::Preseason,
    };
    let places = facts.league.playoff_places();
    let season = facts.stage.season;
    let mut rows: Vec<_> = facts
        .teams
        .iter()
        .map(|(id, team)| {
            let summary = facts.summaries.get(*id);
            let (share, odds) = odds(facts, id, places);
            let row = Row {
                place: summary.map_or(0, |summary| summary.place),
                team: TeamText::new(id, team),
                address: facts.addresses[*id].clone(),
                summary: summary.cloned(),
                odds,
            };
            (share, row)
        })
        .collect();
    if kind == TableKind::Preseason {
        rows.sort_by(|(a, one), (b, two)| {
            b.total_cmp(a)
                .then_with(|| one.team.name.cmp(&two.team.name))
        });
        for (at, (_, row)) in rows.iter_mut().enumerate() {
            row.place = at + 1;
        }
    } else {
        rows.sort_by(|(_, a), (_, b)| (a.place, &a.team.name).cmp(&(b.place, &b.team.name)));
    }
    let rows: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
    let top = format!("The top {}", word(places));
    let note = match kind {
        TableKind::Preseason => {
            format!("Forecast chances before the first match. {top} make the playoffs.")
        }
        TableKind::Underway => {
            let mut played = rows
                .iter()
                .filter_map(|row| Some(row.summary.as_ref()?.played));
            let first = played.next();
            let is_even = played.all(|other| Some(other) == first);
            let why = if is_even {
                ""
            } else {
                ", because teams have played different numbers of matches"
            };
            format!("Ranked by points per match{why}. {top} make the playoffs.")
        }
        TableKind::Final => format!("{top} made the playoffs."),
    };
    Table {
        heading: match kind {
            TableKind::Preseason => format!("{season} playoff odds"),
            TableKind::Underway => "Standings and playoff odds".into(),
            TableKind::Final if in_playoffs => "Final regular-season standings".into(),
            TableKind::Final => format!("{season} final standings"),
        },
        rows,
        kind,
        places,
        has_xg: facts.has_xg,
        note,
    }
}

impl Table {
    /// Odds alone don't say who is in.
    fn has_line(&self) -> bool {
        self.kind != TableKind::Preseason
    }

    fn has_odds(&self) -> bool {
        self.rows.iter().any(|row| !row.odds.is_empty())
    }
}

/// A team's chances to make the playoffs and to finish first, and the first of them as a
/// number. None if the engine refuses to forecast the season.
fn odds(facts: &Facts, id: &String, places: usize) -> (f64, Vec<Odds>) {
    let found = facts.chances.get(id);
    let Some((chances, team)) = found.and_then(|chances| Some((chances, chances.team()?))) else {
        return (0.0, Vec::new());
    };
    let lines = [places, 1].map(|places| {
        let mut lines = chances.lines.iter();
        let line = lines.find(|line| line.places == Some(places))?;
        let share = line.share(team);
        Some((
            share,
            Odds {
                text: line.chance(team),
                tint: format!("{:.0}", share * 100.0),
            },
        ))
    });
    let lines: Vec<_> = lines.into_iter().flatten().collect();
    let share = lines.first().map_or(0.0, |(share, _)| *share);
    (share, lines.into_iter().map(|(_, odds)| odds).collect())
}

fn lean((id, summary): (String, Summary)) -> (String, SummaryText) {
    let summary = SummaryText {
        place: summary.place,
        level: summary.level,
        points: summary.points,
        points_per_match: summary.points_per_match,
        played: summary.played,
        record: summary.record,
        goal_difference: summary.goal_difference,
        xg_difference: summary.xg_difference,
        earned: summary.earned,
    };
    (id, summary)
}

/// A small number as a word.
fn word(number: usize) -> String {
    let words = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    words
        .get(number)
        .map_or_else(|| number.to_string(), |word| (*word).into())
}

fn title(facts: &Facts, playoffs: &Playoffs) -> Option<Title> {
    if playoffs.bracket.is_broken() {
        return None;
    }
    let champion = facts.teams.get(playoffs.champion?)?;
    let rounds = playoffs.bracket.rounds().into_iter().rev().take(2);
    Some(Title {
        heading: format!("{} won the title", champion.short_name),
        cards: rounds.flat_map(|round| round.cards).collect(),
    })
}

fn draw_knockout(facts: &Facts, playoffs: &Playoffs) -> Knockout {
    let rounds = playoffs.bracket.rounds();
    let is_left = |round: &bracket::Round| round.cards.iter().any(|card| !card.has_score());
    let current = rounds.iter().position(is_left);
    let current = current.unwrap_or(rounds.len().saturating_sub(1));
    let is_broken = playoffs.bracket.is_broken() || rounds.is_empty();
    let contenders = playoffs.championship.as_ref();
    let contenders = contenders.and_then(Championship::contenders);
    let contenders = contenders.unwrap_or_default().into_iter().filter_map(|c| {
        let (id, team) = facts.teams.get_key_value(&c.id)?;
        Some(Contender {
            team: TeamText::new(id, team),
            address: facts.addresses[*id].clone(),
            chance: nwsl_engine::chance(c.chance, false, false).into_owned(),
            width: format!("{:.1}", c.chance * 100.0),
        })
    });
    let label = |at: usize| {
        rounds
            .get(at)
            .map_or("", |round| round.label)
            .to_lowercase()
    };
    let started = rounds
        .get(current)
        .is_some_and(|round| round.cards.iter().any(Card::has_score));
    let note = match current {
        _ if started => "Chances after the latest result.".into(),
        0 => format!("Chances before the {}.", label(0)),
        _ => format!("Chances after the {}.", label(current - 1)),
    };
    Knockout {
        out_of_date: playoffs.out_of_date,
        is_broken,
        contenders: contenders.collect(),
        note,
        current,
        rounds,
    }
}

/// The chart of the race for the Shield. During the Playoffs there's no room for it.
fn shield(facts: &Facts, in_playoffs: bool) -> Result<Option<Shield>, String> {
    if in_playoffs {
        return Ok(None);
    }
    let runners = facts.history.race(RUNNERS)?;
    if runners.is_empty() {
        return Ok(None);
    }
    let name = |id: &String| {
        let team = facts.teams.get(id);
        team.map_or_else(String::new, |team| team.short_name.clone())
    };
    let runners = runners.into_iter().map(|runner| (name(&runner.id), runner));
    let winner = shield_winner(facts).map(name);
    Ok(Some(Shield {
        heading: winner.map_or("The Shield race".into(), |name| {
            format!("How {name} won the Shield")
        }),
        runners: runners.collect(),
        is_over: facts.phase == Phase::Over,
        last_matchday: facts.history.last_matchday(),
    }))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::dates;

    #[test]
    fn days_are_listed_once_with_each_month() {
        let day = |month, day| date(2026, month, day);
        for (days, text) in [
            (vec![day(11, 21)], "November 21"),
            (vec![day(11, 15), day(11, 14)], "November 14 and 15"),
            (
                vec![day(11, 1), day(10, 31), day(11, 1)],
                "October 31 and November 1",
            ),
            (
                vec![day(11, 6), day(11, 7), day(11, 8)],
                "November 6, 7, and 8",
            ),
        ] {
            assert_eq!(dates(days), text);
        }
    }
}
