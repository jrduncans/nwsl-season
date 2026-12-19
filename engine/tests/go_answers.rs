//! The engine agrees with the Go search it replaced, wherever Go finished.

mod common;

use common::{Answer, Cutoff, Recording, on_all_cores, recording};
use nwsl_engine::clinching::{
    Clinched, MatchdayOutcome, StatusOutcome, WithoutHelp, matchday, status,
};
use std::collections::BTreeSet;

fn masks(digits: &str) -> BTreeSet<Vec<u8>> {
    digits
        .split_whitespace()
        .map(|d| d.bytes().map(|b| b - b'0').collect())
        .collect()
}

/// Whether every scenario in `narrow` is inside one of `wide`.
fn covered(narrow: &BTreeSet<Vec<u8>>, wide: &[Vec<u8>]) -> bool {
    narrow.iter().all(|n| {
        wide.iter()
            .any(|w| w.len() == n.len() && w.iter().zip(n).all(|(w, n)| w & n == *n))
    })
}

fn check_status(go: &Answer, engine: &StatusOutcome) {
    let status = match engine.status {
        Clinched::Clinched => "clinched",
        Clinched::NotClinched => "not_clinched",
        Clinched::Tiebreak => "unresolved",
    };
    assert_eq!(go.status, status);
    // Go's adapter names the method from these two counts.
    let bound = engine.ahead >= go.places || engine.within_reach < go.places;
    assert_eq!(go.method == "cheap_bound", bound);
    if go.without_help == "stopped" {
        return;
    }
    let (state, wins) = match engine.without_help {
        Some(WithoutHelp::Wins(wins)) => ("guaranteed", wins),
        Some(WithoutHelp::Impossible) => ("impossible", 0),
        Some(WithoutHelp::Tiebreak) => ("tiebreak", 0),
        None => ("", 0),
    };
    assert_eq!((go.without_help.as_str(), go.wins), (state, wins));
}

fn check_matchday(go: &Answer, engine: &MatchdayOutcome) {
    assert!(!engine.stopped);
    let clinches = masks(&go.clinches);
    let eliminates = go.eliminates.as_deref().map(masks);
    if go.stopped {
        // What Go had proved must still be in the answer.
        assert!(covered(&clinches, &engine.clinches));
        if let Some(eliminates) = eliminates {
            assert_eq!(go.already_eliminated, engine.already_eliminated);
            assert!(covered(&eliminates, &engine.eliminates));
        }
        return;
    }
    let state = if engine.already_clinched {
        "already_clinched"
    } else if engine.clinching_results > 0 {
        "can_clinch"
    } else if engine.tiebreak_results > 0 {
        "tiebreak_dependent"
    } else {
        "cannot_clinch"
    };
    assert_eq!(go.state, state);
    assert_eq!(go.clinching_results, engine.clinching_results);
    assert_eq!(go.tiebreak_results, engine.tiebreak_results);
    assert_eq!(clinches, engine.clinches.iter().cloned().collect());
    if let Some(eliminates) = eliminates {
        assert_eq!(go.already_eliminated, engine.already_eliminated);
        assert_eq!(eliminates, engine.eliminates.iter().cloned().collect());
    }
}

/// Checks a cutoff and returns the most steps one season outcome took.
fn check(recording: &Recording, cutoff: &Cutoff) -> u64 {
    let mut most = 0;
    for go in &cutoff.answers {
        let request = recording.request(cutoff, go);
        let settled = status(&request).unwrap();
        let searched = matchday(&request).unwrap();
        let name = format!(
            "{} {} top {}",
            cutoff.name, recording.teams[go.team], go.places
        );
        let result = std::panic::catch_unwind(|| {
            check_status(go, &settled.outcomes[0]);
            check_matchday(go, &searched.outcomes[0]);
        });
        assert!(result.is_ok(), "{name}: {go:?}\n{settled:?}\n{searched:?}");
        most = most.max(settled.work.steps).max(searched.work.steps);
    }
    most
}

#[test]
fn same_answers_as_the_go_search() {
    let recording = recording();
    let most = on_all_cores(&recording.cutoffs, |cutoff| check(&recording, cutoff));
    assert!(most.len() > 50);
    // Far from the limit of 50 million steps, where a calculation stops.
    let most = most.into_iter().max().unwrap();
    println!("the hardest season outcome took {most} steps");
    assert!(most < 1_000_000, "{most} steps");
}
