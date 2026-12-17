package app

import (
	"context"
	"errors"
	"fmt"
	"maps"
	"slices"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
)

// clinchingAssumptionParts restates assumed results in kickoff order, from the
// team's side in its own matches.
func clinchingAssumptionParts(fixed map[string]clinching.Outcome, teamID string, labels map[string]string, games map[string]cache.Game) [][]scenarioRequirementPart {
	parts := [][]scenarioRequirementPart{}
	for _, id := range fixtureIDsInKickoffOrder(slices.Collect(maps.Keys(fixed)), games) {
		perspective := ""
		if g := games[id]; g.HomeTeamID == teamID || g.AwayTeamID == teamID {
			perspective = teamID
		}
		parts = append(parts, requirementParts(scenarioRequirement{GameID: id, Mask: outcomeMask([]clinching.Outcome{fixed[id]})}, perspective, labels, games))
	}
	return parts
}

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
// seed pairs and the fixed results, through the shared forecast executor and
// its cache. It returns nil when no forecast is available, so the page still
// renders without likelihoods; a failed forecast degrades the page. The error
// is errForecastOverloaded when a scenario endpoint request found no free
// calculation slot, and nil otherwise.
func (a *application) clinchingForecast(ctx context.Context, data cache.SeasonData, season string, rules competition.Rules, state forecaststate.State) (*simulation.Result, string, error) {
	if a.forecasts == nil {
		return nil, "", nil
	}
	pairs := seedPairs(season)
	places := playoffPlaces(rules)
	if len(pairs) == 0 || places != 2*len(pairs) {
		return nil, "", nil
	}
	model := forecast.Default().Model
	request := simulation.Request{Teams: data.Teams, Games: standingsGames(data.Games), XGoals: forecastXGoals(data), HistoricalVenue: forecastVenueSample(data), Model: model, Fixed: state.Fixed, Iterations: a.options.ForecastIterations, PlayoffPlaces: places, SeedPairs: pairs}
	key := forecastResultKey(data, state, model.Info().ID, a.options.ForecastIterations, places, nil) + "\x00clinching"
	results, err := a.forecasts.results(withForecastTrigger(ctx, "http"), []forecastTask{{key: key, request: request}})
	if err != nil {
		markDegraded(ctx)
		if errors.Is(err, errForecastOverloaded) && scenarioGate(ctx) != nil {
			return nil, "", err
		}
		return nil, "", nil
	}
	return &results[0], model.Info().Name, nil
}

type clinchingOpponentView struct {
	Code, Likelihood string
	Team             scenarioTeamToken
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

func clinchingOutcome(o simulation.Outcome) clinching.Outcome {
	switch o {
	case simulation.HomeWin:
		return clinching.HomeWin
	case simulation.Draw:
		return clinching.Draw
	default:
		return clinching.AwayWin
	}
}

func clinchingFinishHeading(seed, opponentSeed int) (string, string) {
	switch {
	case seed == 0:
		return "Misses the playoffs", ""
	case seed < opponentSeed:
		return ordinalRank(seed), "hosts " + ordinalRank(opponentSeed)
	default:
		return ordinalRank(seed), "at " + ordinalRank(opponentSeed)
	}
}
