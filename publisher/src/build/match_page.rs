//! A match's page, such as `/seasons/2016/regular-season/matches/N6MmLzjwQE`: how
//! the two teams compare before kickoff, or in the Playoffs, over the regular season,
//! and the default model's outlook and how it gets there.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use askama::Template;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nwsl_engine::forecast_models::{Factors, Model};
use serde::Serialize;

use super::bracket::{self, Chance, Odds, percent};
use super::forecasts::{self, PlayoffOdds, Season};
use super::highs_lows;
use super::layout::Layout;
use super::match_list::{self, Statistic};
use super::menu::{Menu, Section};
use super::numbers::{decimal, ordinal, percentage, signed};
use super::postponed;
use super::share::{Card, MatchFacts};
use super::stage::{self, Phase, TeamText};
use super::timeline::{self, Timeline};
use super::{Input, Page as Planned, explore, explore_paths, teams_in};
use crate::catalog::{Kind, Stage};
use crate::records::{
    self, Match, MatchShots, Passes, Passing, Penalty, Shot, Status, Team, Thirds,
};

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
    /// The addresses of the teams' pages.
    team_pages: &'a [Option<String>; 2],
    has_last_season: bool,
    score: Option<String>,
    has_shots: bool,
    tags: &'a [String],
    ranks: Option<&'a Ranks>,
    links: [TeamLinks; 2],
    head_to_head: Option<String>,
    playoff: bool,
    forecast: Option<&'static str>,
    model: &'static str,
    venue_control: Option<[VenueOption; 3]>,
    variants: Vec<Variant>,
    body: Option<Body>,
    timeline: Option<timeline::View>,
    passing: Option<PassingView>,
    highs_lows: &'a [String],
    records: &'a [explore::Record],
    /// The match's page on goalsadded.com, once there is something on it.
    goals_added: Option<String>,
}

impl Page<'_> {
    /// Only the final has a choice of venues.
    fn is_final(&self) -> bool {
        self.venue_control.is_some()
    }

    fn advance_label(&self) -> &'static str {
        bracket::advance_label(self.is_final())
    }

    fn side_team(&self, side: usize) -> &TeamText {
        if side == 0 { &self.home } else { &self.away }
    }

    /// The body for the venue where the match is.
    fn actual(&self) -> Option<&Body> {
        let variant = self.variants.iter().find(|variant| variant.selected);
        variant.map(|variant| &variant.body).or(self.body.as_ref())
    }

    /// Whether there is anything to say about how the teams compared, or the outlook.
    fn has_details(&self) -> bool {
        self.ranks.is_some() || self.actual().is_some_and(|body| body.outlook.is_some())
    }

    fn has_links(&self) -> bool {
        self.head_to_head.is_some()
            || self.goals_added.is_some()
            || self.links.iter().any(|links| !links.is_empty())
    }
}

/// What each side did with its passes.
struct PassingView {
    /// Of all the passes, and of those from the final third.
    shares: [Share; 2],
    rows: [PassRow; 4],
}

/// How two sides split something.
struct Share {
    label: &'static str,
    /// Home first.
    sides: [Chance; 2],
}

struct PassRow {
    label: &'static str,
    /// Home first.
    tried: [u32; 2],
    completed: [String; 2],
}

/// The ways on from a match for one of its teams.
struct TeamLinks {
    /// Home is 0, away is 1.
    side: usize,
    previous: Option<String>,
    next: Option<String>,
    season: Option<String>,
}

impl TeamLinks {
    fn is_empty(&self) -> bool {
        self.previous.is_none() && self.next.is_none() && self.season.is_none()
    }
}

struct VenueOption {
    value: &'static str,
    label: String,
    selected: bool,
}

struct Variant {
    value: &'static str,
    selected: bool,
    body: Body,
}

struct Body {
    statistics: Vec<Statistic>,
    /// The predicted goals, and the chances to go on, of a match that is over. The card
    /// has them before that.
    predicted: Vec<Statistic>,
    outlook: Option<OutlookView>,
    sides: Vec<SideView>,
}

impl Body {
    /// A side's chance to go on, for the card of a match that isn't over.
    fn card_advance(&self, over: bool, side: usize) -> Option<&str> {
        if over {
            return None;
        }
        Some(self.outlook.as_ref()?.advance.as_ref()?[side].as_str())
    }
}

struct OutlookView {
    playoff: bool,
    label: String,
    outcomes: [Chance; 3],
    advance: Option<[String; 2]>,
}

struct SideView {
    /// Home is 0, away is 1.
    side: usize,
    predicted: String,
    rows: Vec<FactorRow>,
}

struct FactorRow {
    label: String,
    detail: Option<String>,
    value: String,
}

/// What the page is drawn from.
#[derive(Serialize)]
struct Facts<'a> {
    // Compiled in, so only a new program changes it.
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    menu: Menu,
    id: &'a String,
    kickoff: Timestamp,
    /// The day it is on where it is played.
    day: Date,
    /// Whether the same teams had the same score at the same home in another match of the
    /// stage, so that only the day tells them apart.
    has_twin: bool,
    /// Whether the site has a regular season before this one, for the model to start from.
    has_last_season: bool,
    /// Home first.
    teams: [(&'a String, &'a Team); 2],
    /// Only a finished match has one.
    score: Option<[u32; 2]>,
    shootout: Option<[u32; 2]>,
    /// How it was decided, or that it was postponed.
    tags: Vec<String>,
    xg: Option<[f64; 2]>,
    penalty_xg: Option<[f64; 2]>,
    /// Only a finished match has them, and only once ASA's shots give its score.
    shooting: Option<[Shooting; 2]>,
    /// The same.
    timeline: Option<Timeline>,
    /// Only a finished match has them, and only once ASA has where each pass started.
    passing: Option<[Thirds; 2]>,
    /// The round of a playoff match.
    round: Option<&'static str>,
    /// Where the final is played.
    venue: Option<Venue>,
    /// How tired either team might be, in the regular season.
    rest: Option<String>,
    ranks: Option<Ranks>,
    /// The default model's outlook and factors.
    prediction: Option<Prediction>,
    /// What was a season high or low for either team.
    highs_lows: Vec<String>,
    /// Where it ranks since 2016, if it's near the top of a list in Explore.
    records: Vec<explore::Record>,
    /// Explore's names for the two teams, if both have played a regular season.
    head_to_head: Option<[String; 2]>,
    /// Explore's name for each team that has a result in this regular season.
    in_season: [Option<String>; 2],
    /// The addresses of the teams' pages, if they play this regular season.
    team_pages: [Option<String>; 2],
    /// The matches before and after this one that each team has in the stage.
    around: [Around<'a>; 2],
    /// The image that links to it show.
    card: Card<'a>,
}

#[derive(Serialize, Clone, Copy)]
struct Around<'a> {
    previous: Option<&'a String>,
    next: Option<&'a String>,
}

/// The least xG of a quality chance. Since 2016, 30% of such shots were scored, against
/// 5% of the rest.
const QUALITY_CHANCE: f64 = 0.15;

/// How many shots a team took. Own goals aren't shots, and penalties are.
#[derive(Serialize, Clone, Copy, Default)]
struct Shooting {
    shots: u32,
    quality_chances: u32,
}

impl Shooting {
    fn new<'a>(shots: impl Iterator<Item = &'a Shot>) -> Self {
        shots.fold(Self::default(), |total, shot| Self {
            shots: total.shots + 1,
            quality_chances: total.quality_chances + u32::from(shot.xg >= QUALITY_CHANCE),
        })
    }
}

#[derive(Serialize)]
enum Prediction {
    Regular {
        chances: [f64; 3],
        factors: [Factors; 2],
        team_xg: [TeamXg; 2],
    },
    Playoff {
        odds: PlayoffOdds,
        factors: [Factors; 2],
        team_xg: [TeamXg; 2],
    },
    /// Neutral, home team hosting, and away team hosting.
    Final {
        variants: Box<[(PlayoffOdds, [Factors; 2]); 3]>,
        team_xg: [TeamXg; 2],
    },
}

/// One team's xG totals entering the match, for the factor details.
#[derive(Serialize, Clone, Copy, Default)]
struct TeamXg {
    played: u32,
    with_xg: u32,
    scored: f64,
    allowed: f64,
}

impl From<Totals> for TeamXg {
    fn from(totals: Totals) -> Self {
        Self {
            played: totals.played,
            with_xg: totals.with_xg,
            scored: totals.xg[0],
            allowed: totals.xg[1],
        }
    }
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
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

/// What a match's page needs from every regular season.
pub struct Across<'a> {
    /// The teams with a result in any of them.
    pub played: BTreeSet<&'a String>,
    /// Where matches rank, by ID.
    pub records: BTreeMap<String, Vec<explore::Record>>,
}

/// Plans the page of each match in a stage, and its image.
pub fn pages<'a>(
    stage: &'static Stage,
    phase: Phase,
    record: &'a records::Stage,
    input: &'a Input,
    Across { played, records }: &Across,
) -> Result<Vec<(String, Planned<'a>)>, String> {
    let teams = teams_in(record, &input.teams)?;
    let slugs = explore_paths::slugs(&teams);
    let (regular_stage, regular) = match stage.kind {
        Kind::Playoffs => input
            .regular_season(stage.season)
            .map(|(stage, record)| (*stage, record))
            .ok_or("the regular season hasn't been loaded")?,
        _ => (stage, record),
    };
    let rounds = bracket::rounds(stage, record, input);
    let menu = Menu::new(input, stage.season, Section::Matches).below();
    let ranked_teams = teams_in(regular, &input.teams)?;
    let team_pages = stage::team_pages(regular_stage, &ranked_teams);
    let mut stage_totals = StageTotals::new(stage, regular, record);
    let in_season = with_results(regular);
    let mut so_far = vec![(regular_stage, regular)];
    so_far.extend((stage.kind == Kind::Playoffs).then_some((stage, record)));
    let so_far = SoFar::new(&so_far, input);
    let in_order = in_order(record);
    let scores = scores(record);
    let latest = postponed::latest_result(record);
    let has_last_season = input.regular_seasons_before(stage.season).next().is_some();
    let season = Season::new(regular_stage, regular, input)?;
    let playoffs = (stage.kind == Kind::Playoffs).then(|| season.playoffs(Model::DEFAULT));
    let mut regular_models = BTreeMap::new();
    let shots = input.shots(stage);
    let passing = input.passing(stage);
    let rest_schedule = (stage.kind == Kind::RegularSeason)
        .then(|| rest_kickoffs(&record.matches, latest))
        .flatten();
    let mut ordered: Vec<&Match> = record.matches.iter().collect();
    ordered.sort_by_key(|m| m.kickoff);
    let mut pages = Vec::new();
    for m in ordered {
        let Some(path) = stage::match_path(stage, &m.id) else {
            continue;
        };
        let xg = m.xg.as_ref();
        let shots = shots.and_then(|shots| shots.get(&m.id));
        let round = rounds.get(&m.id).copied();
        let is_final = round.is_some_and(|(_, is_final)| is_final);
        let venue = is_final.then(|| venue(m, regular));
        let (ranks, team_xg) = stage_totals.ranks_and_xg(m, &ranked_teams);
        let prediction = predict(
            m,
            is_final,
            team_xg,
            playoffs.as_ref(),
            &season,
            &mut regular_models,
        );
        let day = input.zones.day(m);
        let names = [&m.home, &m.away].map(|id| teams[id].name.as_str());
        let card = card(stage, m, round.map(|(label, _)| label), day, names);
        pages.push(card.clone().plan(&path));
        let facts = Facts {
            stage,
            phase,
            menu: menu.clone(),
            id: &m.id,
            kickoff: m.kickoff,
            day,
            has_twin: scores[&title_score(m)] > 1,
            has_last_season,
            teams: [&m.home, &m.away].map(|id| (id, teams[id])),
            score: score(m),
            shootout: m.shootout,
            tags: tags(m, latest),
            xg: xg.map(|xg| xg.all),
            penalty_xg: xg
                .and_then(|xg| xg.penalty.as_ref())
                .map(|Penalty { xg, .. }| *xg),
            shooting: shots.and_then(|shots| shooting(m, shots)),
            timeline: shots
                .filter(|_| is_result(m))
                .and_then(|shots| Timeline::new(m, shots)),
            passing: passing
                .filter(|_| is_result(m))
                .and_then(|passing| passing.get(&m.id)?.thirds(m)),
            round: round.map(|(label, _)| label),
            venue,
            rest: rest_schedule
                .as_ref()
                .and_then(|kickoffs| rest_from(m, kickoffs, latest, &teams)),
            ranks,
            prediction,
            highs_lows: so_far.highs_lows(m, names, is_final),
            records: records.get(&m.id).cloned().unwrap_or_default(),
            head_to_head: (played.contains(&m.home) && played.contains(&m.away))
                .then(|| [slugs[&m.home].clone(), slugs[&m.away].clone()]),
            in_season: [&m.home, &m.away]
                .map(|team| in_season.contains(team).then(|| slugs[team].clone())),
            team_pages: [&m.home, &m.away].map(|team| team_pages.get(team).cloned()),
            around: [&m.home, &m.away].map(|team| around(m, &in_order[team])),
            card,
        };
        pages.push((path, Planned::new(facts, draw)));
    }
    Ok(pages)
}

/// Where the final is played.
fn venue(m: &Match, regular: &records::Stage) -> Venue {
    let host = bracket::host(&regular.matches, m.stadium.as_ref(), [&m.home, &m.away]);
    host.map_or(Venue::Neutral, |host| {
        Venue::Stadium(usize::from(host == &m.away))
    })
}

/// Only a finished match has one.
fn score(m: &Match) -> Option<[u32; 2]> {
    m.score.filter(|_| m.status == Status::FullTime)
}

/// The teams of a match, home first, and its score.
type TitleScore<'a> = (&'a String, &'a String, Option<[u32; 2]>);

/// What a match's title says, besides when it was.
fn title_score(m: &Match) -> TitleScore<'_> {
    (&m.home, &m.away, score(m))
}

/// How many matches of a stage have each score at each home.
fn scores(record: &records::Stage) -> BTreeMap<TitleScore<'_>, usize> {
    let mut scores = BTreeMap::new();
    for m in &record.matches {
        *scores.entry(title_score(m)).or_default() += 1;
    }
    scores
}

/// What the card says under the score. `latest` is the kickoff of the stage's latest result.
fn tags(m: &Match, latest: Option<Timestamp>) -> Vec<String> {
    let is_postponed = m.status == Status::PreMatch && postponed::is_postponed(m.kickoff, latest);
    let tags = [
        (m.extra_time == Some(true)).then(|| stage::AFTER_EXTRA_TIME.into()),
        m.shootout.map(stage::shootout_text),
        is_postponed.then(|| match_list::POSTPONED_TAG.into()),
    ];
    tags.into_iter().flatten().collect()
}

/// The image that links to a match's page show.
fn card<'a>(
    stage: &'a Stage,
    m: &Match,
    round: Option<&'static str>,
    day: Date,
    names: [&'a str; 2],
) -> Card<'a> {
    Card::of_match(&MatchFacts {
        stage,
        round,
        day,
        names,
        score: score(m),
        shootout: m.shootout,
        extra_time: m.extra_time == Some(true),
        abandoned: m.status == Status::Abandoned,
        xg: m.xg.as_ref().map(|xg| xg.all),
    })
}

/// The teams that have a result.
fn with_results(record: &records::Stage) -> BTreeSet<&String> {
    let results = record.matches.iter().filter(|m| is_result(m));
    results.flat_map(|m| [&m.home, &m.away]).collect()
}

/// Each team's matches, in order of kickoff.
fn in_order(record: &records::Stage) -> BTreeMap<&String, Vec<&Match>> {
    let mut in_order: BTreeMap<&String, Vec<&Match>> = BTreeMap::new();
    for m in &record.matches {
        for team in [&m.home, &m.away] {
            in_order.entry(team).or_default().push(m);
        }
    }
    for matches in in_order.values_mut() {
        matches.sort_by_key(|m| (m.kickoff, &m.id));
    }
    in_order
}

/// A season's matches, and their passes, for what was a high or low in one.
struct SoFar<'a> {
    season: &'static str,
    /// The regular season's, and then the stage's if that is the Playoffs.
    matches: Vec<BTreeMap<&'a String, Vec<&'a Match>>>,
    passing: Vec<&'a Passing>,
}

impl<'a> SoFar<'a> {
    fn new(stages: &[(&'static Stage, &'a records::Stage)], input: &'a Input) -> Self {
        let passing = stages.iter().filter_map(|(stage, _)| input.passing(stage));
        Self {
            season: stages[0].0.season,
            matches: stages.iter().map(|(_, record)| in_order(record)).collect(),
            passing: passing.collect(),
        }
    }

    /// Nothing for a match that isn't finished.
    fn highs_lows(&self, m: &Match, names: [&str; 2], is_last: bool) -> Vec<String> {
        if !is_result(m) {
            return Vec::new();
        }
        let [home, away] = [&m.home, &m.away].map(|team| {
            let matches = self.matches.iter().filter_map(|stage| stage.get(team));
            let earlier = matches
                .flatten()
                .filter(|other| is_result(other) && other.kickoff < m.kickoff);
            earlier.copied().collect::<Vec<_>>()
        });
        highs_lows::lines(
            m,
            [&home, &away],
            &self.passing,
            names,
            self.season,
            is_last,
        )
    }
}

/// Each team's shots in a finished match. None if they no longer fit the match.
fn shooting(m: &Match, shots: &MatchShots) -> Option<[Shooting; 2]> {
    if !is_result(m) {
        return None;
    }
    shots.goals(m)?;
    let of = |team: &String| Shooting::new(shots.shots.iter().filter(|shot| shot.team == *team));
    Some([of(&m.home), of(&m.away)])
}

/// The matches on either side of one, out of a team's in order.
fn around<'a>(m: &Match, matches: &[&'a Match]) -> Around<'a> {
    let at = matches.iter().position(|other| other.id == m.id);
    let id = |at: Option<usize>| Some(&matches.get(at?)?.id);
    Around {
        previous: id(at.and_then(|at| at.checked_sub(1))),
        next: id(at.map(|at| at + 1)),
    }
}

fn is_result(m: &Match) -> bool {
    m.status == Status::FullTime && m.score.is_some()
}

fn predict<'s, 'a>(
    m: &Match,
    is_final: bool,
    team_xg: [TeamXg; 2],
    playoffs: Option<&forecasts::Playoffs<'s, 'a>>,
    season: &'s Season<'a>,
    regular_models: &mut BTreeMap<Option<Timestamp>, forecasts::MatchModel<'s, 'a>>,
) -> Option<Prediction> {
    if let Some(playoffs) = playoffs {
        if is_final {
            let neutral = playoffs.outlook(&m.home, &m.away, true)?;
            let home = playoffs.outlook(&m.home, &m.away, false)?;
            let (odds, [away, home_f]) = playoffs.outlook(&m.away, &m.home, false)?;
            return Some(Prediction::Final {
                variants: Box::new([neutral, home, (odds.reversed(), [home_f, away])]),
                team_xg,
            });
        }
        let (odds, factors) = playoffs.outlook(&m.home, &m.away, false)?;
        return Some(Prediction::Playoff {
            odds,
            factors,
            team_xg,
        });
    }
    let cutoff = is_result(m).then_some(m.kickoff);
    let model = regular_models
        .entry(cutoff)
        .or_insert_with(|| season.fitted_before(Model::DEFAULT, cutoff));
    let (chances, factors) = model.outlook(m)?;
    Some(Prediction::Regular {
        chances,
        factors,
        team_xg,
    })
}

/// A team's results, as far as they count toward the ranks and factor details.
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

enum StageTotals<'a> {
    Playoffs(BTreeMap<&'a String, Totals>),
    Regular(BeforeKickoff<'a>),
}

impl<'a> StageTotals<'a> {
    fn new(stage: &Stage, regular: &'a records::Stage, record: &'a records::Stage) -> Self {
        if stage.kind == Kind::Playoffs {
            Self::Playoffs(totals(
                regular.matches.iter().filter(|other| is_result(other)),
            ))
        } else {
            Self::Regular(BeforeKickoff::new(&record.matches))
        }
    }

    fn ranks_and_xg(
        &mut self,
        m: &Match,
        ranked_teams: &BTreeMap<&String, &Team>,
    ) -> (Option<Ranks>, [TeamXg; 2]) {
        match self {
            Self::Playoffs(totals) => {
                let scope = |teams| format!("Regular season, among {teams} teams");
                (ranks(m, ranked_teams, totals, scope), team_xg(m, totals))
            }
            Self::Regular(before) => {
                let totals = before.for_match(m);
                let scope = |teams| format!("Before kickoff, among {teams} teams");
                (ranks(m, ranked_teams, totals, scope), team_xg(m, totals))
            }
        }
    }
}

struct BeforeKickoff<'a> {
    results: Vec<&'a Match>,
    totals: BTreeMap<&'a String, Totals>,
    all: BTreeMap<&'a String, Totals>,
    cursor: usize,
}

impl<'a> BeforeKickoff<'a> {
    fn new(matches: &'a [Match]) -> Self {
        let mut results: Vec<_> = matches.iter().filter(|m| is_result(m)).collect();
        // In order of kickoff, because adding xG in another order can change the last digit.
        results.sort_by(|a, b| (a.kickoff, &a.id).cmp(&(b.kickoff, &b.id)));
        let mut all = BTreeMap::new();
        for result in &results {
            add_total(&mut all, result);
        }
        Self {
            results,
            totals: BTreeMap::new(),
            all,
            cursor: 0,
        }
    }

    fn for_match(&mut self, target: &Match) -> &BTreeMap<&'a String, Totals> {
        if !is_result(target) {
            return &self.all;
        }
        while self.cursor < self.results.len() && self.results[self.cursor].kickoff < target.kickoff
        {
            add_total(&mut self.totals, self.results[self.cursor]);
            self.cursor += 1;
        }
        &self.totals
    }
}

fn add_total<'a>(totals: &mut BTreeMap<&'a String, Totals>, result: &'a Match) {
    let Some(goals) = result.score else { return };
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

fn totals<'a>(results: impl Iterator<Item = &'a Match>) -> BTreeMap<&'a String, Totals> {
    // In order of kickoff, because adding xG in another order can change the last digit.
    let mut results: Vec<_> = results.collect();
    results.sort_by(|a, b| (a.kickoff, &a.id).cmp(&(b.kickoff, &b.id)));
    let mut totals: BTreeMap<&String, Totals> = BTreeMap::new();
    for result in results {
        add_total(&mut totals, result);
    }
    totals
}

fn team_xg(m: &Match, totals: &BTreeMap<&String, Totals>) -> [TeamXg; 2] {
    [&m.home, &m.away].map(|id| totals.get(id).copied().unwrap_or_default().into())
}

/// The ranks of the two teams in a match, among the teams with a result, in the
/// ways Explore's Rankings rank them. None until both have a result.
fn ranks(
    m: &Match,
    teams: &BTreeMap<&String, &Team>,
    totals: &BTreeMap<&String, Totals>,
    scope: impl Fn(usize) -> String,
) -> Option<Ranks> {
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

const DAY: i64 = 24 * 60 * 60;

fn counts_for_rest(m: &Match, latest: Option<Timestamp>) -> bool {
    m.status != Status::Abandoned
        && !(m.status == Status::PreMatch && postponed::is_postponed(m.kickoff, latest))
}

fn rest_kickoffs(
    matches: &[Match],
    latest: Option<Timestamp>,
) -> Option<BTreeMap<&String, Vec<Timestamp>>> {
    let mut kickoffs: BTreeMap<&String, Vec<Timestamp>> = BTreeMap::new();
    for m in matches.iter().filter(|m| counts_for_rest(m, latest)) {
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
    Some(kickoffs)
}

/// Says which team comes into a match short of rest, or with its third match in nine
/// days. None if neither does, or if any team has two matches at once, which is a
/// mistake in the schedule.
#[cfg(test)]
fn rest(target: &Match, matches: &[Match], teams: &BTreeMap<&String, &Team>) -> Option<String> {
    let latest = matches
        .iter()
        .filter(|m| m.status == Status::FullTime)
        .map(|m| m.kickoff)
        .max();
    let kickoffs = rest_kickoffs(matches, latest)?;
    rest_from(target, &kickoffs, latest, teams)
}

fn rest_from(
    target: &Match,
    kickoffs: &BTreeMap<&String, Vec<Timestamp>>,
    latest: Option<Timestamp>,
    teams: &BTreeMap<&String, &Team>,
) -> Option<String> {
    if !counts_for_rest(target, latest) {
        return None;
    }
    let describe = |team: &String| {
        let times = &kickoffs[team];
        let count = times.partition_point(|&time| time < target.kickoff);
        let since = |back: usize| {
            let time = count.checked_sub(back).map(|at| times[at])?;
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
    let layout = Layout::new(&address, title, description, facts.menu.clone())
        .with_stage(stage.key(), facts.phase)
        .with_image(facts.card.link(&address));
    let kickoff = facts.kickoff.to_zoned_datetime(TimeZone::UTC);
    let head_to_head = facts
        .head_to_head
        .as_ref()
        .map(|[home, away]| format!("/explore/head-to-head/{home}/{away}"));
    let venue = facts.venue.map(|venue| match venue {
        Venue::Stadium(side) => format!("At {}'s stadium", [&home.name, &away.name][side]),
        Venue::Neutral => "Neutral venue".into(),
    });
    let completed = facts.score.is_some();
    let codes = [home.code.as_str(), away.code.as_str()];
    let (venue_control, variants, body) = match &facts.prediction {
        Some(Prediction::Final { variants, team_xg }) => {
            let (control, drawn) = final_variants(facts, codes, variants, *team_xg, completed);
            (Some(control), drawn, None)
        }
        Some(Prediction::Playoff {
            odds,
            factors,
            team_xg,
        }) => {
            let heading = outlook_label(completed, None);
            let body = playoff_body(
                facts, codes, *odds, *factors, *team_xg, false, false, heading,
            );
            (None, Vec::new(), Some(body))
        }
        Some(Prediction::Regular {
            chances,
            factors,
            team_xg,
        }) => {
            let heading = outlook_label(completed, None);
            let body = regular_body(facts, codes, *chances, *factors, *team_xg, heading);
            (None, Vec::new(), Some(body))
        }
        None => (
            None,
            Vec::new(),
            Some(Body {
                statistics: statistics(facts),
                predicted: Vec::new(),
                outlook: None,
                sides: Vec::new(),
            }),
        ),
    };
    let timeline = facts.timeline.as_ref().map(|timeline| {
        let names = [home.name.as_str(), away.name.as_str()];
        timeline.view(names, facts.xg, facts.shootout, before_kickoff(facts))
    });
    let forecast = (stage.kind == Kind::RegularSeason && facts.phase != Phase::Over)
        .then_some(stage::FORECAST);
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
        team_pages: &facts.team_pages,
        has_last_season: facts.has_last_season,
        score: facts.score.map(|[home, away]| format!("{home}–{away}")),
        has_shots: facts.shooting.is_some(),
        tags: &facts.tags,
        ranks: facts.ranks.as_ref(),
        links: [0, 1].map(|side| team_links(facts, side)),
        head_to_head,
        playoff: stage.kind == Kind::Playoffs,
        forecast,
        model: forecasts::DEFAULT_NAME,
        venue_control,
        variants,
        body,
        timeline,
        passing: facts.passing.and_then(passing_view),
        highs_lows: &facts.highs_lows,
        records: &facts.records,
        goals_added: completed.then(|| goals_added(stage, facts.id)),
    };
    page.render().map_err(|error| error.to_string())
}

/// A match's page on goalsadded.com, which has ASA's IDs too. Without the league, it looks
/// for the match in MLS.
fn goals_added(stage: &Stage, id: &str) -> String {
    let season = stage.season;
    format!("https://goalsadded.com/matches/{id}?league=nwsl&season={season}")
}

/// None if nobody tried a pass from a final third, which never happens in a whole match.
fn passing_view(sides: [Thirds; 2]) -> Option<PassingView> {
    let all: [Passes; 2] = sides.map(|thirds| thirds.into_iter().sum());
    let share = |label, [home, away]: [Passes; 2]| {
        let whole = home.tried + away.tried;
        Some(Share {
            label,
            sides: [
                percentage(home.tried, whole)?,
                percentage(away.tried, whole)?,
            ]
            .map(|share| Chance {
                text: format!("{share:.1}%"),
                share: share.to_string(),
            }),
        })
    };
    let row = |label, passes: [Passes; 2]| PassRow {
        label,
        tried: passes.map(|passes| passes.tried),
        completed: passes.map(|passes| {
            let share = percentage(passes.completed, passes.tried);
            share.map_or("—".into(), |share| format!("{share:.1}%"))
        }),
    };
    let from = |third: usize| sides.map(|thirds| thirds[third]);
    Some(PassingView {
        shares: [
            share("All passes", all)?,
            share("From the final third", from(2))?,
        ],
        rows: [
            row("All passes", all),
            row("Own third", from(0)),
            row("Middle third", from(1)),
            row("Final third", from(2)),
        ],
    })
}

fn team_links(facts: &Facts, side: usize) -> TeamLinks {
    let stage = facts.stage;
    let address = |id: &String| stage::match_path(stage, id);
    let Around { previous, next } = facts.around[side];
    // Naming the season keeps the link right once another one is the default.
    let season = |team: &String| format!("/explore/match-by-match/{team}#season={}", stage.season);
    TeamLinks {
        side,
        previous: previous.and_then(address),
        next: next.and_then(address),
        season: facts.in_season[side].as_ref().map(season),
    }
}

/// What the default model gave a match, at the venue where it was played.
fn before_kickoff(facts: &Facts) -> Option<timeline::Kickoff> {
    let playoff = |odds: &PlayoffOdds, factors: &[Factors; 2]| timeline::Kickoff {
        expected: [factors[0].expected, factors[1].expected],
        chances: odds.outcomes,
        advance: Some(odds.advance[0]),
    };
    Some(match facts.prediction.as_ref()? {
        Prediction::Regular {
            chances, factors, ..
        } => timeline::Kickoff {
            expected: [factors[0].expected, factors[1].expected],
            chances: *chances,
            advance: None,
        },
        Prediction::Playoff { odds, factors, .. } => playoff(odds, factors),
        Prediction::Final { variants, .. } => {
            let (odds, factors) = &variants[match facts.venue {
                Some(Venue::Stadium(side)) => 1 + side,
                _ => 0,
            }];
            playoff(odds, factors)
        }
    })
}

fn final_variants(
    facts: &Facts,
    codes: [&str; 2],
    variants: &[(PlayoffOdds, [Factors; 2]); 3],
    team_xg: [TeamXg; 2],
    completed: bool,
) -> ([VenueOption; 3], Vec<Variant>) {
    let actual = facts.venue.unwrap_or(Venue::Neutral);
    let choices = [
        (Venue::Neutral, "neutral", "Neutral".to_owned()),
        (Venue::Stadium(0), "home", format!("{} home", codes[0])),
        (Venue::Stadium(1), "away", format!("{} home", codes[1])),
    ];
    let control = std::array::from_fn(|at| {
        let (choice, value, mut label) = choices[at].clone();
        let selected = choice == actual;
        if selected {
            label.push_str(" (actual)");
        }
        VenueOption {
            value,
            label,
            selected,
        }
    });
    let drawn = choices
        .iter()
        .zip(variants)
        .map(|((choice, value, label), (odds, factors))| {
            let selected = *choice == actual;
            let what_if = (!selected).then(|| {
                if *choice == Venue::Neutral {
                    "neutral".to_owned()
                } else {
                    label.clone()
                }
            });
            let heading = outlook_label(completed, what_if.as_deref());
            let neutral = *choice == Venue::Neutral;
            let flipped = *choice == Venue::Stadium(1);
            Variant {
                value,
                selected,
                body: playoff_body(
                    facts, codes, *odds, *factors, team_xg, neutral, flipped, heading,
                ),
            }
        })
        .collect();
    (control, drawn)
}

fn outlook_label(completed: bool, what_if: Option<&str>) -> String {
    match (completed, what_if) {
        (_, Some(what_if)) => format!("If {what_if}"),
        // Its section is called "Before kickoff".
        (true, None) => String::new(),
        (false, None) => "Match outlook".into(),
    }
}

fn regular_body(
    facts: &Facts,
    codes: [&str; 2],
    chances: [f64; 3],
    factors: [Factors; 2],
    team_xg: [TeamXg; 2],
    label: String,
) -> Body {
    let outcomes = chances.map(|chance| Chance {
        text: percent(chance),
        share: chance.to_string(),
    });
    let sides = [0, 1]
        .into_iter()
        .map(|side| {
            side_view(
                side,
                codes,
                side == 0,
                factors[side],
                false,
                team_xg,
                facts.rest.as_deref(),
            )
        })
        .collect();
    let (statistics, predicted) = with_predicted(facts, factors, None);
    Body {
        statistics,
        predicted,
        outlook: Some(OutlookView {
            playoff: false,
            label,
            outcomes,
            advance: None,
        }),
        sides,
    }
}

#[expect(clippy::too_many_arguments, reason = "one venue variant's inputs")]
fn playoff_body(
    facts: &Facts,
    codes: [&str; 2],
    odds: PlayoffOdds,
    factors: [Factors; 2],
    team_xg: [TeamXg; 2],
    neutral: bool,
    flipped: bool,
    label: String,
) -> Body {
    let is_final = matches!(facts.prediction, Some(Prediction::Final { .. }));
    let Odds {
        outcomes, advance, ..
    } = Odds::new(odds, is_final);
    let sides = [0, 1]
        .into_iter()
        .map(|side| {
            let is_home = if flipped { side == 1 } else { side == 0 };
            side_view(side, codes, is_home, factors[side], neutral, team_xg, None)
        })
        .collect();
    let (statistics, predicted) = with_predicted(facts, factors, Some(&advance));
    Body {
        statistics,
        predicted,
        outlook: Some(OutlookView {
            playoff: true,
            label,
            outcomes,
            advance: Some(advance),
        }),
        sides,
    }
}

fn side_view(
    side: usize,
    codes: [&str; 2],
    is_home: bool,
    factors: Factors,
    neutral: bool,
    team_xg: [TeamXg; 2],
    rest: Option<&str>,
) -> SideView {
    let (venue_label, venue_detail) = if neutral {
        ("League neutral rate", "Average of the home and away rates")
    } else if is_home {
        ("League home rate", "League xG per match at home")
    } else {
        ("League away rate", "League xG per match away from home")
    };
    let xg_detail = |xg: f64, team: TeamXg, noun: &str| {
        if team.played == 0 {
            "No matches yet".into()
        } else if team.with_xg == 0 {
            "No xG yet".into()
        } else {
            format!("{noun} {:.2} per match", xg / f64::from(team.with_xg))
        }
    };
    let own = team_xg[side];
    let opponent = team_xg[1 - side];
    let mut rows = vec![
        FactorRow {
            label: venue_label.into(),
            detail: Some(venue_detail.into()),
            value: format!("{:.2}", factors.venue),
        },
        FactorRow {
            label: format!("× {} attack", codes[side]),
            detail: Some(xg_detail(own.scored, own, "xG")),
            value: format!("{:.2}", factors.attack),
        },
        FactorRow {
            label: format!("× {} defense", codes[1 - side]),
            detail: Some(xg_detail(opponent.allowed, opponent, "xG allowed")),
            value: format!("{:.2}", factors.defense),
        },
    ];
    // Equal load cancels exactly, leaving nothing to show.
    if factors.load.to_bits() != 1.0_f64.to_bits() {
        rows.push(FactorRow {
            label: "× Rest".into(),
            detail: rest.filter(|text| !text.is_empty()).map(str::to_owned),
            value: format!("{:.2}", factors.load),
        });
    }
    if factors.clamped {
        rows.push(FactorRow {
            label: "Rate bound".into(),
            detail: Some("Limited to 0.20–4.50 goals".into()),
            value: format!("{:.2}", factors.expected),
        });
    }
    SideView {
        side,
        predicted: format!("{:.2}", factors.expected),
        rows,
    }
}

/// The lines of the card, and those of what was predicted for a match that is over.
fn with_predicted(
    facts: &Facts,
    factors: [Factors; 2],
    advance: Option<&[String; 2]>,
) -> (Vec<Statistic>, Vec<Statistic>) {
    let mut lines = statistics(facts);
    let goals = |label| statistic(label, None, factors.map(|factors| factors.expected));
    if facts.score.is_none() {
        lines.push(goals("Predicted"));
        return (lines, Vec::new());
    }
    let advance = advance.map(|[home, away]| Statistic {
        label: if matches!(facts.prediction, Some(Prediction::Final { .. })) {
            "Chance to win the title"
        } else {
            "Chance to advance"
        },
        title: None,
        home: home.clone(),
        away: away.clone(),
    });
    let predicted = [goals("Predicted goals")].into_iter().chain(advance);
    (lines, predicted.collect())
}

fn statistic(
    label: &'static str,
    title: Option<&'static str>,
    [home, away]: [f64; 2],
) -> Statistic {
    Statistic {
        label,
        title,
        home: format!("{home:.2}"),
        away: format!("{away:.2}"),
    }
}

/// The xG and shots under the score.
fn statistics(facts: &Facts) -> Vec<Statistic> {
    let mut lines = Vec::new();
    if let (Some(_), Some(all)) = (facts.score, facts.xg) {
        lines.push(statistic("xG", None, all));
        if let Some(penalty) = facts.penalty_xg.filter(|xg| xg.iter().any(|xg| *xg > 0.0)) {
            let rest = [0, 1].map(|side| (all[side] - penalty[side]).max(0.0));
            lines.push(statistic("npxG", Some("Non-penalty expected goals"), rest));
        }
    }
    if let Some(shooting) = facts.shooting {
        let count = |label, [home, away]: [u32; 2]| Statistic {
            label,
            title: None,
            home: home.to_string(),
            away: away.to_string(),
        };
        lines.push(count("Shots", shooting.map(|side| side.shots)));
        if let Some(xg) = facts.xg {
            // The match's xG and not the shots' own, which add up to more when several
            // come close together.
            let [home, away] = [0, 1].map(|side| match shooting[side].shots {
                0 => "—".to_owned(),
                shots => decimal(xg[side] / f64::from(shots)),
            });
            lines.push(Statistic {
                label: "xG per shot",
                title: None,
                home,
                away,
            });
        }
        let chances = shooting.map(|side| side.quality_chances);
        lines.push(count("Quality chances", chances));
    }
    lines
}

/// The title and description.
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
    let day = facts.day.strftime("%b %-d");
    let date = facts.day.strftime("%b %-d, %Y");
    let Some(score) = facts.score else {
        let title = format!("{home} vs {away}, {date}");
        let summary = if facts.prediction.is_some() {
            "how the teams compare and the match outlook"
        } else {
            "how the teams compare"
        };
        let description = format!("{home} vs {away} in {noun} on {day}: {summary}.");
        return (title, description);
    };
    let [home_goals, away_goals] = score;
    let when = if facts.has_twin {
        date.to_string()
    } else {
        competition
    };
    let title = format!("{home} {home_goals}–{away_goals} {away}, {when}");
    let winner = stage::winner(score, facts.shootout);
    // Only a final can be anywhere but at the home team's.
    let at_home = facts.venue.is_none_or(|venue| venue == Venue::Stadium(0));
    let result = result([home, away], score, winner, at_home);
    let xg = match facts.xg {
        Some([home, away]) if winner == Some(1) => format!(" (xG {away:.2}–{home:.2})"),
        Some([home, away]) => format!(" (xG {home:.2}–{away:.2})"),
        None => String::new(),
    };
    (title, format!("{result} in {noun} on {day}{xg}."))
}

/// Who won, and how. `at_home` is whether the home team really was at home.
fn result(
    [home, away]: [&str; 2],
    [home_goals, away_goals]: [u32; 2],
    winner: Option<usize>,
    at_home: bool,
) -> String {
    match winner {
        _ if home_goals == away_goals => match winner {
            Some(0) => {
                format!("{home} beat {away} on penalties after a {home_goals}–{away_goals} draw")
            }
            Some(_) => {
                format!("{away} beat {home} on penalties after a {home_goals}–{away_goals} draw")
            }
            None => format!("{home} and {away} drew {home_goals}–{away_goals}"),
        },
        Some(1) if at_home => format!("{away} won {away_goals}–{home_goals} at {home}"),
        Some(1) => format!("{away} beat {home} {away_goals}–{home_goals}"),
        _ => format!("{home} beat {away} {home_goals}–{away_goals}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_away_team_wins_at_the_home_team_only_if_that_is_where_it_was() {
        let won = |at_home| result(["Home", "Away"], [1, 2], Some(1), at_home);
        assert_eq!(won(true), "Away won 2–1 at Home");
        assert_eq!(won(false), "Away beat Home 2–1");
    }

    #[test]
    fn rest_ignores_postponed_matches() {
        let fixture = |id: &str, day: i64, home: &str, away: &str, status: Status| Match {
            status,
            score: (status == Status::FullTime).then_some([1, 0]),
            ..Match::scheduled(
                id,
                Timestamp::from_second(day * DAY).expect("valid day"),
                [home, away],
            )
        };
        let team = |code: &str| Team {
            name: code.into(),
            short_name: code.into(),
            code: code.into(),
        };
        let (a_id, b_id, c_id) = ("a".to_string(), "b".to_string(), "c".to_string());
        let (a, b, c) = (team("AAA"), team("BBB"), team("CCC"));
        let teams = BTreeMap::from([(&a_id, &a), (&b_id, &b), (&c_id, &c)]);
        // Postponed match on day 1, next match on day 4 (would look like 3 days' rest
        // if the postponed match counted), and a latest result on day 10 so day 1 is postponed.
        let postponed = fixture("p", 1, "a", "b", Status::PreMatch);
        let next = fixture("n", 4, "a", "c", Status::FullTime);
        let later = fixture("l", 10, "b", "c", Status::FullTime);
        let matches = [postponed, next, later];
        assert_eq!(rest(&matches[0], &matches, &teams), None);
        assert_eq!(rest(&matches[1], &matches, &teams), None);
    }
}
