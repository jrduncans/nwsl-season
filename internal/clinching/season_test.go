package clinching

import (
	"context"
	"errors"
	"slices"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func status(teams []standings.Team, games []standings.Game, order []string, team string, achievement competition.Achievement) (AchievementResult, error) {
	season, err := NewSeason(teams, games, order)
	if err != nil {
		return AchievementResult{}, err
	}
	values, _, err := season.Statuses(context.Background(), team, []competition.Achievement{achievement})
	if err != nil {
		return AchievementResult{}, err
	}
	return values[0], nil
}

func newGame(id, home, away string) standings.Game {
	return standings.Game{ID: id, Status: "PreMatch", HomeTeamID: home, AwayTeamID: away}
}
func TestEvaluatePointsClassifications(t *testing.T) {
	teams := []standings.Team{{ID: "t"}, {ID: "a"}, {ID: "b"}}
	achievement := competition.Achievement{ID: "test", Label: "Test", TopK: 1}
	result, err := status(teams, []standings.Game{newGame("a-b", "a", "b")}, []string{"a-b"}, "t", achievement)
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != NotClinched || result.StrictlyAhead != (CountEvidence{Value: 1, Kind: "lower_bound"}) {
		t.Fatalf("not-clinched result=%+v", result)
	}
	// A target already six points clear cannot be caught by either opponent.
	six := 6
	games := []standings.Game{{ID: "t-a", Status: standings.CompletedStatus, HomeTeamID: "t", AwayTeamID: "a", HomeScore: &six, AwayScore: new(0)}, {ID: "t-b", Status: standings.CompletedStatus, HomeTeamID: "t", AwayTeamID: "b", HomeScore: &six, AwayScore: new(0)}}
	result, err = status(teams, games, []string{}, "t", achievement)
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != Clinched {
		t.Fatalf("clinched result=%+v", result)
	}
}

func TestCompletedUndeterminedTieIsComparedWithCutoff(t *testing.T) {
	teams := []standings.Team{{ID: "target"}, {ID: "rival"}, {ID: "sink-a"}, {ID: "sink-b"}}
	zero, one := 0, 1
	games := []standings.Game{
		{ID: "target-win", Status: standings.CompletedStatus, HomeTeamID: "target", AwayTeamID: "sink-a", HomeScore: &one, AwayScore: &zero},
		{ID: "rival-win", Status: standings.CompletedStatus, HomeTeamID: "rival", AwayTeamID: "sink-b", HomeScore: &one, AwayScore: &zero},
	}

	topThree := competition.Achievement{ID: "top-three", Label: "Top three", TopK: 3}
	result, err := status(teams, games, []string{}, "target", topThree)
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != Clinched || result.Method != ProofAccessibleTiebreak {
		t.Fatalf("top-three result = %+v, want accessible-tiebreak clinch", result)
	}
	if result.StrictlyAhead != (CountEvidence{Value: 0, Kind: "lower_bound"}) ||
		result.AtLeastLevel != (CountEvidence{Value: 1, Kind: "upper_bound"}) {
		t.Fatalf("top-three evidence = %+v/%+v, want possible rank range 1-2", result.StrictlyAhead, result.AtLeastLevel)
	}

	shield := competition.Achievement{ID: "shield", Label: "Shield", TopK: 1}
	result, err = status(teams, games, []string{}, "target", shield)
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != Unresolved || result.Method != ProofMissingDisciplinary {
		t.Fatalf("shield result = %+v, want unresolved cutoff-crossing tie", result)
	}
}

func TestCompletedTieCountsAccessibleTeamsDefinitelyAhead(t *testing.T) {
	teams := []standings.Team{{ID: "leader"}, {ID: "target"}, {ID: "rival"}, {ID: "sink-a"}, {ID: "sink-b"}, {ID: "sink-c"}}
	zero, one, two := 0, 1, 2
	games := []standings.Game{
		{ID: "leader-win", Status: standings.CompletedStatus, HomeTeamID: "leader", AwayTeamID: "sink-a", HomeScore: &two, AwayScore: &zero},
		{ID: "target-win", Status: standings.CompletedStatus, HomeTeamID: "target", AwayTeamID: "sink-b", HomeScore: &one, AwayScore: &zero},
		{ID: "rival-win", Status: standings.CompletedStatus, HomeTeamID: "rival", AwayTeamID: "sink-c", HomeScore: &one, AwayScore: &zero},
	}
	shield := competition.Achievement{ID: "shield", Label: "Shield", TopK: 1}

	result, err := status(teams, games, []string{}, "target", shield)
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != NotClinched || result.Method != ProofAccessibleTiebreak {
		t.Fatalf("result = %+v, want leader to settle non-clinch before disciplinary tie", result)
	}
	if result.StrictlyAhead != (CountEvidence{Value: 1, Kind: "lower_bound"}) {
		t.Fatalf("strictly-ahead evidence = %+v, want one definitely-ahead team", result.StrictlyAhead)
	}
}

func TestNoHelpNamesTheMatchesToWin(t *testing.T) {
	teams := []standings.Team{{ID: "a"}, {ID: "b"}, {ID: "t"}}
	won := func(id, home, away string) standings.Game {
		return standings.Game{ID: id, Status: standings.CompletedStatus, HomeTeamID: home, AwayTeamID: away, HomeScore: new(1), AwayScore: new(0)}
	}
	// t has 6 points and b can reach 9: one more win draws level, two go past.
	games := []standings.Game{
		newGame("late", "t", "a"), won("1", "t", "a"), newGame("middle", "b", "a"), won("2", "t", "a"), won("3", "b", "a"), won("4", "b", "a"), newGame("early", "a", "t"), newGame("last", "t", "a"),
	}
	got, err := status(teams, games, []string{"early", "middle", "late", "last"}, "t", competition.Achievement{ID: "test", TopK: 1})
	if err != nil {
		t.Fatal(err)
	}
	if got.Status != NotClinched || got.NoHelp.State != NoHelpGuaranteed || !slices.Equal(got.NoHelp.FixtureIDs, []string{"early", "late"}) {
		t.Fatalf("result = %+v, want t to clinch by winning early and late", got)
	}
}

func TestSettleBacksEachAnswerWithRivalCounts(t *testing.T) {
	const atLeast, atMost = "lower_bound", "upper_bound"
	for name, test := range map[string]struct {
		value         engine.StatusOutcome
		status        Status
		method        ProofMethod
		ahead, level  CountEvidence
		reasonPresent bool
	}{
		"enough already ahead":    {engine.StatusOutcome{Status: engine.NotClinched, Ahead: 5, WithinReach: 9}, NotClinched, ProofCheapBound, CountEvidence{5, atLeast}, CountEvidence{5, atLeast}, false},
		"enough can finish ahead": {engine.StatusOutcome{Status: engine.NotClinched, Ahead: 1, WithinReach: 9}, NotClinched, ProofPointsOptimization, CountEvidence{4, atLeast}, CountEvidence{4, atLeast}, false},
		"too few within reach":    {engine.StatusOutcome{Status: engine.Clinched, Ahead: 1, WithinReach: 3}, Clinched, ProofCheapBound, CountEvidence{1, atMost}, CountEvidence{3, atMost}, false},
		"too few together":        {engine.StatusOutcome{Status: engine.Clinched, Ahead: 1, WithinReach: 4}, Clinched, ProofPointsOptimization, CountEvidence{3, atMost}, CountEvidence{3, atMost}, false},
		"level":                   {engine.StatusOutcome{Status: engine.LeftToTiebreak, Ahead: 1, WithinReach: 4}, Unresolved, ProofUnprovedScoreTiebreak, CountEvidence{3, atMost}, CountEvidence{4, atLeast}, true},
	} {
		got, err := settle(AchievementResult{TopK: 4}, test.value)
		if err != nil {
			t.Fatal(err)
		}
		if got.Status != test.status || got.Method != test.method || got.StrictlyAhead != test.ahead || got.AtLeastLevel != test.level || (got.Reason != "") != test.reasonPresent {
			t.Errorf("%s: %+v", name, got)
		}
	}
	if _, err := settle(AchievementResult{}, engine.StatusOutcome{Status: "new"}); err == nil {
		t.Error("an unknown status was accepted")
	}
}

func TestNewSeasonRejectsUnsafeInput(t *testing.T) {
	teams := []standings.Team{{ID: "a"}, {ID: "b"}}
	g := newGame("g", "a", "b")
	scored, live := g, g
	scored.HomeScore = new(1)
	live.Status = "InProgress"
	for name, test := range map[string]struct {
		teams []standings.Team
		games []standings.Game
		order []string
	}{
		"repeated team":          {[]standings.Team{{ID: "a"}, {ID: "a"}}, nil, nil},
		"unknown team":           {teams, []standings.Game{newGame("g", "a", "c")}, []string{"g"}},
		"team against itself":    {teams, []standings.Game{newGame("g", "a", "a")}, []string{"g"}},
		"repeated match":         {teams, []standings.Game{g, g}, []string{"g", "g"}},
		"score before kickoff":   {teams, []standings.Game{scored}, []string{"g"}},
		"result without a score": {teams, []standings.Game{{ID: "g", Status: standings.CompletedStatus, HomeTeamID: "a", AwayTeamID: "b"}}, nil},
		"match under way":        {teams, []standings.Game{live}, []string{"g"}},
		"match not in the order": {teams, []standings.Game{g}, nil},
		"order repeats a match":  {teams, []standings.Game{g, newGame("h", "b", "a")}, []string{"g", "g"}},
	} {
		if _, err := NewSeason(test.teams, test.games, test.order); err == nil {
			t.Errorf("%s: accepted", name)
		}
	}
}

func TestStatusesStopWhenCanceled(t *testing.T) {
	season, err := NewSeason([]standings.Team{{ID: "a"}, {ID: "b"}}, []standings.Game{{ID: "g", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "b"}}, []string{"g"})
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, _, err := season.Statuses(ctx, "a", []competition.Achievement{{ID: competition.AchievementShield, TopK: 1}}); !errors.Is(err, context.Canceled) {
		t.Fatalf("err = %v, want context.Canceled", err)
	}
}
