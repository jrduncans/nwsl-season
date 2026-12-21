//! How Explore's addresses name teams, as in
//! `/explore/head-to-head/portland-thorns/gotham-fc`.

use std::collections::{BTreeMap, BTreeSet};

use crate::records::Team;

/// Each known team's name in addresses, so that one ASA renames keeps its pages.
/// A team that isn't here, such as a new expansion club, takes one made from its
/// name. Go's `exploreTeamSlugs` has the same list.
const FIXED: [(&str, &str); 19] = [
    ("kRQa8JOqKZ", "angel-city"),
    ("315VnJ759x", "bay-fc"),
    ("4wM4Ezg5jB", "boston-breakers"),
    ("odMX2OJqYL", "boston-legacy"),
    ("KPqjw8PQ6v", "chicago-stars"),
    ("2lqRn34qr0", "denver-summit"),
    ("kRQaWa15KZ", "fc-kansas-city"),
    ("4JMAk47qKg", "houston-dash"),
    ("4wM4rZdqjB", "kansas-city-current"),
    ("raMyrr25d2", "gotham-fc"),
    ("zeQZeazqKw", "north-carolina-courage"),
    ("XVqKeVKM01", "orlando-pride"),
    ("Pk5LeeNqOW", "portland-thorns"),
    ("eV5DR6YQKn", "racing-louisville"),
    ("7VqG1lYMvW", "san-diego-wave"),
    ("7vQ7BBzqD1", "seattle-reign"),
    ("eV5D2w9QKn", "utah-royals"),
    ("aDQ0lzvQEv", "washington-spirit"),
    ("xW5pwDBMg1", "western-new-york-flash"),
];

/// The name in addresses of each of these teams. Two teams whose names make the
/// same one are numbered in order of ID.
pub fn slugs<'a>(teams: &BTreeMap<&'a String, &Team>) -> BTreeMap<&'a String, String> {
    let mut taken: BTreeSet<String> = FIXED.iter().map(|(_, slug)| (*slug).into()).collect();
    let mut slugs = BTreeMap::new();
    for (id, team) in teams {
        if let Some((_, slug)) = FIXED.iter().find(|(fixed, _)| fixed == id) {
            slugs.insert(*id, (*slug).into());
            continue;
        }
        let base = slug_of(&team.name);
        let mut slug = base.clone();
        for n in 2.. {
            if !taken.contains(&slug) {
                break;
            }
            slug = format!("{base}-{n}");
        }
        taken.insert(slug.clone());
        slugs.insert(*id, slug);
    }
    slugs
}

/// The name in addresses of every team that has one of its own, and of each of
/// these teams.
pub fn every(teams: &BTreeMap<&String, &Team>) -> BTreeMap<String, String> {
    let fixed = FIXED
        .iter()
        .map(|(id, slug)| ((*id).to_owned(), (*slug).to_owned()));
    let named = slugs(teams)
        .into_iter()
        .map(|(id, slug)| (id.clone(), slug));
    fixed.chain(named).collect()
}

/// Lowercase letters and digits, joined by hyphens, without "FC" at the end.
fn slug_of(name: &str) -> String {
    let lower = name.to_lowercase();
    let words = lower.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit());
    let mut words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    if words.len() > 1 && words.last() == Some(&"fc") {
        words.pop();
    }
    if words.is_empty() {
        return "team".into();
    }
    words.join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_makes_a_slug_without_fc() {
        assert_eq!(slug_of("Denver Summit FC"), "denver-summit");
        assert_eq!(slug_of("FC"), "fc");
        assert_eq!(slug_of("Racing Louisville FC 2"), "racing-louisville-fc-2");
        assert_eq!(slug_of("¡!"), "team");
    }

    #[test]
    fn teams_that_make_the_same_slug_are_numbered() {
        let team = |name: &str| Team {
            name: name.into(),
            short_name: String::new(),
            code: String::new(),
        };
        let [a, b, c] = [team("Angel City FC"), team("New FC"), team("New")];
        let ids = ["a".to_owned(), "b".to_owned(), "kRQa8JOqKZ".to_owned()];
        let teams = BTreeMap::from([(&ids[0], &a), (&ids[1], &b), (&ids[2], &c)]);
        let slugs = slugs(&teams);
        let found: Vec<_> = slugs.values().map(String::as_str).collect();
        assert_eq!(found, ["angel-city-2", "new", "angel-city"]);
    }
}
