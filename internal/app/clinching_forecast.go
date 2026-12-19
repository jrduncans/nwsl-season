package app

import (
	"context"
	"fmt"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
)

// seedPairs are the first-round seed pairs of season's playoffs, empty when
// its bracket isn't known.
func seedPairs(season string) [][2]int {
	pairs := [][2]int{}
	entry, ok := competition.Lookup(season, "Playoffs")
	if !ok || entry.BracketFormat == nil {
		return pairs
	}
	for _, slot := range entry.BracketFormat.Slots {
		if slot.SeedPair != nil {
			pairs = append(pairs, *slot.SeedPair)
		}
	}
	return pairs
}

// clinchingForecast runs the default Forecast Lab model with the bracket's
// seed pairs, through the shared forecast executor and its cache. It returns
// nil when no forecast is available, so the page still renders without
// likelihoods; a failed forecast degrades the page.
func (a *application) clinchingForecast(ctx context.Context, data cache.SeasonData, season string, rules competition.Rules) *simulation.Result {
	if a.forecasts == nil {
		return nil
	}
	pairs := seedPairs(season)
	places := playoffPlaces(rules)
	if len(pairs) == 0 || places != 2*len(pairs) {
		return nil
	}
	model := forecast.Default().Model
	request := simulation.Request{Teams: data.Teams, Games: standingsGames(data.Games), XGoals: forecastXGoals(data), HistoricalVenue: forecastVenueSample(data), Model: model, Iterations: a.options.ForecastIterations, PlayoffPlaces: places, SeedPairs: pairs}
	key := forecastResultKey(data, forecaststate.State{}, model.Info().ID, a.options.ForecastIterations, places, nil) + "\x00clinching"
	results, err := a.forecasts.results(withForecastTrigger(ctx, "http"), []forecastTask{{key: key, request: request}})
	if err != nil {
		markDegraded(ctx)
		return nil
	}
	return &results[0]
}

// likelihoodText rounds a simulated share for a finish the exact search says
// is possible: distinguish no samples from a small share, and allow "100%"
// only when the caller certifies a complete share for the sole possibility.
func likelihoodText(p float64, only bool) string {
	switch {
	case p <= 0:
		return "possible; odds unavailable"
	case only:
		return "100%"
	case p < 0.005:
		return "<1%"
	case p >= 0.995:
		return ">99%"
	default:
		return fmt.Sprintf("%.0f%%", p*100)
	}
}
