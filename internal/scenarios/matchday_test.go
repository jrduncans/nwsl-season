package scenarios

import (
	"context"
	"fmt"
	"reflect"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func testSeason(t *testing.T, teams []standings.Team, games []standings.Game, order []string) *clinching.Season {
	t.Helper()
	season, err := clinching.NewSeason(teams, games, order)
	if err != nil {
		t.Fatal(err)
	}
	return season
}

// generateAll answers for one team from its real position before the slate.
func generateAll(t *testing.T, season *clinching.Season, slate Slate, team string, decisionDay bool, achievements ...competition.Achievement) map[competition.AchievementID]Result {
	t.Helper()
	statuses, _, err := season.Statuses(context.Background(), team, achievements)
	if err != nil {
		t.Fatal(err)
	}
	baselines := map[competition.AchievementID]clinching.AchievementResult{}
	for _, status := range statuses {
		baselines[status.Achievement] = status
	}
	results, _, err := Generate(context.Background(), Request{Season: season, Slate: slate, TeamID: team, Achievements: achievements, Baselines: baselines, DecisionDay: decisionDay})
	if err != nil {
		t.Fatal(err)
	}
	for _, result := range results {
		if err := result.Validate(slate); err != nil {
			t.Errorf("%s %s: %v", team, result.Achievement, err)
		}
	}
	return results
}

func generate(t *testing.T, season *clinching.Season, slate Slate, team string, achievement competition.Achievement) Result {
	t.Helper()
	return generateAll(t, season, slate, team, false, achievement)[achievement.ID]
}

func TestGenerateFindsMinimalOutcomeOnlyClause(t *testing.T) {
	teams := []standings.Team{{ID: "a", Name: "Alpha"}, {ID: "b", Name: "Bravo"}}
	game := standings.Game{ID: "g1", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "b"}
	slate, err := DefineSlate([]ScheduledGame{{ID: "g1", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "b", KickoffUTC: time.Date(2026, 8, 1, 20, 0, 0, 0, time.UTC), Matchday: new(4)}})
	if err != nil {
		t.Fatal(err)
	}
	season := testSeason(t, teams, []standings.Game{game}, []string{"g1"})
	result := generate(t, season, slate, "a", competition.Achievement{ID: competition.AchievementPlayoffs, TopK: 1})
	if result.State != OpportunityCanClinch || !result.CanClinch {
		t.Fatalf("result = %+v, want can clinch", result)
	}
	if len(result.Clauses) != 1 || len(result.Clauses[0].Conditions) != 1 {
		t.Fatalf("clauses = %+v, want one single-fixture clause", result.Clauses)
	}
	condition := result.Clauses[0].Conditions[0]
	if condition.GameID != "g1" || len(condition.AllowedOutcomes) != 1 || condition.AllowedOutcomes[0] != clinching.HomeWin {
		t.Fatalf("condition = %+v, want g1 home win", condition)
	}
	if result.TotalAssignments != 3 || result.CertifiedAssignments != 1 {
		t.Fatalf("result diagnostics = %+v, want one certified assignment", result)
	}
}

func TestGenerateSearchesTiebreakOnlyUnresolvedBaseline(t *testing.T) {
	teams := []standings.Team{{ID: "target"}, {ID: "rival"}, {ID: "sink-a"}, {ID: "sink-b"}}
	zero, one := 0, 1
	games := []standings.Game{
		{ID: "target-played", Status: standings.CompletedStatus, HomeTeamID: "target", AwayTeamID: "sink-a", HomeScore: &one, AwayScore: &zero},
		{ID: "rival-played", Status: standings.CompletedStatus, HomeTeamID: "rival", AwayTeamID: "sink-b", HomeScore: &one, AwayScore: &zero},
		{ID: "slate", Status: "PreMatch", HomeTeamID: "target", AwayTeamID: "sink-a"},
	}
	slate, err := DefineSlate([]ScheduledGame{{
		ID: "slate", Status: "PreMatch", HomeTeamID: "target", AwayTeamID: "sink-a",
		KickoffUTC: time.Date(2026, 8, 1, 20, 0, 0, 0, time.UTC), Matchday: new(4),
	}})
	if err != nil {
		t.Fatal(err)
	}
	season := testSeason(t, teams, games, []string{"slate"})
	achievement := competition.Achievement{ID: competition.AchievementHomePlayoff, TopK: 2}
	baselines, _, err := season.Statuses(context.Background(), "target", []competition.Achievement{achievement})
	if err != nil {
		t.Fatal(err)
	}
	if baselines[0].Status != clinching.Unresolved || baselines[0].Method != clinching.ProofUnprovedScoreTiebreak {
		t.Fatalf("baseline = %+v, want unresolved score-tiebreak frontier", baselines[0])
	}

	result := generate(t, season, slate, "target", achievement)
	if result.State != OpportunityCanClinch || !result.CanClinch || result.CertifiedAssignments != 2 || result.UnresolvedAssignments != 1 {
		t.Fatalf("result = %+v, want win-or-draw points clinch plus one unresolved loss", result)
	}
	if len(result.Clauses) != 1 || len(result.Clauses[0].Conditions) != 1 {
		t.Fatalf("clauses = %+v, want one merged condition", result.Clauses)
	}
	condition := result.Clauses[0].Conditions[0]
	if condition.GameID != "slate" || fmt.Sprint(condition.AllowedOutcomes) != fmt.Sprint([]clinching.Outcome{clinching.HomeWin, clinching.Draw}) {
		t.Fatalf("condition = %+v, want target win or draw", condition)
	}
}

func TestGenerateFindsPlayoffEliminationClause(t *testing.T) {
	teams := []standings.Team{{ID: "a", Name: "Alpha"}, {ID: "b", Name: "Bravo"}}
	game := standings.Game{ID: "g1", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "b"}
	slate, err := DefineSlate([]ScheduledGame{{ID: "g1", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "b", KickoffUTC: time.Date(2026, 8, 1, 20, 0, 0, 0, time.UTC), Matchday: new(4)}})
	if err != nil {
		t.Fatal(err)
	}
	season := testSeason(t, teams, []standings.Game{game}, []string{"g1"})
	achievement := competition.Achievement{ID: competition.AchievementPlayoffs, TopK: 1}
	result := generate(t, season, slate, "a", achievement)
	if result.AlreadyEliminated || !result.CanBeEliminated {
		t.Fatalf("elimination result = %+v, want one upcoming elimination path", result)
	}
	if len(result.EliminationClauses) != 1 || len(result.EliminationClauses[0].Conditions) != 1 {
		t.Fatalf("elimination clauses = %+v, want one single-fixture clause", result.EliminationClauses)
	}
	condition := result.EliminationClauses[0].Conditions[0]
	if condition.GameID != "g1" || len(condition.AllowedOutcomes) != 1 || condition.AllowedOutcomes[0] != clinching.AwayWin {
		t.Fatalf("elimination condition = %+v, want g1 away win", condition)
	}
}

func TestGenerateMarksAlreadyPointsEliminatedFromPlayoffs(t *testing.T) {
	teams := []standings.Team{{ID: "a"}, {ID: "b"}, {ID: "c"}}
	zero, one := 0, 1
	games := []standings.Game{
		{ID: "played", Status: standings.CompletedStatus, HomeTeamID: "b", AwayTeamID: "a", HomeScore: &one, AwayScore: &zero},
		{ID: "g1", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c"},
	}
	slate, err := DefineSlate([]ScheduledGame{{ID: "g1", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c", KickoffUTC: time.Date(2026, 8, 1, 20, 0, 0, 0, time.UTC), Matchday: new(4)}})
	if err != nil {
		t.Fatal(err)
	}
	season := testSeason(t, teams, games, []string{"g1"})
	achievement := competition.Achievement{ID: competition.AchievementPlayoffs, TopK: 1}
	result := generate(t, season, slate, "a", achievement)
	if !result.AlreadyEliminated || result.CanBeEliminated || len(result.EliminationClauses) != 0 {
		t.Fatalf("elimination result = %+v, want already eliminated", result)
	}
}

func TestPlayoffEliminationUsesTheFullSeasonPointsCeiling(t *testing.T) {
	teams := []standings.Team{{ID: "a"}, {ID: "b"}, {ID: "c"}}
	games := []standings.Game{
		{ID: "slate", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c"},
		{ID: "later", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "c"},
	}
	slate, err := DefineSlate([]ScheduledGame{
		{ID: "slate", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c", KickoffUTC: time.Date(2026, 8, 1, 20, 0, 0, 0, time.UTC), Matchday: new(4)},
		{ID: "later", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "c", KickoffUTC: time.Date(2026, 8, 8, 20, 0, 0, 0, time.UTC), Matchday: new(5)},
	})
	if err != nil {
		t.Fatal(err)
	}
	season := testSeason(t, teams, games, []string{"slate", "later"})
	achievement := competition.Achievement{ID: competition.AchievementPlayoffs, TopK: 1}
	result := generate(t, season, slate, "a", achievement)
	if result.AlreadyEliminated || result.CanBeEliminated {
		t.Fatalf("elimination result = %+v, a later target win must keep elimination unproved", result)
	}
}

func TestDefineSlateUsesKickoffWindowWhenMatchdayIsUnavailable(t *testing.T) {
	start := time.Date(2026, 8, 1, 20, 0, 0, 0, time.UTC)
	slate, err := DefineSlate([]ScheduledGame{
		{ID: "near", Status: "PreMatch", HomeTeamID: "a", AwayTeamID: "b", KickoffUTC: start},
		{ID: "inside", Status: "PreMatch", HomeTeamID: "c", AwayTeamID: "d", KickoffUTC: start.Add(119 * time.Hour)},
		{ID: "outside", Status: "PreMatch", HomeTeamID: "e", AwayTeamID: "f", KickoffUTC: start.Add(120 * time.Hour)},
	})
	if err != nil {
		t.Fatal(err)
	}
	if slate.Source != SourceKickoffWindow || len(slate.FixtureIDs) != 2 || slate.FixtureIDs[0] != "near" || slate.FixtureIDs[1] != "inside" {
		t.Fatalf("slate = %+v, want deterministic 120-hour kickoff window", slate)
	}
}

func TestResultValidateRejectsEmptyConditionOutcomes(t *testing.T) {
	slate := Slate{ID: "s", DefinitionVersion: DefinitionVersion, State: SlateReady, Source: SourceKickoffWindow, StartsAtUTC: time.Unix(1, 0), LatestKickoffUTC: time.Unix(1, 0), CutoffUTC: time.Unix(2, 0), FixtureIDs: []string{"g"}}
	result := Result{TeamID: "a", Achievement: competition.AchievementPlayoffs, TopK: 1, State: OpportunityCanClinch, CanClinch: true, TotalAssignments: 3, CertifiedAssignments: 1, Clauses: []Clause{{Conditions: []FixtureCondition{{GameID: "g", AllowedOutcomes: []clinching.Outcome{}}}}}}
	if err := result.Validate(slate); err == nil {
		t.Fatal("empty allowed outcomes were accepted")
	}
}

func TestGenerateFindsEliminationForcedByLaterFixture(t *testing.T) {
	teams := []standings.Team{}
	for _, id := range []string{"target", "a", "b", "c", "e", "f", "g", "h"} {
		teams = append(teams, standings.Team{ID: id})
	}
	zero, one := 0, 1
	completed := func(id, home, away string, homeScore, awayScore *int) standings.Game {
		return standings.Game{ID: id, Status: standings.CompletedStatus, HomeTeamID: home, AwayTeamID: away, HomeScore: homeScore, AwayScore: awayScore}
	}
	games := []standings.Game{
		completed("t-win", "target", "e", &one, &zero),
		completed("t-draw", "target", "f", &one, &one),
		completed("a-win", "a", "f", &one, &zero),
		completed("a-draw-1", "a", "g", &one, &one),
		completed("a-draw-2", "a", "h", &one, &one),
		completed("b-win", "b", "g", &one, &zero),
		completed("c-draw-1", "c", "f", &one, &one),
		completed("c-draw-2", "c", "h", &one, &one),
		{ID: "slate", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "e"},
		{ID: "later", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c"},
	}
	start := time.Date(2026, 9, 25, 20, 0, 0, 0, time.UTC)
	slate, err := DefineSlate([]ScheduledGame{
		{ID: "slate", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "e", KickoffUTC: start, Matchday: new(1)},
		{ID: "later", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c", KickoffUTC: start.Add(7 * 24 * time.Hour), Matchday: new(2)},
	})
	if err != nil {
		t.Fatal(err)
	}
	season := testSeason(t, teams, games, []string{"slate", "later"})
	achievement := competition.Achievement{ID: competition.AchievementPlayoffs, TopK: 2}
	result := generate(t, season, slate, "target", achievement)
	if result.AlreadyEliminated || !result.CanBeEliminated || len(result.EliminationClauses) != 1 {
		t.Fatalf("elimination result = %+v, want one later-fixture-forced clause", result)
	}
	conditions := result.EliminationClauses[0].Conditions
	if len(conditions) != 1 || conditions[0].GameID != "slate" || len(conditions[0].AllowedOutcomes) != 2 || conditions[0].AllowedOutcomes[0] != clinching.HomeWin || conditions[0].AllowedOutcomes[1] != clinching.Draw {
		t.Fatalf("conditions = %+v, want b win or draw", conditions)
	}
}

// On decision day the batch proves only who is already out. It must agree with
// the full search, including when only the matches left force the last opponent
// past the team.
func TestDecisionDayBatchKeepsAlreadyEliminated(t *testing.T) {
	teams := []standings.Team{}
	for _, id := range []string{"top", "out", "b", "c", "d"} {
		teams = append(teams, standings.Team{ID: id})
	}
	games := []standings.Game{
		{ID: "1", Status: standings.CompletedStatus, HomeTeamID: "top", AwayTeamID: "d", HomeScore: new(1), AwayScore: new(0)},
		{ID: "2", Status: standings.CompletedStatus, HomeTeamID: "top", AwayTeamID: "d", HomeScore: new(1), AwayScore: new(0)},
		{ID: "3", Status: standings.CompletedStatus, HomeTeamID: "out", AwayTeamID: "d", HomeScore: new(1), AwayScore: new(0)},
		{ID: "4", Status: standings.CompletedStatus, HomeTeamID: "b", AwayTeamID: "d", HomeScore: new(1), AwayScore: new(0)},
		{ID: "5", Status: standings.CompletedStatus, HomeTeamID: "c", AwayTeamID: "d", HomeScore: new(1), AwayScore: new(0)},
		{ID: "last", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c"},
	}
	scheduled := []ScheduledGame{{ID: "last", Status: "PreMatch", HomeTeamID: "b", AwayTeamID: "c", KickoffUTC: time.Date(2026, 11, 1, 22, 0, 0, 0, time.UTC), Matchday: new(6)}}
	slate, err := DefineSlate(scheduled)
	if err != nil {
		t.Fatal(err)
	}
	if !slate.DecisionDay(scheduled) {
		t.Fatal("the only match left should make it decision day")
	}
	season := testSeason(t, teams, games, []string{"last"})
	achievements := []competition.Achievement{{ID: competition.AchievementPlayoffs, TopK: 2}, {ID: competition.AchievementShield, TopK: 1}}
	for _, team := range teams {
		full, quick := generateAll(t, season, slate, team.ID, false, achievements...), generateAll(t, season, slate, team.ID, true, achievements...)
		for _, achievement := range achievements {
			got, want := quick[achievement.ID], full[achievement.ID]
			if got.AlreadyEliminated != want.AlreadyEliminated || got.AlreadyClinched != want.AlreadyClinched {
				t.Errorf("%s %s: eliminated %t clinched %t, want %t %t", team.ID, achievement.ID, got.AlreadyEliminated, got.AlreadyClinched, want.AlreadyEliminated, want.AlreadyClinched)
			}
			if got.CanClinch || got.CanBeEliminated || got.Incomplete() || got.UnresolvedAssignments != 0 {
				t.Errorf("%s %s searched the slate: %+v", team.ID, achievement.ID, got)
			}
		}
	}
	// Only "top" is ahead on points now, but b or c must pass "out".
	if !generateAll(t, season, slate, "out", true, achievements...)[competition.AchievementPlayoffs].AlreadyEliminated {
		t.Error("the last match forces a second team past it, so it is already eliminated")
	}
	if got := generateAll(t, season, slate, "b", true, achievements...)[competition.AchievementPlayoffs]; got.AlreadyEliminated || got.State != OpportunityUnresolved || got.Limitation != LimitationDecisionDay {
		t.Errorf("b can still finish second: %+v", got)
	}
}

func TestDecisionDayIsTheWholeRestOfTheSeason(t *testing.T) {
	start := time.Date(2026, 10, 25, 22, 0, 0, 0, time.UTC)
	game := func(id, home, away string, days, matchday int) ScheduledGame {
		return ScheduledGame{ID: id, Status: "PreMatch", HomeTeamID: home, AwayTeamID: away, KickoffUTC: start.AddDate(0, 0, days), Matchday: new(matchday)}
	}
	for name, test := range map[string]struct {
		games []ScheduledGame
		want  bool
	}{
		"last matchday":       {[]ScheduledGame{game("a", "1", "2", 0, 27), game("b", "3", "4", 0, 27)}, true},
		"two matchdays left":  {[]ScheduledGame{game("a", "1", "2", 0, 26), game("b", "3", "4", 7, 27)}, false},
		"season already over": {nil, false},
	} {
		slate, err := DefineSlate(test.games)
		if err != nil {
			t.Fatal(err)
		}
		if got := slate.DecisionDay(test.games); got != test.want {
			t.Errorf("%s: decision day = %t, want %t", name, got, test.want)
		}
	}
}

func TestGenerateListsWidestScenariosBroadestFirst(t *testing.T) {
	fixtures := []string{"z", "a", "b"}
	open, win, notLoss := engine.AllowsAny, engine.AllowsHomeWin, engine.AllowsHomeWin|engine.AllowsDraw
	got := clauses([]engine.Scenario{{win, notLoss, open}, {notLoss, open, open}, {open, win, win}, {open, open, notLoss}}, fixtures)
	home, draw := clinching.HomeWin, clinching.Draw
	want := []Clause{
		{Conditions: []FixtureCondition{{"b", []clinching.Outcome{home, draw}}}},
		{Conditions: []FixtureCondition{{"z", []clinching.Outcome{home, draw}}}},
		{Conditions: []FixtureCondition{{"z", []clinching.Outcome{home}}, {"a", []clinching.Outcome{home, draw}}}},
		{Conditions: []FixtureCondition{{"a", []clinching.Outcome{home}}, {"b", []clinching.Outcome{home}}}},
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("clauses = %v, want %v", got, want)
	}
}

// The engine stops at its step limit on a slate far bigger than a matchday.
func TestGenerateReportsAnUnfinishedSearch(t *testing.T) {
	slate := Slate{FixtureIDs: []string{"g"}}
	open := Result{TeamID: "a", Achievement: competition.AchievementPlayoffs, TopK: 8, State: OpportunityUnresolved}
	for _, eliminated := range []bool{false, true} {
		got := finish(open, engine.MatchdayOutcome{Places: 8, AlreadyEliminated: eliminated, Stopped: true}, Request{Slate: slate})
		if !got.Incomplete() || got.CanClinch || got.State != OpportunityUnresolved || got.AlreadyEliminated != eliminated {
			t.Errorf("unfinished search = %+v", got)
		}
	}
}
