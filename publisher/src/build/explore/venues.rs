//! The time zone of each stadium, so that a match has the date it had where it was
//! played. The IDs are ASA's, which keep through a stadium's new names.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::records::{Match, Status};

/// ASA lists no stadium for these matches, both at Inter&Co Stadium.
const CORRECTED: [(&str, &str); 2] = [("Xj5YPveRMb", "vzqoJrj5ap"), ("KXMeXv6vQ6", "vzqoJrj5ap")];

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

/// The date of a kickoff where it was played, as "Jan 2, 2006", or None for a
/// stadium that isn't on the list.
pub fn date(kickoff: Timestamp, stadium: Option<&str>, id: &str) -> Option<String> {
    let day = day_there(kickoff, stadium, id)?;
    Some(day.strftime("%b %-d, %Y").to_string())
}

/// The day a match kicked off where it was played, or in UTC if its stadium isn't on the
/// list.
pub fn day(m: &Match) -> Date {
    day_there(m.kickoff, m.stadium.as_deref(), &m.id)
        .unwrap_or_else(|| TimeZone::UTC.to_datetime(m.kickoff).date())
}

/// What has to be added to the lists above, if anything: each stadium that isn't there,
/// and each finished match without one.
pub fn missing<'a>(matches: impl IntoIterator<Item = &'a Match>) -> BTreeSet<String> {
    let unplaced = matches
        .into_iter()
        .filter(|m| day_there(m.kickoff, m.stadium.as_deref(), &m.id).is_none());
    unplaced
        .filter_map(|m| match &m.stadium {
            Some(stadium) => Some(format!("stadium {stadium}")),
            // ASA can add it before kickoff.
            None => (m.status == Status::FullTime).then(|| format!("match {}", m.id)),
        })
        .collect()
}

fn day_there(kickoff: Timestamp, stadium: Option<&str>, id: &str) -> Option<Date> {
    let corrected = CORRECTED.iter().find(|(other, _)| *other == id);
    let stadium = stadium.or(corrected.map(|(_, stadium)| *stadium))?;
    let (_, zone) = ZONES.iter().find(|(other, _)| *other == stadium)?;
    let zone = TimeZone::get(zone).expect("the program has every zone on the list");
    Some(zone.to_datetime(kickoff).date())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_kickoff_is_dated_where_it_was_played() {
        let kickoff: Timestamp = "2016-04-17T02:30:00Z".parse().unwrap();
        let date = |stadium| super::date(kickoff, Some(stadium), "match");
        assert_eq!(date("p6qbX06M0G").as_deref(), Some("Apr 16, 2016"));
        assert_eq!(date("xW5pwORMg1").as_deref(), Some("Apr 16, 2016"));
        assert_eq!(date("unknown"), None);
        assert_eq!(
            super::date(kickoff, None, "Xj5YPveRMb").as_deref(),
            Some("Apr 16, 2016")
        );
    }

    #[test]
    fn a_day_is_in_utc_only_where_the_stadium_is_unknown() {
        let day = |stadium: &str| {
            let m = serde_json::json!({
                "id": "match", "kickoff": "2023-11-12T01:00:00Z", "home": "a", "away": "b",
                "status": "FullTime", "stadium": stadium,
            });
            super::day(&serde_json::from_value(m).unwrap()).to_string()
        };
        assert_eq!(day("Oa5wKXY514"), "2023-11-11");
        assert_eq!(day("unknown"), "2023-11-12");
    }

    #[test]
    fn stadiums_to_add_are_named_once() {
        let m = |id: &str, status: &str, stadium: Option<&str>| -> Match {
            let m = serde_json::json!({
                "id": id, "kickoff": "2027-03-13T01:00:00Z", "home": "a", "away": "b",
                "status": status, "stadium": stadium,
            });
            serde_json::from_value(m).unwrap()
        };
        let matches = [
            m("known", "PreMatch", Some("Oa5wKXY514")),
            m("one", "PreMatch", Some("new")),
            m("two", "FullTime", Some("new")),
            m("later", "PreMatch", None),
            m("played", "FullTime", None),
            m("Xj5YPveRMb", "FullTime", None),
        ];
        let missing: Vec<_> = missing(&matches).into_iter().collect();
        assert_eq!(missing, ["match played", "stadium new"]);
    }
}
