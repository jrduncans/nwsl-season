package engine

import "context"

// ForecastRequest asks for the chances of every finish. Teams, matches and
// bracket slots are numbered from 0, and seeds from 1.
type ForecastRequest struct {
	Teams         int             `json:"teams"`
	Matches       []ForecastMatch `json:"matches"`
	PlayoffPlaces int             `json:"playoff_places"`
	// Iterations is how many times to play the rest of the season.
	Iterations int    `json:"iterations"`
	Seed       uint64 `json:"seed"`
	// Bracket is nil to leave out the playoffs.
	Bracket *ForecastBracket `json:"bracket,omitempty"`
	// SeedPairs, when set, also counts each team's first-round opponents.
	SeedPairs [][2]int `json:"seed_pairs,omitempty"`
}

// ForecastMatch has either a score or expected goals, home team first.
type ForecastMatch struct {
	Home     int         `json:"home"`
	Away     int         `json:"away"`
	Score    *[2]int     `json:"score,omitempty"`
	Expected *[2]float64 `json:"expected,omitempty"`
	// Assumed fixes the result of a match still to play.
	Assumed Result `json:"assumed,omitempty"`
}

// ForecastBracket is a fixed playoff bracket.
type ForecastBracket struct {
	Rounds int `json:"rounds"`
	// Slots are in round order, so the final is last.
	Slots []ForecastSlot `json:"slots"`
	// Advance has each home team's chance to advance against each away team: a
	// row for every home team.
	Advance [][]float64 `json:"advance,omitempty"`
	// Progress is nil before the playoff field is final.
	Progress *ForecastProgress `json:"progress,omitempty"`
}

// ForecastSlot is one match of the bracket.
type ForecastSlot struct {
	Round int           `json:"round"`
	Sides ForecastSides `json:"sides"`
}

// ForecastSides has the two seeds that meet in a slot, or the two earlier slots
// whose winners do.
type ForecastSides struct {
	Seeds   *[2]int `json:"seeds,omitempty"`
	Winners *[2]int `json:"winners,omitempty"`
}

// ForecastProgress is the final playoff field and the matches known so far.
type ForecastProgress struct {
	// Seeds has the team with each seed, best first.
	Seeds   []int                  `json:"seeds"`
	Matches []ForecastPlayoffMatch `json:"matches,omitempty"`
	// Assumed has winners a visitor chose for matches without a result.
	Assumed []ForecastPlayoffMatch `json:"assumed,omitempty"`
}

type ForecastPlayoffMatch struct {
	Slot int `json:"slot"`
	Home int `json:"home"`
	Away int `json:"away"`
	// Winner is nil for a match still to play.
	Winner *int `json:"winner,omitempty"`
	// Hosted means the final is at the home team's own stadium.
	Hosted bool `json:"hosted,omitempty"`
}

// Forecast has chances from 0 to 1. Teams, rounds and slots are in the
// request's order.
type Forecast struct {
	Teams []ForecastTeam `json:"teams"`
	// Slots has each team's chance to be on each side of each bracket slot.
	Slots    [][2][]float64    `json:"slots,omitempty"`
	Seedings []ForecastSeeding `json:"seedings,omitempty"`
}

// ForecastTeam is one team's chances. Teams level on everything but
// disciplinary points share the places between them equally.
type ForecastTeam struct {
	ExpectedPoints float64 `json:"expected_points"`
	// The ranges leave out about a tenth of the runs at each end.
	PointsRange      [2]int           `json:"points_range"`
	Points           []ForecastPoints `json:"points"`
	ExpectedPosition float64          `json:"expected_position"`
	PositionRange    [2]int           `json:"position_range"`
	// Positions has the chance of each place, from first.
	Positions []float64 `json:"positions"`
	Shield    float64   `json:"shield"`
	TopFour   float64   `json:"top_four"`
	Playoffs  float64   `json:"playoffs"`
	// Reach and Lose have the chance to play and to go out in each round.
	Reach    []float64 `json:"reach,omitempty"`
	Lose     []float64 `json:"lose,omitempty"`
	Miss     float64   `json:"miss"`
	Champion float64   `json:"champion"`
	// Settled is nil before the playoff field is final.
	Settled *ForecastRun `json:"settled"`
}

type ForecastPoints struct {
	Points int     `json:"points"`
	Chance float64 `json:"chance"`
}

// ForecastRun is a team's playoffs so far, with any assumed winners.
type ForecastRun struct {
	Champion   bool `json:"champion"`
	Contending bool `json:"contending"`
	// Reached has the rounds the team is sure to play in.
	Reached []int `json:"reached"`
	// Lost is the round it went out in.
	Lost *int `json:"lost"`
}

// ForecastSeeding is the chance of one seed, first opponent and set of own
// results for a team.
type ForecastSeeding struct {
	Team int `json:"team"`
	// Seed is 0 for a team outside the first round, which has no Opponent.
	Seed     int  `json:"seed"`
	Opponent *int `json:"opponent"`
	// Own has the results of the team's matches still to play, in the request's
	// order.
	Own    []Result `json:"own"`
	Chance float64  `json:"chance"`
}

// SeasonForecast plays the rest of a season many times. Equal requests have
// equal answers.
func SeasonForecast(ctx context.Context, request ForecastRequest) (Forecast, error) {
	return call[Forecast](ctx, "season_forecast", request)
}

// CheckSeasonForecast returns an error if SeasonForecast couldn't follow the
// request's bracket and its progress. Advance may be missing.
func CheckSeasonForecast(ctx context.Context, request ForecastRequest) error {
	_, err := call[struct{}](ctx, "season_forecast_check", request)
	return err
}
