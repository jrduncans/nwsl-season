package app

import "fmt"

type exploreContextHolder struct {
	ID     string `json:"id"`
	Name   string `json:"name"`
	Season string `json:"season"`
	Played int    `json:"played"`
}

type exploreContextExtreme struct {
	Value   float64                `json:"value"`
	Display string                 `json:"-"`
	Holders []exploreContextHolder `json:"holders"`
}

type exploreSeasonContext struct {
	Season  string                 `json:"season"`
	Active  bool                   `json:"active"`
	Low     *exploreContextExtreme `json:"low"`
	High    *exploreContextExtreme `json:"high"`
	Covered int                    `json:"covered"`
	Teams   int                    `json:"teams"`
	// PlayoffLine is set on the Points series only.
	PlayoffLine *exploreContextPlayoffLine `json:"playoffLine,omitempty"`
}

// exploreContextPlayoffLine sits midway between the per-match points of the
// last playoff qualifier and the first team out in the standings.
type exploreContextPlayoffLine struct {
	Value    float64              `json:"value"`
	Display  string               `json:"-"`
	Places   int                  `json:"places"`
	LastIn   exploreContextHolder `json:"lastIn"`
	FirstOut exploreContextHolder `json:"firstOut"`
}

type exploreSeriesContext struct {
	Label   string                 `json:"label"`
	Seasons []exploreSeasonContext `json:"seasons"`
	Low     *exploreContextExtreme `json:"low"`
	High    *exploreContextExtreme `json:"high"`
	Since   string                 `json:"since"`
	Partial bool                   `json:"partial"`
}

type exploreMetricContext struct {
	Goals exploreSeriesContext `json:"goals"`
	XG    exploreSeriesContext `json:"xg"`
}

// Context shares the team comparison's eligibility rules. Expected-value
// extrema require all compared teams to have complete xG or xPoints for the
// selected measure, so partial coverage cannot appear as a league record.
func exploreTeamContext(seasons []exploreTeamSeason) [4]exploreMetricContext {
	var metrics [4]exploreMetricContext
	for index, labels := range [][2]string{{"Goals scored", "xG scored"}, {"Goals allowed", "xG allowed"}, {"Goal differential", "xG differential"}, {"Points", "xPoints"}} {
		metrics[index] = exploreMetricContext{
			Goals: exploreContextSeries(seasons, index, false, labels[0]),
			XG:    exploreContextSeries(seasons, index, true, labels[1]),
		}
	}
	// Playoff places are decided on points, so only actual points get a line.
	for index, season := range seasons {
		metrics[3].Goals.Seasons[index].PlayoffLine = exploreContextPlayoffLineFor(season)
	}
	return metrics
}

func exploreContextPlayoffLineFor(season exploreTeamSeason) *exploreContextPlayoffLine {
	cut := season.PlayoffLineTeams
	if cut == nil {
		return nil
	}
	var lastIn, firstOut *exploreTeamRecord
	for index := range season.Teams {
		switch season.Teams[index].ID {
		case cut.LastIn:
			lastIn = &season.Teams[index]
		case cut.FirstOut:
			firstOut = &season.Teams[index]
		}
	}
	if lastIn == nil || firstOut == nil {
		return nil
	}
	// Plotted (earned) rates, not official points, so the line always falls
	// between the two teams' dots even when awards or deductions apply.
	value := (lastIn.Values[3].Actual + firstOut.Values[3].Actual) / 2
	holder := func(team *exploreTeamRecord) exploreContextHolder {
		return exploreContextHolder{ID: team.ID, Name: team.Name, Season: season.Season, Played: team.Played}
	}
	return &exploreContextPlayoffLine{Value: value, Display: fmt.Sprintf("%.2f", value), Places: cut.Places, LastIn: holder(lastIn), FirstOut: holder(firstOut)}
}

// exploreContextDetails is one series of the server-rendered "League records
// and season context" details, with the selected team's rank in each season.
// The page ranks teams from the season payload instead.
type exploreContextDetails struct {
	exploreSeriesContext
	Seasons []exploreContextDetailsSeason
}

type exploreContextDetailsSeason struct {
	exploreSeasonContext
	// Rank is empty when the season has no league context or the team did
	// not play it.
	Rank string
}

// exploreContextDetailsFor ranks team in each season of series that has
// league context, among every team's measure rate, for example "4th of 12" or
// "Tied 4th of 12". Lower is better for Goals allowed.
func exploreContextDetailsFor(series exploreSeriesContext, seasons []exploreTeamSeason, measure int, expected bool, team string) exploreContextDetails {
	details := exploreContextDetails{exploreSeriesContext: series}
	for index, row := range series.Seasons {
		season := exploreContextDetailsSeason{exploreSeasonContext: row}
		if row.Low != nil {
			values := make([]float64, len(seasons[index].Teams))
			own := -1
			for teamIndex, record := range seasons[index].Teams {
				values[teamIndex] = record.Values[measure].Actual
				if expected {
					values[teamIndex] = *record.Values[measure].Expected
				}
				if record.ID == team {
					own = teamIndex
				}
			}
			if own >= 0 {
				rank, tied := competitionRank(values, own, measure == 1)
				season.Rank = fmt.Sprintf("%s of %d", competitionRankText(rank, tied), len(values))
			}
		}
		details.Seasons = append(details.Seasons, season)
	}
	return details
}

func exploreContextSeries(seasons []exploreTeamSeason, measure int, expected bool, label string) exploreSeriesContext {
	series := exploreSeriesContext{Label: label}
	for _, season := range seasons {
		row := exploreSeasonContext{Season: season.Season, Active: season.Active, Teams: len(season.Teams)}
		for _, team := range season.Teams {
			value := team.Values[measure].Actual
			if expected {
				if team.Values[measure].Expected == nil {
					continue
				}
				value = *team.Values[measure].Expected
			}
			row.Covered++
			holder := exploreContextHolder{ID: team.ID, Name: team.Name, Season: season.Season, Played: team.Played}
			row.Low = exploreContextBound(row.Low, value, holder, false)
			row.High = exploreContextBound(row.High, value, holder, true)
		}
		if row.Covered != row.Teams {
			row.Low, row.High = nil, nil
			series.Partial = true
		}
		series.Seasons = append(series.Seasons, row)
		if row.Active || row.Low == nil {
			continue
		}
		if series.Since == "" || row.Season < series.Since {
			series.Since = row.Season
		}
		for _, holder := range row.Low.Holders {
			series.Low = exploreContextBound(series.Low, row.Low.Value, holder, false)
		}
		for _, holder := range row.High.Holders {
			series.High = exploreContextBound(series.High, row.High.Value, holder, true)
		}
	}
	return series
}

func exploreContextBound(bound *exploreContextExtreme, value float64, holder exploreContextHolder, high bool) *exploreContextExtreme {
	if bound == nil || (high && value > bound.Value) || (!high && value < bound.Value) {
		return &exploreContextExtreme{Value: value, Display: fmt.Sprintf("%.2f", value), Holders: []exploreContextHolder{holder}}
	}
	if value == bound.Value {
		bound.Holders = append(bound.Holders, holder)
	}
	return bound
}
