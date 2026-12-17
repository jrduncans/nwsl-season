package simulation

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// The ways a team's season ends other than losing in a round.
const (
	runMissed   = "did-not-qualify"
	runChampion = "champion"
)

// playoffs is a bracket as the engine numbers it, with the IDs behind the
// numbers.
type playoffs struct {
	bracket       engine.ForecastBracket
	rounds, slots []string
}

// CheckPostseason reports whether Run would accept the request's postseason
// progress, so callers can withhold odds with an explanation instead of
// failing the forecast. It does not sample or build predictions.
func CheckPostseason(request Request) error {
	if request.Postseason == nil {
		return nil
	}
	season, err := numberTeams(request.Teams)
	if err != nil {
		return err
	}
	playoffs, err := preparePlayoffs(request, season)
	if err != nil || playoffs == nil {
		return err
	}
	// A canceled page request must not look like progress that can't be
	// followed, and this takes a millisecond.
	return engine.CheckSeasonForecast(context.Background(), engine.ForecastRequest{Teams: len(season.teams), Matches: []engine.ForecastMatch{}, PlayoffPlaces: request.PlayoffPlaces, Iterations: 1, Bracket: &playoffs.bracket})
}

// preparePlayoffs returns nil when the request has no playoffs to simulate. The
// engine checks that the bracket is complete and that the progress follows it.
func preparePlayoffs(request Request, season season) (*playoffs, error) {
	if request.PlayoffBracket == nil || (request.Postseason != nil && request.Postseason.Unavailable != "") {
		return nil, nil
	}
	format := request.PlayoffBracket.Copy()
	if err := format.Validate(); err != nil {
		return nil, fmt.Errorf("forecast playoff bracket: %w", err)
	}
	if format.AdvancementPolicy != competition.AdvancementFixed {
		return nil, errors.New("forecast playoff bracket needs fixed advancement")
	}
	prepared := &playoffs{bracket: engine.ForecastBracket{Rounds: len(format.Rounds)}}
	for _, round := range format.Rounds {
		prepared.rounds = append(prepared.rounds, round.ID)
	}
	round := func(slot competition.BracketSlot) int { return slices.Index(prepared.rounds, slot.RoundID) }
	slices.SortFunc(format.Slots, func(a, b competition.BracketSlot) int {
		if difference := round(a) - round(b); difference != 0 {
			return difference
		}
		return strings.Compare(a.ID, b.ID)
	})
	for _, slot := range format.Slots {
		prepared.slots = append(prepared.slots, slot.ID)
	}
	for _, slot := range format.Slots {
		sides := engine.ForecastSides{Seeds: slot.SeedPair}
		for _, connection := range format.Connections {
			if connection.DestinationSlotID != slot.ID {
				continue
			}
			if len(connection.SourceSlotIDs) != 2 || slot.SeedPair != nil {
				return nil, fmt.Errorf("forecast playoff slot %q must have a seed pair or two prior winners", slot.ID)
			}
			sides.Winners = &[2]int{slices.Index(prepared.slots, connection.SourceSlotIDs[0]), slices.Index(prepared.slots, connection.SourceSlotIDs[1])}
		}
		if sides == (engine.ForecastSides{}) {
			return nil, fmt.Errorf("forecast playoff slot %q has no teams", slot.ID)
		}
		prepared.bracket.Slots = append(prepared.bracket.Slots, engine.ForecastSlot{Round: round(slot), Sides: sides})
	}
	if request.Postseason == nil {
		return prepared, nil
	}
	for _, game := range request.Games {
		if game.Status != standings.CompletedStatus {
			return nil, errors.New("postseason requires final regular-season results")
		}
	}
	var err error
	prepared.bracket.Progress, err = prepared.progress(*request.Postseason, season)
	return prepared, err
}

func (p *playoffs) progress(state Postseason, season season) (*engine.ForecastProgress, error) {
	progress := &engine.ForecastProgress{Seeds: make([]int, len(state.Seeds))}
	for seed := range progress.Seeds {
		number, known := season.number[state.Seeds[seed+1]]
		if !known {
			return nil, errors.New("postseason needs resolved final seeds")
		}
		progress.Seeds[seed] = number
	}
	var err error
	if progress.Matches, err = p.matches(state.Slots, season); err != nil {
		return nil, err
	}
	progress.Assumed, err = p.matches(state.Scenarios, season)
	return progress, err
}

func (p *playoffs) matches(bySlot map[string]PostseasonMatch, season season) ([]engine.ForecastPlayoffMatch, error) {
	matches := make([]engine.ForecastPlayoffMatch, 0, len(bySlot))
	for slot, id := range p.slots {
		match, ok := bySlot[id]
		if !ok {
			continue
		}
		home, homeKnown := season.number[match.Home]
		away, awayKnown := season.number[match.Away]
		numbered := engine.ForecastPlayoffMatch{Slot: slot, Home: home, Away: away, Hosted: match.Hosted}
		winner, winnerKnown := season.number[match.Winner]
		if !homeKnown || !awayKnown || (match.Winner != "" && !winnerKnown) {
			return nil, fmt.Errorf("postseason slot %q has an unknown team", id)
		}
		if winnerKnown {
			numbered.Winner = &winner
		}
		matches = append(matches, numbered)
	}
	if len(matches) != len(bySlot) {
		return nil, errors.New("postseason includes unknown bracket slots")
	}
	return matches, nil
}

// describe adds a team's playoff chances, and what is already settled.
func (p *playoffs) describe(row *TeamResult, chances engine.ForecastTeam) {
	add := func(to map[string]float64, key string, chance float64) {
		if chance > 0 {
			to[key] = chance
		}
	}
	for number, round := range p.rounds {
		add(row.RoundReach, round, chances.Reach[number])
		add(row.RunEnds, round, chances.Lose[number])
	}
	add(row.RunEnds, runMissed, chances.Miss)
	add(row.RunEnds, runChampion, chances.Champion)
	settled := chances.Settled
	if settled == nil {
		return
	}
	row.ChampionshipClinched, row.ChampionshipEliminated = settled.Champion, !settled.Contending
	row.ReachedRounds = map[string]bool{}
	for _, round := range settled.Reached {
		row.ReachedRounds[p.rounds[round]] = true
	}
	if settled.Lost != nil {
		row.EliminatedRound = p.rounds[*settled.Lost]
	}
}

// MatchOutlook contains regulation results and chances to advance, oriented to
// the supplied home and away teams. A neutral match averages both assignments.
type MatchOutlook struct {
	forecast.OutcomeProbabilities
	HomeAdvance, AwayAdvance float64
}

// PlayoffMatchOutlook uses the simulator's distribution and draw resolution.
func PlayoffMatchOutlook(predictor forecast.Predictor, home, away string, neutral bool) (MatchOutlook, error) {
	odds, advance, err := playoffMatch(predictor, home, away)
	if err != nil {
		return MatchOutlook{}, err
	}
	if neutral {
		other, otherAdvance, err := playoffMatch(predictor, away, home)
		if err != nil {
			return MatchOutlook{}, err
		}
		odds = forecast.OutcomeProbabilities{HomeWin: (odds.HomeWin + other.AwayWin) / 2, Draw: (odds.Draw + other.Draw) / 2, AwayWin: (odds.AwayWin + other.HomeWin) / 2}
		advance = (advance + 1 - otherAdvance) / 2
	}
	return MatchOutlook{OutcomeProbabilities: odds, HomeAdvance: advance, AwayAdvance: 1 - advance}, nil
}

// playoffMatch returns the regulation results and the home team's chance to
// advance. A draw goes to each team in proportion to its chance to win.
func playoffMatch(predictor forecast.Predictor, home, away string) (forecast.OutcomeProbabilities, float64, error) {
	game := standings.Game{ID: "playoff:" + home + ":" + away, Status: RemainingStatus, HomeTeamID: home, AwayTeamID: away}
	predict := predictor.Distribution
	if postseason, ok := predictor.(forecast.PostseasonPredictor); ok {
		predict = postseason.PostseasonDistribution
	}
	distribution, err := predict(game)
	if err != nil {
		return forecast.OutcomeProbabilities{}, 0, fmt.Errorf("forecast playoff pairing %q and %q: %w", home, away, err)
	}
	odds := distribution.Outcomes()
	homeShare := .5
	if decisive := odds.HomeWin + odds.AwayWin; decisive > 0 {
		homeShare = odds.HomeWin / decisive
	}
	return odds, odds.HomeWin + odds.Draw*homeShare, nil
}

// advanceChances has every home team's chance to advance against every away
// team.
func advanceChances(predictor forecast.Predictor, teams []standings.Team) ([][]float64, error) {
	chances := make([][]float64, len(teams))
	for home := range teams {
		chances[home] = make([]float64, len(teams))
		for away := range teams {
			if home == away {
				continue
			}
			_, advance, err := playoffMatch(predictor, teams[home].ID, teams[away].ID)
			if err != nil {
				return nil, err
			}
			chances[home][away] = min(advance, 1)
		}
	}
	return chances, nil
}
