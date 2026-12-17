package scenarios

import (
	"context"
	"fmt"

	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// maxSeasonFixtures bounds the remaining matches. Two matchdays of a 16-team
// league is 16 matches; postponements add a few.
const maxSeasonFixtures = 84

type seasonGame struct {
	id         string
	home, away int
}

// seasonState is the season so far plus the remaining results fixed while
// answers are worked out.
type seasonState struct {
	ctx     context.Context
	target  int
	teamIDs []string
	// games are the remaining matches, and outcome each one's fixed result
	// (home win, draw, away win) or -1.
	games   []seasonGame
	outcome []int8
	// points and wins include completed matches and fixed results.
	points, wins []int
	// Completed-match values.
	gdNow, gfNow []int
	// h2hPoints[a][b] is the points a earned against b in completed matches.
	h2hPoints [][]int
	// h2hGoals[a][b] is the goals a scored against b in completed matches.
	h2hGoals  [][]int
	teamGames [][]int
}

func newSeasonState(ctx context.Context, teams []standings.Team, games []standings.Game, targetTeamID string) (*seasonState, error) {
	n := len(teams)
	index := make(map[string]int, n)
	s := &seasonState{
		ctx: ctx, teamIDs: make([]string, n),
		points: make([]int, n), wins: make([]int, n), gdNow: make([]int, n), gfNow: make([]int, n),
		h2hPoints: make([][]int, n), h2hGoals: make([][]int, n), teamGames: make([][]int, n),
	}
	for i, team := range teams {
		index[team.ID], s.teamIDs[i] = i, team.ID
		s.h2hPoints[i], s.h2hGoals[i] = make([]int, n), make([]int, n)
	}
	target, ok := index[targetTeamID]
	if !ok {
		return nil, fmt.Errorf("target team %q not found", targetTeamID)
	}
	s.target = target
	for _, game := range games {
		home, homeOK := index[game.HomeTeamID]
		away, awayOK := index[game.AwayTeamID]
		if !homeOK || !awayOK || home == away {
			return nil, fmt.Errorf("game %q has unknown teams", game.ID)
		}
		switch game.Status {
		case standings.CompletedStatus:
			if game.HomeScore == nil || game.AwayScore == nil {
				return nil, fmt.Errorf("completed game %q lacks score", game.ID)
			}
			s.addCompleted(home, away, *game.HomeScore, *game.AwayScore)
		case fixtures.PreMatchStatus:
			s.teamGames[home] = append(s.teamGames[home], len(s.games))
			s.teamGames[away] = append(s.teamGames[away], len(s.games))
			s.games = append(s.games, seasonGame{id: game.ID, home: home, away: away})
			s.outcome = append(s.outcome, -1)
		default:
			return nil, fmt.Errorf("game %q has unsafe status %q", game.ID, game.Status)
		}
	}
	if len(s.games) > maxSeasonFixtures {
		return nil, fmt.Errorf("too many remaining matches: %d", len(s.games))
	}
	return s, nil
}

func (s *seasonState) addCompleted(home, away, homeScore, awayScore int) {
	s.gdNow[home] += homeScore - awayScore
	s.gdNow[away] += awayScore - homeScore
	s.gfNow[home] += homeScore
	s.gfNow[away] += awayScore
	homePoints, awayPoints := 1, 1
	switch {
	case homeScore > awayScore:
		homePoints, awayPoints = 3, 0
		s.wins[home]++
	case awayScore > homeScore:
		homePoints, awayPoints = 0, 3
		s.wins[away]++
	}
	s.points[home] += homePoints
	s.points[away] += awayPoints
	s.h2hPoints[home][away] += homePoints
	s.h2hPoints[away][home] += awayPoints
	s.h2hGoals[home][away] += homeScore
	s.h2hGoals[away][home] += awayScore
}

func (s *seasonState) set(index int, outcome int8) {
	s.outcome[index] = outcome
	s.applyOutcome(s.games[index], outcome, 1)
}

func (s *seasonState) clear(index int) {
	s.applyOutcome(s.games[index], s.outcome[index], -1)
	s.outcome[index] = -1
}

func (s *seasonState) applyOutcome(game seasonGame, outcome int8, sign int) {
	switch outcome {
	case 0:
		s.points[game.home] += 3 * sign
		s.wins[game.home] += sign
	case 1:
		s.points[game.home] += sign
		s.points[game.away] += sign
	case 2:
		s.points[game.away] += 3 * sign
		s.wins[game.away] += sign
	}
}
