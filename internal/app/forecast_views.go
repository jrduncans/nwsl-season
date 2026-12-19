package app

import (
	"fmt"
	"html/template"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

type forecastPage struct {
	pageHead
	Title          string
	Season         string
	Stage          string
	HomePath       string
	StylesheetPath string
	ScriptPath     string
	CatalogPage    bool
	SeasonPath     string
	Navigation     []navigationItem
	SeasonSelector []seasonSelectorItem
	StageSelector  []seasonSelectorItem
	ForecastPath   string
	// View is the Forecast Lab root's contents, drawn by the season engine.
	View template.HTML
	// Scenario is what the browser's scenario client needs on the root element.
	Scenario          scenarioRoot
	Freshness         string
	FreshnessFallback string
}

type forecastFixtureOption struct {
	ID         string
	Kickoff    string
	KickoffUTC string
	HomeTeamID string
	AwayTeamID string
	Home       teamNameView
	Away       teamNameView
}

func percent(value float64) string { return fmt.Sprintf("%.1f%%", value*100) }

func forecastFixtures(data cache.SeasonData, state forecaststate.State, location *time.Location, teamID string) []forecastFixtureOption {
	teams := make(map[string]teamNameView, len(data.Teams))
	for _, team := range data.Teams {
		teams[team.ID] = teamName(team)
	}
	options := make([]forecastFixtureOption, 0)
	for _, game := range data.Games {
		if game.Status != simulation.RemainingStatus {
			continue
		}
		if _, fixed := state.Fixed[game.ASAID]; fixed {
			continue
		}
		if teamID != "" && game.HomeTeamID != teamID && game.AwayTeamID != teamID {
			continue
		}
		kickoff, err := fixtures.ParseKickoff(game.KickoffUTC)
		if err != nil {
			continue
		}
		home, away := teams[game.HomeTeamID], teams[game.AwayTeamID]
		options = append(options, forecastFixtureOption{
			ID: game.ASAID, Kickoff: kickoff.In(location).Format("Mon Jan 2, 3:04 PM MST"), KickoffUTC: kickoff.UTC().Format(time.RFC3339),
			HomeTeamID: game.HomeTeamID, AwayTeamID: game.AwayTeamID, Home: home, Away: away,
		})
	}
	return options
}

func teamDisplay(teams []standings.Team, id string) string {
	for _, team := range teams {
		if team.ID == id {
			return displayName(team)
		}
	}
	return id
}
