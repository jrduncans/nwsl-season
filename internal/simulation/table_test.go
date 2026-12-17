package simulation

import (
	"context"
	"fmt"
	"math"
	"math/rand"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/standings"
)

// The engine ranks simulated seasons and the standings package ranks real ones,
// so both must give the same table. A finished season shows the engine's: each
// team's chance is 1 for its place, or shared between the places of the teams
// it is still level with.
func TestEngineTableMatchesTheStandings(t *testing.T) {
	rng := rand.New(rand.NewSource(1)) // #nosec G404 -- reproducible test seasons.
	level, headToHead := 0, 0
	for index := range 3000 {
		teams, games := randomSeason(rng)
		result, err := Run(context.Background(), Request{Teams: teams, Games: games, Model: fixedModel{}, Iterations: 1, PlayoffPlaces: 1})
		if err != nil {
			t.Fatal(err)
		}
		rows := map[string]TeamResult{}
		for _, row := range result.Teams {
			rows[row.Team.ID] = row
		}
		table := standings.Calculate(teams, games, standings.OfficialTotalRules())
		for place, row := range table {
			want := make([]float64, len(teams))
			if row.TieBreak.Undetermined {
				level++
				for other, value := range table {
					if value.TieBreak.Undetermined && fmt.Sprint(value.TieBreak.TiedTeamIDs) == fmt.Sprint(row.TieBreak.TiedTeamIDs) {
						want[other] = 1 / float64(len(row.TieBreak.TiedTeamIDs))
					}
				}
			} else {
				want[place] = 1
				if place > 0 && sameOverall(row.Record, table[place-1].Record) {
					headToHead++
				}
			}
			got := rows[row.Team.ID]
			if got.ExpectedPoints != float64(row.Record.Points) {
				t.Fatalf("season %d: %s has %g points, not %d", index, row.Team.ID, got.ExpectedPoints, row.Record.Points)
			}
			for other := range want {
				if math.Abs(got.PositionProbability[other]-want[other]) > 1e-9 {
					t.Fatalf("season %d: %s has places %v, not %v", index, row.Team.ID, got.PositionProbability, want)
				}
			}
		}
	}
	// Otherwise the last rules weren't really tested.
	if level < 1000 || headToHead < 400 {
		t.Fatalf("only %d teams stayed level and %d were split by head-to-head", level, headToHead)
	}
}

func sameOverall(a, b standings.Record) bool {
	return a.Points == b.Points && a.GoalDifference() == b.GoalDifference() && a.Wins == b.Wins && a.GoalsFor == b.GoalsFor
}

// randomSeason has few goals and matches, so that many teams finish level. In
// half the seasons every match ends 1-0 one way or the other: then teams with
// equal points differ only in the matches between them.
func randomSeason(rng *rand.Rand) ([]standings.Team, []standings.Game) {
	teams := make([]standings.Team, 2+rng.Intn(15))
	for index := range teams {
		teams[index].ID = string(rune('a' + index))
	}
	most, oneNil := 2+rng.Intn(3), rng.Intn(2) == 0
	games := make([]standings.Game, rng.Intn(6*len(teams)))
	for index := range games {
		home := rng.Intn(len(teams))
		away := (home + 1 + rng.Intn(len(teams)-1)) % len(teams)
		homeGoals, awayGoals := rng.Intn(most), rng.Intn(most)
		if oneNil {
			homeGoals = rng.Intn(2)
			awayGoals = 1 - homeGoals
		}
		games[index] = standings.Game{ID: fmt.Sprintf("%03d", index), Status: standings.CompletedStatus, HomeTeamID: teams[home].ID, AwayTeamID: teams[away].ID, HomeScore: &homeGoals, AwayScore: &awayGoals}
	}
	return teams, games
}
