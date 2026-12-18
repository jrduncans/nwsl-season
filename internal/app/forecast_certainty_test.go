package app

import (
	"testing"

	"github.com/jrduncans/nwsl-season/internal/standings"
)

func TestPointsEliminationsCountOnlyTeamsStrictlyOutOfReach(t *testing.T) {
	score := func(value int) *int { return &value }
	completed := func(id, home, away string, homeScore, awayScore int) standings.Game {
		return standings.Game{ID: id, Status: standings.CompletedStatus, HomeTeamID: home, AwayTeamID: away, HomeScore: score(homeScore), AwayScore: score(awayScore)}
	}
	teams := []standings.Team{{ID: "a"}, {ID: "b"}, {ID: "c"}, {ID: "d"}}
	games := []standings.Game{
		completed("1", "a", "d", 1, 0),
		completed("2", "a", "c", 1, 0),
		completed("3", "b", "d", 1, 0),
		completed("4", "b", "c", 1, 0),
		completed("5", "c", "d", 1, 0),
		// d (0 points) and c (3 points) each have one match left.
		{ID: "6", Status: "PreMatch", HomeTeamID: "c", AwayTeamID: "d"},
	}

	got := pointsEliminations(teams, games, []int{1, 2})
	// a and b have 6 points. d can reach 3, so both stay ahead of it.
	if !got["d"][1] || !got["d"][2] {
		t.Fatalf("d eliminations = %v, want places 1 and 2", got["d"])
	}
	// c can reach 6 and tie a and b, so the points bound cannot rule it out.
	if got["c"][1] || got["c"][2] {
		t.Fatalf("c eliminations = %v, want none while a tie remains possible", got["c"])
	}
	if len(got["a"]) != 0 || len(got["b"]) != 0 {
		t.Fatalf("leaders were eliminated: a=%v b=%v", got["a"], got["b"])
	}
}
