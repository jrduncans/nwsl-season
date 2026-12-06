package app

import (
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
)

// Bound the number of complete scenarios rendered, never the conditions within one.
const seedingScenariosPerPage = 4

type seedingScenarioView struct {
	Number, Requirements int
	Conditions           []scenarioRequirement
	Preview              string
	Selected, Scores     bool
}

type seedingAlternativesView struct {
	Team                     scenarioTeamToken
	Finish, Heading, BackURL string
	// Back returns to the finish's summary; the caller sets BackURL or Back.
	Back                 scenarioLink
	Total, First, Last   int
	Scenarios            []seedingScenarioView
	HasPrevious, HasNext bool
	Previous, Next       scenarioLink
	HistoryNote          string
}

// scenarioLink is a link to a page from the fixed list, or, when URL is
// empty, a button that applies State (a canonical scenario query, empty for
// none) through the scenario endpoint, then scrolls to Scroll's element.
type scenarioLink struct {
	URL, State, Scroll string
}

// Button reports whether the link applies a scenario rather than opening a
// page.
func (l scenarioLink) Button() bool { return l.URL == "" }

// scenarioLinkWithText pairs a link with its text for the "scenarioLink"
// template.
type scenarioLinkWithText struct {
	Link scenarioLink
	Text string
}

func scenarioLinkText(link scenarioLink, text string) scenarioLinkWithText {
	return scenarioLinkWithText{Link: link, Text: text}
}

// seedingAlternatives lists one page (from 1) of a finish's complete
// scenarios. It reports false for a page past the last. The caller fills in
// the back and paging links.
func seedingAlternatives(result scenarios.SeedingResult, finish int, team string, page int, labels map[string]string, games map[string]cache.Game, fixed map[string]uint8, history scenarioHistory) (*seedingAlternativesView, bool) {
	var clauses []scenarios.Clause
	for _, seed := range result.Seeds {
		if seed.Seed == finish {
			clauses = seed.Clauses
		}
	}
	start := (page - 1) * seedingScenariosPerPage
	if page < 1 || start >= len(clauses) {
		return nil, false
	}
	end := min(start+seedingScenariosPerPage, len(clauses))
	view := &seedingAlternativesView{Total: len(clauses), First: start + 1, Last: end, Finish: "finishes " + ordinalRank(finish), Heading: "can finish " + ordinalRank(finish)}
	if finish == 0 {
		view.Finish = "misses the playoffs"
		view.Heading = "can miss the playoffs"
	}
	for i := start; i < end; i++ {
		clause := clauses[i]
		requirements := []scenarioRequirement{}
		for _, c := range clause.Conditions {
			if mask := outcomeMask(c.AllowedOutcomes); mask != 7 {
				requirements = append(requirements, scenarioRequirement{GameID: c.GameID, Mask: mask})
			}
		}
		for _, c := range clause.ScoreConditions {
			requirements = append(requirements, scenarioRequirement{Score: &c})
		}
		card := seedingScenarioView{Number: i + 1, Requirements: len(requirements), Selected: i == start, Scores: len(clause.ScoreConditions) > 0}
		assumed := addAssumptions(fixed, requirements)
		for _, r := range requirementsOwnFirst(requirements, team, games) {
			perspective := ""
			if ownRequirement(r, team, games) {
				perspective = team
			}
			r.Text = requirementText(r, perspective, labels, games)
			r.Parts = requirementParts(r, perspective, labels, games)
			presentScore(&r, labels, games, assumed, history)
			card.Conditions = append(card.Conditions, r)
		}
		view.Scenarios = append(view.Scenarios, card)
	}
	// Lead with own results, then favor conditions that differ on this page.
	frequency := map[string]int{}
	for _, card := range view.Scenarios {
		seen := map[string]bool{}
		for _, r := range card.Conditions {
			if !seen[r.Text] {
				frequency[r.Text]++
				seen[r.Text] = true
			}
		}
	}
	for i := range view.Scenarios {
		card := &view.Scenarios[i]
		preview := []string{}
		chosen := map[int]bool{}
		for j, r := range card.Conditions {
			if ownRequirement(r, team, games) && len(preview) < 2 {
				preview = append(preview, r.Text)
				chosen[j] = true
			}
		}
		for _, differing := range []bool{true, false} {
			for j, r := range card.Conditions {
				if !chosen[j] && len(preview) < 2 && (!differing || frequency[r.Text] < len(view.Scenarios)) {
					preview = append(preview, r.Text)
					chosen[j] = true
				}
			}
		}
		card.Preview = strings.Join(preview, "; ")
		if len(card.Conditions) > len(preview) {
			card.Preview += "; …"
		}
	}

	view.HasPrevious, view.HasNext = start > 0, end < len(clauses)
	view.HistoryNote = history.Note()
	return view, true
}
