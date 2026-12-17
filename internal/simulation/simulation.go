// Package simulation forecasts a season by playing the rest of it many times.
// It fits the model and works out each match's expected goals; the season engine
// (engine/) does the rest. It is independent of HTTP, SQLite, and the
// source-data cache.
package simulation

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"sort"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// RemainingStatus is the source status for an unplayed fixture.
const RemainingStatus = fixtures.PreMatchStatus

// Outcome is a visitor's fixed match result.
type Outcome string

const (
	HomeWin Outcome = "h"
	Draw    Outcome = "d"
	AwayWin Outcome = "a"
)

var engineResults = map[Outcome]engine.Result{HomeWin: engine.HomeWin, Draw: engine.Draw, AwayWin: engine.AwayWin}

var outcomes = map[engine.Result]Outcome{engine.HomeWin: HomeWin, engine.Draw: Draw, engine.AwayWin: AwayWin}

// Valid reports whether o is a supported fixed result.
func (o Outcome) Valid() bool { return engineResults[o] != "" }

// Request describes one reproducible forecast.
type Request struct {
	Teams             []standings.Team
	Games             []standings.Game
	XGoals            map[string]forecast.ExpectedGoals
	HistoricalGames   []standings.Game
	HistoricalXGoals  map[string]forecast.ExpectedGoals
	HistoricalSeasons []forecast.HistoricalSeason
	HistoricalVenue   forecast.VenueSample
	Model             forecast.Model
	Fixed             map[string]Outcome
	Iterations        int
	PlayoffPlaces     int
	PlayoffBracket    *competition.BracketFormat
	Postseason        *Postseason
	// SeedPairs, when set, also counts each team's first-round pairing under
	// these bracket seed pairs; see Result.Seedings.
	SeedPairs [][2]int
}

// TeamResult contains probability and uncertainty aggregates for one team.
type TeamResult struct {
	Team                    standings.Team
	ExpectedPoints          float64
	PointsLow               int
	PointsHigh              int
	PointsProbability       []PointsProbability
	ExpectedPosition        float64
	PositionLow             int
	PositionHigh            int
	PositionProbability     []float64
	TopFourProbability      float64
	PlayoffProbability      float64
	ShieldProbability       float64
	ChampionshipProbability float64
	ChampionshipClinched    bool
	ChampionshipEliminated  bool
	RoundReach              map[string]float64
	RunEnds                 map[string]float64
	ReachedRounds           map[string]bool
	EliminatedRound         string
}

type PointsProbability struct {
	Points      int
	Probability float64
}

// Result is a complete forecast result.
type Result struct {
	Model                 forecast.Info
	Iterations            int
	Seed                  uint64
	FixedCount            int
	Remaining             int
	Teams                 []TeamResult
	ChampionshipSimulated bool
	// Seedings is set when the request names SeedPairs, keyed by team ID.
	Seedings map[string][]SeedingCount
	// BracketPositions counts the two topology sides of each slot separately.
	BracketPositions map[string][2]map[string]float64
	// Forecast is the engine's answer, with teams and matches numbered as in
	// the request's Question.
	Forecast engine.Forecast
}

// Question is a request as the engine gets it. Its teams and matches are
// numbered by their place in Teams and Games.
type Question struct {
	Teams   []standings.Team
	Games   []standings.Game
	Request engine.ForecastRequest
}

// Translate fits the request's model and returns the question Run would ask.
func Translate(request Request) (Question, error) {
	season, _, question, err := translate(request)
	return Question{Teams: season.teams, Games: season.games, Request: question}, err
}

// SeedingCount is the share of simulated seasons in which a team finished in
// Seed (zero outside the bracket) against OpponentID, with Own as its results
// in its remaining matches, fixed ones included. A finish that disciplinary
// points decide is not counted.
type SeedingCount struct {
	Seed        int
	OpponentID  string
	Own         map[string]Outcome
	Probability float64
}

// season is a request's teams and matches as the engine numbers them: by ID, so
// that the order they arrive in makes no difference.
type season struct {
	teams  []standings.Team
	number map[string]int
	// games has the completed and remaining ones. matches has the same, in the
	// same order, without the expected goals.
	games   []standings.Game
	matches []engine.ForecastMatch
}

// Run fits the model once and simulates the requested number of seasons. It
// can't be interrupted once the simulation starts, which takes well under a
// second.
func Run(ctx context.Context, request Request) (Result, error) {
	season, playoffs, engineRequest, err := translate(request)
	if err != nil {
		return Result{}, err
	}
	answer, err := engine.SeasonForecast(ctx, engineRequest)
	if err != nil {
		return Result{}, err
	}

	result := Result{
		Model:                 request.Model.Info(),
		Iterations:            request.Iterations,
		Seed:                  engineRequest.Seed,
		FixedCount:            len(request.Fixed),
		Remaining:             season.remaining(),
		ChampionshipSimulated: playoffs != nil,
		BracketPositions:      map[string][2]map[string]float64{},
		Forecast:              answer,
	}
	for number, team := range season.teams {
		row := teamResult(team, answer.Teams[number])
		if playoffs != nil {
			playoffs.describe(&row, answer.Teams[number])
		}
		result.Teams = append(result.Teams, row)
	}
	sortTeamResults(result.Teams)
	for slot, sides := range answer.Slots {
		result.BracketPositions[playoffs.slots[slot]] = [2]map[string]float64{season.chances(sides[0]), season.chances(sides[1])}
	}
	if len(request.SeedPairs) > 0 {
		result.Seedings = season.seedings(answer.Seedings)
	}
	return result, nil
}

// translate fits the model and asks the engine's question. The playoffs are nil
// when there are none to simulate.
func translate(request Request) (season, *playoffs, engine.ForecastRequest, error) {
	fail := func(err error) (season, *playoffs, engine.ForecastRequest, error) {
		return season{}, nil, engine.ForecastRequest{}, err
	}
	prepared, err := prepare(request)
	if err != nil {
		return fail(err)
	}
	predictor, err := request.Model.Fit(forecast.FitInput{Teams: request.Teams, Games: request.Games, XGoals: request.XGoals, HistoricalGames: request.HistoricalGames, HistoricalXGoals: request.HistoricalXGoals, HistoricalSeasons: request.HistoricalSeasons, HistoricalVenue: request.HistoricalVenue})
	if err != nil {
		return fail(fmt.Errorf("fit forecast model: %w", err))
	}
	if err := prepared.expect(predictor); err != nil {
		return fail(err)
	}
	playoffs, err := preparePlayoffs(request, prepared)
	if err != nil {
		return fail(err)
	}
	material := append(predictor.SeedMaterial(), request.Postseason.Material()...)
	question := engine.ForecastRequest{
		Teams: len(prepared.teams), Matches: prepared.matches, PlayoffPlaces: request.PlayoffPlaces, SeedPairs: request.SeedPairs,
		Iterations: request.Iterations, Seed: Seed(request.Model.Info().ID, request.Teams, request.Games, material),
	}
	if playoffs != nil {
		question.Bracket = &playoffs.bracket
		if question.Bracket.Advance, err = advanceChances(predictor, prepared.teams); err != nil {
			return fail(err)
		}
	}
	return prepared, playoffs, question, nil
}

func teamResult(team standings.Team, chances engine.ForecastTeam) TeamResult {
	row := TeamResult{
		Team:           team,
		ExpectedPoints: chances.ExpectedPoints, PointsLow: chances.PointsRange[0], PointsHigh: chances.PointsRange[1],
		ExpectedPosition: chances.ExpectedPosition, PositionLow: chances.PositionRange[0], PositionHigh: chances.PositionRange[1],
		PositionProbability: chances.Positions,
		TopFourProbability:  chances.TopFour, PlayoffProbability: chances.Playoffs, ShieldProbability: chances.Shield,
		ChampionshipProbability: chances.Champion,
		RoundReach:              map[string]float64{}, RunEnds: map[string]float64{},
	}
	for _, value := range chances.Points {
		row.PointsProbability = append(row.PointsProbability, PointsProbability{Points: value.Points, Probability: value.Chance})
	}
	return row
}

// chances names the teams that have any chance.
func (s season) chances(byTeam []float64) map[string]float64 {
	named := map[string]float64{}
	for number, chance := range byTeam {
		if chance > 0 {
			named[s.teams[number].ID] = chance
		}
	}
	return named
}

func (s season) seedings(counts []engine.ForecastSeeding) map[string][]SeedingCount {
	own := make([][]string, len(s.teams))
	for index, match := range s.matches {
		if match.Score == nil {
			own[match.Home] = append(own[match.Home], s.games[index].ID)
			own[match.Away] = append(own[match.Away], s.games[index].ID)
		}
	}
	named := map[string][]SeedingCount{}
	for _, count := range counts {
		row := SeedingCount{Seed: count.Seed, Own: make(map[string]Outcome, len(count.Own)), Probability: count.Chance}
		if count.Opponent != nil {
			row.OpponentID = s.teams[*count.Opponent].ID
		}
		for index, result := range count.Own {
			row.Own[own[count.Team][index]] = outcomes[result]
		}
		id := s.teams[count.Team].ID
		named[id] = append(named[id], row)
	}
	return named
}

func (s season) remaining() int {
	remaining := 0
	for _, match := range s.matches {
		if match.Score == nil {
			remaining++
		}
	}
	return remaining
}

// expect adds the expected goals of every remaining match.
func (s season) expect(predictor forecast.Predictor) error {
	for index := range s.matches {
		if s.matches[index].Score != nil {
			continue
		}
		distribution, err := predictor.Distribution(s.games[index])
		if err != nil {
			return fmt.Errorf("forecast fixture %q: %w", s.games[index].ID, err)
		}
		s.matches[index].Expected = &[2]float64{distribution.HomeGoals, distribution.AwayGoals}
	}
	return nil
}

func sortTeamResults(rows []TeamResult) {
	sort.Slice(rows, func(i, j int) bool {
		if rows[i].ExpectedPoints != rows[j].ExpectedPoints {
			return rows[i].ExpectedPoints > rows[j].ExpectedPoints
		}
		if rows[i].PlayoffProbability != rows[j].PlayoffProbability {
			return rows[i].PlayoffProbability > rows[j].PlayoffProbability
		}
		if rows[i].TopFourProbability != rows[j].TopFourProbability {
			return rows[i].TopFourProbability > rows[j].TopFourProbability
		}
		left, right := standings.DisplayName(rows[i].Team), standings.DisplayName(rows[j].Team)
		if left != right {
			return left < right
		}
		return rows[i].Team.ID < rows[j].Team.ID
	})
}

func prepare(request Request) (season, error) {
	if request.Model == nil {
		return season{}, errors.New("forecast model is required")
	}
	prepared, err := numberTeams(request.Teams)
	if err != nil {
		return season{}, err
	}
	prepared.matches = []engine.ForecastMatch{}
	games := slices.Clone(request.Games)
	slices.SortFunc(games, func(a, b standings.Game) int { return strings.Compare(a.ID, b.ID) })
	assumed := 0
	for index, game := range games {
		if game.ID == "" {
			return season{}, errors.New("forecast game has an empty ID")
		}
		if index > 0 && games[index-1].ID == game.ID {
			return season{}, fmt.Errorf("duplicate forecast game %q", game.ID)
		}
		home, homeKnown := prepared.number[game.HomeTeamID]
		away, awayKnown := prepared.number[game.AwayTeamID]
		if !homeKnown || !awayKnown {
			return season{}, fmt.Errorf("game %q references an unknown team", game.ID)
		}
		match := engine.ForecastMatch{Home: home, Away: away}
		switch game.Status {
		case standings.CompletedStatus:
			if game.HomeScore == nil || game.AwayScore == nil {
				return season{}, fmt.Errorf("completed game %q has no score", game.ID)
			}
			match.Score = &[2]int{*game.HomeScore, *game.AwayScore}
		case RemainingStatus:
			if game.HomeScore != nil || game.AwayScore != nil {
				return season{}, fmt.Errorf("remaining game %q already has a score", game.ID)
			}
			if outcome, ok := request.Fixed[game.ID]; ok {
				if !outcome.Valid() {
					return season{}, fmt.Errorf("invalid fixed outcome for game %q", game.ID)
				}
				match.Assumed = engineResults[outcome]
				assumed++
			}
		default:
			continue
		}
		prepared.games = append(prepared.games, game)
		prepared.matches = append(prepared.matches, match)
	}
	if assumed != len(request.Fixed) {
		return season{}, errors.New("a fixed game is not remaining")
	}
	return prepared, nil
}

func numberTeams(teams []standings.Team) (season, error) {
	numbered := season{teams: slices.Clone(teams), number: make(map[string]int, len(teams))}
	slices.SortFunc(numbered.teams, func(a, b standings.Team) int { return strings.Compare(a.ID, b.ID) })
	for number, team := range numbered.teams {
		if team.ID == "" {
			return season{}, errors.New("forecast team has an empty ID")
		}
		if _, exists := numbered.number[team.ID]; exists {
			return season{}, fmt.Errorf("duplicate forecast team %q", team.ID)
		}
		numbered.number[team.ID] = number
	}
	return numbered, nil
}
