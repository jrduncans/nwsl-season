//! Made-up seasons for the browser tests, as records. Each scenario is a site with
//! what some tests need, such as a season with matches left.
//!
//! Past seasons keep who really played whom, because the site needs every match of a
//! finished one. Their scores and xG repeat a pattern, except in `thresholds`.
//! The browser tests make the same current seasons, to work out what pages should say
//! (`e2e/support/standings.ts`).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use jiff::{SignedDuration, Timestamp};
use nwsl_publisher::catalog::{Catalog, Kind, STAGES};
use nwsl_publisher::records::{
    Checks, Folder, Match, MatchPassing, MatchShots, Passes, Passing, Penalty, Shot, Shots,
    Stage as Record, StageChecks, Status, Team, Teams, Xg,
};
use serde::Deserialize;

/// The season in progress.
const CURRENT: &str = "2026";

const ANGEL_CITY: &str = "kRQa8JOqKZ";
const BAY: &str = "315VnJ759x";
const HOUSTON: &str = "4JMAk47qKg";
const PORTLAND: &str = "Pk5LeeNqOW";
const WASHINGTON: &str = "aDQ0lzvQEv";

/// In seconds.
const DAY: i64 = 24 * 60 * 60;

/// What the IDs of the numbered teams start with. The rest is a number.
const NUMBERED: &str = "team-";

/// The current season's teams, with the names that most scenarios use.
const TEAMS: [(&str, &str); 16] = [
    (ANGEL_CITY, "Angel City FC"),
    (BAY, "Bay FC"),
    ("odMX2OJqYL", "Boston Legacy FC"),
    ("KPqjw8PQ6v", "Chicago Stars FC"),
    ("2lqRn34qr0", "Denver Summit FC"),
    ("raMyrr25d2", "Gotham FC"),
    (HOUSTON, "Houston Dash"),
    ("4wM4rZdqjB", "Kansas City Current"),
    ("zeQZeazqKw", "North Carolina Courage"),
    ("XVqKeVKM01", "Orlando Pride"),
    (PORTLAND, "Portland Thorns FC"),
    ("eV5DR6YQKn", "Racing Louisville FC"),
    ("7VqG1lYMvW", "San Diego Wave FC"),
    ("7vQ7BBzqD1", "Seattle Reign FC"),
    ("eV5D2w9QKn", "Utah Royals FC"),
    (WASHINGTON, "Washington Spirit"),
];

const STADIUMS: [&str; 16] = [
    "7vQ7xbOMD1",
    "Vj58W84M8n",
    "2lqRXGLMr0",
    "KXMe8lXQ64",
    "p6qb18650G",
    "NWMW84L5lz",
    "0x5g6ojM7O",
    "xW5p3L0Mg1",
    "gpMOrLOQzy",
    "vzqoJrj5ap",
    "p6qbX06M0G",
    "BLMvra8Mxe",
    "Oa5wKXY514",
    "9Yqda07QvJ",
    "e7MzlRjqr0",
    "xW5pwORMg1",
];

/// Real results, for who played whom.
#[derive(Deserialize)]
struct Recorded {
    /// Each team's ID and name.
    teams: Vec<(String, String)>,
    /// The home and away teams' positions in `teams`, then their goals.
    seasons: BTreeMap<String, Vec<(usize, usize, u32, u32)>>,
}

/// A playoff match: its ID, teams, kickoff, goals, and penalty shootout.
type Playoff = (
    String,
    String,
    String,
    String,
    u32,
    u32,
    Option<u32>,
    Option<u32>,
);

fn recorded() -> Recorded {
    let results = include_str!("../../tests/testdata/recorded/results.json");
    serde_json::from_str(results).unwrap()
}

fn recorded_playoffs() -> BTreeMap<String, Vec<Playoff>> {
    let playoffs = include_str!("../../tests/testdata/recorded/playoffs.json");
    serde_json::from_str(playoffs).unwrap()
}

/// Matches by their stage's key.
type Matches = BTreeMap<String, Vec<Match>>;

/// Saves a scenario's records, and returns the seasons that its site has. ASA was last
/// asked about them today, which is also what the kickoffs of a season with numbered
/// teams go by.
pub fn save(name: &str, folder: &Folder, today: Timestamp) -> Result<Catalog, String> {
    let mut names: BTreeMap<_, _> = recorded().teams.into_iter().collect();
    // Two scenarios keep the names of the time.
    if !matches!(name, "single" | "thresholds") {
        names.extend(TEAMS.map(|(id, name)| (id.into(), name.into())));
    }
    let mut stages = match name {
        // The current season's schedule isn't out.
        "empty" => Matches::new(),
        "single" => single(),
        "teams" => with_teams(Pattern::Teams, &["2025"]),
        "teams-meeting-without-xg" => meeting_without_xg(),
        "no-xg" => with_teams(Pattern::NoXg, &["2025"]),
        "season-trend" => season_trend(),
        "season-trend-no-xg" => changed(season_trend(), |m| m.xg = None),
        "season-trend-no-xpoints" => no_xpoints(),
        "team-history" => team_history(),
        "team-history-no-penalty-split" => changed(team_history(), |m| {
            if let Some(xg) = &mut m.xg {
                xg.penalty = None;
            }
        }),
        "team-history-portland-hosts" => changed(team_history(), |m| {
            if m.home == WASHINGTON && m.away == PORTLAND {
                switch_sides(m);
            }
        }),
        "team-history-first-meeting" => first_meeting(),
        "team-history-one-season" => {
            let mut stages = team_history();
            stages.retain(|stage, _| *stage == regular_season("2025"));
            stages
        }
        "team-history-early" => early(),
        "overview" => overview(),
        "thresholds" => thresholds(),
        "preseason" => preseason(today),
        "half-season" => half_season(today),
        "half-season-postponed" => half_season_postponed(today),
        "late-season" => late_season(today),
        "late-season-won" => late_season_won(today),
        "late-season-half-xg" => late_season_half_xg(today),
        "late-season-needs" => late_season_needs(today),
        _ => match name.strip_prefix("playoffs-").and_then(playoffs_at) {
            Some(playoffs) => finished_season(today, playoffs),
            None => return Err(format!("there is no scenario named {name:?}")),
        },
    };
    stages.entry(regular_season(CURRENT)).or_default();

    let ids = stages.values().flatten().flat_map(|m| [&m.home, &m.away]);
    let teams: Teams = ids
        .map(|id| {
            let numbered = id.strip_prefix(NUMBERED);
            let team = match numbered.map(|number| number.parse::<usize>().unwrap()) {
                Some(number) => Team {
                    name: format!("Team {number} FC"),
                    short_name: format!("Team {number}"),
                    code: format!("T{number:02}"),
                },
                None => Team {
                    name: names[id].clone(),
                    short_name: names[id].clone(),
                    code: id[..3].into(),
                },
            };
            (id.clone(), team)
        })
        .collect();
    folder.save_teams(&teams)?;
    let mut checks = Checks::new();
    let mut site = Vec::new();
    let catalog = Catalog::through(STAGES, CURRENT);
    for stage in catalog.stages() {
        let matches = stages.remove(&stage.key());
        if let Some(matches) = matches {
            let changed = today;
            if stage.has_match_pages() {
                folder.save_shots(stage, &shots(&matches))?;
                folder.save_passing(stage, &passing(&matches))?;
            }
            folder.save_stage(stage, &Record { changed, matches })?;
            let check = StageChecks {
                matches: Some(today),
                xg: Some(today),
                ..StageChecks::default()
            };
            checks.insert(stage.key(), check);
        } else if !catalog.is_current(stage) {
            continue;
        }
        site.push(*stage);
    }
    folder.save_checks(&checks)?;
    assert!(stages.is_empty(), "the catalog has no {:?}", stages.keys());
    Ok(Catalog::new(site.leak()))
}

/// Passes for every match that has xG. Each home team has its own number, and the away
/// team the rest of a thousand. A third of each team's own are from its own third, and the
/// final third has fewer of them the more it has.
fn passing(matches: &[Match]) -> Passing {
    let with_xg = matches.iter().filter_map(|m| Some((m, m.xg.as_ref()?)));
    let passing = with_xg.map(|(m, xg)| {
        let home = 400 + m.home.bytes().map(u32::from).sum::<u32>() % 200;
        let sides = [(&m.home, home), (&m.away, 1000 - home)];
        let passing = MatchPassing {
            xg: xg.all,
            attempted: sides.map(|(team, tried)| (team.clone(), tried)).into(),
            thirds: sides
                .map(|(team, tried)| (team.clone(), thirds(tried)))
                .into(),
        };
        (m.id.clone(), passing)
    });
    passing.collect()
}

/// Where a team's passes started, and how many were completed: fewer farther up the field.
fn thirds(tried: u32) -> [Passes; 3] {
    let (own, last) = (tried / 3, 150 - tried / 10);
    let each = [(own, 85), (tried - own - last, 80), (last, 65)];
    each.map(|(tried, percent)| Passes {
        tried,
        completed: tried * percent / 100,
    })
}

/// Shots for every match that has xG: each side's goals and three misses, one of them a
/// quality chance.
fn shots(matches: &[Match]) -> Shots {
    let with_xg = matches
        .iter()
        .enumerate()
        .filter_map(|(n, m)| Some((n, m, m.score?, m.xg.as_ref()?)));
    let shots = with_xg.map(|(n, m, score, xg)| {
        let shots = MatchShots {
            score,
            xg: Some(xg.all),
            shots: match_shots(m, score, n % 2),
        };
        (m.id.clone(), shots)
    });
    shots.collect()
}

/// A match's shots, all of one team's and then all of the other's. `first` is the side
/// that has the first ones.
fn match_shots(m: &Match, score: [u32; 2], first: usize) -> Vec<Shot> {
    let mut shots = Vec::new();
    let mut before = [0, 0];
    for side in [first, 1 - first] {
        let team = [&m.home, &m.away][side];
        let misses = [0.2, 0.05, 0.04].map(|xg| (false, xg));
        let scored = (0..score[side]).map(|_| (true, 0.4));
        for (goal, xg) in misses.into_iter().chain(scored) {
            let minute = 1 + goals(shots.len());
            shots.push(Shot {
                period: 1,
                minute,
                expanded: minute,
                order: minute,
                team: team.clone(),
                goal,
                penalty: false,
                xg,
                psxg: None,
                before,
                scorer: goal.then(|| format!("Scorer {}", 1 + before[side])),
                assist: (goal && before[side] == 1).then(|| "Playmaker One".into()),
            });
            before[side] += u32::from(goal);
        }
    }
    shots
}

fn regular_season(season: &str) -> String {
    format!("{season}/regular-season")
}

/// How a scenario's scores and xG follow from a match's position in the season.
#[derive(Clone, Copy, PartialEq)]
enum Pattern {
    Teams,
    NoXg,
    SeasonTrend,
    TeamHistory,
}

impl Pattern {
    /// How many matches there are before a past season's scores and xG repeat.
    fn length(self) -> usize {
        match self {
            Pattern::Teams => 64,
            Pattern::NoXg | Pattern::SeasonTrend => 240,
            Pattern::TeamHistory => 96,
        }
    }

    fn score(self, season: &str, n: usize) -> [u32; 2] {
        match self {
            Pattern::TeamHistory => {
                let year = last_digit(season);
                [goals((n + year) % 5), goals((n / 3 + year) % 3)]
            }
            _ => [goals(n % 4), goals(n / 3 % 3)],
        }
    }

    fn xg(self, season: &str, n: usize) -> Option<Xg> {
        // Some matches have no xG, or no expected points.
        let missing = match self {
            Pattern::Teams => n == 17,
            // Only the first match has it.
            Pattern::NoXg => n > 0,
            Pattern::TeamHistory => season == "2022" && n == 1,
            Pattern::SeasonTrend => false,
        };
        if missing || season == CURRENT && n == 2 {
            return None;
        }
        let no_points = n == 1 && (season == CURRENT || self == Pattern::Teams);
        let points = [1.3 + share(n % 5) * 0.12, 1.3 - share(n % 5) * 0.08];
        // A converted penalty is one of the home team's goals.
        let has_penalty = n.is_multiple_of(9) && self.score(season, n)[0] > 0;
        Some(Xg {
            all: [0.5 + share(n % 7) * 0.3, 0.2 + share(n % 5) * 0.25],
            points: (!no_points).then_some(points),
            penalty: Some(if has_penalty { PENALTY } else { NO_PENALTIES }),
        })
    }

    /// The current season, and its number of matches that have been played.
    fn current(self) -> (Vec<[usize; 2]>, usize) {
        match self {
            Pattern::Teams => ((0..64).map(offset_pair).collect(), 64),
            Pattern::TeamHistory => ((0..240).map(derby_pair).collect(), 96),
            // Each team has one match left.
            Pattern::NoXg | Pattern::SeasonTrend => ((0..240).map(round_robin_pair).collect(), 232),
        }
    }
}

const NO_PENALTIES: Penalty = Penalty {
    xg: [0.0, 0.0],
    goals: [0, 0],
};

const PENALTY: Penalty = Penalty {
    xg: [0.3, 0.0],
    goals: [1, 0],
};

/// Seasons that differ in how full they are, for the views that compare teams.
fn with_teams(pattern: Pattern, past: &[&str]) -> Matches {
    let recorded = recorded();
    let mut stages = Matches::new();
    for &season in past {
        let mut matches = past_season(&recorded, season);
        for (n, m) in matches.iter_mut().enumerate() {
            let n = n % pattern.length();
            m.stadium = Some(STADIUMS[n % 16].into());
            m.score = Some(pattern.score(season, n));
            m.xg = pattern.xg(season, n);
        }
        stages.insert(regular_season(season), matches);
    }

    let (pairs, played) = pattern.current();
    let matches = pairs.iter().enumerate().map(|(n, &[home, away])| {
        let mut m = unplayed(current_id(n), weekly(n), TEAMS[home].0, TEAMS[away].0);
        m.stadium = Some(STADIUMS[n % 16].into());
        if n < played {
            m.status = Status::FullTime;
            m.score = Some(pattern.score(CURRENT, n));
            m.xg = pattern.xg(CURRENT, n);
        }
        m
    });
    stages.insert(regular_season(CURRENT), matches.collect());
    stages
}

/// Every season but 2024, for teams' records over the years.
fn team_history() -> Matches {
    let past = [
        "2016", "2017", "2018", "2019", "2021", "2022", "2023", "2025",
    ];
    with_teams(Pattern::TeamHistory, &past)
}

/// The same, but Portland and Boston Legacy have their first match in the last round.
fn first_meeting() -> Matches {
    let mut stages = team_history();
    let matches = stages.get_mut(&regular_season(CURRENT)).unwrap();
    // Portland–Washington and Seattle–Boston trade away teams.
    let boston = matches[237].away.clone();
    matches[237].away = std::mem::replace(&mut matches[234].away, boston);
    stages
}

/// The same, but each team has played only eight matches of the current season.
fn early() -> Matches {
    let mut stages = team_history();
    let matches = stages.get_mut(&regular_season(CURRENT)).unwrap();
    for m in &mut matches[64..] {
        m.status = Status::PreMatch;
        m.score = None;
        m.xg = None;
    }
    stages
}

/// `teams`, but the first meeting of Bay and Houston in 2025 has no xG.
fn meeting_without_xg() -> Matches {
    let mut stages = with_teams(Pattern::Teams, &["2025"]);
    let mut matches = stages.get_mut(&regular_season("2025")).unwrap().iter_mut();
    let meeting = matches.find(|m| {
        let teams = [m.home.as_str(), m.away.as_str()];
        m.xg.is_some() && teams.contains(&BAY) && teams.contains(&HOUSTON)
    });
    meeting.unwrap().xg = None;
    stages
}

/// `season-trend`, but the current season has no expected points, and no stadium is a
/// known one.
fn no_xpoints() -> Matches {
    let mut stages = changed(season_trend(), |m| m.stadium = Some("unknown".into()));
    for m in stages.get_mut(&regular_season(CURRENT)).unwrap() {
        if let Some(xg) = &mut m.xg {
            xg.points = None;
        }
    }
    stages
}

/// Makes the same change to every match.
fn changed(mut stages: Matches, change: impl Fn(&mut Match)) -> Matches {
    stages.values_mut().flatten().for_each(change);
    stages
}

/// Makes the away team the home team, with the goals and xG that it had.
fn switch_sides(m: &mut Match) {
    std::mem::swap(&mut m.home, &mut m.away);
    if let Some(score) = &mut m.score {
        score.reverse();
    }
    if let Some(xg) = &mut m.xg {
        xg.all.reverse();
        if let Some(points) = &mut xg.points {
            points.reverse();
        }
        if let Some(penalty) = &mut xg.penalty {
            penalty.xg.reverse();
            penalty.goals.reverse();
        }
    }
}

/// Two seasons for match by match charts. Angel City's first two matches of 2025
/// have easy numbers, and only the second has a penalty.
fn season_trend() -> Matches {
    let mut stages = with_teams(Pattern::SeasonTrend, &["2025"]);
    let matches = stages.get_mut(&regular_season("2025")).unwrap();
    let mut matches = matches
        .iter_mut()
        .filter(|m| m.home == ANGEL_CITY || m.away == ANGEL_CITY);
    let mut change = |score, all, penalty| {
        let m = matches.next().unwrap();
        if m.away == ANGEL_CITY {
            std::mem::swap(&mut m.home, &mut m.away);
        }
        m.score = Some(score);
        let xg = m.xg.as_mut().unwrap();
        xg.all = all;
        xg.points.as_mut().unwrap()[0] = 1.54;
        xg.penalty = Some(penalty);
    };
    change([2, 0], [1.1, 0.7], NO_PENALTIES);
    change([1, 0], [0.8, 0.9], PENALTY);
    stages
}

/// Every season, each with its own home advantage and balance between teams, for
/// the views of the league.
fn overview() -> Matches {
    let recorded = recorded();
    let mut stages = Matches::new();
    for season in recorded.seasons.keys() {
        let mut matches = past_season(&recorded, season);
        let mut order: Vec<String> = Vec::new();
        for (n, m) in matches.iter_mut().enumerate() {
            m.score = Some(overview_score(season, n % 20));
            m.xg = Some(overview_xg(n % 20));
            for team in [&m.home, &m.away] {
                if !order.contains(team) {
                    order.push(team.clone());
                }
            }
        }
        // The first teams beat the rest, and draw with each other.
        let strong = match season.as_str() {
            "2018" => &order[..7],
            "2024" => &order[..2],
            "2025" => &order[..1],
            _ => &[],
        };
        if !strong.is_empty() {
            for m in &mut matches {
                let [home, away] = [&m.home, &m.away].map(|team| strong.contains(team));
                m.score = Some([1 + u32::from(home && !away), 1 + u32::from(away && !home)]);
            }
        }
        stages.insert(regular_season(season), matches);
    }

    // Six teams play 20 matches of the current season.
    let pairs: Vec<_> = (0..6)
        .flat_map(|a| (a + 1..6).map(move |b| [a, b]))
        .collect();
    let matches = (0..20).map(|n| {
        let mut pair = pairs[(n + last_digit(CURRENT)) % pairs.len()];
        if n % 2 == 1 {
            pair.reverse();
        }
        let [home, away] = pair.map(|team| TEAMS[team].0);
        let mut m = unplayed(current_id(n), weekly(n), home, away);
        m.status = Status::FullTime;
        m.score = Some(overview_score(CURRENT, n));
        m.xg = Some(overview_xg(n));
        m
    });
    stages.insert(regular_season(CURRENT), matches.collect());
    stages
}

fn overview_score(season: &str, n: usize) -> [u32; 2] {
    let digit = last_digit(season);
    let total = (n + digit) % 6;
    let mut score = [goals(total / 2), goals(total - total / 2)];
    // The odd goal is the home team's in most matches, but not in as many each year.
    if !(n / 2 + digit).is_multiple_of(3) {
        score.reverse();
    }
    score
}

fn overview_xg(n: usize) -> Xg {
    Xg {
        all: [1.2 + share(n % 3) * 0.1, 1.1],
        points: Some([1.4 + share(n % 3) * 0.1, 1.1]),
        penalty: None,
    }
}

/// One season, whose away teams won every match by a goal.
fn single() -> Matches {
    let mut matches = past_season(&recorded(), "2024");
    for m in &mut matches {
        m.score = Some([0, 1]);
    }
    [(regular_season("2024"), matches)].into()
}

/// The real results of every past season and its Playoffs, for what points earned.
fn thresholds() -> Matches {
    let recorded = recorded();
    let playoffs = recorded_playoffs();
    let mut stages = Matches::new();
    for (season, results) in &recorded.seasons {
        let mut matches = past_season(&recorded, season);
        for (n, (m, result)) in matches.iter_mut().zip(results).enumerate() {
            m.id = format!("threshold-{season}-{n}");
            m.kickoff = "2020-01-01T00:00:00Z".parse::<Timestamp>().unwrap() + hours(n);
            m.score = Some([result.2, result.3]);
        }
        stages.insert(regular_season(season), matches);

        let matches = playoffs[season].iter().map(|playoff| {
            let (id, home, away, kickoff, home_goals, away_goals, ..) = playoff;
            let kickoff = kickoff.replace(' ', "T").replace("TUTC", "Z");
            let mut m = unplayed(id.clone(), kickoff.parse().unwrap(), home, away);
            m.status = Status::FullTime;
            m.score = Some([*home_goals, *away_goals]);
            m.shootout = playoff.6.zip(playoff.7).map(<[u32; 2]>::from);
            m.penalties = Some(m.shootout.is_some());
            m.knockout = Some(true);
            m
        });
        let stage = STAGES
            .iter()
            .find(|stage| stage.season == season && stage.kind == Kind::Playoffs);
        stages.insert(stage.unwrap().key(), matches.collect());
    }
    stages
}

/// A season that starts in a month.
fn preseason(today: Timestamp) -> Matches {
    let midnight = Timestamp::from_second(today.as_second() / DAY * DAY).unwrap();
    with_past(numbered_season(midnight + hours(30 * 24 + 19)))
}

/// A season with 15 of its 30 rounds played, and a round due today.
fn half_season(today: Timestamp) -> Matches {
    let midnight = Timestamp::from_second(today.as_second() / DAY * DAY).unwrap();
    let mut matches = numbered_season(midnight - hours(105 * 24) + hours(19));
    for (n, m) in matches[..15 * 8].iter_mut().enumerate() {
        let score = [[2, 1], [1, 1], [0, 1]][(n + 1) % 10 % 3];
        play(m, score);
        let mut xg = xg_from(score);
        // Some goals are penalties.
        let scorer = if n.is_multiple_of(5) && score[0] > 0 {
            Some(0)
        } else if n % 7 == 3 && score[1] > 0 {
            Some(1)
        } else {
            None
        };
        if let Some(side) = scorer {
            let penalty = xg.penalty.as_mut().unwrap();
            penalty.xg[side] = 0.76;
            penalty.goals[side] = 1;
        }
        m.xg = Some(xg);
    }
    with_past(matches)
}

/// The same, but the first match was postponed, and has no new date.
fn half_season_postponed(today: Timestamp) -> Matches {
    let mut stages = half_season(today);
    let first = &mut stages.get_mut(&regular_season(CURRENT)).unwrap()[0];
    first.status = Status::PreMatch;
    first.score = None;
    first.xg = None;
    stages
}

/// The numbered teams' whole schedule, a round each week. Nothing has been played.
fn numbered_season(first: Timestamp) -> Vec<Match> {
    let matches = (0..240).map(|n| {
        let (round, slot) = (n / 8, n % 8);
        let [home, away] = circle_pair(round, slot).map(numbered);
        let id = format!("game-{:03}", n + 1);
        let kickoff = first + hours(round * 7 * 24 + slot);
        let mut m = unplayed(id, kickoff, &home, &away);
        m.matchday = Some(goals(round + 1));
        m.stadium = Some(home.replace(NUMBERED, "stadium-"));
        m
    });
    matches.collect()
}

fn numbered(team: usize) -> String {
    format!("{NUMBERED}{team}")
}

/// The current regular season with every past one, because each page's menu links to
/// them.
fn with_past(current: Vec<Match>) -> Matches {
    let mut stages = thresholds();
    // What the menu opens for 2020, which had no regular season.
    let group_stage = (0..16).map(|n| {
        let kickoff = "2020-06-27T16:00:00Z".parse::<Timestamp>().unwrap() + hours(24 * n);
        let [home, away] = offset_pair(n).map(|team| TEAMS[team].0);
        let mut m = unplayed(format!("cup-2020-{n}"), kickoff, home, away);
        play(&mut m, [1, 0]);
        m
    });
    stages.insert(
        "2020/challenge-cup-group-stage".into(),
        group_stage.collect(),
    );
    stages.insert(regular_season(CURRENT), current);
    stages
}

/// Two matches of a season are left, in an hour or so: team 0's, at team 14, and team
/// 8's, against team 5. They decide the last of the eight places in the Playoffs.
///
/// Every other match has been played. The stronger team won each of them, but teams 1
/// and 8 drew both of theirs. So after 29 rounds:
///
/// - Teams 1 to 7 have at least 54 points.
/// - Team 0, the eighth strongest, has 45. It won both matches against each of the eight
///   weaker teams, except for the one it has left.
/// - Team 8 has 44, from 14 wins over the seven weaker teams and its two draws. Its last
///   match is against a stronger team, so it isn't missing a win.
/// - Team 9 has 36, and the rest have fewer. None of them can get more, except for team
///   14, which is far behind.
///
/// Team 8 can reach 47, so team 0 hasn't clinched. If team 0 wins, it has 48, and only
/// the seven stronger teams can finish above it, so it has clinched.
fn late_season(today: Timestamp) -> Matches {
    let strength = [1, 2, 3, 4, 5, 6, 7, 0, 8, 9, 10, 11, 12, 13, 14, 15];
    last_round(today, &strength, &[[1, 8]], &[0, 8])
}

/// The same, once team 0 has won its match. Its xG isn't out yet.
fn late_season_won(today: Timestamp) -> Matches {
    let mut stages = late_season(today);
    let mut matches = stages.get_mut(&regular_season(CURRENT)).unwrap().iter_mut();
    let team = numbered(0);
    let last =
        matches.find(|m| m.status == Status::PreMatch && [&m.home, &m.away].contains(&&team));
    let last = last.unwrap();
    play(last, if last.home == team { [1, 0] } else { [0, 1] });
    stages
}

/// The same as `late-season`, but every other match that was played has no xG.
fn late_season_half_xg(today: Timestamp) -> Matches {
    let mut stages = late_season(today);
    let matches = stages.get_mut(&regular_season(CURRENT)).unwrap();
    let played = matches.iter_mut().filter(|m| m.xg.is_some());
    played.step_by(2).for_each(|m| m.xg = None);
    stages
}

/// Three teams, close together, have a match left each, so some of what team 0 can
/// clinch needs a rival to slip up.
fn late_season_needs(today: Timestamp) -> Matches {
    let strength = [1, 2, 3, 4, 5, 6, 0, 8, 9, 7, 10, 11, 12, 13, 14, 15];
    last_round(today, &strength, &[[0, 8], [8, 9]], &[0, 8, 9])
}

/// A season whose last round starts in an hour, with only some teams' matches left. The
/// stronger team, first in `strength`, won every other match 1–0, but the pairs in
/// `level` drew.
fn last_round(
    today: Timestamp,
    strength: &[usize; 16],
    level: &[[usize; 2]],
    waiting: &[usize],
) -> Matches {
    let mut matches = numbered_season(minute(today) + hours(1) - hours(29 * 7 * 24));
    for (n, m) in matches.iter_mut().enumerate() {
        let (round, slot) = (n / 8, n % 8);
        let [home, away] = circle_pair(round, slot);
        if round == 29 && (waiting.contains(&home) || waiting.contains(&away)) {
            continue;
        }
        let place = |team| strength.iter().position(|other| *other == team);
        let score = if level.contains(&[home, away]) || level.contains(&[away, home]) {
            [1, 1]
        } else if place(home) < place(away) {
            [1, 0]
        } else {
            [0, 1]
        };
        play(m, score);
        m.xg = Some(xg_from(score));
    }
    with_past(matches)
}

/// A regular season that ended a week ago, without xG, and these matches of its
/// Playoffs. The team whose ID comes first won every match, so that is the order of the
/// seeds too.
fn finished_season(today: Timestamp, playoffs: Vec<Match>) -> Matches {
    let mut matches = numbered_season(minute(today) - hours(30 * 7 * 24));
    for m in &mut matches {
        let score = if m.home < m.away { [2, 0] } else { [0, 2] };
        play(m, score);
    }
    let mut stages = with_past(matches);
    if !playoffs.is_empty() {
        stages.insert(format!("{CURRENT}/playoffs"), playoffs);
    }
    stages
}

/// The matches of the current Playoffs at a point in them.
fn playoffs_at(point: &str) -> Option<Vec<Match>> {
    let mut matches = playoffs();
    Some(match point {
        "waiting" => Vec::new(),
        // ASA has listed only one quarterfinal.
        "partial" => vec![upcoming(matches.remove(3))],
        "played" => vec![first_quarterfinal([2, 0])],
        "quarterfinal" => matches[..1].to_vec(),
        // It ended level, and nothing says who won.
        "unresolved" => vec![first_quarterfinal([2, 2])],
        "semifinal" => matches[..6].to_vec(),
        "final" => {
            let last = matches.remove(6);
            matches.push(upcoming(last));
            matches
        }
        "champion" => matches,
        _ => return None,
    })
}

/// Whole Playoffs, in which the better seed won every match. The first quarterfinal took
/// a shootout. Their dates are the real ones, more or less, whatever today is.
fn playoffs() -> Vec<Match> {
    let mut teams: Vec<_> = (0..16).map(numbered).collect();
    teams.sort();
    let seeds = [[1, 8], [4, 5], [2, 7], [3, 6], [1, 4], [2, 3], [1, 2]];
    let first = format!("{CURRENT}-11-01T20:00:00Z");
    let first: Timestamp = first.parse().unwrap();
    let matches = seeds.iter().enumerate().map(|(n, pair)| {
        let [home, away] = pair.map(|seed: usize| &teams[seed - 1]);
        let id = format!("postseason-{n}");
        let mut m = unplayed(id, first + hours(n * 24), home, away);
        m.knockout = Some(true);
        play(&mut m, [2, 0]);
        m
    });
    let mut matches: Vec<_> = matches.collect();
    let shootout = &mut matches[0];
    shootout.score = Some([2, 2]);
    shootout.extra_time = Some(true);
    shootout.penalties = Some(true);
    shootout.shootout = Some([5, 4]);
    matches
}

/// The first quarterfinal with this score, and no shootout.
fn first_quarterfinal(score: [u32; 2]) -> Match {
    let mut m = playoffs().remove(0);
    m.score = Some(score);
    m.extra_time = Some(score[0] == score[1]);
    m.penalties = None;
    m.shootout = None;
    m
}

/// The match before it is played.
fn upcoming(m: Match) -> Match {
    Match {
        status: Status::PreMatch,
        score: None,
        ..m
    }
}

fn play(m: &mut Match, score: [u32; 2]) {
    m.status = Status::FullTime;
    m.score = Some(score);
}

/// The start of its minute.
fn minute(time: Timestamp) -> Timestamp {
    Timestamp::from_second(time.as_second() / 60 * 60).unwrap()
}

/// Each side's xG is a little more than its goals, none of them penalties.
fn xg_from(score: [u32; 2]) -> Xg {
    Xg {
        all: score.map(|goals| f64::from(goals) + 0.35),
        points: Some(match score[0].cmp(&score[1]) {
            Ordering::Greater => [2.2, 0.4],
            Ordering::Equal => [1.0, 1.0],
            Ordering::Less => [0.4, 2.2],
        }),
        penalty: Some(NO_PENALTIES),
    }
}

/// A double round robin by the circle method: the first team stays in place, and the
/// rest move around it each round.
fn circle_pair(round: usize, slot: usize) -> [usize; 2] {
    let turn = round % 15;
    let team = |place: usize| match place {
        0 => 0,
        _ => 1 + (place - 1 + turn) % 15,
    };
    let mut pair = [team(slot), team(15 - slot)];
    if ((slot + turn) % 2 == 1) != (round >= 15) {
        pair.reverse();
    }
    pair
}

/// A past season's matches, a day apart. They have no scores yet.
fn past_season(recorded: &Recorded, season: &str) -> Vec<Match> {
    let first: Timestamp = format!("{season}-03-01T00:00:00Z").parse().unwrap();
    let matches = recorded.seasons[season].iter().enumerate();
    matches
        .map(|(n, &(home, away, ..))| {
            let [home, away] = [home, away].map(|team| recorded.teams[team].0.as_str());
            let kickoff = first + hours(24 * n);
            let mut m = unplayed(format!("cache-{season}-{n}"), kickoff, home, away);
            m.status = Status::FullTime;
            m
        })
        .collect()
}

fn unplayed(id: String, kickoff: Timestamp, home: &str, away: &str) -> Match {
    Match {
        id,
        kickoff,
        matchday: None,
        home: home.into(),
        away: away.into(),
        stadium: None,
        status: Status::PreMatch,
        score: None,
        minutes: None,
        knockout: None,
        extra_time: None,
        penalties: None,
        shootout: None,
        asa_updated: None,
        xg: None,
    }
}

fn current_id(n: usize) -> String {
    format!("history-{CURRENT}-{n}")
}

/// The current season's kickoffs: eight matches at once, each week.
fn weekly(n: usize) -> Timestamp {
    let first: Timestamp = "2026-03-02T01:00:00Z".parse().unwrap();
    first + hours(n / 8 * 7 * 24)
}

/// Each team plays the one five places after it.
fn offset_pair(n: usize) -> [usize; 2] {
    [n % 16, (n + 5) % 16]
}

/// The same, but Portland plays Seattle twice, once at each home.
fn derby_pair(n: usize) -> [usize; 2] {
    match n {
        10 => [13, 10],
        26 => [10, 13],
        8 | 24 => [8, 15],
        _ => offset_pair(n),
    }
}

/// A double round robin, with every team in each round of eight matches.
fn round_robin_pair(n: usize) -> [usize; 2] {
    let (round, slot) = (n / 8, n % 8);
    let mut pair = match slot {
        0 => [15, round % 15],
        _ => [(round + slot) % 15, (round + 15 - slot) % 15],
    };
    if round >= 15 {
        pair.reverse();
    }
    pair
}

fn last_digit(season: &str) -> usize {
    season[3..].parse().unwrap()
}

fn hours(n: usize) -> SignedDuration {
    SignedDuration::from_hours(i64::try_from(n).unwrap())
}

fn goals(n: usize) -> u32 {
    u32::try_from(n).unwrap()
}

fn share(n: usize) -> f64 {
    f64::from(goals(n))
}
