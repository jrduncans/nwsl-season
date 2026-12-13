package app

import (
	"bytes"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
)

func TestClinchingPresentation(t *testing.T) {
	score := scenarioRequirement{Score: &scenarios.ScoreCondition{}}
	plain := scenarioRequirement{Text: "UTA loses at NJY"}
	leaf := scenarioExpression{Conditions: []scenarioRequirement{plain}}
	for _, tt := range []struct {
		name  string
		group clinchingGroupView
		want  string
	}{
		{"certain", clinchingGroupView{}, "certain"},
		{"simple", clinchingGroupView{Summary: leaf}, "compact"},
		{"three requirements", clinchingGroupView{Summary: scenarioExpression{Conditions: []scenarioRequirement{plain, plain, plain}}}, "compact"},
		{"four requirements", clinchingGroupView{Summary: scenarioExpression{Conditions: []scenarioRequirement{plain, plain, plain, plain}}}, "dense"},
		{"nested score", clinchingGroupView{Summary: scenarioExpression{Alternatives: []scenarioExpression{{Alternatives: []scenarioExpression{{Conditions: []scenarioRequirement{score}}}}}}}, "dense"},
		{"nested alternatives", clinchingGroupView{Summary: scenarioExpression{Alternatives: []scenarioExpression{{Alternatives: []scenarioExpression{leaf, leaf, leaf}}}}}, "dense"},
		{"count factored occurrences", clinchingGroupView{Summary: scenarioExpression{Conditions: []scenarioRequirement{plain}, Alternatives: []scenarioExpression{leaf, leaf}}}, "compact"},
		{"grouped summary", clinchingGroupView{GroupedSummary: &clinchingGroupedSummary{}}, "dense"},
		{"rival score", clinchingGroupView{RivalState: "Clinches if", Rivals: []clinchingRivalView{{Ties: []clinchingRivalTieView{{Condition: &score}}}}}, "dense"},
		{"rival alternatives", clinchingGroupView{RivalState: "Clinches if", Rivals: []clinchingRivalView{{Ties: []clinchingRivalTieView{{Alternative: true}, {Alternative: true}}}}}, "dense"},
		{"three rival choices", clinchingGroupView{RivalState: "Clinches if any of:", RivalChoice: true, Rivals: make([]clinchingRivalView, 3)}, "dense"},
		{"overflow", clinchingGroupView{SummaryOverflow: true, Help: scenarioExpression{Conditions: []scenarioRequirement{score}}}, "overflow"},
	} {
		t.Run(tt.name, func(t *testing.T) {
			if got := tt.group.Presentation(); got != tt.want {
				t.Fatalf("presentation = %s, want %s", got, tt.want)
			}
		})
	}
	// Rest-of-season is a grouping option, never a density signal.
	groups := clinchingGroupViews([]scenarios.Clause{testScenarioClause(testScenarioCondition("sd-bos", 1))}, "njy", rivalTestTeams, rivalTestTeams, rivalTestGames(), clinchingGroupOptions{SummaryLimit: maxSeasonSummaryPaths, RestOfSeason: true})
	if len(groups) != 1 || groups[0].Presentation() != "compact" {
		t.Fatalf("simple season group = %+v", groups)
	}
}

func TestClinchingRivalFixtureCrests(t *testing.T) {
	application := newApplicationWithForecastExecutor(nil, Options{Location: time.UTC}, nil)
	teams := map[string]string{"kc": "KC", "lou": "LOU", "was": "WAS", "lou-other": "LOU"}
	games := map[string]cache.Game{
		"away":      {HomeTeamID: "lou", AwayTeamID: "kc", KickoffUTC: "2026-10-26T19:00:00Z"},
		"home":      {HomeTeamID: "kc", AwayTeamID: "was", KickoffUTC: "2026-10-25T19:00:00Z"},
		"same-code": {HomeTeamID: "lou-other", AwayTeamID: "kc", KickoffUTC: "2026-10-27T19:00:00Z"},
	}
	for _, tt := range []struct {
		name      string
		need      scenarios.RivalNeed
		want      string
		opponents []string
	}{
		{"away loss", scenarios.RivalNeed{RivalID: "kc", GameIDs: []string{"away"}, MaxPoints: 0}, "KC loses at LOU", []string{"lou"}},
		{"home result", scenarios.RivalNeed{RivalID: "kc", GameIDs: []string{"home"}, MaxPoints: 1}, "KC draws or loses vs WAS", []string{"was"}},
		{"multiple fixtures", scenarios.RivalNeed{RivalID: "kc", GameIDs: []string{"home", "away"}, MaxPoints: 3}, "KC earns at most 3 points (vs WAS, at LOU)", []string{"was", "lou"}},
		{"three fixtures", scenarios.RivalNeed{RivalID: "kc", GameIDs: []string{"home", "away", "same-code"}, MaxPoints: 3}, "KC earns at most 3 points (vs WAS, at LOU, at LOU)", []string{"was", "lou", "lou-other"}},
		{"mandatory result", scenarios.RivalNeed{RivalID: "kc", GameIDs: []string{"away"}, MaxPoints: -1, Ties: []scenarios.RivalTie{{Points: 0}}}, "KC loses at LOU", []string{"lou"}},
		{"mandatory pair", scenarios.RivalNeed{RivalID: "kc", GameIDs: []string{"home", "away"}, MaxPoints: -1, Ties: []scenarios.RivalTie{{Points: 0}}}, "KC loses both matches (vs WAS, at LOU)", []string{"was", "lou"}},
	} {
		t.Run(tt.name, func(t *testing.T) {
			var buf bytes.Buffer
			if err := application.app.pages.ExecuteTemplate(&buf, "clinchingRival", rivalView(tt.need, teams, games)); err != nil {
				t.Fatal(err)
			}
			body := "<div class=\"rival\">" + buf.String() + "</div>"
			requireText(t, body, ".rival", tt.want)
			for _, id := range append([]string{"kc"}, tt.opponents...) {
				requireAttr(t, body, `img[src="`+clubLogoURL(id)+`"]`, "src", clubLogoURL(id))
			}
			if got := strings.Count(body, "<img"); got != len(tt.opponents)+1 {
				t.Fatalf("fixture crests missing or duplicated: %s", body)
			}
		})
	}
}

func TestClinchingEssentialScoreConditionsStayVisible(t *testing.T) {
	application := newApplicationWithForecastExecutor(nil, Options{Location: time.UTC}, nil)
	score := &scenarios.ScoreCondition{TeamID: "njy", RivalID: "sd", Levels: []scenarios.ScoreLevel{
		{Measure: scenarios.MeasureGoalDifference, MinimumGain: 2, TeamNow: 4, RivalNow: 5},
		{Measure: scenarios.MeasureGoalsScored, MinimumGain: 1, TeamNow: 40, RivalNow: 40},
	}}
	for _, maxPoints := range []int{-1, 0} {
		rival := rivalView(scenarios.RivalNeed{RivalID: "sd", GameIDs: []string{"sd-bos"}, MaxPoints: maxPoints, Ties: []scenarios.RivalTie{{Points: 1, Condition: score}}}, rivalTestTeams, rivalTestGames())
		presentRival(&rival, rivalTestTeams, rivalTestGames(), nil, scenarioHistory{})
		var buf bytes.Buffer
		if err := application.app.pages.ExecuteTemplate(&buf, "clinchingRival", rival); err != nil {
			t.Fatal(err)
		}
		body := buf.String()
		if maxPoints == 0 {
			requireExact(t, body, ".clinching-rival-alternatives strong", "At least one of these conditions:")
			items := find(t, body, ".clinching-rival-alternatives ul li")
			if len(items) != 2 {
				t.Fatalf("expected separate loss and draw alternatives: %s", body)
			}
			if got := text(items[0]); got != "SD loses vs BOS" {
				t.Fatalf("loss should stand alone without a tiebreak: %q", got)
			}
			if got := text(items[1]); !strings.HasPrefix(got, "SD draws vs BOS and") || !strings.Contains(got, "Tiebreak details") {
				t.Fatalf("draw should name the fixture and own its tiebreak details: %q", got)
			}
		}
		requireText(t, body, ".clinching-condition-score", "NJY’s final goal difference must exceed SD’s; if equal, NJY must have more total goals scored than SD")
		requireExact(t, body, "summary", "Tiebreak details")
		requireText(t, body, "details div", "SD currently leads by 1", "The teams are currently level on goals scored at 40")
		// Essential text is outside every disclosure, including equality cascades.
		for _, node := range find(t, body, "details") {
			if strings.Contains(text(node), "must finish") {
				t.Fatal("essential condition hidden in explanation")
			}
		}
		if strings.Count(body, "<img") < 6 {
			t.Fatal("missing score or fixture team crests")
		}
	}
	// No useful arithmetic means no disclosure.
	var buf bytes.Buffer
	if err := application.app.pages.ExecuteTemplate(&buf, "clinchingRequirement", scenarioRequirement{Text: "plain condition"}); err != nil {
		t.Fatal(err)
	}
	forbidRaw(t, buf.String(), "<details")
}

func TestSeedingOverflowCompactPresentation(t *testing.T) {
	application := newApplicationWithForecastExecutor(nil, Options{Location: time.UTC}, nil)
	for _, tt := range []struct {
		name string
		view seedingOverflowView
		want []string
	}{
		{"no common requirement", seedingOverflowView{Matches: []string{"KC vs WAS", "NJY vs UTA"}, Some: [][]scenarioRequirement{{{Text: "KC earns 2+ points (vs WAS, at LOU)"}}}, SomeHigh: 1, Scores: true}, []string{"Some scenarios depend on goal difference or goals scored."}},
		{"common requirement", seedingOverflowView{Matches: []string{"KC vs WAS", "KC vs LOU"}, Always: []scenarioRequirement{{Text: "KC earns 2+ points (vs WAS, vs LOU)"}}}, []string{"Common requirements (all of):", "KC earns 2+ points"}},
		{"positive minimum", seedingOverflowView{SomeLow: 1, SomeHigh: 2, Some: [][]scenarioRequirement{{{Text: "UTA loses at NJY"}}}}, []string{"Each way also needs 1 to 2 of these:", "UTA loses at NJY"}},
	} {
		t.Run(tt.name, func(t *testing.T) {
			var buf bytes.Buffer
			if err := application.app.pages.ExecuteTemplate(&buf, "seedingOverflow", tt.view); err != nil {
				t.Fatal(err)
			}
			body := buf.String()
			requireText(t, body, ".seeding-overflow", append(tt.want, "This summary alone does not guarantee the finish.")...)
			for _, unwanted := range []string{"Some ways also need up to"} {
				if strings.Contains(body, unwanted) {
					t.Fatalf("overflow contains %q: %s", unwanted, body)
				}
			}
			if tt.view.SomeLow == 0 && len(tt.view.Always) == 0 {
				forbidRaw(t, body, "<ul>", "KC earns at least")
			}
		})
	}
}

func TestSeedingChanceMeaningAppearsInHeaders(t *testing.T) {
	application := newApplicationWithForecastExecutor(nil, Options{Location: time.UTC}, nil)
	view := clinchingPage{Seeding: &seedingPage{LikelihoodModel: "Test model", Columns: []seedingColumnView{{Lines: []string{"Wins at HOU"}, Likelihood: "48%"}}, Rows: []seedingRowView{{Heading: "4th", Likelihood: "2%", Cells: []seedingCellView{{Possible: true, Likelihood: "2%"}}}}}}
	var buf bytes.Buffer
	if err := application.app.pages.ExecuteTemplate(&buf, "clinchingSeeding", view); err != nil {
		t.Fatal(err)
	}
	body := buf.String()
	requireText(t, body, ".seeding-grid thead", "Overall odds", "48% overall")
	forbidRaw(t, body, "Finish + these results", "seeding-joint-heading")
	requireText(t, body, ".seeding-chance-key", "Finish odds are overall.", "Cells show the chance of the finish and the column’s results.")
	requireText(t, body, ".seeding-chance-help", "Assume match results", "among counted forecasts", "joint odds", "conditional on the selected finish", "venue availability")

}

func TestClinchingCompactGuaranteedRowsAcrossOutcomes(t *testing.T) {
	application := newApplicationWithForecastExecutor(nil, Options{Location: time.UTC}, nil)
	for _, test := range []struct{ outcome, want string }{{"clinching", "Clinches"}, {"elimination", "Eliminated"}, {"seeding", "Finishes 4th"}} {
		t.Run(test.outcome, func(t *testing.T) {
			groups := []clinchingGroupView{{Heading: "Win at HOU"}}
			name := "clinchingClauses"
			var value any = clinchingRowView{Groups: groups, Elimination: test.outcome == "elimination"}
			if test.outcome == "seeding" {
				name = "clinchingSeeding"
				value = clinchingPage{Seeding: &seedingPage{Conditions: &seedingConditionsView{State: "Finishes 4th", Groups: []seedingGroupView{{clinchingGroupView: groups[0]}}}}}
			}
			var buf bytes.Buffer
			if err := application.app.pages.ExecuteTemplate(&buf, name, value); err != nil {
				t.Fatal(err)
			}
			body := buf.String()
			requireExact(t, body, ".clinching-result-header", "Win at HOU")
			if len(find(t, body, ".clinching-presentation-certain")) != 1 {
				t.Fatal("missing compact row")
			}
			// A result that is enough on its own says so on the right, in
			// place of a list of conditions.
			requireExact(t, body, ".clinching-presentation-certain .clinching-result-sufficient", test.want)
			forbidElements(t, body, ".clinching-presentation-certain .clinching-result-state", ".clinching-presentation-certain .clinching-summary")
		})
	}
}

func TestTiebreakScopeStaysInsideDetails(t *testing.T) {
	application := newApplicationWithForecastExecutor(nil, Options{Location: time.UTC}, nil)
	var buf bytes.Buffer
	r := scenarioRequirement{Score: &scenarios.ScoreCondition{}, Text: "POR finishes ahead of KC on tiebreakers", Explanation: []scenarioRequirementPart{{Text: "POR must overcome the goal-difference gap."}}}
	if err := application.app.pages.ExecuteTemplate(&buf, "clinchingRequirement", r); err != nil {
		t.Fatal(err)
	}
	requireText(t, buf.String(), ".clinching-score-disclosure .clinching-score-scope", "include all remaining matches", "assuming a result leaves its score open")
	requireText(t, buf.String(), ".clinching-score-disclosure", "POR must overcome the goal-difference gap.")
}
