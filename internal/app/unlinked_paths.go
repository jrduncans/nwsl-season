package app

import (
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/forecast"
)

// UnlinkedPaths lists, from the site root, the addresses that no page has to
// link: each stage's tools, which redirect once the stage is decided, addresses
// the site used to have, and Compare teams for each season, because /explore
// shows one of them and explore.js can still name it in the address. A copy of
// the site needs them for remembered and shared links. Many answer 404 or are
// pages at any one time. A last segment of "*" stands for any name: the application answers the
// literal address as it does every other, so its redirect holds for all.
//
// A renamed team's former slugs aren't listed, because no team has one yet;
// TestUnlinkedPathsCoverFormerSlugs fails when one does.
func UnlinkedPaths() []string {
	var paths []string
	for _, entry := range competition.PublicEntries() {
		if entry.Stage == defaultStage {
			paths = append(paths, "/explore/"+entry.Season)
		}
		stage := stageURL(entry.Season, entry.Slug)
		for _, suffix := range []string{"/fixtures", "/schedule-difficulty", "/forecast", "/clinching", "/model-evaluation"} {
			paths = append(paths, stage+suffix)
		}
		for _, model := range forecast.AcceptedIDs() {
			paths = append(paths, stage+"/forecast/"+model)
		}
		paths = append(paths, clinchingPath(entry.Season, entry.Slug, clinchingRoute{View: clinchingViewTeam, Team: "*"}))
	}
	return paths
}
