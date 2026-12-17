package app

import (
	"fmt"
	"html/template"
	"sort"
	"strconv"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

type forecastPage struct {
	pageHead
	ClinchingTeam       string
	AtFixedLimit        bool
	Title               string
	Season              string
	Stage               string
	HomePath            string
	StylesheetPath      string
	ScriptPath          string
	CatalogPage         bool
	SeasonPath          string
	Navigation          []navigationItem
	SeasonSelector      []seasonSelectorItem
	StageSelector       []seasonSelectorItem
	ForecastPath        string
	ModelEvaluationPath string
	// View is the Forecast Lab root's contents, drawn by the season engine.
	View template.HTML
	// Scenario is the root's endpoint, base page and current state.
	Scenario scenarioRoot
	// ResetState is the scenario with every assumption removed, keeping
	// any comparison.
	ResetState        string
	ModelName         string
	ModelDetail       string
	Models            []forecastModelView
	HasComparison     bool
	ComparisonName    string
	Freshness         string
	FreshnessFallback string
	Iterations        int
	FixedCount        int
	Remaining         int
	Assumptions       []forecastAssumptionView
	Teams             []forecastTeamOption
	StateValues       []string
	Fixtures          []forecastFixtureOption
	AllFixtures       []forecastFixtureOption
	CanAdd            bool
	DefaultHome       teamNameView
	DefaultAway       teamNameView
}

func (p forecastPage) SimulationCount() string {
	count := strconv.Itoa(p.Iterations)
	for i := len(count) - 3; i > 0; i -= 3 {
		count = count[:i] + "," + count[i:]
	}
	return count
}

type forecastModelView struct {
	// Path is the model's Forecast Lab page.
	ID, Name, Path                string
	Default, Selected, Comparison bool
}

type forecastAssumptionView struct {
	Fixture    string
	Kickoff    string
	KickoffUTC string
	Outcome    string
	// Remove is the scenario's canonical query without this assumption.
	Remove string
}

type forecastTeamOption struct {
	ID   string
	Name string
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

func forecastTeamOptions(teams []standings.Team) []forecastTeamOption {
	options := make([]forecastTeamOption, 0, len(teams))
	for _, team := range teams {
		options = append(options, forecastTeamOption{ID: team.ID, Name: displayName(team)})
	}
	sort.Slice(options, func(i, j int) bool {
		if options[i].Name != options[j].Name {
			return options[i].Name < options[j].Name
		}
		return options[i].ID < options[j].ID
	})
	return options
}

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

func forecastAssumptions(data cache.SeasonData, state forecaststate.State, removeURL func(string) string, location *time.Location) []forecastAssumptionView {
	byID := make(map[string]cache.Game, len(data.Games))
	for _, game := range data.Games {
		byID[game.ASAID] = game
	}
	values := make([]forecastAssumptionView, 0, len(state.Fixed))
	for gameID, outcome := range state.Fixed {
		game := byID[gameID]
		kickoff, _ := fixtures.ParseKickoff(game.KickoffUTC)
		fixture := fmt.Sprintf("%s vs %s", teamDisplay(data.Teams, game.HomeTeamID), teamDisplay(data.Teams, game.AwayTeamID))
		values = append(values, forecastAssumptionView{
			Fixture: fixture, Kickoff: kickoff.In(location).Format("Mon Jan 2, 3:04 PM MST"), KickoffUTC: kickoff.UTC().Format(time.RFC3339),
			Outcome: outcomeLabel(data.Teams, game, outcome), Remove: removeURL(gameID),
		})
	}
	sort.Slice(values, func(i, j int) bool { return values[i].Fixture < values[j].Fixture })
	return values
}

func teamDisplay(teams []standings.Team, id string) string {
	for _, team := range teams {
		if team.ID == id {
			return displayName(team)
		}
	}
	return id
}

func outcomeLabel(teams []standings.Team, game cache.Game, outcome simulation.Outcome) string {
	switch outcome {
	case simulation.HomeWin:
		return teamDisplay(teams, game.HomeTeamID) + " win"
	case simulation.AwayWin:
		return teamDisplay(teams, game.AwayTeamID) + " win"
	default:
		return "Draw"
	}
}
