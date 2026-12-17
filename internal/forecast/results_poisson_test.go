package forecast

import (
	"math"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/standings"
)

func TestResultsPoissonUsesPriorsWithoutCompletedGames(t *testing.T) {
	predictor, err := NewResultsPoissonV1().Fit(FitInput{Teams: teams()})
	if err != nil {
		t.Fatal(err)
	}
	distribution, err := predictor.Distribution(standings.Game{ID: "future", Status: "PreMatch", HomeTeamID: "alpha", AwayTeamID: "bravo"})
	if err != nil {
		t.Fatal(err)
	}
	poisson := distribution
	if poisson.HomeGoals != priorHomeGoals || poisson.AwayGoals != priorAwayGoals {
		t.Fatalf("rates = %.2f, %.2f; want priors %.2f, %.2f", poisson.HomeGoals, poisson.AwayGoals, priorHomeGoals, priorAwayGoals)
	}
}

func TestResultsPoissonStrengthsAndClamp(t *testing.T) {
	goals := 20
	zero := 0
	predictor, err := NewResultsPoissonV1().Fit(FitInput{Teams: teams(), Games: []standings.Game{
		{ID: "done", Status: standings.CompletedStatus, HomeTeamID: "alpha", AwayTeamID: "bravo", HomeScore: &goals, AwayScore: &zero},
	}})
	if err != nil {
		t.Fatal(err)
	}
	distribution, err := predictor.Distribution(standings.Game{ID: "future", Status: "PreMatch", HomeTeamID: "alpha", AwayTeamID: "bravo"})
	if err != nil {
		t.Fatal(err)
	}
	poisson := distribution
	if poisson.HomeGoals != maximumRate {
		t.Fatalf("home rate = %.2f, want clamp %.2f", poisson.HomeGoals, maximumRate)
	}
	if poisson.AwayGoals <= minimumRate || poisson.AwayGoals >= priorAwayGoals {
		t.Fatalf("away rate = %.2f, want a shrunk value between %.2f and prior %.2f", poisson.AwayGoals, minimumRate, priorAwayGoals)
	}
}

func TestResultsPoissonRejectsMalformedCompletedGame(t *testing.T) {
	_, err := NewResultsPoissonV1().Fit(FitInput{Teams: teams(), Games: []standings.Game{{ID: "bad", Status: standings.CompletedStatus, HomeTeamID: "alpha", AwayTeamID: "bravo"}}})
	if err == nil {
		t.Fatal("Fit accepted a completed game without scores")
	}
}

func TestStrengthsAreNeutralAtPrior(t *testing.T) {
	attack, defense := strengths(teamTotals{}, 1.35)
	if math.Abs(attack-1) > 1e-12 || math.Abs(defense-1) > 1e-12 {
		t.Fatalf("strengths = %.12f, %.12f; want neutral", attack, defense)
	}
}

func teams() []standings.Team {
	return []standings.Team{{ID: "alpha", Name: "Alpha"}, {ID: "bravo", Name: "Bravo"}}
}
