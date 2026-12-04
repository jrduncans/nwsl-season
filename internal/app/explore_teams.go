package app

import (
	"fmt"
	"maps"
	"net/url"
	"slices"
	"sort"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
)

type exploreTeamValues struct {
	Actual   float64  `json:"actual"`
	Expected *float64 `json:"expected"`
}

type exploreTeamRecord struct {
	ID             string                `json:"id"`
	Name           string                `json:"name"`
	LogoURL        string                `json:"logo"`
	Played         int                   `json:"played"`
	XGCovered      int                   `json:"xgCovered"`
	XPointsCovered int                   `json:"xPointsCovered"`
	Values         [4]exploreTeamValues  `json:"values"`
	Totals         [4]exploreTeamValues  `json:"totals"`
	Rankings       [2][6]exploreTeamRank `json:"rankings"`
	// Matches renders server-side views. The payload carries MatchRefs
	// instead: each is an index into the shared match list, which explore.js
	// expands back into these records. See linkExploreTeamMatches.
	Matches   []exploreMatchRecord `json:"-"`
	MatchRefs []int                `json:"matches,omitempty"`
}

type exploreTeamSeason struct {
	Season     string                  `json:"season"`
	Active     bool                    `json:"active"`
	Teams      []exploreTeamRecord     `json:"teams"`
	Benchmarks []exploreTrendBenchmark `json:"benchmarks"`
	// Opponents is absent when the season offers no opponent adjustment.
	Opponents *exploreOpponentCoverage `json:"opponents,omitempty"`
	// PlayoffLineTeams feeds Season by season's playoff line; the payload
	// carries the derived line in the league context instead.
	PlayoffLineTeams *explorePlayoffLineTeams `json:"-"`
}

// explorePlayoffLineTeams names, by ASA team ID, the teams either side of a
// season's playoff line: the last team at or above the playoffs' place
// threshold and the first team below it.
type explorePlayoffLineTeams struct {
	Places           int
	LastIn, FirstOut string
}

type exploreTeamRow struct {
	Team   teamNameView
	Values []exploreTeamRowValues
	Played int
}

type exploreTeamRowValues struct {
	Actual, Expected, Gap string
}

type exploreTeamColumn struct {
	Key, Label, URL, Sort string
	Description           string
	Leading               bool
	// Labels and Descriptions carry a basis-dependent column's text on both
	// bases; they are empty for a column whose text never changes.
	Labels, Descriptions basisPair
}

// basisColumn is a sortable column whose label and description name the
// scoring basis.
func basisColumn(basis history.ScoringBasis, key, label, description string) exploreTeamColumn {
	return exploreTeamColumn{
		Key: key, Label: basisText(basis, label), Description: basisText(basis, description),
		Labels:       basisPair{All: label, NP: basisText(history.NonPenalty, label)},
		Descriptions: basisPair{All: description, NP: basisText(history.NonPenalty, description)},
	}
}

type exploreTeamsView struct {
	TeamSeasons             []exploreTeamSeason
	TeamSeason, TeamMeasure string
	// DefaultTeamSeason is the season an unspecified season takes on this
	// basis, whatever the query selects.
	DefaultTeamSeason                           string
	TeamActualLabel, TeamXGLabel                string
	TeamDisplay, TeamSort, TeamOrder, TeamUnits string
	TeamQuadrantData                            string
	// TeamDisplayURLs links each display, keeping the rest of the selection.
	TeamDisplayURLs                   map[string]string
	TeamMissingXG, TeamMissingXPoints bool
	TeamColumns                       []exploreTeamColumn
	TeamRows                          []exploreTeamRow
}

// recorded holds each season's playoff line teams from recorded qualifiers;
// see explorePlayoffLines. summaries must be on the query's basis.
func exploreTeams(query url.Values, summaries []history.SeasonScoring, archive []cache.HistoricalSeason, recorded map[string]explorePlayoffLineTeams) (exploreTeamsView, error) {
	basis, err := penaltiesBasis(query)
	if err != nil {
		basis = history.AllShots
	}
	list := exploreTeamSeasonsFor(basis, summaries, archive, recorded)
	return exploreTeamsFrom(query, exploreTeamSeasonsBase{list, list})
}

// exploreTeamSeasonList is one basis's team seasons, newest first, and the
// newest season with a team comparison.
type exploreTeamSeasonList struct {
	seasons       []exploreTeamSeason
	defaultSeason string
}

// exploreTeamSeasonsFor builds one basis's team seasons from the archive
// alone, before forecast benchmarks.
func exploreTeamSeasonsFor(basis history.ScoringBasis, summaries []history.SeasonScoring, archive []cache.HistoricalSeason, recorded map[string]explorePlayoffLineTeams) exploreTeamSeasonList {
	t := func(text string) string { return basisText(basis, text) }
	var list exploreTeamSeasonList
	names := make(map[string]map[string]string, len(archive))
	for _, season := range archive {
		names[season.Entry.Season] = make(map[string]string, len(season.Data.Teams))
		for _, team := range season.Data.Teams {
			names[season.Entry.Season][team.ID] = displayName(team)
		}
	}
	// Newest first, including unavailable seasons so an explicit selection never
	// silently substitutes another year's data.
	for _, summary := range slices.Backward(summaries) {

		season := exploreTeamSeason{Season: summary.Season, Active: summary.InProgress()}
		if summary.TeamComparisonEligible() {
			for _, team := range summary.Teams {
				row := exploreTeamRecord{ID: team.TeamID, Name: names[summary.Season][team.TeamID], LogoURL: clubLogoURL(team.TeamID), Played: team.Played, XGCovered: team.XGCovered, XPointsCovered: team.XPointsCovered}
				if row.Name == "" {
					row.Name = team.TeamID
				}
				row.Matches = exploreMatches(team.Matches, names[summary.Season])
				played := float64(team.Played)
				row.Totals[0].Actual = float64(team.GoalsFor)
				row.Totals[1].Actual = float64(team.GoalsAgainst)
				row.Totals[2].Actual = float64(team.GoalsFor - team.GoalsAgainst)
				row.Totals[3].Actual = float64(team.Points)
				if team.XGFor != nil && team.XGAgainst != nil {
					difference := *team.XGFor - *team.XGAgainst
					row.Totals[0].Expected, row.Totals[1].Expected, row.Totals[2].Expected = team.XGFor, team.XGAgainst, &difference
				}
				row.Totals[3].Expected = team.XPoints
				for index, total := range row.Totals {
					row.Values[index].Actual = total.Actual / played
					if total.Expected != nil {
						expected := *total.Expected / played
						row.Values[index].Expected = &expected
					}
				}
				season.Teams = append(season.Teams, row)
			}
			if list.defaultSeason == "" {
				list.defaultSeason = summary.Season
			}
		}
		populateExploreTeamRanks(season.Teams)
		if basis.ExcludesPenalties() {
			for teamIndex := range season.Teams {
				for unit := range season.Teams[teamIndex].Rankings {
					for rank := range season.Teams[teamIndex].Rankings[unit] {
						label := &season.Teams[teamIndex].Rankings[unit][rank].Label
						*label = t(*label)
					}
				}
			}
		}
		for _, input := range archive {
			if input.Entry.Season == summary.Season {
				season.Benchmarks = exploreTrendBenchmarks(season, input)
				season.PlayoffLineTeams = explorePlayoffLineTeamsFor(season, input, recorded)
				populateExploreOpponentFactors(&season, input.Data)
				break
			}
		}
		list.seasons = append(list.seasons, season)
	}
	if list.defaultSeason == "" && len(list.seasons) > 0 {
		list.defaultSeason = list.seasons[0].Season
	}
	return list
}

// exploreTeamsFrom is Compare teams' view of the query's selection, from
// archive-only team seasons.
func exploreTeamsFrom(query url.Values, base exploreTeamSeasonsBase) (exploreTeamsView, error) {
	teamsView, _ := exploreViewFor("teams")
	page := exploreTeamsView{TeamMeasure: "difference", TeamDisplay: teamsView.defaultDisplay(), TeamSort: "difference-gap", TeamOrder: "desc", TeamUnits: "per-match", TeamQuadrantData: "goals"}
	for _, field := range []struct {
		key     string
		value   *string
		allowed []string
	}{
		{"display", &page.TeamDisplay, teamsView.displayKeys()},
		{"quadrant-data", &page.TeamQuadrantData, []string{"goals", "xg", "both"}},
		{"team-sort", &page.TeamSort, []string{"name", "played", "actual", "expected", "gap", "difference-actual", "difference-expected", "difference-gap", "for-actual", "for-expected", "for-gap", "against-actual", "against-expected", "against-gap", "points-actual", "points-expected", "points-gap"}},
		{"team-order", &page.TeamOrder, []string{"asc", "desc"}},
		{"units", &page.TeamUnits, []string{"per-match", "total"}},
	} {
		if values, present := query[field.key]; present {
			if len(values) != 1 || !slices.Contains(field.allowed, values[0]) {
				return page, fmt.Errorf("invalid %s selection", field.key)
			}
			*field.value = values[0]
		}
	}
	if values, present := query["measure"]; present {
		if len(values) != 1 || (values[0] != "for" && values[0] != "against" && values[0] != "difference" && values[0] != "points") {
			return page, fmt.Errorf("measure must be for, against, difference, or points")
		}
		page.TeamMeasure = values[0]
	}
	basis, err := penaltiesBasis(query)
	if err != nil {
		return page, err
	}
	t := func(text string) string { return basisText(basis, text) }
	// Preserve links to the former metric-specific table. New links name their
	// metric explicitly so chart selection cannot change table ordering.
	if slices.Contains([]string{"actual", "expected", "gap"}, page.TeamSort) {
		page.TeamSort = page.TeamMeasure + "-" + page.TeamSort
	}
	list := base[basisIndex(basis)]
	// Copy the seasons: a request sets forecast benchmarks on its own copy,
	// while the teams within stay shared and read-only.
	page.TeamSeasons = slices.Clone(list.seasons)
	page.TeamSeason = list.defaultSeason
	page.DefaultTeamSeason = page.TeamSeason
	if values, present := query["season"]; present {
		if len(values) != 1 || !seasonYearPattern.MatchString(values[0]) {
			return page, fmt.Errorf("season must be one supported four-digit year")
		}
		found := false
		for _, season := range page.TeamSeasons {
			found = found || season.Season == values[0]
		}
		if !found {
			return page, fmt.Errorf("season %s is not in the regular-season catalog", values[0])
		}
		page.TeamSeason = values[0]
	}
	page.TeamActualLabel, page.TeamXGLabel = "Goals", "xG"
	switch page.TeamMeasure {
	case "against":
		page.TeamActualLabel, page.TeamXGLabel = "Goals allowed", "xG allowed"
	case "difference":
		page.TeamActualLabel, page.TeamXGLabel = "Goal differential", "xG differential"
	case "points":
		page.TeamActualLabel, page.TeamXGLabel = "Points", "xPoints"
	}
	page.TeamActualLabel, page.TeamXGLabel = t(page.TeamActualLabel), t(page.TeamXGLabel)
	selection := url.Values{"view": {"teams"}, "season": {page.TeamSeason}, "measure": {page.TeamMeasure}, "display": {page.TeamDisplay}, "team-sort": {page.TeamSort}, "team-order": {page.TeamOrder}, "units": {page.TeamUnits}, "quadrant-data": {page.TeamQuadrantData}}
	if basis.ExcludesPenalties() {
		selection.Set(penaltiesParam, penaltiesExclude)
	}
	page.TeamDisplayURLs = map[string]string{}
	for _, display := range teamsView.displayKeys() {
		page.TeamDisplayURLs[display] = exploreTeamURL(selection, map[string]string{"display": display})
	}
	columns := []exploreTeamColumn{{Key: "name", Label: "Team", Description: "Team", Leading: true}, {Key: "played", Label: "Played", Description: "Played", Leading: true}}
	for _, group := range []struct{ key, label string }{{"difference", "Goal differential"}, {"for", "Goals scored"}, {"against", "Goals allowed"}, {"points", "Points"}} {
		for _, value := range []struct{ key, label string }{{"actual", "Actual"}, {"expected", "xG"}, {"gap", "Gap"}} {
			if group.key == "points" && value.key == "expected" {
				value.label = "xPoints"
			}
			columns = append(columns, basisColumn(basis, group.key+"-"+value.key, value.label, group.label+": "+value.label))
		}
	}
	for _, column := range columns {
		column.Sort = "none"
		order := "desc"
		if column.Key == "name" {
			order = "asc"
		}
		if column.Key == page.TeamSort {
			column.Sort = "descending"
			order = "asc"
			if page.TeamOrder == "asc" {
				column.Sort, order = "ascending", "desc"
			}
		}
		column.URL = exploreTeamURL(selection, map[string]string{"display": "table", "team-sort": column.Key, "team-order": order})
		page.TeamColumns = append(page.TeamColumns, column)
	}
	for _, season := range page.TeamSeasons {
		if season.Season != page.TeamSeason {
			continue
		}
		rows := append([]exploreTeamRecord(nil), season.Teams...)
		sortExploreTeams(rows, page.TeamSort, page.TeamOrder, page.TeamUnits)
		for _, row := range rows {
			view := exploreTeamRow{Team: teamNameView{ID: row.ID, Name: row.Name, LogoURL: row.LogoURL}, Played: row.Played}
			for _, index := range []int{2, 0, 1, 3} {
				value := row.Values[index]
				if page.TeamUnits == "total" {
					value = row.Totals[index]
				}
				actual := fmt.Sprintf("%.2f", value.Actual)
				if page.TeamUnits == "total" {
					actual = fmt.Sprintf("%.0f", value.Actual)
				}
				cells := exploreTeamRowValues{Actual: actual, Expected: "Unavailable", Gap: "Unavailable"}
				if value.Expected != nil {
					cells.Expected = fmt.Sprintf("%.2f", *value.Expected)
					cells.Gap = fmt.Sprintf("%+.2f", value.Actual-*value.Expected)
				} else {
					if index == 3 {
						page.TeamMissingXPoints = true
					} else {
						page.TeamMissingXG = true
					}
				}
				view.Values = append(view.Values, cells)
			}
			page.TeamRows = append(page.TeamRows, view)
		}
	}
	return page, nil
}

func exploreTeamURL(selection url.Values, changes map[string]string) string {
	values := make(url.Values, len(selection))
	maps.Copy(values, selection)
	for key, value := range changes {
		values.Set(key, value)
	}
	// The default basis is never spelled out, so existing links are unchanged.
	if values.Get(penaltiesParam) == penaltiesInclude {
		values.Del(penaltiesParam)
	}
	if values.Get("team-seasons-display") == "ranking" {
		values.Del("team-seasons-display")
	}
	return exploreSelectionURL(values)
}

// exploreSelectionURL links another selection in the page's view as a query
// string, without the view, which is the page's path. renderExplore then makes
// the link canonical; see resolveSelectionLinks.
func exploreSelectionURL(values url.Values) string {
	values = cloneQuery(values)
	values.Del("view")
	return "?" + values.Encode()
}

func sortExploreTeams(rows []exploreTeamRecord, column, order string, units ...string) {
	measure, valueColumn := exploreTeamSortMetric(column)
	value := func(row exploreTeamRecord) *float64 {
		metric := row.Values[measure]
		if len(units) > 0 && units[0] == "total" {
			metric = row.Totals[measure]
		}
		number := metric.Actual
		switch valueColumn {
		case "played":
			number = float64(row.Played)
		case "expected":
			return metric.Expected
		case "gap":
			if metric.Expected == nil {
				return nil
			}
			number -= *metric.Expected
		}
		return &number
	}
	sort.SliceStable(rows, func(i, j int) bool {
		if column == "name" && rows[i].Name != rows[j].Name {
			if order == "asc" {
				return rows[i].Name < rows[j].Name
			}
			return rows[i].Name > rows[j].Name
		}
		if column != "name" {
			a, b := value(rows[i]), value(rows[j])
			if a == nil || b == nil {
				if (a == nil) != (b == nil) {
					return b == nil
				}
			} else if *a != *b {
				if order == "asc" {
					return *a < *b
				}
				return *a > *b
			}
		}
		if rows[i].Name != rows[j].Name {
			return rows[i].Name < rows[j].Name
		}
		return rows[i].ID < rows[j].ID
	})
}

func exploreTeamSortMetric(column string) (int, string) {
	for index, name := range []string{"for", "against", "difference", "points"} {
		if suffix, ok := strings.CutPrefix(column, name+"-"); ok {
			return index, suffix
		}
	}
	return 2, column
}

// linkExploreTeamMatches replaces each team's match records in the payload
// with indexes into the shared match list, and moves the opponent-adjustment
// factors onto those matches, so the payload stores each match once. Every
// team-comparison season on either basis is an official one, so the list
// holds every team match.
func linkExploreTeamMatches(seasons []exploreTeamSeason, data *exploreHeadToHeadPayload) error {
	indexes := make(map[string]int, len(data.Fixtures))
	for i, fixture := range data.Fixtures {
		indexes[fixture.ID] = i
	}
	for _, season := range seasons {
		// season is a copy, but its Teams share the caller's backing array.
		for t := range season.Teams {
			team := &season.Teams[t]
			team.MatchRefs = make([]int, 0, len(team.Matches))
			for _, match := range team.Matches {
				index, ok := indexes[match.ID]
				if !ok {
					return fmt.Errorf("team %s match %s is missing from the match list", team.ID, match.ID)
				}
				team.MatchRefs = append(team.MatchRefs, index)
				if match.Opponents == nil {
					continue
				}
				fixture := &data.Fixtures[index]
				if fixture.Opponents == nil {
					fixture.Opponents = &[2][3]float64{}
				}
				side := 1
				if match.Venue == "Home" {
					side = 0
				}
				fixture.Opponents[side] = [3]float64{match.Opponents.Scored, match.Opponents.Allowed, match.Opponents.ExpectedPoints}
			}
		}
	}
	return nil
}

// Compare teams' chart card controls submit with the Season form above them.
// Compare is unused by the table and Scored vs allowed; Show only by Scored
// vs allowed.
func (p explorePage) TeamMeasureControl() exploreSegmentGroup {
	return exploreSegmentGroup{Legend: "Compare", Name: "measure", Form: "team-controls", Hidden: p.TeamDisplay == "table" || p.TeamDisplay == "quadrant", Options: exploreMeasureSegments(p.TeamMeasure)}
}

func (p explorePage) TeamQuadrantControl() exploreSegmentGroup {
	return exploreSegmentGroup{Legend: "Show", Name: "quadrant-data", Form: "team-controls", Hidden: p.TeamDisplay != "quadrant", Options: exploreSegments(p.TeamQuadrantData,
		exploreSegment{Value: "goals", Label: "Goals"}, exploreSegment{Value: "xg", Label: "xG"}, exploreSegment{Value: "both", Label: "Goals and xG"})}
}

func (p explorePage) TeamUnitsControl() exploreSegmentGroup {
	return exploreSegmentGroup{Legend: "Values", Name: "units", Form: "team-controls", Options: exploreUnitsSegments(p.TeamUnits)}
}
