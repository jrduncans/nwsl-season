package engine

import (
	"context"
	"encoding/json"
	"errors"
)

// PlayoffsLab is one season's Playoffs Forecast Lab data file: everything a
// browser needs to simulate playoff scenarios and draw the page. Teams, rounds
// and slots are numbered from 0, and seeds from 1.
type PlayoffsLab struct {
	Season string `json:"season"`
	// Warning is non-empty when championship odds are withheld.
	Warning       string                 `json:"warning,omitempty"`
	Iterations    int                    `json:"iterations"`
	PlayoffPlaces int                    `json:"playoff_places"`
	Teams         []ForecastLabTeam      `json:"teams"`
	Qualifiers    []PlayoffsQualifier    `json:"qualifiers"`
	Rounds        []PlayoffsRound        `json:"rounds"`
	Slots         []PlayoffsSlot         `json:"slots"`
	Seeds         []int                  `json:"seeds,omitempty"`
	Matches       []ForecastPlayoffMatch `json:"matches,omitempty"`
	Eliminated    []PlayoffsEliminated   `json:"eliminated,omitempty"`
	Models        []PlayoffsLabModel     `json:"models"`
}

type PlayoffsQualifier struct {
	Team int `json:"team"`
	Seed int `json:"seed"`
}

type PlayoffsRound struct {
	ID       string `json:"id"`
	Label    string `json:"label"`
	Singular string `json:"singular"`
}

type PlayoffsSlot struct {
	ID    string        `json:"id"`
	Label string        `json:"label"`
	Round int           `json:"round"`
	Sides ForecastSides `json:"sides"`
}

type PlayoffsEliminated struct {
	Team  int  `json:"team"`
	Round *int `json:"round,omitempty"`
}

// PlayoffsLabModel is a forecast model fitted to the regular season.
type PlayoffsLabModel struct {
	ID          string      `json:"id"`
	Name        string      `json:"name"`
	Description string      `json:"description"`
	Default     bool        `json:"default,omitempty"`
	Seed        uint64      `json:"seed,omitempty"`
	Advance     [][]float64 `json:"advance,omitempty"`
}

// PlayoffsConditionalForecast is one precomputed conditional forecast for the
// By match view, keyed by bracket slot and assumed winner IDs.
type PlayoffsConditionalForecast struct {
	Slot     string   `json:"slot"`
	Winner   string   `json:"winner"`
	Forecast Forecast `json:"forecast"`
}

// PlayoffsForecastRequest asks for a playoff scenario as HTML.
type PlayoffsForecastRequest struct {
	// Lab is an encoded PlayoffsLab.
	Lab        json.RawMessage `json:"lab"`
	Model      string          `json:"model"`
	Comparison string          `json:"comparison,omitempty"`
	// Assumed has playoff winners as a scenario link does:
	// "slot-id:winner-id:team-a:team-b".
	Assumed []string `json:"assumed,omitempty"`
	// Forecasts has Model's forecast of the scenario, then Comparison's. The
	// engine calculates them when empty, as it does in a browser.
	Forecasts []Forecast `json:"forecasts,omitempty"`
	// Impact has the conditional forecasts for By match, keyed by slot and
	// winner IDs. The engine calculates them when empty unless OmitImpact is set.
	Impact     []PlayoffsConditionalForecast `json:"impact,omitempty"`
	OmitImpact bool                          `json:"omit_impact,omitempty"`
}

// DrawPlayoffsForecast returns the contents of a Playoffs Forecast Lab page's
// scenario root.
func DrawPlayoffsForecast(ctx context.Context, request PlayoffsForecastRequest) (string, error) {
	answer, err := call[struct {
		HTML    string `json:"html"`
		Refused string `json:"refused"`
	}](ctx, "playoffs_forecast", request)
	if err != nil {
		return "", err
	}
	if answer.Refused != "" {
		return "", errors.New(answer.Refused)
	}
	return answer.HTML, nil
}
