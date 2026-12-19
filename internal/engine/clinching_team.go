package engine

import (
	"context"
	"encoding/json"
	"errors"
)

// ClinchingTeamData is one season's clinching team-page data file: everything
// a browser or server needs to answer what any team needs and draw its page.
// Teams are numbered from 0 in team-ID order, matches in match-ID order, and
// fixtures list every pending match in kickoff order (ties broken by ID).
type ClinchingTeamData struct {
	Season        string                 `json:"season"`
	PlayoffPlaces int                    `json:"playoff_places"`
	Achievements  []ClinchingAchievement `json:"achievements"`
	SeedPairs     [][2]int               `json:"seed_pairs,omitempty"`
	Record        ScoreRecord            `json:"record,omitzero"`
	// Complete is true when no team has more than one match left on the real
	// schedule, ignoring visitor assumptions.
	Complete bool                 `json:"complete,omitempty"`
	Teams    []ForecastLabTeam    `json:"teams"`
	Matches  []ForecastLabMatch   `json:"matches"`
	Fixtures []ForecastLabFixture `json:"fixtures"`
	// Forecast is nil when the season has no bracket or forecast fitting failed.
	Forecast *ClinchingTeamForecast `json:"forecast,omitempty"`
}

type ClinchingAchievement struct {
	ID   string `json:"id"`
	TopK int    `json:"top_k"`
}

// ClinchingTeamForecast holds the default forecast model's fitted numbers for a
// season's clinching team pages.
type ClinchingTeamForecast struct {
	ModelName  string       `json:"model_name"`
	Iterations int          `json:"iterations"`
	Seed       uint64       `json:"seed"`
	Expected   [][2]float64 `json:"expected"`
}

// ClinchingTeamRequest asks for one team's clinching scenario root as HTML.
type ClinchingTeamRequest struct {
	// Data is an encoded ClinchingTeamData.
	Data    json.RawMessage `json:"data"`
	Team    string          `json:"team"`
	Assumed []string        `json:"assumed,omitempty"`
	// Forecast is a precomputed forecast for this scenario from the server's
	// cache. When nil and OmitForecast is false, the engine computes it from
	// Data.Forecast (as in a browser).
	Forecast *Forecast `json:"forecast,omitempty"`
	// OmitForecast draws without chances even when Data.Forecast is present.
	OmitForecast bool `json:"omit_forecast,omitempty"`
}

// DrawClinchingTeam returns the contents of a clinching team page's scenario
// root. A scenario that doesn't fit the season is an error here; callers check
// first.
func DrawClinchingTeam(ctx context.Context, request ClinchingTeamRequest) (string, error) {
	answer, err := call[struct {
		HTML    string `json:"html"`
		Refused string `json:"refused"`
	}](ctx, "clinching_team", request)
	if err != nil {
		return "", err
	}
	if answer.Refused != "" {
		return "", errors.New(answer.Refused)
	}
	return answer.HTML, nil
}

// ClinchingDecisionsRequest asks for Decision Day clinching and elimination
// rows for each contender team.
type ClinchingDecisionsRequest struct {
	// Data is an encoded ClinchingTeamData.
	Data  json.RawMessage `json:"data"`
	Teams []string        `json:"teams"`
}

type ClinchingDecisionLine struct {
	Phrase   string `json:"phrase"`
	RowsHTML string `json:"rows_html"`
}

type ClinchingTeamDecision struct {
	Team           string                  `json:"team"`
	Lines          []ClinchingDecisionLine `json:"lines"`
	EliminatedHTML string                  `json:"eliminated_html"`
}

// DrawClinchingDecisions returns each contender's Decision Day clinching and
// elimination rows as HTML.
func DrawClinchingDecisions(ctx context.Context, request ClinchingDecisionsRequest) ([]ClinchingTeamDecision, error) {
	return call[[]ClinchingTeamDecision](ctx, "clinching_decisions", request)
}
