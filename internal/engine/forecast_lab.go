package engine

import (
	"context"
	"encoding/json"
	"errors"
)

// ForecastLab is one season's Forecast Lab data file: everything a browser
// needs to forecast the season and draw the page. Teams and matches are
// numbered from 0, as in a ForecastRequest.
type ForecastLab struct {
	Season string `json:"season"`
	// ResultsThrough is the date of the last match played, empty before the
	// first.
	ResultsThrough string `json:"results_through"`
	// ScheduleNote says what is wrong with the cached matches, if anything.
	// VenueNote is added for a model whose VenuePending is set.
	ScheduleNote  string             `json:"schedule_note"`
	VenueNote     string             `json:"venue_note"`
	Iterations    int                `json:"iterations"`
	PlayoffPlaces int                `json:"playoff_places"`
	Teams         []ForecastLabTeam  `json:"teams"`
	Matches       []ForecastLabMatch `json:"matches"`
	// Fixtures are the matches a visitor can assume, in kickoff order.
	Fixtures []ForecastLabFixture `json:"fixtures"`
	// Clinched and Eliminated have, for each team, the settled finishes: 1 for
	// first, 4 for the top four, and so on.
	Clinched   [][]int `json:"clinched"`
	Eliminated [][]int `json:"eliminated"`
	// Bracket leaves out Advance, which each model has. Nil leaves out the
	// playoffs.
	Bracket *ForecastBracket   `json:"bracket,omitempty"`
	Models  []ForecastLabModel `json:"models"`
}

type ForecastLabTeam struct {
	ID   string `json:"id"`
	Name string `json:"name"`
	Code string `json:"code"`
	Logo string `json:"logo"`
}

type ForecastLabMatch struct {
	ID   string `json:"id"`
	Home int    `json:"home"`
	Away int    `json:"away"`
	// Score is nil for a match still to play.
	Score *[2]int `json:"score,omitempty"`
}

type ForecastLabFixture struct {
	Match int `json:"match"`
	// Kickoff is for a page without its script, which shows local times.
	Kickoff    string `json:"kickoff"`
	KickoffUTC string `json:"kickoff_utc"`
}

// ForecastLabModel is a forecast model fitted to the season.
type ForecastLabModel struct {
	ID           string `json:"id"`
	Name         string `json:"name"`
	Description  string `json:"description"`
	Inputs       string `json:"inputs"`
	Assumptions  string `json:"assumptions"`
	Default      bool   `json:"default,omitempty"`
	VenuePending bool   `json:"venue_pending,omitempty"`
	Seed         uint64 `json:"seed"`
	// Expected has the expected goals of each match still to play, in order.
	Expected [][2]float64 `json:"expected"`
	Advance  [][]float64  `json:"advance,omitempty"`
}

// ForecastLabRequest asks for a scenario as HTML.
type ForecastLabRequest struct {
	// Lab is an encoded ForecastLab.
	Lab        json.RawMessage `json:"lab"`
	Model      string          `json:"model"`
	Comparison string          `json:"comparison,omitempty"`
	// Assumed has results as a scenario link does, such as "match-id:h".
	Assumed []string `json:"assumed,omitempty"`
	// Forecasts has Model's forecast of the scenario, then Comparison's. The
	// engine calculates them when it is empty, as it does in a browser.
	Forecasts []Forecast `json:"forecasts,omitempty"`
}

// DrawForecastLab returns the contents of a Forecast Lab page's scenario root.
// A scenario that doesn't fit the season is an error here; callers check first.
func DrawForecastLab(ctx context.Context, request ForecastLabRequest) (string, error) {
	answer, err := call[struct {
		HTML    string `json:"html"`
		Refused string `json:"refused"`
	}](ctx, "forecast_lab", request)
	if err != nil {
		return "", err
	}
	if answer.Refused != "" {
		return "", errors.New(answer.Refused)
	}
	return answer.HTML, nil
}

// Binary is the engine itself, for browsers to run.
func Binary() []byte { return binary }
