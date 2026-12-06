package app

import (
	"errors"
	"fmt"
	"slices"
	"sort"

	"github.com/jrduncans/nwsl-season/internal/history"
)

// portlandThornsTeamID is the ASA ID of Portland Thorns FC, the site owner's
// team and the default Team profile selection.
const portlandThornsTeamID = "Pk5LeeNqOW"

type exploreTeamHistoryRecord struct {
	exploreTeamRecord
	Season string
	Active bool
}

type exploreTeamHistoryRow struct {
	Season string
	Active bool
	Played int
	Values []exploreTeamRowValues
}

type exploreTeamHistoryView struct {
	HistoryTeam teamNameView
	// HistoryDefaultTeam is the team a page without one in its path shows.
	HistoryDefaultTeam            string
	HistoryTeamOptions            []teamNameView
	TeamHistoryRows               []exploreTeamHistoryRow
	TeamHistoryMissingXG          bool
	TeamHistoryMissingXPoints     bool
	HistorySort, HistoryOrder     string
	HistoryColumns                []exploreTeamColumn
	HistorySeries, HistoryContext string
	HistoryContextData            [4]exploreMetricContext
	HistoryContextDetails         []exploreContextDetails
	// HistoryPlayoffLegend shows the Playoff line legend entry: Points with
	// actual points shown, and at least one season with a line.
	HistoryPlayoffLegend bool
}

// errExploreTeam reports a path's team without recorded regular-season
// results. It is a 404.
var errExploreTeam = errors.New("team is not in the recorded regular-season results")

// exploreTeamHistory is Season by season's default view on one basis for the
// path's team, or the default team when teamID is empty. It reuses the
// eligible team-season rates so history and season comparisons have
// identical coverage rules. Identity is ASA's team ID, never a name match,
// and identity choices follow identities, the all-shots archive, even when
// the basis has no eligible records for a team.
func exploreTeamHistory(teamID string, basis history.ScoringBasis, seasons, identities []exploreTeamSeason) (exploreTeamHistoryView, error) {
	page := exploreTeamHistoryView{HistorySort: "season", HistoryOrder: "desc", HistoryColumns: exploreTeamHistoryColumns(basis), HistorySeries: "both", HistoryContext: "off"}
	page.HistoryContextData = exploreHistoryContextData(seasons, basis)
	byID := exploreTeamIdentities(identities)
	page.HistoryTeamOptions = exploreHistoryTeamOptions(identities)
	if team, found := byID[portlandThornsTeamID]; found {
		page.HistoryTeam = team
	} else if len(page.HistoryTeamOptions) > 0 {
		page.HistoryTeam = page.HistoryTeamOptions[0]
	}
	page.HistoryDefaultTeam = page.HistoryTeam.ID
	if teamID != "" {
		team, found := byID[teamID]
		if !found {
			return page, errExploreTeam
		}
		page.HistoryTeam = team
	}
	measure, _ := exploreTeamSortMetric("difference-actual")
	metric := page.HistoryContextData[measure]
	if page.HistorySeries != "xg" {
		page.HistoryContextDetails = append(page.HistoryContextDetails, exploreContextDetailsFor(metric.Goals, seasons, measure, false, page.HistoryTeam.ID))
		page.HistoryPlayoffLegend = slices.ContainsFunc(metric.Goals.Seasons, func(row exploreSeasonContext) bool { return row.PlayoffLine != nil })
	}
	if page.HistorySeries != "goals" {
		page.HistoryContextDetails = append(page.HistoryContextDetails, exploreContextDetailsFor(metric.XG, seasons, measure, true, page.HistoryTeam.ID))
	}
	var records []exploreTeamHistoryRecord
	for _, season := range seasons {
		for _, team := range season.Teams {
			if team.ID != page.HistoryTeam.ID {
				continue
			}
			records = append(records, exploreTeamHistoryRecord{exploreTeamRecord: team, Season: season.Season, Active: season.Active})
		}
	}
	sortExploreTeamHistory(records, page.HistorySort, page.HistoryOrder)
	for _, team := range records {
		row := exploreTeamHistoryRow{Season: team.Season, Active: team.Active, Played: team.Played}
		for _, index := range []int{2, 0, 1, 3} {
			value := team.Values[index]
			cells := exploreTeamRowValues{Actual: fmt.Sprintf("%.2f", value.Actual), Expected: "Unavailable"}
			if value.Expected != nil {
				cells.Expected = fmt.Sprintf("%.2f", *value.Expected)
			} else {
				if index == 3 {
					page.TeamHistoryMissingXPoints = true
				} else {
					page.TeamHistoryMissingXG = true
				}
			}
			row.Values = append(row.Values, cells)
		}
		page.TeamHistoryRows = append(page.TeamHistoryRows, row)
	}
	for i := range page.HistoryColumns {
		column := &page.HistoryColumns[i]
		column.Sort = "none"
		if column.Key == page.HistorySort {
			column.Sort = "descending"
		}
	}
	return page, nil
}

func exploreTeamHistoryColumns(basis history.ScoringBasis) []exploreTeamColumn {
	columns := []exploreTeamColumn{{Key: "season", Label: "Season", Description: "Season", Leading: true}, {Key: "played", Label: "Played", Description: "Played", Leading: true}}
	for _, group := range []struct{ key, label string }{{"difference", "Goal differential"}, {"for", "Goals scored"}, {"against", "Goals allowed"}, {"points", "Points"}} {
		for _, value := range []struct{ key, label string }{{"actual", "Goals"}, {"expected", "xG"}} {
			if group.key == "points" {
				if value.key == "actual" {
					value.label = "Points"
				} else {
					value.label = "xPoints"
				}
			}
			columns = append(columns, basisColumn(basis, group.key+"-"+value.key, value.label, group.label+": "+value.label))
		}
	}
	return columns
}

func sortExploreTeamHistory(rows []exploreTeamHistoryRecord, column, order string) {
	measure, valueColumn := exploreTeamSortMetric(column)
	value := func(row exploreTeamHistoryRecord) *float64 {
		metric := row.Values[measure]
		number := metric.Actual
		if valueColumn == "expected" {
			return metric.Expected
		}
		if column == "played" {
			number = float64(row.Played)
		}
		return &number
	}
	sort.SliceStable(rows, func(i, j int) bool {
		if column == "season" {
			if order == "asc" {
				return rows[i].Season < rows[j].Season
			}
			return rows[i].Season > rows[j].Season
		}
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
		return rows[i].Season > rows[j].Season
	})
}

// exploreHistoryContextData is Season by season's league context, labeled
// for basis.
func exploreHistoryContextData(seasons []exploreTeamSeason, basis history.ScoringBasis) [4]exploreMetricContext {
	data := exploreTeamContext(seasons)
	for index := range data {
		data[index].Goals.Label = basisText(basis, data[index].Goals.Label)
		data[index].XG.Label = basisText(basis, data[index].XG.Label)
	}
	return data
}

// HistoryMeasureControl and HistorySeriesControl sit in the Season by season
// chart card and submit with its form. Show names the measure's own series.
func (p explorePage) HistoryMeasureControl() exploreSegmentGroup {
	return exploreSegmentGroup{Legend: "Compare", Name: "measure", Form: "team-history-controls", Options: exploreMeasureSegments(p.TeamMeasure)}
}

func (p explorePage) HistorySeriesControl() exploreSegmentGroup {
	actual, expected := "Goals", "xG"
	if p.TeamMeasure == "points" {
		actual, expected = "Points", "xPoints"
	}
	return exploreSegmentGroup{Legend: "Show", Name: "series", Form: "team-history-controls", Options: exploreSegments(p.HistorySeries,
		exploreSegment{Value: "both", Label: actual + " and " + expected}, exploreSegment{Value: "goals", Label: actual}, exploreSegment{Value: "xg", Label: expected})}
}

// exploreTeamIdentities names each team by its most recent recorded name.
// Seasons arrive newest first.
func exploreTeamIdentities(seasons []exploreTeamSeason) map[string]teamNameView {
	byID := make(map[string]teamNameView)
	for _, season := range seasons {
		for _, team := range season.Teams {
			if _, exists := byID[team.ID]; !exists {
				byID[team.ID] = teamNameView{ID: team.ID, Name: team.Name, LogoURL: team.LogoURL}
			}
		}
	}
	return byID
}

// exploreHistoryTeamOptions lists every recorded team by name, then ID.
func exploreHistoryTeamOptions(seasons []exploreTeamSeason) []teamNameView {
	var options []teamNameView
	for _, team := range exploreTeamIdentities(seasons) {
		options = append(options, team)
	}
	sort.Slice(options, func(i, j int) bool {
		left, right := options[i], options[j]
		if left.Name != right.Name {
			return left.Name < right.Name
		}
		return left.ID < right.ID
	})
	return options
}
