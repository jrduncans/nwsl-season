package app

import (
	"net/url"
	"slices"
)

// exploreRule is a declarative selection rule shared with explore.js: it
// matches when any alternative matches, and an alternative matches when every
// named parameter, or the view's default for a blank one, is an allowed value.
// An empty alternative always matches; a rule with no alternatives never does.
type exploreRule []map[string][]string

func (rule exploreRule) matches(query url.Values, defaults map[string]string) bool {
	return slices.ContainsFunc(rule, func(alternative map[string][]string) bool {
		for name, allowed := range alternative {
			value := query.Get(name)
			if value == "" {
				value = defaults[name]
			}
			if !slices.Contains(allowed, value) {
				return false
			}
		}
		return true
	})
}

// exploreViewGroup is one view group: its tab opens its first view.
type exploreViewGroup struct {
	Key   string        `json:"key"`
	Label string        `json:"-"`
	Views []exploreView `json:"views"`
}

// exploreView describes one Explore view for the server and, through the
// shared payload's views, for explore.js.
type exploreView struct {
	Key   string `json:"key"`
	Label string `json:"-"`
	// Slug names the view's path, /explore/<slug>; the default view has none
	// and lives at /explore. See exploreViewPath.
	Slug string `json:"slug,omitempty"`
	// TeamSegments counts the teams the view's page can name after its slug:
	// one for a single-team view, two for Head to head's team and opponent.
	// See exploreSelectionHref.
	TeamSegments int `json:"teamSegments,omitempty"`
	// TeamTitle and PairTitle are Title for a page that names its team, and
	// for Head to head its opponent too, with %[1]s for the team's name and
	// %[2]s for the opponent's; TeamDescription and PairDescription likewise.
	TeamTitle       string `json:"teamTitle,omitempty"`
	TeamDescription string `json:"-"`
	PairTitle       string `json:"pairTitle,omitempty"`
	PairDescription string `json:"-"`
	// SeasonSegment views name a season other than their default at the end
	// of their path: /explore/2024, or
	// /explore/match-by-match/portland-thorns/2025, which needs its team.
	// SeasonTitle and SeasonDescription name it with %[1]s; TeamSeasonTitle
	// and TeamSeasonDescription name the team with %[1]s and the season
	// with %[2]s.
	SeasonSegment         bool   `json:"seasonSegment,omitempty"`
	SeasonTitle           string `json:"seasonTitle,omitempty"`
	SeasonDescription     string `json:"-"`
	TeamSeasonTitle       string `json:"teamSeasonTitle,omitempty"`
	TeamSeasonDescription string `json:"-"`
	// SortParams name the parameters that sort the view's table. explore.js
	// keeps them in history state, never in a link, and drops them when it
	// switches views.
	SortParams []string `json:"sortParams,omitempty"`
	// Title and Description are the view page's <title> and meta
	// description. DocumentTitle is Title as the <title> shows it, which
	// explore.js sets when it switches views in place.
	Title         string `json:"-"`
	Description   string `json:"-"`
	DocumentTitle string `json:"title"`
	// Displays are Compare teams' tabs; the first is the default display.
	Displays []exploreDisplay `json:"displays,omitempty"`
	// Defaults supply blank parameters for the view's rules.
	Defaults map[string]string `json:"defaults,omitempty"`
	// PointsOnly matches points-only selections, which ignore the scoring basis.
	PointsOnly exploreRule `json:"pointsOnly,omitempty"`
	// PointsNote matches selections that show points beside the non-penalty basis.
	PointsNote exploreRule `json:"pointsNote,omitempty"`
	// OpponentAdjustment matches selections that offer Adjust for opponents.
	// Elsewhere a carried opponents value is ignored but kept.
	OpponentAdjustment exploreRule `json:"opponentAdjustment,omitempty"`
	// BothBases views carry both scoring bases, so switching basis in place
	// needs no reload.
	BothBases bool `json:"bothBases,omitempty"`
	// A SkipsForecast request renders no forecast benchmarks, so entering a
	// NeedsForecast view from it reloads the page.
	SkipsForecast bool `json:"skipsForecast,omitempty"`
	NeedsForecast bool `json:"needsForecast,omitempty"`
}

type exploreDisplay struct {
	Key   string `json:"key"`
	Label string `json:"-"`
}

// exploreViewGroups lists every Explore view in tab order. The first view of
// the first group is the default view.
var exploreViewGroups = []exploreViewGroup{
	{Key: "teams", Label: "Compare teams", Views: []exploreView{
		{
			Key:               "teams",
			SortParams:        []string{"team-sort", "team-order"},
			Title:             "NWSL teams: actual vs expected",
			Description:       "How each NWSL team's goals, points, and goals allowed compare with xG and xPoints in a season, as a chart, gap, outlier plot, or table.",
			SeasonSegment:     true,
			SeasonTitle:       "%[1]s NWSL teams: actual vs expected",
			SeasonDescription: "How each NWSL team's goals, points, and goals allowed compared with xG and xPoints in %[1]s, as a chart, gap, outlier plot, or table.",
			Displays: []exploreDisplay{
				{"chart", "Actual vs expected"}, {"gap", "Gap to expected"}, {"scatter", "Outlier plot"},
				{"quadrant", "Scored vs allowed"}, {"table", "Table"},
			},
			Defaults:   map[string]string{"display": "chart", "measure": "difference"},
			PointsOnly: exploreRule{{"display": {"chart", "gap", "scatter"}, "measure": {"points"}}},
			PointsNote: exploreRule{{"display": {"table"}}},
		},
	}},
	{Key: "profile", Label: "Team profile", Views: []exploreView{
		{
			Key: "team-rankings", Label: "Rankings", Slug: "rankings",
			Title: "NWSL team rankings", Description: "Where an NWSL team ranked in the league each season, measure by measure.",
			TeamSegments: 1, TeamTitle: "%[1]s rankings by season", TeamDescription: "Where %[1]s ranked in the NWSL each season, measure by measure.",
		},
		{
			Key: "season-trend", Label: "Match by match", Slug: "match-by-match", SortParams: []string{"trend-sort", "trend-order"},
			Title: "NWSL team form match by match", Description: "An NWSL team's results, goals, and xG match by match through a season, with rolling averages.",
			TeamSegments: 1, TeamTitle: "%[1]s match by match", TeamDescription: "%[1]s results, goals, and xG match by match through an NWSL season, with rolling averages.",
			SeasonSegment: true, TeamSeasonTitle: "%[1]s match by match, %[2]s", TeamSeasonDescription: "%[1]s results, goals, and xG match by match through the %[2]s NWSL season, with rolling averages.",
			Defaults:           map[string]string{"trend-view": "balance", "average-series": "goals"},
			PointsOnly:         exploreRule{{"trend-view": {"points"}}, {"trend-view": {"relative"}, "average-series": {"points", "xpoints"}}},
			OpponentAdjustment: exploreRule{{"trend-view": {"balance", "difference", "points"}}},
			NeedsForecast:      true,
		},
		{
			Key: "team-history", Label: "Season by season", Slug: "season-by-season", SortParams: []string{"history-sort", "history-order"},
			Title: "NWSL team history season by season", Description: "An NWSL team's goals, xG, points, and xPoints season by season.",
			TeamSegments: 1, TeamTitle: "%[1]s season by season", TeamDescription: "%[1]s goals, xG, points, and xPoints in every NWSL season.",
			PointsOnly: exploreRule{{"measure": {"points"}}}, PointsNote: exploreRule{{}},
		},
		{
			Key: "head-to-head", Label: "Head to head", Slug: "head-to-head", SortParams: []string{"h2h-sort", "h2h-order"},
			Title: "NWSL head-to-head records", Description: "Every NWSL meeting between two teams, with results, goals, and xG.",
			TeamSegments: 2, TeamTitle: "%[1]s head-to-head records", TeamDescription: "Every NWSL meeting between %[1]s and each opponent, with results, goals, and xG.",
			PairTitle: "%[1]s vs %[2]s head to head", PairDescription: "Every NWSL meeting between %[1]s and %[2]s, with results, goals, and xG.",
			PointsOnly: exploreRule{{"h2h-series": {"points"}}}, BothBases: true,
		},
	}},
	{Key: "league", Label: "League trends", Views: []exploreView{
		{
			Key: "trend", Label: "Scoring trend", Slug: "scoring-trend",
			Title: "NWSL scoring trends by season", Description: "Goals and xG per match in every NWSL regular season.",
		},
		{
			Key: "distribution", Label: "Goal distribution", Slug: "goal-distribution", SortParams: []string{"distribution-sort", "distribution-order"},
			Title: "NWSL goal distribution by season", Description: "The share of NWSL regular-season matches with 0, 1, 2, 3, or 4+ goals, season by season.",
		},
		{
			Key: "home-advantage", Label: "Home advantage", Slug: "home-advantage", SortParams: []string{"home-sort", "home-order"},
			Title: "NWSL home advantage by season", Description: "How much better NWSL home teams do per match in goals, xG, points, and xPoints, season by season.",
		},
		{
			Key: "parity", Label: "Parity", Slug: "parity", SortParams: []string{"parity-sort", "parity-order"},
			Title: "NWSL parity by season", Description: "How evenly matched NWSL teams were each season, measured by the spread of their points.",
			PointsOnly: exploreRule{{}},
		},
		{
			Key: "thresholds", Label: "Shield and playoff thresholds", Slug: "playoff-thresholds", SortParams: []string{"threshold-sort", "threshold-order"},
			Title: "NWSL points needed for the playoffs and Shield", Description: "How many points it took to win the NWSL Shield, earn a home playoff game or a bye, and make the playoffs each season.",
			PointsOnly: exploreRule{{}}, BothBases: true, SkipsForecast: true,
		},
		{
			Key: "team-seasons", Label: "Team-seasons", Slug: "team-seasons", SortParams: []string{"team-seasons-sort", "team-seasons-order"},
			Title: "Best and worst NWSL team-seasons", Description: "Every NWSL team-season ranked by points, goals, xG, and more.",
			Defaults:   map[string]string{"team-seasons-measure": "points"},
			PointsOnly: exploreRule{{"team-seasons-measure": {"points"}}},
			BothBases:  true,
		},
		{
			Key: "table", Label: "Scoring table", Slug: "scoring-table", SortParams: []string{"sort", "order"},
			Title: "NWSL scoring by season", Description: "Goals, xG, and goals minus xG per match for every NWSL regular season.",
		},
	}},
}

func init() {
	for i := range exploreViewGroups {
		for j := range exploreViewGroups[i].Views {
			view := &exploreViewGroups[i].Views[j]
			view.DocumentTitle = documentTitle(view.Title)
		}
	}
}

// exploreViewPath is the view's page, from the site root: /explore/<slug>,
// or /explore for the default view.
func exploreViewPath(view exploreView) string {
	if view.Slug == "" {
		return "/explore"
	}
	return "/explore/" + view.Slug
}

// exploreViewForSlug finds the view a /explore/<slug> path names.
func exploreViewForSlug(slug string) (exploreView, bool) {
	for _, group := range exploreViewGroups {
		for _, view := range group.Views {
			if slug != "" && view.Slug == slug {
				return view, true
			}
		}
	}
	return exploreView{}, false
}

func exploreViewFor(key string) (exploreView, bool) {
	for _, group := range exploreViewGroups {
		for _, view := range group.Views {
			if view.Key == key {
				return view, true
			}
		}
	}
	return exploreView{}, false
}

// exploreSelection is what an Explore path names: the view, a team view's
// team and Head to head's opponent (as team IDs), and a SeasonSegment view's
// season. The server renders that path's default for everything else;
// explore.js applies the rest from the URL fragment.
type exploreSelection struct {
	View, Team, Opponent, Season string
}

// exploreParsedPath is an Explore path's parts after /explore: its view,
// its team slugs and its season, before the slugs are resolved.
type exploreParsedPath struct {
	view   exploreView
	teams  []string
	season string
}

// parseExplorePath splits the parts of a path after /explore. A
// SeasonSegment view's season is a four-digit last part; Match by match's
// needs the team before it.
func parseExplorePath(parts []string) (exploreParsedPath, bool) {
	parsed := exploreParsedPath{view: exploreViewGroups[0].Views[0]}
	if slices.Contains(parts, "") {
		return parsed, false
	}
	if len(parts) > 0 {
		if view, ok := exploreViewForSlug(parts[0]); ok {
			parsed.view, parts = view, parts[1:]
		}
	}
	if last := len(parts) - 1; parsed.view.SeasonSegment && last >= 0 && seasonYearPattern.MatchString(parts[last]) {
		parsed.season, parts = parts[last], parts[:last]
		if len(parts) != parsed.view.TeamSegments {
			return parsed, false
		}
	}
	parsed.teams = parts
	return parsed, len(parts) <= parsed.view.TeamSegments
}

func exploreGroupOf(key string) string {
	for _, group := range exploreViewGroups {
		for _, view := range group.Views {
			if view.Key == key {
				return group.Key
			}
		}
	}
	return ""
}

func (view exploreView) defaultDisplay() string {
	if len(view.Displays) == 0 {
		return ""
	}
	return view.Displays[0].Key
}

// pointsOnlyExploreSelection identifies selections where the penalty basis
// cannot change any plotted value or eligibility rule.
func pointsOnlyExploreSelection(query url.Values) bool {
	view, ok := exploreViewFor(query.Get("view"))
	return ok && view.PointsOnly.matches(query, view.Defaults)
}
