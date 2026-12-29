//! The forecast of the regular season, and of the Playoffs.

use super::*;

const LAB_DATA: &str = "/forecast/data/2026-regular-season.json";
const RECENT_FORM: &str = "/forecast/xg-poisson-recent-form-v1";

/// A regular season in progress has a forecast page for each model, which the
/// season engine draws from its data file, as the browser does. This
/// covers which changes draw them again, and that they end with the season.
#[test]
fn the_forecast_has_a_page_for_each_model_until_the_season_is_over() {
    type Change = fn(&mut Vec<Match>);
    let site = load_clinching(3);
    let drawn = rebuild(&site, "three played");
    for address in [FORECAST, LAB_DATA, RESULTS_MODEL, RECENT_FORM] {
        assert!(drawn.contains(&address.into()), "{address}: {drawn:?}");
    }
    let page = body(&site, FORECAST);
    assert!(page.contains("<h1>2026 playoff and Shield odds</h1>"));
    assert!(page.contains(r#"<a href="/forecast" aria-current="page">Forecast</a>"#));
    assert!(page.contains(r#"data-scenario-data="/forecast/data/2026-regular-season.json""#));
    assert!(page.contains(r#"data-scenario-model="xg-poisson-schedule-load-carry-over-v2""#));
    let page = body(&site, RESULTS_MODEL);
    assert!(page.contains(r#"<a href="/forecast" aria-current="true">Forecast</a>"#));
    assert!(page.contains(r#"data-scenario-data="/forecast/data/2026-regular-season.json""#));
    let redirects = body(&site, "/_redirects");
    // The default model's address, and those that the lab no longer has.
    for model in [
        "xg-poisson-schedule-load-carry-over-v2",
        "xg-poisson-schedule-load-carry-over-v1",
        "current-pace-v1",
    ] {
        let line = format!("{FORECAST}/{model} {FORECAST} 303");
        assert!(redirects.contains(&line), "{line}: {redirects}");
    }
    // Where they were before.
    let below = |address: &str| address.trim_start_matches(FORECAST).to_owned();
    for (old, new) in [
        (below(FORECAST), FORECAST),
        (below(RESULTS_MODEL), RESULTS_MODEL),
        ("/data/lab.json".into(), LAB_DATA),
    ] {
        let line = format!("{LIVE}/forecast{old} {new} 301\n");
        assert!(redirects.contains(&line), "{line}: {redirects}");
    }

    // A page has only its own model's numbers, so xG doesn't draw the pages of
    // the models that use only results.
    let cases: [(&str, &[&str], &[&str], Change); 3] = [
        (
            "score",
            &[FORECAST, LAB_DATA, RESULTS_MODEL, RECENT_FORM],
            &[],
            |m| {
                m[0].score = Some([2, 0]);
            },
        ),
        (
            "xg",
            &[FORECAST, LAB_DATA, RECENT_FORM],
            &[RESULTS_MODEL],
            |m| {
                m[0].xg = Some(Xg {
                    all: [1.5, 0.5],
                    points: None,
                    penalty: None,
                });
            },
        ),
        ("stadium", &[], &[FORECAST, LAB_DATA, RESULTS_MODEL], |m| {
            m[10].stadium = Some("another".into());
        }),
    ];
    for (what, redrawn, kept, edit) in cases {
        change_season(&site, "2026", edit);
        let drawn = rebuild(&site, what);
        for address in redrawn {
            assert!(drawn.contains(&(*address).into()), "{what}: {address}");
        }
        for address in kept {
            assert!(!drawn.contains(&(*address).into()), "{what}: {address}");
        }
    }

    change_season(&site, "2026", |m| {
        for m in m.iter_mut().skip(6) {
            m.status = Status::FullTime;
            m.score = Some([0, 0]);
        }
    });
    rebuild(&site, "over");
    let built = site.saved.built().unwrap().unwrap();
    for address in [LAB_DATA, RESULTS_MODEL] {
        assert!(!built.contains_key(address), "{address}");
    }
    // This season has no Playoffs, so nothing is left to forecast.
    assert!(body(&site, FORECAST).contains("<h1>An early look at 2027</h1>"));
    let redirects = body(&site, "/_redirects");
    let line = format!("{RESULTS_MODEL} {FORECAST} 307\n");
    assert!(redirects.contains(&line), "{line}: {redirects}");
}

const PLAYOFFS_LAB_DATA: &str = "/forecast/data/2026-playoffs.json";

/// The current Playoffs have a forecast from the moment the regular season's
/// table is final until they are over, at the same address as the regular season's.
/// This covers which changes draw them again, the odds being withheld, and the end.
#[test]
fn the_playoffs_have_a_forecast_until_they_are_over() {
    let site = load_before_playoffs_with(PLACES);
    let drawn = rebuild(&site, "first");
    for address in [FORECAST, PLAYOFFS_LAB_DATA, RESULTS_MODEL] {
        assert!(drawn.contains(&address.into()), "{address}: {drawn:?}");
    }
    let page = body(&site, FORECAST);
    assert!(
        page.contains("<title>2026 NWSL championship forecast"),
        "{page}"
    );
    assert!(page.contains(r#"<a href="/forecast" aria-current="page">Forecast</a>"#));
    assert!(page.contains("<h1>2026 championship odds</h1>"));
    assert!(
        page.contains("Four teams left. The semifinals are next."),
        "{page}"
    );
    assert!(page.contains(r#"data-scenario-kind="playoffs""#));
    let lab: serde_json::Value = serde_json::from_str(&body(&site, PLAYOFFS_LAB_DATA)).unwrap();
    // Teams are numbered in order of ID.
    assert_eq!(lab["seeds"], serde_json::json!([1, 2, 0, 3]), "{lab}");
    assert!(lab.get("warning").is_none(), "{lab}");
    let redirects = body(&site, "/_redirects");
    for line in [
        "/seasons/2026/regular-season/forecast /forecast 301",
        "/seasons/2026/playoffs/forecast /forecast 301",
        "/seasons/2026/playoffs/forecast/data/lab.json /forecast/data/2026-playoffs.json 301",
        "/forecast/xg-poisson-schedule-load-carry-over-v2 /forecast 303",
        "/forecast/xg-poisson-schedule-load-carry-over-v1 /forecast 303",
        "/forecast/current-pace-v1 /forecast 303",
        "/seasons/2026/regular-season/schedule-difficulty /seasons/2026/regular-season 307",
    ] {
        assert!(redirects.contains(line), "{line}: {redirects}");
    }

    // When ASA's last answer about the Playoffs couldn't be used, so are the odds.
    let fail = |failed: bool| {
        let mut checks = site.folder.checks().unwrap();
        let times = checks.entry("2026/playoffs".into()).or_default();
        times.matches_failed = failed.then(|| "2026-05-02T00:00:00Z".parse().unwrap());
        site.folder.save_checks(&checks).unwrap();
    };
    fail(true);
    rebuild(&site, "failed");
    let lab: serde_json::Value = serde_json::from_str(&body(&site, PLAYOFFS_LAB_DATA)).unwrap();
    let warning = lab["warning"].as_str().unwrap_or_default();
    assert!(warning.contains("may be out of date"), "{lab}");
    fail(false);

    // Each model's seed hashes the match in each slot, so a listed match draws every
    // page again.
    list_playoffs(
        &site,
        vec![knockout(
            "two",
            "2026-05-09T20:00:00Z",
            [WASHINGTON, CHICAGO],
            None,
        )],
    );
    let drawn = rebuild(&site, "one semifinal");
    for address in [FORECAST, PLAYOFFS_LAB_DATA, RESULTS_MODEL] {
        assert!(drawn.contains(&address.into()), "{address}: {drawn:?}");
    }

    // A level match without a shootout leaves the odds withheld.
    let mut level = finished_semifinal(None);
    level.score = Some([1, 1]);
    list_playoffs(&site, vec![level]);
    rebuild(&site, "level");
    let lab: serde_json::Value = serde_json::from_str(&body(&site, PLAYOFFS_LAB_DATA)).unwrap();
    let warning = lab["warning"].as_str().unwrap_or_default();
    assert!(
        warning.contains("disagree with the verified bracket"),
        "{lab}"
    );
    assert!(lab["models"][0].get("advance").is_none(), "{lab}");
    assert!(body(&site, FORECAST).contains("Championship odds are withheld"));

    let mut finished = finished_semifinal(None);
    finished.score = Some([2, 1]);
    let final_match = knockout(
        "three",
        "2026-05-16T20:00:00Z",
        [PORTLAND, WASHINGTON],
        Some([1, 0]),
    );
    let second = knockout(
        "two",
        "2026-05-09T20:00:00Z",
        [WASHINGTON, CHICAGO],
        Some([2, 1]),
    );
    list_playoffs(&site, vec![finished, second, final_match]);
    rebuild(&site, "over");
    let built = site.saved.built().unwrap().unwrap();
    for address in [PLAYOFFS_LAB_DATA, RESULTS_MODEL] {
        assert!(!built.contains_key(address), "{address}");
    }
    // The same address has an early look at the next season until its schedule is out.
    let page = body(&site, FORECAST);
    assert!(page.contains("<h1>An early look at 2027</h1>"), "{page}");
    assert!(page.contains("The full forecast starts when the schedule is out."));
}
