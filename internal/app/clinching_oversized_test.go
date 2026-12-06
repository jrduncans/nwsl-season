package app

import (
	"testing"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
)

func TestOversizedThresholdCountsRenderedConditions(t *testing.T) {
	g := clinchingGroupView{Summary: scenarioExpression{Conditions: make([]scenarioRequirement, oversizedConditionLimit)}}
	if oversizedGroup(g) {
		t.Fatal("threshold itself should remain inline")
	}
	g.Summary.Alternatives = []scenarioExpression{{}}
	if !oversizedGroup(g) {
		t.Fatal("nested alternative should cross threshold")
	}
	g = clinchingGroupView{Summary: scenarioExpression{Conditions: []scenarioRequirement{{Score: &scenarios.ScoreCondition{Levels: make([]scenarios.ScoreLevel, oversizedConditionLimit)}}}}}
	if !oversizedGroup(g) {
		t.Fatal("score cascade must count toward size")
	}
}

func TestOversizedClausesIncludeOwnAndScore(t *testing.T) {
	games := rivalTestGames()
	game := games["sd-bos"]
	team := game.HomeTeamID
	group := clinchingGroupView{Own: []scenarioRequirement{{GameID: "sd-bos", Mask: maskHomeWin}}}
	score := scenarios.ScoreCondition{TeamID: team, RivalID: game.AwayTeamID, Levels: []scenarios.ScoreLevel{{Measure: scenarios.MeasureGoalDifference}, {Measure: scenarios.MeasureGoalsScored}}}
	clauses := []scenarios.Clause{{Conditions: []scenarios.FixtureCondition{{GameID: "sd-bos", AllowedOutcomes: []clinching.Outcome{clinching.HomeWin, clinching.Draw}}}, ScoreConditions: []scenarios.ScoreCondition{score}}}
	got := clausesForGroup(clauses, group, team, games)
	if len(got) != 1 || len(got[0].Conditions) != 1 || got[0].Conditions[0].AllowedOutcomes[0] != clinching.HomeWin || len(got[0].ScoreConditions) != 1 || len(got[0].ScoreConditions[0].Levels) != 2 {
		t.Fatalf("lost requirements: %+v", got)
	}
}

func TestOversizedScenarioCardsBoundedAndComplete(t *testing.T) {
	score := scenarios.ScoreCondition{TeamID: "sd", RivalID: "bos", Levels: []scenarios.ScoreLevel{{Measure: scenarios.MeasureGoalDifference}, {Measure: scenarios.MeasureGoalsScored}}}
	clauses := make([]scenarios.Clause, 101)
	for i := range clauses {
		clauses[i] = scenarios.Clause{Conditions: []scenarios.FixtureCondition{{GameID: "sd-bos", AllowedOutcomes: []clinching.Outcome{clinching.HomeWin}}}, ScoreConditions: []scenarios.ScoreCondition{score}}
	}
	view, ok := seedingAlternatives(scenarios.SeedingResult{Seeds: []scenarios.SeedFinish{{Seed: 1, Clauses: clauses}}}, 1, "njy", 2, rivalTestTeams, rivalTestGames(), nil, scenarioHistory{})
	if !ok {
		t.Fatal("page 2 missing")
	}
	if len(view.Scenarios) != 4 || view.First != 5 || view.Last != 8 || !view.HasPrevious || !view.HasNext {
		t.Fatalf("unbounded or missing navigation: %+v", view)
	}
	for _, card := range view.Scenarios {
		if len(card.Conditions) != 2 || card.Conditions[1].Score == nil || len(card.Conditions[1].Score.Levels) != 2 {
			t.Fatalf("incomplete card: %+v", card)
		}
	}
}
