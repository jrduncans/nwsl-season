//! Which seasons and stages there are, and the facts about each that ASA's data
//! can't tell us.

/// One stage of one season, such as the 2016 regular season.
#[derive(Debug, PartialEq, Eq)]
pub struct Stage {
    pub season: &'static str,
    pub kind: Kind,
    /// What the league published about it. Sync and build handle only stages
    /// that have this; the rest are here because pages link to them.
    pub league: Option<League>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    RegularSeason,
    Playoffs,
    CupGroups,
    CupKnockout,
    CupFinal,
}

/// A regular season's size and what its places earned.
#[derive(Debug, PartialEq, Eq)]
pub struct League {
    pub teams: usize,
    pub matches_each: usize,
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
    pub fn matches(&self) -> usize {
        self.teams * self.matches_each / 2
    }

    pub fn playoff_places(&self) -> usize {
        self.outcomes.last().map_or(0, |outcome| outcome.places)
    }
}

impl Stage {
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

const fn stage(season: &'static str, kind: Kind) -> Stage {
    Stage {
        season,
        kind,
        league: None,
    }
}

/// Every stage, newest season first. A season's first stage is the one its link
/// in the season picker opens. Sources for the facts are in
/// docs/competitions-guide.md.
pub static STAGES: &[Stage] = &[
    stage("2026", Kind::RegularSeason),
    stage("2026", Kind::Playoffs),
    stage("2026", Kind::CupFinal),
    stage("2025", Kind::RegularSeason),
    stage("2025", Kind::Playoffs),
    stage("2025", Kind::CupFinal),
    stage("2024", Kind::RegularSeason),
    stage("2024", Kind::Playoffs),
    stage("2024", Kind::CupFinal),
    stage("2023", Kind::RegularSeason),
    stage("2023", Kind::Playoffs),
    stage("2023", Kind::CupGroups),
    stage("2023", Kind::CupKnockout),
    stage("2022", Kind::RegularSeason),
    stage("2022", Kind::Playoffs),
    stage("2022", Kind::CupGroups),
    stage("2022", Kind::CupKnockout),
    stage("2021", Kind::RegularSeason),
    stage("2021", Kind::Playoffs),
    stage("2021", Kind::CupGroups),
    stage("2021", Kind::CupKnockout),
    // ASA has no 2020 regular season.
    stage("2020", Kind::CupGroups),
    stage("2020", Kind::CupKnockout),
    stage("2019", Kind::RegularSeason),
    stage("2019", Kind::Playoffs),
    stage("2018", Kind::RegularSeason),
    stage("2018", Kind::Playoffs),
    stage("2017", Kind::RegularSeason),
    stage("2017", Kind::Playoffs),
    Stage {
        season: "2016",
        kind: Kind::RegularSeason,
        league: Some(League {
            teams: 10,
            matches_each: 20,
            outcomes: FOUR_TEAM_PLAYOFFS,
        }),
    },
    stage("2016", Kind::Playoffs),
];

/// The stages that sync and build handle, newest season first.
pub fn handled() -> impl Iterator<Item = (&'static Stage, &'static League)> {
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
