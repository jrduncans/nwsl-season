//! The time zone of each stadium, so that a match has the date it had where it was
//! played. The IDs are ASA's, which keep through a stadium's new names.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::catalog;
use crate::records::{Match, Stadiums, Stage, Status};

/// ASA lists no stadium for these matches, both at Inter&Co Stadium.
const CORRECTED: [(&str, &str); 2] = [("Xj5YPveRMb", "vzqoJrj5ap"), ("KXMeXv6vQ6", "vzqoJrj5ap")];

/// The stadiums whose zone we have checked.
const ZONES: [(&str, &str); 49] = [
    ("0Oq62v7q6D", "America/Los_Angeles"),         // Torero Stadium
    ("0x5g6ojM7O", "America/Chicago"),             // Shell Energy Stadium
    ("0x5gJ7mM7O", "America/Chicago"),             // Field of Legends
    ("2lqRXGLMr0", "America/New_York"),            // Centreville Bank Stadium
    ("2vQ1eawQrA", "America/New_York"),            // Lower.com Field
    ("4wM4ZmdqjB", "America/New_York"),            // Rochester Rinos Stadium
    ("7VqG1OWMvW", "America/Chicago"),             // Wrigley Field
    ("7vQ7xbOMD1", "America/Los_Angeles"),         // BMO Stadium
    ("9Yqda07QvJ", "America/Los_Angeles"),         // Lumen Field
    ("9YqdkYR5vJ", "America/Chicago"),             // SeatGeek Stadium
    ("9YqdwY75vJ", "America/New_York"),            // Jordan Field
    ("9z5kRwJMA3", "America/Los_Angeles"),         // AT&T Park
    ("9z5ka6gQA3", "America/Denver"),              // Dick's Sporting Goods Park
    ("9z5ka8PQA3", "America/Denver"),              // Empower Field at Mile High
    ("BLMvra8Mxe", "America/Kentucky/Louisville"), // Lynn Family Stadium
    ("KAqBVWBqbg", "America/New_York"),            // Citi Field
    ("KPqjw8PQ6v", "America/Denver"),              // Zions Bank Stadium
    ("KXMe8lXQ64", "America/Chicago"),             // Northwestern Stadium
    ("NPqxAnWQ9d", "America/New_York"),            // Frontier Field
    ("NPqxnokM9d", "America/Los_Angeles"),         // Titan Stadium
    ("NPqxy6XQ9d", "America/Chicago"),             // Children's Mercy Park
    ("NWMW84L5lz", "America/New_York"),            // Red Bull Arena
    ("NWMW8ZN5lz", "America/New_York"),            // Subaru Park
    ("NWMWoE7Mlz", "America/New_York"),            // MSU Soccer Park
    ("Oa5wKXY514", "America/Los_Angeles"),         // Snapdragon Stadium
    ("Oa5wdz9q14", "America/Los_Angeles"),         // Cheney Stadium
    ("Pk5L6mmQOW", "America/Chicago"),             // Children's Mercy Victory Field
    ("Vj58W84M8n", "America/Los_Angeles"),         // PayPal Park
    ("a35rBro5L6", "America/Los_Angeles"),         // UW Medicine Pitch at Memorial Stadium
    ("e7MzlRjqr0", "America/Denver"),              // America First Field
    ("eVq3ZzV5WO", "America/New_York"),            // Icahn Stadium
    ("eVq3alGMWO", "America/Chicago"),             // Toyota Stadium
    ("gOMna3xQwN", "America/New_York"),            // Osceola Heritage Park
    ("gOMnlReqwN", "America/Los_Angeles"),         // Moda Field
    ("gjMN7lK5Kp", "America/New_York"),            // Segra Field
    ("gpMOoayMzy", "America/New_York"),            // Yurcak Field
    ("gpMOrLOQzy", "America/New_York"),            // WakeMed Soccer Park
    ("gpMOzPrQzy", "America/New_York"),            // Camping World Stadium
    ("gpMOzdEQzy", "America/Chicago"),             // Soldier Field
    ("jYQJXZd5GR", "America/Los_Angeles"),         // One Spokane Stadium
    ("p6qb18650G", "America/Denver"),              // Centennial Stadium
    ("p6qbX06M0G", "America/Los_Angeles"),         // Providence Park
    ("raMyKkeqd2", "America/New_York"),            // Daytona International Speedway Stadium
    ("vzqoGO7qap", "America/New_York"),            // Maryland SoccerPlex
    ("vzqoJrj5ap", "America/New_York"),            // Inter&Co Stadium
    ("wvq9p1Y5Wn", "America/Los_Angeles"),         // Dignity Health Sports Park
    ("wvq9p775Wn", "America/New_York"),            // Gillette Stadium
    ("xW5p3L0Mg1", "America/Chicago"),             // CPKC Stadium
    ("xW5pwORMg1", "America/New_York"),            // Audi Field
];

/// The zone of each state, and whether some of the state has another. If so, it's the one
/// that most of its people have.
const STATES: [(&str, &str, bool); 51] = [
    ("Alabama", "America/Chicago", false),
    ("Alaska", "America/Anchorage", true),
    ("Arizona", "America/Phoenix", true),
    ("Arkansas", "America/Chicago", false),
    ("California", "America/Los_Angeles", false),
    ("Colorado", "America/Denver", false),
    ("Connecticut", "America/New_York", false),
    ("Delaware", "America/New_York", false),
    ("District of Columbia", "America/New_York", false),
    ("Florida", "America/New_York", true),
    ("Georgia", "America/New_York", false),
    ("Hawaii", "Pacific/Honolulu", false),
    ("Idaho", "America/Boise", true),
    ("Illinois", "America/Chicago", false),
    ("Indiana", "America/Indiana/Indianapolis", true),
    ("Iowa", "America/Chicago", false),
    ("Kansas", "America/Chicago", true),
    ("Kentucky", "America/New_York", true),
    ("Louisiana", "America/Chicago", false),
    ("Maine", "America/New_York", false),
    ("Maryland", "America/New_York", false),
    ("Massachusetts", "America/New_York", false),
    ("Michigan", "America/Detroit", true),
    ("Minnesota", "America/Chicago", false),
    ("Mississippi", "America/Chicago", false),
    ("Missouri", "America/Chicago", false),
    ("Montana", "America/Denver", false),
    ("Nebraska", "America/Chicago", true),
    ("Nevada", "America/Los_Angeles", true),
    ("New Hampshire", "America/New_York", false),
    ("New Jersey", "America/New_York", false),
    ("New Mexico", "America/Denver", false),
    ("New York", "America/New_York", false),
    ("North Carolina", "America/New_York", false),
    ("North Dakota", "America/Chicago", true),
    ("Ohio", "America/New_York", false),
    ("Oklahoma", "America/Chicago", false),
    ("Oregon", "America/Los_Angeles", true),
    ("Pennsylvania", "America/New_York", false),
    ("Rhode Island", "America/New_York", false),
    ("South Carolina", "America/New_York", false),
    ("South Dakota", "America/Chicago", true),
    ("Tennessee", "America/Chicago", true),
    ("Texas", "America/Chicago", true),
    ("Utah", "America/Denver", false),
    ("Vermont", "America/New_York", false),
    ("Virginia", "America/New_York", false),
    ("Washington", "America/Los_Angeles", false),
    ("West Virginia", "America/New_York", false),
    ("Wisconsin", "America/Chicago", false),
    ("Wyoming", "America/Denver", false),
];

/// The time zone of every match, by its ID. What we have checked comes first, then the
/// state that ASA says the stadium is in, and then where the home team usually plays.
#[derive(PartialEq, Debug, Default)]
pub struct Zones {
    matches: BTreeMap<String, &'static str>,
    unsure: BTreeSet<String>,
}

impl Zones {
    pub fn new(stages: &[(&'static catalog::Stage, Stage)], stadiums: &Stadiums) -> Self {
        let mut homes: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
        let regular = stages.iter().filter(|(stage, _)| stage.league.is_some());
        for m in regular.flat_map(|(_, record)| &record.matches) {
            if let Some((zone, _)) = located(m, stadiums) {
                *homes.entry(&m.home).or_default().entry(zone).or_default() += 1;
            }
        }
        let usual = |team: &str| {
            let zones = homes.get(team)?.iter();
            zones
                .max_by_key(|(_, times)| **times)
                .map(|(zone, _)| *zone)
        };

        let mut zones = Self::default();
        for m in stages.iter().flat_map(|(_, record)| &record.matches) {
            let (zone, source) = match located(m, stadiums) {
                Some((zone, true)) => (Some(zone), None),
                Some((zone, false)) => (Some(zone), Some("from its state")),
                None => (usual(&m.home), Some("from the home team")),
            };
            // ASA can add the stadium before kickoff.
            let settled = m.stadium.is_some() || m.status == Status::FullTime;
            if let Some(source) = source.filter(|_| settled) {
                let place = name(m, stadiums);
                zones.unsure.insert(match zone {
                    Some(zone) => format!("{place} ({zone}, {source})"),
                    None => format!("{place} (unknown)"),
                });
            }
            if let Some(zone) = zone {
                zones.matches.insert(m.id.clone(), zone);
            }
        }
        zones
    }

    pub fn get(&self, m: &Match) -> Option<&'static str> {
        self.matches.get(&m.id).copied()
    }

    /// The day a match kicked off where it was played, or in UTC if nothing says where
    /// that was.
    pub fn day(&self, m: &Match) -> Date {
        day(m.kickoff, self.get(m).unwrap_or("UTC"))
    }

    /// The stadiums whose zone is a guess or unknown, and the finished matches without a
    /// stadium. They belong on the lists above.
    pub fn unsure(&self) -> impl Iterator<Item = &String> {
        self.unsure.iter()
    }
}

/// Whether we have checked a stadium's zone, so that ASA needn't be asked where it is.
pub fn is_listed(stadium: &str) -> bool {
    ZONES.iter().any(|(other, _)| *other == stadium)
}

/// The date of a kickoff in a time zone, as "Jan 2, 2006".
pub fn date(kickoff: Timestamp, zone: &str) -> String {
    day(kickoff, zone).strftime("%b %-d, %Y").to_string()
}

fn day(kickoff: Timestamp, zone: &str) -> Date {
    let zone = TimeZone::get(zone).expect("the program has every zone on the lists");
    zone.to_datetime(kickoff).date()
}

/// The zone of the place where a match is played, and whether it's certain.
fn located(m: &Match, stadiums: &Stadiums) -> Option<(&'static str, bool)> {
    let corrected = CORRECTED.iter().find(|(id, _)| *id == m.id);
    let stadium = m.stadium.as_deref();
    let stadium = stadium.or(corrected.map(|(_, stadium)| *stadium))?;
    if let Some((_, zone)) = ZONES.iter().find(|(id, _)| *id == stadium) {
        return Some((zone, true));
    }
    let state = &stadiums.get(stadium)?.state;
    let (_, zone, has_another) = STATES.iter().find(|(name, ..)| name == state)?;
    Some((zone, !has_another))
}

fn name(m: &Match, stadiums: &Stadiums) -> String {
    let Some(id) = &m.stadium else {
        return format!("match {}", m.id);
    };
    match stadiums.get(id).map(|stadium| stadium.name.as_str()) {
        None | Some("") => format!("stadium {id}"),
        Some(name) => format!("stadium {id}, {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::STAGES;
    use crate::records::Stadium;

    fn at(id: &str, stadium: Option<&str>, home: &str, status: &str) -> Match {
        let m = serde_json::json!({
            "id": id, "kickoff": "2027-02-07T01:30:00Z", "home": home, "away": "b",
            "status": status, "stadium": stadium,
        });
        serde_json::from_value(m).unwrap()
    }

    fn zones(matches: Vec<Match>, stadiums: &[(&str, &str, &str)]) -> Zones {
        let stage = STAGES.iter().find(|stage| stage.league.is_some()).unwrap();
        let changed = Timestamp::UNIX_EPOCH;
        let stadiums = stadiums.iter().map(|(id, name, state)| {
            let stadium = Stadium {
                name: (*name).into(),
                state: (*state).into(),
                asked: changed,
            };
            ((*id).to_owned(), stadium)
        });
        Zones::new(&[(stage, Stage { changed, matches })], &stadiums.collect())
    }

    #[test]
    fn a_late_kickoff_is_dated_where_it_was_played() {
        let kickoff: Timestamp = "2016-04-17T02:30:00Z".parse().unwrap();
        assert_eq!(date(kickoff, "America/Los_Angeles"), "Apr 16, 2016");
        assert_eq!(date(kickoff, "UTC"), "Apr 17, 2016");
    }

    #[test]
    fn the_program_has_every_zone() {
        let states = STATES.iter().map(|(_, zone, _)| zone);
        for zone in ZONES.iter().map(|(_, zone)| zone).chain(states) {
            assert!(TimeZone::get(zone).is_ok(), "{zone}");
        }
    }

    #[test]
    fn a_zone_comes_from_the_list_then_the_state_then_the_home_team() {
        let matches = vec![
            // Most of its home matches are in Portland.
            at("home", Some("p6qbX06M0G"), "a", "FullTime"),
            at("home again", Some("p6qbX06M0G"), "a", "FullTime"),
            at("home at last", Some("p6qbX06M0G"), "a", "FullTime"),
            at("moved", Some("xW5pwORMg1"), "a", "FullTime"),
            at("Xj5YPveRMb", None, "a", "FullTime"),
            at("utah", Some("in Utah"), "a", "PreMatch"),
            at("texas", Some("in Texas"), "a", "PreMatch"),
            at("nowhere", Some("no state"), "a", "PreMatch"),
            at("unlisted", Some("new"), "a", "PreMatch"),
            at("later", None, "a", "PreMatch"),
            at("played", None, "a", "FullTime"),
            at("stranger", Some("newer"), "c", "PreMatch"),
        ];
        let stadiums = [
            ("in Utah", "One", "Utah"),
            ("in Texas", "Two", "Texas"),
            ("no state", "Three", ""),
            // What we have checked comes first.
            ("p6qbX06M0G", "Four", "Texas"),
        ];
        let zones = zones(matches.clone(), &stadiums);
        let [west, east] = ["America/Los_Angeles", "America/New_York"].map(Some);
        let found: Vec<_> = matches.iter().map(|m| zones.get(m)).collect();
        assert_eq!(found[..5], [west, west, west, east, east]);
        assert_eq!(
            found[5..7],
            [Some("America/Denver"), Some("America/Chicago")]
        );
        assert_eq!(found[7..], [west, west, west, west, None]);
        assert_eq!(zones.day(&matches[6]).to_string(), "2027-02-06");
        assert_eq!(zones.day(&matches[11]).to_string(), "2027-02-07");
        let unsure: Vec<_> = zones.unsure().collect();
        assert_eq!(
            unsure,
            [
                "match played (America/Los_Angeles, from the home team)",
                "stadium in Texas, Two (America/Chicago, from its state)",
                "stadium new (America/Los_Angeles, from the home team)",
                "stadium newer (unknown)",
                "stadium no state, Three (America/Los_Angeles, from the home team)",
            ]
        );
    }
}
