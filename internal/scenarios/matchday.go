package scenarios

import (
	"cmp"
	"context"
	"fmt"
	"math/bits"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
)

// Request asks what a slate can settle for one team.
type Request struct {
	Season       *clinching.Season
	Slate        Slate
	TeamID       string
	Achievements []competition.Achievement
	// Baselines has the team's position in each season outcome before the slate.
	Baselines map[competition.AchievementID]clinching.AchievementResult
	// DecisionDay is Slate.DecisionDay. The results then say only whether the
	// team has clinched or is already eliminated.
	DecisionDay bool
}

// Generate finds every widest scenario that settles each season outcome on
// points, whatever happens later. It also finds playoff eliminations.
func Generate(ctx context.Context, r Request) (map[competition.AchievementID]Result, engine.Work, error) {
	if err := r.Slate.Validate(); err != nil {
		return nil, engine.Work{}, err
	}
	results := make(map[competition.AchievementID]Result, len(r.Achievements))
	open := []competition.Achievement{}
	for _, achievement := range r.Achievements {
		baseline, ok := r.Baselines[achievement.ID]
		if !ok || baseline.TeamID != r.TeamID || baseline.Achievement != achievement.ID || baseline.TopK != achievement.TopK {
			return nil, engine.Work{}, fmt.Errorf("scenario baseline does not match season outcome %q", achievement.ID)
		}
		out := Result{TeamID: r.TeamID, Achievement: achievement.ID, TopK: achievement.TopK, Clauses: []Clause{}, EliminationClauses: []Clause{}}
		if r.Slate.State == SlateReady {
			out.TotalAssignments = pow3(len(r.Slate.FixtureIDs))
		}
		switch {
		case baseline.Status == clinching.Clinched:
			out.State, out.AlreadyClinched = OpportunityAlreadyClinched, true
		case baseline.Status == clinching.Unresolved && baseline.Method != clinching.ProofUnprovedScoreTiebreak:
			out.State, out.Limitation = OpportunityUnresolved, cmp.Or(baseline.Reason, string(baseline.Method))
		case r.Slate.State == SlateNoUpcoming:
			out.State = OpportunityCannotClinch
		case r.Slate.State != SlateReady:
			out.State, out.Limitation = OpportunityUnresolved, r.Slate.Reason
		case r.DecisionDay:
			out.State, out.Limitation = OpportunityUnresolved, LimitationDecisionDay
			if achievement.ID == competition.AchievementPlayoffs {
				open = append(open, achievement)
			}
		default:
			open = append(open, achievement)
		}
		results[achievement.ID] = out
	}
	if len(open) == 0 {
		return results, engine.Work{}, nil
	}

	request, err := r.Season.Request(r.TeamID, open)
	if err != nil {
		return nil, engine.Work{}, err
	}
	for _, achievement := range open {
		if achievement.ID == competition.AchievementPlayoffs {
			request.Eliminations = []int{achievement.TopK}
		}
	}
	// With no matches to decide, the engine answers only what is already
	// settled.
	if !r.DecisionDay {
		if request.Matchday, err = r.Season.Positions(r.Slate.FixtureIDs); err != nil {
			return nil, engine.Work{}, err
		}
	}
	answer, err := engine.ClinchingMatchday(ctx, request)
	if err != nil {
		return nil, engine.Work{}, err
	}
	if len(answer.Outcomes) != len(open) {
		return nil, engine.Work{}, fmt.Errorf("engine answered %d of %d season outcomes", len(answer.Outcomes), len(open))
	}
	for i, value := range answer.Outcomes {
		id := open[i].ID
		if value.AlreadyClinched {
			return nil, engine.Work{}, fmt.Errorf("season outcome %q is already clinched, but its baseline says otherwise", id)
		}
		results[id] = finish(results[id], value, r)
	}
	return results, answer.Work, nil
}

// finish records the engine's answer for one season outcome.
func finish(out Result, value engine.MatchdayOutcome, r Request) Result {
	out.AlreadyEliminated = value.AlreadyEliminated
	if r.DecisionDay && !value.AlreadyEliminated && !value.Stopped {
		return out // The page works out the rest.
	}
	switch {
	case value.Stopped:
		out.State, out.Limitation = OpportunityUnresolved, LimitationStepLimit
	case value.ClinchingResults > 0:
		out.State, out.CanClinch = OpportunityCanClinch, true
		if value.TiebreakResults > 0 {
			out.Limitation = "additional paths may depend on score or unavailable tiebreak data; no outcome-only path is published"
		}
	case value.TiebreakResults > 0:
		out.State = OpportunityTiebreakDependent
		out.Limitation = "a clinch may depend on score or unavailable tiebreak data; no outcome-only path is published"
	default:
		out.State, out.Limitation = OpportunityCannotClinch, ""
	}
	// Both are at most TotalAssignments.
	out.CertifiedAssignments, out.UnresolvedAssignments = int(value.ClinchingResults), int(value.TiebreakResults) // #nosec G115
	out.Clauses, out.EliminationClauses = clauses(value.Clinches, r.Slate.FixtureIDs), clauses(value.Eliminates, r.Slate.FixtureIDs)
	out.CanBeEliminated = len(out.EliminationClauses) > 0
	return out
}

// clauses lists scenarios with the fewest conditions first, then those that
// allow the most combinations of results.
func clauses(scenarios []engine.Scenario, fixtureIDs []string) []Clause {
	type sortable struct {
		Clause
		combinations int
		key          string
	}
	rows := make([]sortable, len(scenarios))
	for i, scenario := range scenarios {
		row := sortable{Conditions: []FixtureCondition{}, combinations: 1}
		for at, allowed := range scenario {
			row.combinations *= bits.OnesCount(uint(allowed)) // #nosec G115 -- a set of three results
			if allowed != engine.AllowsAny {
				row.Conditions = append(row.Conditions, FixtureCondition{GameID: fixtureIDs[at], AllowedOutcomes: outcomes(allowed)})
			}
		}
		row.key = clauseKey(row.Conditions)
		rows[i] = row
	}
	slices.SortFunc(rows, func(a, b sortable) int {
		return cmp.Or(cmp.Compare(len(a.Conditions), len(b.Conditions)), cmp.Compare(b.combinations, a.combinations), strings.Compare(a.key, b.key))
	})
	out := make([]Clause, len(rows))
	for i, row := range rows {
		out[i] = row.Clause
	}
	return out
}

func outcomes(allowed engine.Allowed) []clinching.Outcome {
	out := []clinching.Outcome{}
	for _, value := range []struct {
		allowed engine.Allowed
		outcome clinching.Outcome
	}{{engine.AllowsHomeWin, clinching.HomeWin}, {engine.AllowsDraw, clinching.Draw}, {engine.AllowsAwayWin, clinching.AwayWin}} {
		if allowed&value.allowed != 0 {
			out = append(out, value.outcome)
		}
	}
	return out
}

// clauseKey identifies conditions whatever order they are in.
func clauseKey(conditions []FixtureCondition) string {
	parts := make([]string, len(conditions))
	for i, condition := range conditions {
		values := make([]string, len(condition.AllowedOutcomes))
		for j, outcome := range condition.AllowedOutcomes {
			values[j] = string(outcome)
		}
		parts[i] = condition.GameID + "=" + strings.Join(values, "|")
	}
	slices.Sort(parts)
	return strings.Join(parts, ";")
}

func pow3(n int) int {
	x := 1
	for range n {
		x *= 3
	}
	return x
}
