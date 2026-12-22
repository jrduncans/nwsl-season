//go:build e2e

package e2e

import (
	"fmt"
	"testing"
)

// The static site's preview makes up the matches of each scenario
// (publisher/examples/preview_tests/scenarios.rs). For the regular seasons in progress
// or just over, this makes the same ones, so that a test can work out what a page should
// say.

// currentSeason is the season in progress.
const currentSeason = "2026"

// Each season has 16 teams that play each other home and away.
const (
	fixtureTeams       = 16
	fixtureGames       = fixtureTeams * (fixtureTeams - 1)
	fixturePlayedGames = fixtureGames / 2
)

type game struct {
	ID, Home, Away       string
	Round                int // from 0
	Played               bool
	HomeGoals, AwayGoals int
}

// seasonConfig describes a season that is part of a scenario.
type seasonConfig struct {
	// scenario is its name in the preview.
	scenario string
	// playedRounds is how many rounds are completed, from the first.
	playedRounds int
	// leaveUnplayed, when set, completes every match of the next round for which it
	// returns false.
	leaveUnplayed func(game) bool
	// score gives completed matches' results; nil uses halfSeasonScore.
	score func(game) (home, away int)
}

// games makes the season's matches: a double round robin by the circle method, with
// venues that alternate in the first half and swap in the second.
func (cfg seasonConfig) games() []game {
	score := cfg.score
	if score == nil {
		score = halfSeasonScore
	}
	const half = fixtureTeams - 1
	var games []game
	for round := range 2 * half {
		pairing := round % half
		slot := func(i int) int {
			if i == 0 {
				return 0
			}
			return 1 + (i-1+pairing)%half
		}
		for i := range fixtureTeams / 2 {
			home, away := slot(i), slot(fixtureTeams-1-i)
			if (i+pairing)%2 == 1 {
				home, away = away, home
			}
			if round >= half {
				home, away = away, home
			}
			g := game{ID: fmt.Sprintf("game-%03d", len(games)+1), Home: teamID(home), Away: teamID(away), Round: round}
			if round < cfg.playedRounds || round == cfg.playedRounds && cfg.leaveUnplayed != nil && !cfg.leaveUnplayed(g) {
				g.Played = true
				g.HomeGoals, g.AwayGoals = score(g)
			}
			games = append(games, g)
		}
	}
	return games
}

// teamID is the ID of a made-up team. Lower numbers come first in the final table of
// openPostseason's season by ID, not by number: team-10 is before team-2.
func teamID(i int) string { return fmt.Sprintf("team-%d", i) }

// halfSeasonScore gives deterministic wins, draws and losses.
func halfSeasonScore(g game) (int, int) {
	switch g.ID[len(g.ID)-1] % 3 {
	case 0:
		return 2, 1
	case 1:
		return 1, 1
	default:
		return 0, 1
	}
}

// halfSeason is a season with half of its matches played.
func halfSeason() seasonConfig { return seasonConfig{scenario: "half-season", playedRounds: 15} }

// winFor returns g completed 1-0 for the team.
func winFor(g game, team string) game {
	g.Played, g.HomeGoals, g.AwayGoals = true, 1, 0
	if g.Home != team {
		g.HomeGoals, g.AwayGoals = 0, 1
	}
	return g
}

// pendingGameOf returns the team's only unplayed match. The late-season scenarios leave
// exactly one for some teams.
func pendingGameOf(t *testing.T, games []game, team string) game {
	t.Helper()
	var found []game
	for _, g := range games {
		if !g.Played && (g.Home == team || g.Away == team) {
			found = append(found, g)
		}
	}
	if len(found) != 1 {
		t.Fatalf("%s has %d unplayed matches, want 1", team, len(found))
	}
	return found[0]
}

// withGame returns a copy of games with the one of the same ID replaced.
func withGame(games []game, changed game) []game {
	out := append([]game(nil), games...)
	for i := range out {
		if out[i].ID == changed.ID {
			out[i] = changed
		}
	}
	return out
}
