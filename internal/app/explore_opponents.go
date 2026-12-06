package app

import (
	"fmt"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/forecast"
)

// opponentAdjustmentNote describes the switch, so the note reads the same, and
// keeps its length, whether the switch is on or off.
const opponentAdjustmentNote = "Adjust for opponents rescales values to an average opponent at a neutral venue with even rest."

// exploreOpponentFactors divide a match's values for (Scored) and against
// (Allowed) the team; ExpectedPoints, less the season's AveragePoints, is
// subtracted from its points and xPoints. See forecast.OpponentAdjustments.
type exploreOpponentFactors struct {
	Scored         float64 `json:"scored"`
	Allowed        float64 `json:"allowed"`
	ExpectedPoints float64 `json:"expectedPoints"`
}

// exploreOpponentCoverage counts the season's completed matches with xG,
// which alone contribute to opponent ratings. AveragePoints is an average
// team's expected points in the season's average match.
type exploreOpponentCoverage struct {
	XGMatches     int     `json:"xgMatches"`
	Completed     int     `json:"completed"`
	AveragePoints float64 `json:"averagePoints"`
}

// Note returns the coverage clause, or nothing when coverage is complete.
func (coverage exploreOpponentCoverage) Note() string {
	if coverage.XGMatches == coverage.Completed {
		return ""
	}
	return fmt.Sprintf("Opponent ratings use %d of %d matches with xG.", coverage.XGMatches, coverage.Completed)
}

// populateExploreOpponentFactors gives each match its team's factors. A season
// without xG, or whose ratings cannot be fitted, has no coverage, so it offers
// no adjustment.
func populateExploreOpponentFactors(season *exploreTeamSeason, data cache.SeasonData) {
	adjustment, err := forecast.OpponentAdjustments(forecast.FitInput{
		Teams: data.Teams, Games: standingsGames(data.Games),
		XGoals: forecastXGoals(data), HistoricalVenue: forecastVenueSample(data),
	})
	if err != nil || adjustment.XGMatches == 0 {
		return
	}
	season.Opponents = &exploreOpponentCoverage{XGMatches: adjustment.XGMatches, Completed: adjustment.CompletedMatches, AveragePoints: adjustment.AveragePoints}
	for teamIndex := range season.Teams {
		matches := season.Teams[teamIndex].Matches
		for index := range matches {
			fixture, ok := adjustment.Fixtures[matches[index].ID]
			if !ok {
				continue
			}
			side := fixture.Away
			if matches[index].Venue == "Home" {
				side = fixture.Home
			}
			matches[index].Opponents = &exploreOpponentFactors{Scored: side.Scored, Allowed: side.Allowed, ExpectedPoints: side.ExpectedPoints}
		}
	}
}

// adjustedPointsCovered reports whether an adjusted match has adjusted
// points: points, unlike goals, have no coverage flag of their own.
func adjustedPointsCovered(match exploreMatchRecord) bool {
	return match.Opponents != nil
}
