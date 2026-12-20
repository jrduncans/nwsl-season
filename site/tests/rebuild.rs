//! Changes records and draws only the pages that the change affects, which has to
//! give the same site as drawing all of them.

mod common;

use common::{Site, load, season_2016};
use nwsl_site::build::saved::Saved;
use nwsl_site::records::{Match, Status, Teams};

const STANDINGS: &str = "/seasons/2016/regular-season";
const MATCHES: &str = "/seasons/2016/regular-season/fixtures";

/// Draws what is affected, checks it against a whole build, and returns the
/// pages that were drawn.
fn rebuild(site: &Site, what: &str) -> Vec<String> {
    let built = site
        .saved
        .build(&site.folder, site.stages, "program")
        .unwrap();
    let directory = site.directory.path().join(format!("whole {what}"));
    let whole = Saved::new(directory);
    whole.build(&site.folder, site.stages, "program").unwrap();
    // A file's name comes from its contents.
    assert_eq!(site.saved.built(), whole.built(), "{what}");
    for name in site.saved.built().unwrap().unwrap().values() {
        site.saved.read(name).unwrap();
    }
    built.drawn
}

#[test]
fn only_affected_pages_are_drawn_and_the_site_is_whole() {
    type Change = fn(&mut Vec<Match>);
    let site = load();
    rebuild(&site, "first");
    assert_eq!(rebuild(&site, "nothing"), [""; 0]);

    let both: &[&str] = &[STANDINGS, MATCHES];
    let cases: [(&str, &[&str], Change); 10] = [
        ("score", both, |m| m[0].score = Some([9, 0])),
        ("xg", both, |m| {
            m[0].xg.as_mut().unwrap().all = [4.5, 0.25];
        }),
        ("xg points", &[STANDINGS], |m| {
            m[0].xg.as_mut().unwrap().points = None;
        }),
        ("no xg", both, |m| m[0].xg = None),
        ("teams", both, |m| {
            let Match { home, away, .. } = &mut m[0];
            std::mem::swap(home, away);
        }),
        ("kickoff", &[MATCHES], |m| {
            m[0].kickoff = "2016-04-16T17:00:00Z".parse().unwrap();
        }),
        ("penalties", &[MATCHES], |m| {
            m[1].xg.as_mut().unwrap().penalty = None;
        }),
        ("matchday", &[MATCHES], |m| m[0].matchday = Some(99)),
        // Neither uses these.
        ("update time", &[], |m| m[0].asa_updated = None),
        ("stadium", &[], |m| m[0].stadium = Some("another".into())),
    ];
    for (what, pages, change) in cases {
        let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
        change(&mut record.matches);
        site.folder.save_stage(season_2016(), &record).unwrap();
        assert_eq!(rebuild(&site, what), pages, "{what}");
    }
}

#[test]
fn a_renamed_team_affects_only_the_pages_that_show_it() {
    let site = load();
    rebuild(&site, "first");
    let rename = |change: fn(&mut Teams)| {
        let mut teams = site.folder.teams().unwrap();
        change(&mut teams);
        site.folder.save_teams(&teams).unwrap();
    };
    rename(|teams| teams.get_mut("aDQ0lzvQEv").unwrap().name = "Spirit".into());
    assert_eq!(rebuild(&site, "renamed"), [STANDINGS, MATCHES]);
    rename(|teams| {
        let team = teams["aDQ0lzvQEv"].clone();
        teams.insert("new".into(), team);
    });
    assert_eq!(rebuild(&site, "added"), [""; 0]);
}

#[test]
fn a_build_that_stopped_partway_is_made_right() {
    let site = load();
    let score = |goals| {
        let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
        record.matches[0].score = Some([goals, 0]);
        site.folder.save_stage(season_2016(), &record).unwrap();
    };
    let drawn = site.directory.path().join("site/drawn.json");
    score(1);
    rebuild(&site, "one");
    let before = std::fs::read(&drawn).unwrap();
    let list = site.saved.built().unwrap().unwrap();
    let pages = [STANDINGS, MATCHES].map(|address| {
        let name = &list[address];
        (name, site.saved.read(name).unwrap())
    });
    score(9);
    rebuild(&site, "nine");
    // As if it had stopped before saving what the pages were drawn from, and
    // before removing the old pages. Then the score went back.
    std::fs::write(&drawn, before).unwrap();
    for (name, body) in pages {
        std::fs::write(site.directory.path().join("site/files").join(name), body).unwrap();
    }
    score(1);
    assert_eq!(rebuild(&site, "one again"), [""; 0]);
}

/// No regular season has an abandoned match, or one without a matchday, so
/// `site-check` can't cover them.
#[test]
fn an_abandoned_match_leaves_the_table_open() {
    let site = load();
    let body = |address: &str| {
        let name = site.saved.built().unwrap().unwrap()[address].clone();
        String::from_utf8(site.saved.read(&name).unwrap()).unwrap()
    };
    rebuild(&site, "first");
    assert!(body(STANDINGS).contains("2016 Regular Season final standings"));
    assert!(body(STANDINGS).contains("playoff bracket"));
    assert!(!body(MATCHES).contains("Abandoned"));

    let mut record = site.folder.stage(season_2016()).unwrap().unwrap();
    record.matches[0].status = Status::Abandoned;
    record.matches[0].matchday = None;
    let path = format!("matches/{}", record.matches[0].id);
    site.folder.save_stage(season_2016(), &record).unwrap();
    assert_eq!(rebuild(&site, "abandoned"), [STANDINGS, MATCHES]);
    assert!(body(STANDINGS).contains(">2016 Regular Season standings<"));
    assert!(!body(STANDINGS).contains("playoff bracket"));
    let list = body(MATCHES);
    let row = list.split("<li ").find(|row| row.contains(&path)).unwrap();
    assert!(row.contains(">vs</a></strong>"), "{row}");
    assert!(list.contains("<h2>Saturday, April 16 "));
    assert!(row.contains(r#" data-heading-date="2016-04-16">"#), "{row}");
    assert!(
        row.contains(r#"<span class="scheduled">Abandoned</span>"#),
        "{row}"
    );
}
