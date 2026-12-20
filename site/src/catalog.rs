//! Which seasons and stages there are, and the facts about each that ASA's data
//! can't tell us.

/// One stage of one season, such as the 2016 regular season.
#[derive(Debug, PartialEq, Eq)]
pub struct Stage {
    pub season: &'static str,
    pub kind: Kind,
    pub size: Size,
    /// What its places earned. Build draws only stages that have this, so far.
    pub league: Option<League>,
}

/// How many matches a stage has. It tells a whole list from a short one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Every team plays the same number.
    Even {
        teams: usize,
        matches_each: usize,
        /// The winner and loser of each match that was decided without being
        /// played. ASA doesn't list them.
        awarded: &'static [[&'static str; 2]],
    },
    Matches(usize),
    /// Its matches are published as teams qualify, so a short list may be right.
    /// It has this many in the end.
    Filling(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    RegularSeason,
    Playoffs,
    CupGroups,
    CupKnockout,
    CupFinal,
}

/// What the places in a regular season earned.
#[derive(Debug, PartialEq, Eq)]
pub struct League {
    /// From the fewest places to the most.
    pub outcomes: &'static [Outcome],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub label: &'static str,
    /// Its name in a sentence, as in "Earned a playoff spot."
    pub phrase: &'static str,
    /// How many places earn it.
    pub places: usize,
}

impl League {
    pub fn playoff_places(&self) -> usize {
        self.outcomes.last().map_or(0, |outcome| outcome.places)
    }
}

impl Stage {
    /// Whether it is part of the newest season. Only that one can have matches
    /// that ASA hasn't listed yet.
    pub fn is_current(&self) -> bool {
        self.season == STAGES[0].season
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

/// Through 2019, four teams qualified and the top two hosted a semifinal.
const FOUR_TEAM_PLAYOFFS: &[Outcome] = &[
    Outcome {
        label: "Shield",
        phrase: "the Shield",
        places: 1,
    },
    Outcome {
        label: "Home playoff game",
        phrase: "a home playoff game",
        places: 2,
    },
    Outcome {
        label: "Playoffs",
        phrase: "a playoff spot",
        places: 4,
    },
];

/// Washington's forfeits to the Reign and Portland. Sources are in
/// docs/historical-outcomes-audit.md.
const AWARDED_2021: &[[&str; 2]] = &[["7vQ7BBzqD1", "aDQ0lzvQEv"], ["Pk5LeeNqOW", "aDQ0lzvQEv"]];

const fn stage(season: &'static str, kind: Kind, size: Size) -> Stage {
    Stage {
        season,
        kind,
        size,
        league: None,
    }
}

const fn regular_season(season: &'static str, teams: usize, matches_each: usize) -> Stage {
    let size = Size::Even {
        teams,
        matches_each,
        awarded: &[],
    };
    stage(season, Kind::RegularSeason, size)
}

/// Every stage, newest season first. A season's first stage is the one its link
/// in the season picker opens. Sources for the facts are in
/// docs/competitions-guide.md.
pub static STAGES: &[Stage] = &[
    regular_season("2026", 16, 30),
    stage("2026", Kind::Playoffs, Size::Filling(7)),
    stage("2026", Kind::CupFinal, Size::Matches(1)),
    regular_season("2025", 14, 26),
    stage("2025", Kind::Playoffs, Size::Matches(7)),
    stage("2025", Kind::CupFinal, Size::Matches(1)),
    regular_season("2024", 14, 26),
    stage("2024", Kind::Playoffs, Size::Matches(7)),
    stage("2024", Kind::CupFinal, Size::Matches(1)),
    regular_season("2023", 12, 22),
    stage("2023", Kind::Playoffs, Size::Matches(5)),
    stage("2023", Kind::CupGroups, Size::Matches(36)),
    stage("2023", Kind::CupKnockout, Size::Matches(3)),
    regular_season("2022", 12, 22),
    stage("2022", Kind::Playoffs, Size::Matches(5)),
    stage("2022", Kind::CupGroups, Size::Matches(36)),
    stage("2022", Kind::CupKnockout, Size::Matches(3)),
    stage(
        "2021",
        Kind::RegularSeason,
        Size::Even {
            teams: 10,
            matches_each: 24,
            awarded: AWARDED_2021,
        },
    ),
    stage("2021", Kind::Playoffs, Size::Matches(5)),
    stage("2021", Kind::CupGroups, Size::Matches(20)),
    stage("2021", Kind::CupKnockout, Size::Matches(1)),
    // ASA has no 2020 regular season.
    stage("2020", Kind::CupGroups, Size::Matches(16)),
    stage("2020", Kind::CupKnockout, Size::Matches(7)),
    regular_season("2019", 9, 24),
    stage("2019", Kind::Playoffs, Size::Matches(3)),
    regular_season("2018", 9, 24),
    stage("2018", Kind::Playoffs, Size::Matches(3)),
    regular_season("2017", 10, 24),
    stage("2017", Kind::Playoffs, Size::Matches(3)),
    Stage {
        league: Some(League {
            outcomes: FOUR_TEAM_PLAYOFFS,
        }),
        ..regular_season("2016", 10, 20)
    },
    stage("2016", Kind::Playoffs, Size::Matches(3)),
];

/// Every forecast model that has had an address, as Go's `forecast.AcceptedIDs`.
pub const FORECAST_MODELS: &[&str] = &[
    "current-pace-v1",
    "results-poisson-home-two-seasons-v1",
    "results-poisson-v1",
    "xg-poisson-home-two-seasons-v1",
    "xg-poisson-npxg-strength-v1",
    "xg-poisson-recent-form-v1",
    "xg-poisson-schedule-load-v1",
    "xg-poisson-v1",
];

/// The stages that build draws, newest season first.
pub fn drawn() -> impl Iterator<Item = (&'static Stage, &'static League)> {
    STAGES
        .iter()
        .filter_map(|stage| Some((stage, stage.league.as_ref()?)))
}

/// A season's stages, the one its link opens first.
pub fn season(season: &str) -> impl Iterator<Item = &'static Stage> {
    STAGES.iter().filter(move |stage| stage.season == season)
}

/// Each season's first stage.
pub fn seasons() -> impl Iterator<Item = &'static Stage> {
    STAGES
        .chunk_by(|a, b| a.season == b.season)
        .map(|stages| &stages[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_season_can_still_be_filling() {
        assert!(
            STAGES
                .iter()
                .all(|stage| stage.is_current() || !matches!(stage.size, Size::Filling(_)))
        );
    }
}
