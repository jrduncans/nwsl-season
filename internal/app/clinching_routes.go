package app

import "net/http"

// clinchingPatterns are the clinching page's paths after /clinching: this
// matchday, then one team's season. A team's page with assumed results goes
// through the scenario endpoint instead (scenario_api.go).
var clinchingPatterns = []string{"", "/{team}"}

// clinchingRoute is what a clinching path selects.
type clinchingRoute struct {
	View string
	// Team is the team page's slug.
	Team string
}

// parseClinchingRoute reads r's clinching path.
func parseClinchingRoute(r *http.Request) clinchingRoute {
	if team := r.PathValue("team"); team != "" {
		return clinchingRoute{View: clinchingViewTeam, Team: team}
	}
	return clinchingRoute{View: clinchingViewNextMatchday}
}

// clinchingPath is a clinching page's path from the site root.
func clinchingPath(season, stageSlug string, route clinchingRoute) string {
	target := stageURL(season, stageSlug) + "/clinching"
	if route.View == clinchingViewTeam {
		target += "/" + route.Team
	}
	return target
}
