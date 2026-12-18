package engine

import (
	"context"
	"strings"
	"testing"
)

func answerLeague() AnswersRequest {
	score := func(h, a int) *[2]int { return &[2]int{h, a} }
	return AnswersRequest{
		Teams: 4,
		Matches: []AnswerMatch{
			{Home: 0, Away: 1, Score: score(2, 0)},
			{Home: 2, Away: 3, Score: score(1, 1)},
			{Home: 0, Away: 2},
			{Home: 1, Away: 3},
		},
		Team:         0,
		Achievements: []int{1, 2},
		Places:       4,
		Record:       ScoreRecord{Margin: 6, Goals: 7},
		Complete:     true,
	}
}

func TestClinchingAnswersExport(t *testing.T) {
	ans, err := ClinchingAnswers(context.Background(), answerLeague())
	if err != nil {
		t.Fatal(err)
	}
	if ans.Team != 0 || len(ans.Games) != 1 || ans.Games[0] != 2 {
		t.Fatalf("unexpected games = %+v", ans)
	}
	if len(ans.Lines) != 2 || ans.Lines[0].TopK != 1 || ans.Lines[0].State != "open" || len(ans.Lines[0].Misses) == 0 {
		t.Fatalf("unexpected lines = %+v", ans.Lines)
	}
	if len(ans.Finishes) == 0 {
		t.Fatalf("expected possible finishes, got none")
	}
}

func TestClinchingAnswersBadRequests(t *testing.T) {
	for name, tc := range map[string]struct {
		change func(*AnswersRequest)
		want   string
	}{
		"team out of range": {func(r *AnswersRequest) { r.Team = 4 }, "team 4 of 4"},
		"too many teams":    {func(r *AnswersRequest) { r.Teams = 100 }, "100 teams"},
		"negative score":    {func(r *AnswersRequest) { s := [2]int{-1, 0}; r.Matches[0].Score = &s }, "negative score"},
		"completed assumed": {func(r *AnswersRequest) { r.Matches[0].Assumed = HomeWin }, "cannot have an assumed result"},
		"too many own": {func(r *AnswersRequest) {
			for range 4 {
				r.Matches = append(r.Matches, AnswerMatch{Home: 0, Away: 3})
			}
		}, "team has 5 matches left"},
		"bad record": {func(r *AnswersRequest) { r.Record = ScoreRecord{Margin: 99, Goals: 99} }, "invalid score record"},
		"unknown opponent": {func(r *AnswersRequest) {
			opp := 99
			finishes := []FinishShare{{Place: 1, Opponent: &opp, Own: []Result{HomeWin}, Share: 0.5}}
			r.Finishes = &finishes
		}, "finish opponent 99 of 4"},
		"self opponent": {func(r *AnswersRequest) {
			opp := 0
			finishes := []FinishShare{{Place: 1, Opponent: &opp, Own: []Result{HomeWin}, Share: 0.5}}
			r.Finishes = &finishes
		}, "finish opponent 0 of 4"},
		"wrong own length": {func(r *AnswersRequest) {
			opp := 1
			finishes := []FinishShare{{Place: 1, Opponent: &opp, Own: []Result{HomeWin, Draw}, Share: 0.5}}
			r.Finishes = &finishes
		}, "finish has 2 own results; expected 1"},
	} {
		t.Run(name, func(t *testing.T) {
			req := answerLeague()
			tc.change(&req)
			_, err := ClinchingAnswers(context.Background(), req)
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Errorf("error = %v, want substring %q", err, tc.want)
			}
		})
	}
}
