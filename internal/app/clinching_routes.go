package app

import (
	"net/http"
	"strconv"
	"strings"
)

// clinchingPatterns are the clinching page's paths after /clinching. The bare
// path is the next matchday; rest-of-season groups too large to summarize
// have pages of complete scenarios; and seeding names a team, then a finish,
// then that finish's pages of scenarios. Each is a fixed list per data
// update. Seeding with assumed results goes through the scenario endpoint
// instead, with the finish and page after # (scenario_api.go).
var clinchingPatterns = []string{
	"",
	"/" + clinchingViewRestOfSeason,
	"/" + clinchingViewRestOfSeason + "/{team}/{achievement}/{group}",
	"/" + clinchingViewRestOfSeason + "/{team}/{achievement}/{group}/{page}",
	"/" + clinchingViewSeeding,
	"/" + clinchingViewSeeding + "/{team}",
	"/" + clinchingViewSeeding + "/{team}/{finish}",
	"/" + clinchingViewSeeding + "/{team}/{finish}/scenarios",
	"/" + clinchingViewSeeding + "/{team}/{finish}/scenarios/{page}",
}

// clinchingRoute is what a clinching path selects.
type clinchingRoute struct {
	View string
	// Team is a seeding or scenario-group team's slug, empty for the
	// default seeding team.
	Team string
	// Achievement and Group select a rest-of-season scenario group.
	Achievement string
	Group       int
	// Finish is the seeding finish key ("1"…, "miss"), empty for none.
	Finish string
	// Scenarios marks a finish's or group's pages of complete scenarios;
	// Page is the page, from 1.
	Scenarios bool
	Page      int
}

// parseClinchingRoute reads r's clinching path. A page number of 1 or less,
// or a group below 1, matches no page: the first page has no number.
func parseClinchingRoute(r *http.Request) (clinchingRoute, bool) {
	_, rest, _ := strings.Cut(r.URL.Path, "/clinching")
	parts := strings.Split(strings.Trim(rest, "/"), "/")
	route := clinchingRoute{View: clinchingViewNextMatchday, Team: r.PathValue("team"), Achievement: r.PathValue("achievement"), Finish: r.PathValue("finish"), Page: 1}
	if rest == "" {
		return route, true
	}
	route.View = parts[0]
	page := func(value string) bool {
		if value == "" {
			return true
		}
		n, err := strconv.Atoi(value)
		if err != nil || n < 2 || strconv.Itoa(n) != value {
			return false
		}
		route.Page = n
		return true
	}
	switch route.View {
	case clinchingViewRestOfSeason:
		if route.Achievement != "" {
			group, err := strconv.Atoi(r.PathValue("group"))
			if err != nil || group < 1 || strconv.Itoa(group) != r.PathValue("group") {
				return clinchingRoute{}, false
			}
			route.Group, route.Scenarios = group, true
		}
		return route, page(r.PathValue("page"))
	case clinchingViewSeeding:
		route.Scenarios = len(parts) >= 4 && parts[3] == "scenarios"
		if route.Finish != "" {
			if _, err := seedingFinish(route.Finish); err != nil {
				return clinchingRoute{}, false
			}
		}
		return route, page(r.PathValue("page"))
	}
	return clinchingRoute{}, false
}

// clinchingPath is a clinching page's path from the site root.
func clinchingPath(season, stageSlug string, route clinchingRoute) string {
	target := stageURL(season, stageSlug) + "/clinching"
	switch route.View {
	case clinchingViewRestOfSeason:
		target += "/" + clinchingViewRestOfSeason
		if route.Scenarios {
			target += "/" + route.Team + "/" + route.Achievement + "/" + strconv.Itoa(route.Group)
		}
	case clinchingViewSeeding:
		target += "/" + clinchingViewSeeding
		if route.Team != "" {
			target += "/" + route.Team
			if route.Finish != "" {
				target += "/" + route.Finish
				if route.Scenarios {
					target += "/scenarios"
				}
			}
		}
	}
	if route.Scenarios && route.Page > 1 {
		target += "/" + strconv.Itoa(route.Page)
	}
	return target
}
