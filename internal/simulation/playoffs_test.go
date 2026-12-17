package simulation

import (
	"context"
	"math"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func testPlayoffTeams() []standings.Team {
	teams := make([]standings.Team, 8)
	for i := range teams {
		teams[i] = standings.Team{ID: string(rune('a' + i))}
	}
	return teams
}

func testPlayoffBracket(t *testing.T) *competition.BracketFormat {
	t.Helper()
	entry, ok := competition.Lookup("2026", "Playoffs")
	if !ok || entry.BracketFormat == nil {
		t.Fatal("2026 playoff bracket unavailable")
	}
	return entry.BracketFormat
}

func TestPlayoffBracketAdvancesHigherSeedsAndTreatsFinalAsNeutral(t *testing.T) {
	teams := testPlayoffTeams()
	state := &Postseason{Seeds: map[int]string{}}
	for i, team := range teams {
		state.Seeds[i+1] = team.ID
	}
	result, err := Run(context.Background(), Request{Teams: teams, Model: homeAlwaysWins, Iterations: 1000, PlayoffPlaces: 8, PlayoffBracket: testPlayoffBracket(t), Postseason: state})
	if err != nil {
		t.Fatal(err)
	}
	for _, row := range result.Teams {
		finalist := row.Team.ID == "a" || row.Team.ID == "b"
		if finalist && row.ChampionshipProbability < .4 || !finalist && row.ChampionshipProbability != 0 {
			t.Errorf("%s wins %.3f; expected the two bracket finalists to split the neutral final", row.Team.ID, row.ChampionshipProbability)
		}
	}
}

func TestRunChampionshipOddsSumToOneAndRespectPlayoffQualification(t *testing.T) {
	teams := testPlayoffTeams()
	request := Request{Teams: teams, Model: forecast.NewXGPoissonScheduleLoadV1(), Iterations: 200, PlayoffPlaces: 8, PlayoffBracket: testPlayoffBracket(t)}
	first, err := Run(context.Background(), request)
	if err != nil {
		t.Fatal(err)
	}
	second, err := Run(context.Background(), request)
	if err != nil {
		t.Fatal(err)
	}
	if !first.ChampionshipSimulated || first.Seed != second.Seed {
		t.Fatalf("forecast metadata = %+v", first)
	}
	total := 0.0
	for i, row := range first.Teams {
		if row.ChampionshipProbability != second.Teams[i].ChampionshipProbability {
			t.Fatal("same snapshot produced different championship odds")
		}
		if row.ChampionshipProbability > row.PlayoffProbability {
			t.Fatalf("%s championship chance exceeds playoff chance", row.Team.ID)
		}
		total += row.ChampionshipProbability
	}
	if math.Abs(total-1) > 1e-9 {
		t.Fatalf("championship probabilities sum to %f, want 1", total)
	}
}

func TestRunRejectsMismatchedPlayoffBracket(t *testing.T) {
	_, err := Run(context.Background(), Request{Teams: testPlayoffTeams(), Model: fixedModel{}, Iterations: 1, PlayoffPlaces: 4, PlayoffBracket: testPlayoffBracket(t)})
	if err == nil {
		t.Fatal("accepted an eight-seed bracket with four playoff places")
	}
}
