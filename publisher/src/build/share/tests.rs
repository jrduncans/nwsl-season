use jiff::civil::date;

use super::*;
use crate::catalog::STAGES;

fn stage(key: &str) -> &'static Stage {
    STAGES.iter().find(|stage| stage.key() == key).unwrap()
}

fn final_match() -> MatchFacts<'static> {
    MatchFacts {
        stage: stage("2025/playoffs"),
        round: Some("Semifinals"),
        day: date(2025, 11, 15),
        names: ["Washington Spirit", "Portland Thorns FC"],
        score: Some([1, 1]),
        shootout: Some([3, 4]),
        extra_time: true,
        abandoned: false,
        xg: Some([1.234, 0.5]),
    }
}

fn team() -> TeamFacts<'static> {
    TeamFacts {
        stage: stage("2025/regular-season"),
        name: "Bay FC",
        standing: Some(Standing {
            place: Some(2),
            points: 44,
            record: [13, 5, 8],
            earned: Some("Earned a playoff spot.".into()),
        }),
        is_champion: false,
        chances: None,
        through: None,
    }
}

#[test]
fn the_words_say_what_the_image_shows() {
    let words = |facts| Card::of_match(&facts).words();
    assert_eq!(
        words(final_match()),
        "Washington Spirit 1, Portland Thorns FC 1. 2025 Playoffs · Semifinal. Sat, Nov 15 · xG 1.23–0.50 · Penalties 3–4."
    );
    let extra_time = MatchFacts {
        score: Some([2, 1]),
        shootout: None,
        xg: None,
        ..final_match()
    };
    assert!(words(extra_time).ends_with("Sat, Nov 15 · After extra time."));
    let upcoming = || MatchFacts {
        score: None,
        shootout: None,
        extra_time: false,
        xg: None,
        ..final_match()
    };
    assert_eq!(
        words(upcoming()),
        "Washington Spirit vs Portland Thorns FC. 2025 Playoffs · Semifinal. Sat, Nov 15."
    );
    let abandoned = MatchFacts {
        abandoned: true,
        ..upcoming()
    };
    assert!(words(abandoned).ends_with("Sat, Nov 15 · Abandoned."));

    assert_eq!(
        Card::of_team(team()).words(),
        "Bay FC. 2025 Regular Season. Place: 2nd, Points: 44, Wins–draws–losses: 13–5–8. Earned a playoff spot."
    );
    let champion = |place| {
        let mut facts = team();
        facts.is_champion = true;
        facts.standing.as_mut().unwrap().place = Some(place);
        Card::of_team(facts).words()
    };
    assert!(champion(2).ends_with("13–5–8. Won the championship."));
    assert!(champion(1).ends_with("13–5–8. Won the championship and the Shield."));
    // The rules can't tell its place from another team's.
    let mut level = team();
    level.standing.as_mut().unwrap().place = None;
    assert!(!Card::of_team(level).words().contains("Place"));
}

#[test]
fn a_shootout_decides_which_team_is_brighter() {
    let winner = |facts| match Card::of_match(&facts).body {
        Body::Match { winner, .. } => winner,
        Body::Team { .. } => panic!("it's a match"),
    };
    assert_eq!(winner(final_match()), Some(1));
    let draw = MatchFacts {
        shootout: None,
        ..final_match()
    };
    assert_eq!(winner(draw), None);
}

#[test]
fn an_address_changes_with_what_the_image_says() {
    let page = "/seasons/2025/playoffs/matches/one";
    let address = |facts| Card::of_match(&facts).address(page);
    let first = address(final_match());
    let start = first.strip_prefix("/share/seasons/2025/playoffs/matches/one.");
    let fingerprint = start.unwrap().strip_suffix(".png").unwrap();
    assert_eq!(fingerprint.len(), 12);
    assert_eq!(first, address(final_match()));
    let other = MatchFacts {
        score: Some([2, 1]),
        ..final_match()
    };
    assert_ne!(first, address(other));
}

/// The size in a PNG's header, once each part's checksum has been checked.
fn size(png: &[u8]) -> [u32; 2] {
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    let mut at = 8;
    let mut names = Vec::new();
    while at < png.len() {
        let length = usize::try_from(number(at)).unwrap();
        let mut sum = flate2::Crc::new();
        sum.update(&png[at + 4..at + 8 + length]);
        assert_eq!(sum.sum(), number(at + 8 + length));
        names.push(str::from_utf8(&png[at + 4..at + 8]).unwrap());
        at += length + 12;
    }
    assert_eq!(names, ["IHDR", "PLTE", "IDAT", "IEND"]);
    [number(16), number(20)]
}

#[test]
fn images_are_the_size_that_pages_say() {
    for card in [Card::of_match(&final_match()), Card::of_team(team())] {
        let png = draw(&card).unwrap();
        assert_eq!(size(&png), [1200, 630]);
        assert_eq!(png, draw(&card).unwrap());
        // Some sites skip a preview over a few hundred kilobytes.
        assert!(png.len() < 60_000, "{}", png.len());
    }
}

#[test]
fn the_fonts_have_every_letter_the_site_needs() {
    let teams = [
        include_str!("../../../tests/testdata/2016/teams.json"),
        include_str!("../../../tests/testdata/2026/teams.json"),
    ];
    let mut texts = String::from("0123456789 ·–<>.%,:vsPlacePointsWins–draws–losses");
    texts.push_str("ThroughAbandonedxGChampionshipWon the championship and the Shield");
    for month in 1..=12 {
        let day = date(2026, month, 1);
        texts.push_str(&day.strftime("%a %b").to_string());
    }
    for day in 1..=7 {
        texts.push_str(&date(2026, 1, day).strftime("%a").to_string());
    }
    texts.push_str(stage::AFTER_EXTRA_TIME);
    texts.push_str(&stage::shootout_text([1, 2]));
    for stage in STAGES {
        texts.push_str(&heading(stage));
        for outcome in stage.league.iter().flat_map(|league| league.outcomes) {
            texts.push_str(outcome.label);
            texts.push_str(outcome.phrase);
        }
    }
    for file in teams {
        texts.push_str(file);
    }
    // For teams to come.
    texts.push_str("ÁÉÍÓÚÑÜáéíóúñüçãõâêôàøåäöæß’");
    for weight in [Weight::Medium, Weight::Bold] {
        for letter in texts.chars().filter(|c| !c.is_control()) {
            assert!(weight.font().has(letter), "{weight:?} has no {letter:?}");
        }
    }
}

#[test]
fn long_names_shrink_to_fit_and_letters_are_kerned() {
    let style = Style {
        weight: Weight::Bold,
        size: 100.0,
        ink: Ink::White,
    };
    let long = "Western New York Flash and Friends";
    assert!(style.width(long) > ACROSS);
    let fitted = style.fit(long, ACROSS);
    assert!((fitted.width(long) - ACROSS).abs() < 0.1);
    let short = style.fit("Bay FC", ACROSS);
    assert!((short.size - 100.0).abs() < f32::EPSILON);
    let apart = style.width("A") + style.width("V");
    assert!(style.width("AV") < apart - 1.0);
}

#[test]
fn a_letter_the_font_lacks_leaves_a_box() {
    let mut facts = team();
    facts.name = "松本 FC";
    assert!(draw(&Card::of_team(facts)).is_ok());
}
