package app

import (
	"fmt"
	"maps"
	"slices"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// clinchingTonedRow is one matchday answer row styled by its Tone: "yes", "no"
// or "open".
type clinchingTonedRow struct {
	Own    []scenarioRequirementPart
	Result string
	// Needs is one list under Result's "all of", "any of" or "at least".
	Needs []clinchingCondition
	Tone  string
}

// matchdayRows says what each own result of row settles: enough by itself, or
// everything it needs from the other matches.
func matchdayRows(row clinchingRowView, labels map[string]string, games map[string]cache.Game) []clinchingTonedRow {
	settled := "Clinches"
	if row.Elimination {
		settled = "Eliminated"
	}
	rows := make([]clinchingTonedRow, 0, len(row.Groups))
	for _, group := range row.Groups {
		view := clinchingTonedRow{Own: group.HeadingParts, Result: settled, Tone: "open"}
		words, label := matchdayWords{labels: labels, games: games}, ""
		if group.SummaryOverflow {
			var ok bool
			if label, view.Needs, ok = words.flat(group.paths); !ok {
				// Hundreds of combinations say less than the matches in them.
				ids := pathFixtures(fixturePaths(group.paths, games), games)
				view.Result = fmt.Sprintf("Depends on %d other matches", len(ids))
				view.Needs = []clinchingCondition{{Parts: words.matches(ids)}}
				rows = append(rows, view)
				continue
			}
		} else {
			label, view.Needs = words.list(group.Summary)
		}
		switch {
		case len(view.Needs) == 0:
			view.Tone = "yes"
		case label != "":
			view.Result += " if " + label
		default:
			view.Result += " if"
		}
		rows = append(rows, view)
	}
	return rows
}

// clinchingCondition is one condition of a row, or several joined by "and".
// Label and Of add a shorter list that must hold as well: "SEA wins vs BOS,
// and at least 2 of" some others.
type clinchingCondition struct {
	Parts []scenarioRequirementPart
	Label string
	Of    []clinchingCondition
}

type matchdayWords struct {
	labels map[string]string
	games  map[string]cache.Game
}

// flat words paths as one list under "all of", "any of" or "at least N of",
// with no label for a single condition, or returns false when no one list is
// exact.
func (w matchdayWords) flat(paths [][]scenarioRequirement) (string, []clinchingCondition, bool) {
	need, list, ok := flatRequirements(paths, fixturePaths(paths, w.games), w.games)
	if !ok {
		return "", nil, false
	}
	out := []clinchingCondition{}
	for _, requirement := range list {
		out = append(out, clinchingCondition{Parts: w.joined([]scenarioRequirement{requirement})})
	}
	switch {
	case len(list) <= 1:
		return "", out, true
	case need == len(list):
		return "all of", out, true
	case need == 1:
		return "any of", out, true
	}
	return fmt.Sprintf("at least %d of", need), out, true
}

// list words e as one list, with shorter lists inside it where one isn't
// enough. It never drops a condition.
func (w matchdayWords) list(e scenarioExpression) (string, []clinchingCondition) {
	if label, out, ok := w.flat(e.Combinations()); ok {
		return label, out
	}
	out := []clinchingCondition{}
	if len(e.Conditions) > 0 {
		for _, requirement := range e.Conditions {
			out = append(out, clinchingCondition{Parts: w.joined([]scenarioRequirement{requirement})})
		}
		label, of := w.list(scenarioExpression{Alternatives: e.Alternatives})
		return "all of", append(out, clinchingCondition{Label: capitalize(label), Of: of})
	}
	for _, alternative := range e.Alternatives {
		condition := clinchingCondition{Parts: w.joined(alternative.Conditions)}
		if len(alternative.Alternatives) > 0 {
			condition.Label, condition.Of = w.list(scenarioExpression{Alternatives: alternative.Alternatives})
		}
		out = append(out, condition)
	}
	return "any of", out
}

// joined words requirements as one sentence: "DEN wins at KC and NC wins at UTA".
func (w matchdayWords) joined(requirements []scenarioRequirement) []scenarioRequirementPart {
	out := []scenarioRequirementPart{}
	for i, requirement := range requirementsInKickoffOrder(requirements, w.games) {
		if i > 0 {
			if len(requirements) > 2 {
				out = append(out, scenarioRequirementPart{Text: ",", NoSpaceBefore: true})
			}
			if i == len(requirements)-1 {
				out = append(out, scenarioRequirementPart{Text: "and"})
			}
		}
		out = append(out, requirementParts(requirement, "", w.labels, w.games)...)
	}
	return out
}

// matches names ids' matches, home team first: "SEA vs BOS, KC vs DEN".
func (w matchdayWords) matches(ids []string) []scenarioRequirementPart {
	out := []scenarioRequirementPart{}
	for i, id := range ids {
		if i > 0 {
			out = append(out, scenarioRequirementPart{Text: ",", NoSpaceBefore: true})
		}
		game := w.games[id]
		out = append(out, teamPart(game.HomeTeamID, w.labels), scenarioRequirementPart{Text: "vs"}, teamPart(game.AwayTeamID, w.labels))
	}
	return out
}

// fixturePath is the outcomes one path allows in each match it depends on.
type fixturePath map[string]uint8

// fixturePaths restates paths one match at a time, splitting a minimum over
// two matches into the results that reach it.
func fixturePaths(paths [][]scenarioRequirement, games map[string]cache.Game) []fixturePath {
	out := []fixturePath{}
	for _, path := range paths {
		split := []fixturePath{{}}
		add := func(options ...fixturePath) {
			next := []fixturePath{}
			for _, base := range split {
				for _, option := range options {
					merged, possible := fixturePath{}, true
					maps.Copy(merged, base)
					for id, mask := range option {
						if prior, ok := merged[id]; ok {
							mask &= prior
						}
						merged[id] = mask
						possible = possible && mask != 0
					}
					if possible {
						next = append(next, merged)
					}
				}
			}
			split = next
		}
		for _, r := range path {
			if r.SecondGameID == "" {
				add(fixturePath{r.GameID: r.Mask})
				continue
			}
			options := []fixturePath{}
			for first := range scenarioOutcomes {
				second := uint8(0)
				for outcome := range scenarioOutcomes {
					if requirementMatches(r, map[string]int{r.GameID: first, r.SecondGameID: outcome}, games) {
						second |= 1 << outcome
					}
				}
				if second != 0 {
					options = append(options, fixturePath{r.GameID: 1 << first, r.SecondGameID: second})
				}
			}
			add(options...)
		}
		out = append(out, split...)
	}
	return out
}

func pathFixtures(paths []fixturePath, games map[string]cache.Game) []string {
	ids := []string{}
	for _, path := range paths {
		for id := range path {
			if !slices.Contains(ids, id) {
				ids = append(ids, id)
			}
		}
	}
	return fixtureIDsInKickoffOrder(ids, games)
}

// maxFlatFixtures bounds the matches checked together for a flat list, at
// 3^8 combinations of results.
const maxFlatFixtures = 8

// flatRequirements restates requirements, whose paths are given match by match,
// as "at least need of list", or returns false when no one list is exact. An
// empty list needs nothing.
func flatRequirements(requirements [][]scenarioRequirement, paths []fixturePath, games map[string]cache.Game) (int, []scenarioRequirement, bool) {
	if slices.ContainsFunc(requirements, func(path []scenarioRequirement) bool { return len(path) == 0 }) {
		return 0, nil, true
	}
	if len(requirements) == 1 {
		list := requirementsInKickoffOrder(requirements[0], games)
		return len(list), list, true
	}
	if ids := pathFixtures(paths, games); len(ids) <= maxFlatFixtures {
		if need, list, ok := countedRequirements(paths, ids); ok {
			return need, list, true
		}
	}
	list := []scenarioRequirement{}
	for _, path := range requirements {
		if len(path) != 1 {
			return 0, nil, false
		}
		list = append(list, path[0])
	}
	return 1, requirementsInKickoffOrder(list, games), true
}

// countedRequirements finds the one condition for each match that a counted
// list could use, from which of its results help, then checks the count against
// every combination. It finds "B or C" behind "B, or not B and C".
func countedRequirements(paths []fixturePath, ids []string) (int, []scenarioRequirement, bool) {
	size := 1
	step := make([]int, len(ids))
	for i := range ids {
		step[i] = size
		size *= len(scenarioOutcomes)
	}
	outcome := func(combination, match int) int { return combination / step[match] % len(scenarioOutcomes) }
	allowed := make([]bool, size)
	for combination := range allowed {
		allowed[combination] = slices.ContainsFunc(paths, func(path fixturePath) bool {
			for i, id := range ids {
				if mask, ok := path[id]; ok && mask&(1<<outcome(combination, i)) == 0 {
					return false
				}
			}
			return true
		})
	}
	// covers reports whether result a of a match works wherever b does.
	covers := func(match, a, b int) bool {
		for combination, ok := range allowed {
			if ok && outcome(combination, match) == b && !allowed[combination+(a-b)*step[match]] {
				return false
			}
		}
		return true
	}
	list, matches := []scenarioRequirement{}, []int{}
	for i, id := range ids {
		mask, best := uint8(0), 0
		for result := range scenarioOutcomes {
			if covers(i, result, best) {
				best = result
			}
		}
		for result := range scenarioOutcomes {
			if covers(i, result, best) {
				mask |= 1 << result
			}
		}
		if mask != maskAny {
			list, matches = append(list, scenarioRequirement{GameID: id, Mask: mask}), append(matches, i)
		}
	}
	for need := 1; need <= len(list); need++ {
		exact := true
		for combination, ok := range allowed {
			held := 0
			for i, match := range matches {
				if list[i].Mask&(1<<outcome(combination, match)) != 0 {
					held++
				}
			}
			if ok != (held >= need) {
				exact = false
				break
			}
		}
		if exact {
			return need, list, true
		}
	}
	return 0, nil, false
}
