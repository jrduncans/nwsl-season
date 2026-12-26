//! Which seasons and stages there are, and the facts about each that ASA's data
//! can't tell us.

use jiff::Timestamp;
use jiff::civil::{Date, date};
use jiff::tz::Offset;

/// One stage of one season, such as the 2016 regular season.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    pub season: &'static str,
    pub kind: Kind,
    pub size: Size,
    /// What only a regular season has.
    pub league: Option<League>,
}

/// How many matches a stage has. It tells a whole list from a short one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Every team plays the same number.
    Even {
        teams: usize,
        matches_each: usize,
        /// The matches that were decided without being played. ASA doesn't list
        /// them.
        awarded: &'static [Awarded],
    },
    Matches(usize),
    /// Its matches are published as teams qualify, so a short list may be right.
    /// It has this many in the end.
    Filling(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Awarded {
    pub home: &'static str,
    pub away: &'static str,
    pub score: [u32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    RegularSeason,
    Playoffs,
    CupGroups,
    CupKnockout,
    CupFinal,
}

/// How a regular season's table works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct League {
    /// What its places earn, from the fewest places to the most.
    pub outcomes: &'static [Outcome],
    /// In order of date.
    pub deductions: &'static [Deduction],
}

/// Points the league took from a team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deduction {
    pub team: &'static str,
    /// The day it took effect.
    pub from: Date,
    pub points: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub label: &'static str,
    /// Its name in a sentence, as in "Earned a playoff spot."
    pub phrase: &'static str,
    /// How many places earn it.
    pub places: usize,
}

/// One match of a knockout stage, and where its teams come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub round: Round,
    pub from: [Entrant; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Quarterfinals,
    Semifinals,
    Final,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entrant {
    /// The team with this place in the regular season.
    Seed(usize),
    /// Whoever wins the slot at this position in the bracket.
    Winner(usize),
    /// A team that qualified in a way that the bracket doesn't tell.
    Unknown,
}

impl League {
    pub fn playoff_places(&self) -> usize {
        self.outcomes.last().map_or(0, |outcome| outcome.places)
    }

    /// The league as it was at a time, without the points it took from teams later.
    #[must_use]
    pub fn at(self, time: Timestamp) -> Self {
        let day = Offset::UTC.to_datetime(time).date();
        let taken = self.deductions.partition_point(|d| d.from <= day);
        Self {
            deductions: &self.deductions[..taken],
            ..self
        }
    }

    /// The points taken from each team, as the season engine has them: empty if the
    /// league took none.
    pub fn deducted<'a>(&self, teams: impl IntoIterator<Item = &'a String>) -> Vec<u32> {
        if self.deductions.is_empty() {
            return vec![];
        }
        let from = |team: &String| {
            let theirs = self.deductions.iter().filter(|d| d.team == team);
            theirs.map(|d| d.points).sum()
        };
        teams.into_iter().map(from).collect()
    }

    /// How many places earn an outcome. 0 if the season didn't have it.
    pub fn places(&self, label: &str) -> usize {
        let mut outcomes = self.outcomes.iter();
        let outcome = outcomes.find(|outcome| outcome.label == label);
        outcome.map_or(0, |outcome| outcome.places)
    }
}

impl Stage {
    /// The matches in it that ASA doesn't list.
    pub fn awarded(&self) -> &'static [Awarded] {
        match self.size {
            Size::Even { awarded, .. } => awarded,
            Size::Matches(_) | Size::Filling(_) => &[],
        }
    }

    /// The slots of a knockout stage, round by round, with the top of the bracket
    /// first. How many matches there are tells which bracket it is. The Playoffs
    /// never pair teams again by seed after the first round.
    pub fn bracket(&self) -> Option<&'static [Slot]> {
        let matches = match self.size {
            Size::Matches(matches) | Size::Filling(matches) => matches,
            Size::Even { .. } => return None,
        };
        match (self.kind, matches) {
            (Kind::Playoffs, 3) => Some(FOUR_SEEDS),
            (Kind::Playoffs, 5) => Some(SIX_SEEDS),
            (Kind::Playoffs | Kind::CupKnockout, 7) => Some(EIGHT_SEEDS),
            (Kind::CupKnockout, 3) => Some(FOUR_TEAMS),
            (Kind::CupKnockout | Kind::CupFinal, 1) => Some(ONLY_A_FINAL),
            _ => None,
        }
    }

    /// The teams that a group stage's table put ahead of others with the same points,
    /// goal difference, and goals, for what its matches don't tell. In 2020, Chicago was
    /// ahead of Sky Blue for having fewer yellow cards. The source is in
    /// docs/historical-outcomes-audit.md.
    pub fn ahead_when_level(&self) -> &'static [&'static str] {
        match (self.season, self.kind) {
            ("2020", Kind::CupGroups) => &["KPqjw8PQ6v"],
            _ => &[],
        }
    }

    /// Whether its matches have pages of their own.
    pub fn has_match_pages(&self) -> bool {
        matches!(self.kind, Kind::RegularSeason | Kind::Playoffs)
    }

    /// ASA's name for the stage.
    pub fn asa_name(&self) -> &'static str {
        match self.kind {
            Kind::RegularSeason => "Regular Season",
            Kind::Playoffs => "Playoffs",
            Kind::CupGroups => "NWSL Challenge Cup Group Stage",
            Kind::CupKnockout => "NWSL Challenge Cup Knockout Round",
            Kind::CupFinal => "NWSL Challenge Cup Final",
        }
    }

    /// Its name in the competition picker.
    pub fn label(&self) -> &'static str {
        match self.kind {
            Kind::RegularSeason => "Regular Season",
            Kind::Playoffs => "Playoffs",
            Kind::CupGroups => "Challenge Cup Group Stage",
            Kind::CupKnockout => "Challenge Cup Knockout",
            Kind::CupFinal => "Challenge Cup Final",
        }
    }

    pub fn slug(&self) -> &'static str {
        match self.kind {
            Kind::RegularSeason => "regular-season",
            Kind::Playoffs => "playoffs",
            Kind::CupGroups => "challenge-cup-group-stage",
            Kind::CupKnockout => "challenge-cup-knockout-round",
            Kind::CupFinal => "challenge-cup-final",
        }
    }

    /// Names the stage in files, such as `2016/regular-season`.
    pub fn key(&self) -> String {
        format!("{}/{}", self.season, self.slug())
    }

    /// The address of its page.
    pub fn path(&self) -> String {
        format!("/seasons/{}", self.key())
    }
}

const SHIELD: Outcome = Outcome {
    label: "Shield",
    phrase: "the Shield",
    places: 1,
};

const fn bye(places: usize) -> Outcome {
    Outcome {
        label: "Playoff bye",
        phrase: "a playoff bye",
        places,
    }
}

const fn home_game(places: usize) -> Outcome {
    Outcome {
        label: "Home playoff game",
        phrase: "a home playoff game",
        places,
    }
}

const fn playoffs(places: usize) -> Outcome {
    Outcome {
        label: "Playoffs",
        phrase: "a playoff spot",
        places,
    }
}

/// The top two hosted a semifinal.
const FOUR_TEAM_PLAYOFFS: &[Outcome] = &[SHIELD, home_game(2), playoffs(4)];

/// The top two skipped the quarterfinals and hosted a semifinal. The next two
/// hosted a quarterfinal.
const SIX_TEAM_PLAYOFFS: &[Outcome] = &[SHIELD, bye(2), home_game(4), playoffs(6)];

/// The top four host a quarterfinal.
const EIGHT_TEAM_PLAYOFFS: &[Outcome] = &[SHIELD, home_game(4), playoffs(8)];

const fn slot(round: Round, a: Entrant, b: Entrant) -> Slot {
    Slot {
        round,
        from: [a, b],
    }
}

const ONLY_A_FINAL: &[Slot] = &[slot(Round::Final, Entrant::Unknown, Entrant::Unknown)];

const FOUR_TEAMS: &[Slot] = &[
    slot(Round::Semifinals, Entrant::Unknown, Entrant::Unknown),
    slot(Round::Semifinals, Entrant::Unknown, Entrant::Unknown),
    slot(Round::Final, Entrant::Winner(0), Entrant::Winner(1)),
];

const FOUR_SEEDS: &[Slot] = &[
    slot(Round::Semifinals, Entrant::Seed(1), Entrant::Seed(4)),
    slot(Round::Semifinals, Entrant::Seed(2), Entrant::Seed(3)),
    slot(Round::Final, Entrant::Winner(0), Entrant::Winner(1)),
];

const SIX_SEEDS: &[Slot] = &[
    slot(Round::Quarterfinals, Entrant::Seed(4), Entrant::Seed(5)),
    slot(Round::Quarterfinals, Entrant::Seed(3), Entrant::Seed(6)),
    slot(Round::Semifinals, Entrant::Seed(1), Entrant::Winner(0)),
    slot(Round::Semifinals, Entrant::Seed(2), Entrant::Winner(1)),
    slot(Round::Final, Entrant::Winner(2), Entrant::Winner(3)),
];

/// The 2020 Challenge Cup's seeds came from its group stage.
const EIGHT_SEEDS: &[Slot] = &[
    slot(Round::Quarterfinals, Entrant::Seed(1), Entrant::Seed(8)),
    slot(Round::Quarterfinals, Entrant::Seed(4), Entrant::Seed(5)),
    slot(Round::Quarterfinals, Entrant::Seed(2), Entrant::Seed(7)),
    slot(Round::Quarterfinals, Entrant::Seed(3), Entrant::Seed(6)),
    slot(Round::Semifinals, Entrant::Winner(0), Entrant::Winner(1)),
    slot(Round::Semifinals, Entrant::Winner(2), Entrant::Winner(3)),
    slot(Round::Final, Entrant::Winner(4), Entrant::Winner(5)),
];

/// Washington's forfeits to the Reign and Portland. Sources are in
/// docs/historical-outcomes-audit.md.
const AWARDED_2021: &[Awarded] = &[
    Awarded {
        home: "aDQ0lzvQEv",
        away: "7vQ7BBzqD1",
        score: [0, 3],
    },
    Awarded {
        home: "Pk5LeeNqOW",
        away: "aDQ0lzvQEv",
        score: [3, 0],
    },
];

/// Angel City's, for breaking the salary cap. The source is in
/// docs/historical-outcomes-audit.md.
const DEDUCTIONS_2024: &[Deduction] = &[Deduction {
    team: "kRQa8JOqKZ",
    from: date(2024, 10, 3),
    points: 3,
}];

const fn stage(season: &'static str, kind: Kind, size: Size) -> Stage {
    Stage {
        season,
        kind,
        size,
        league: None,
    }
}

const fn regular_season(
    season: &'static str,
    teams: usize,
    matches_each: usize,
    outcomes: &'static [Outcome],
) -> Stage {
    Stage {
        season,
        kind: Kind::RegularSeason,
        size: Size::Even {
            teams,
            matches_each,
            awarded: &[],
        },
        league: Some(League {
            outcomes,
            deductions: &[],
        }),
    }
}

/// Every stage, newest season first. The newest season can be listed before ASA has its
/// schedule: a site has it only once it has arrived ([`seasons`](crate::seasons)). A
/// season's first stage is the one its link in the season picker opens. Sources for the facts are in
/// docs/competitions-guide.md.
pub static STAGES: &[Stage] = &[
    regular_season("2027", 16, 30, EIGHT_TEAM_PLAYOFFS),
    stage("2027", Kind::Playoffs, Size::Filling(7)),
    stage("2027", Kind::CupFinal, Size::Matches(1)),
    regular_season("2026", 16, 30, EIGHT_TEAM_PLAYOFFS),
    stage("2026", Kind::Playoffs, Size::Filling(7)),
    stage("2026", Kind::CupFinal, Size::Matches(1)),
    regular_season("2025", 14, 26, EIGHT_TEAM_PLAYOFFS),
    stage("2025", Kind::Playoffs, Size::Matches(7)),
    stage("2025", Kind::CupFinal, Size::Matches(1)),
    Stage {
        league: Some(League {
            outcomes: EIGHT_TEAM_PLAYOFFS,
            deductions: DEDUCTIONS_2024,
        }),
        ..regular_season("2024", 14, 26, EIGHT_TEAM_PLAYOFFS)
    },
    stage("2024", Kind::Playoffs, Size::Matches(7)),
    stage("2024", Kind::CupFinal, Size::Matches(1)),
    regular_season("2023", 12, 22, SIX_TEAM_PLAYOFFS),
    stage("2023", Kind::Playoffs, Size::Matches(5)),
    stage("2023", Kind::CupGroups, Size::Matches(36)),
    stage("2023", Kind::CupKnockout, Size::Matches(3)),
    regular_season("2022", 12, 22, SIX_TEAM_PLAYOFFS),
    stage("2022", Kind::Playoffs, Size::Matches(5)),
    stage("2022", Kind::CupGroups, Size::Matches(36)),
    stage("2022", Kind::CupKnockout, Size::Matches(3)),
    Stage {
        size: Size::Even {
            teams: 10,
            matches_each: 24,
            awarded: AWARDED_2021,
        },
        ..regular_season("2021", 10, 24, SIX_TEAM_PLAYOFFS)
    },
    stage("2021", Kind::Playoffs, Size::Matches(5)),
    stage("2021", Kind::CupGroups, Size::Matches(20)),
    stage("2021", Kind::CupKnockout, Size::Matches(1)),
    // ASA has no 2020 regular season.
    stage("2020", Kind::CupGroups, Size::Matches(16)),
    stage("2020", Kind::CupKnockout, Size::Matches(7)),
    regular_season("2019", 9, 24, FOUR_TEAM_PLAYOFFS),
    stage("2019", Kind::Playoffs, Size::Matches(3)),
    regular_season("2018", 9, 24, FOUR_TEAM_PLAYOFFS),
    stage("2018", Kind::Playoffs, Size::Matches(3)),
    regular_season("2017", 10, 24, FOUR_TEAM_PLAYOFFS),
    stage("2017", Kind::Playoffs, Size::Matches(3)),
    regular_season("2016", 10, 20, FOUR_TEAM_PLAYOFFS),
    stage("2016", Kind::Playoffs, Size::Matches(3)),
];

/// The seasons that a site has, and which is the current one: only that can have matches
/// that ASA hasn't listed yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catalog {
    stages: &'static [Stage],
    /// It may be none of them, if all are over.
    current: Option<&'static str>,
}

impl Catalog {
    /// Takes stages in the order of [`STAGES`]. The first season is the current one.
    pub fn new(stages: &'static [Stage]) -> Self {
        Self {
            stages,
            current: stages.first().map(|stage| stage.season),
        }
    }

    /// The same, with another current season.
    #[must_use]
    pub fn with_current(self, season: &'static str) -> Self {
        Self {
            current: Some(season),
            ..self
        }
    }

    /// The seasons as they were when `season` was the newest.
    pub fn through(stages: &'static [Stage], season: &str) -> Self {
        let newer = stages.iter().take_while(|stage| stage.season != season);
        Self::new(&stages[newer.count()..])
    }

    pub fn stages(self) -> &'static [Stage] {
        self.stages
    }

    pub fn current(self) -> Option<&'static str> {
        self.current
    }

    pub fn is_current(self, stage: &Stage) -> bool {
        self.current == Some(stage.season)
    }

    /// A season's stages, the one its link opens first.
    pub fn season(self, season: &str) -> impl Iterator<Item = &'static Stage> {
        let stages = self.stages.iter();
        stages.filter(move |stage| stage.season == season)
    }

    /// Each season's first stage.
    pub fn seasons(self) -> impl Iterator<Item = &'static Stage> {
        self.stages
            .chunk_by(|a, b| a.season == b.season)
            .map(|stages| &stages[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_two_seasons_can_still_be_filling() {
        // The newest may not have arrived, and then the one before it is current.
        let catalog = Catalog::new(STAGES);
        let older = catalog.seasons().skip(2);
        let mut older = older.flat_map(|first| catalog.season(first.season));
        assert!(older.all(|stage| !matches!(stage.size, Size::Filling(_))));
    }

    #[test]
    fn a_deduction_counts_from_the_day_it_was_made() {
        let mut stages = Catalog::new(STAGES).season("2024");
        let league = stages.find_map(|s| s.league).unwrap();
        let teams = ["kRQa8JOqKZ", "another"].map(String::from);
        let on = |day: &str| {
            let time = format!("{day}T23:00:00Z").parse().unwrap();
            league.at(time).deducted(&teams)
        };
        assert_eq!(on("2024-10-02"), Vec::<u32>::new());
        assert_eq!(on("2024-10-03"), [3, 0]);
        assert_eq!(league.deducted(&teams), [3, 0]);
    }

    #[test]
    fn every_knockout_stage_has_a_bracket_for_all_its_matches() {
        for stage in STAGES {
            let matches = match stage.size {
                Size::Matches(n) | Size::Filling(n) if stage.kind != Kind::CupGroups => Some(n),
                _ => None,
            };
            let slots = stage.bracket().map(<[Slot]>::len);
            assert_eq!(slots, matches, "{}", stage.key());
        }
    }

    #[test]
    fn the_playoffs_take_the_places_that_earned_them() {
        for stage in STAGES.iter().filter(|s| s.kind == Kind::Playoffs) {
            let mut stages = Catalog::new(STAGES).season(stage.season);
            let league = stages.find_map(|s| s.league.as_ref()).unwrap();
            let entrants = stage.bracket().unwrap().iter().flat_map(|slot| slot.from);
            let mut seeds: Vec<_> = entrants
                .filter_map(|entrant| match entrant {
                    Entrant::Seed(seed) => Some(seed),
                    _ => None,
                })
                .collect();
            seeds.sort_unstable();
            let places: Vec<_> = (1..=league.playoff_places()).collect();
            assert_eq!(seeds, places, "{}", stage.key());
        }
    }
}
