package app

import (
	"fmt"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// clinchingAnswerRequest joins a season with a forecast of it that counted
// seedings and the record scorelines before it. A zero forecast leaves every
// chance unknown.
func clinchingAnswerRequest(teams []standings.Team, games []standings.Game, rules competition.Rules, teamID string, fixed map[string]simulation.Outcome, odds simulation.Result, record scenarios.ScoreRecord) scenarios.AnswerRequest {
	request := scenarios.AnswerRequest{Teams: teams, Games: games, TargetTeamID: teamID, Achievements: rules.Achievements, Places: playoffPlaces(rules), Fixed: map[string]clinching.Outcome{}, Record: record, Complete: oneMatchdayLeft(games)}
	for id, outcome := range fixed {
		request.Fixed[id] = clinchingOutcome(outcome)
	}
	for _, count := range odds.Seedings[teamID] {
		own := make(map[string]clinching.Outcome, len(count.Own))
		for id, outcome := range count.Own {
			own[id] = clinchingOutcome(outcome)
		}
		request.Finishes = append(request.Finishes, scenarios.FinishShare{Place: count.Seed, OpponentID: count.OpponentID, Own: own, Share: count.Probability})
	}
	return request
}

// oneMatchdayLeft reports whether no team has more than one match left, so
// complete answers stay short.
func oneMatchdayLeft(games []standings.Game) bool {
	left := map[string]int{}
	for _, game := range games {
		if game.Status == simulation.RemainingStatus {
			left[game.HomeTeamID]++
			left[game.AwayTeamID]++
		}
	}
	for _, matches := range left {
		if matches > 1 {
			return false
		}
	}
	return true
}

// clinchingAnswerView words one row of own results: what the team does, what
// that gives it, and what it needs from rivals.
type clinchingAnswerView struct {
	Own    []scenarioRequirementPart
	Result string
	// Needs is one list under Result's "all of", "any of" or "at least".
	Needs []clinchingCondition
	// Details holds the exceptions to the row and the math behind it.
	Details *clinchingTiebreakDetails
}

// clinchingAnswerWords is what an answer calls success and failure.
type clinchingAnswerWords struct{ yes, no string }

// recordOnly is the result when only an exception gets there.
const recordOnly = "Only with a scoreline no match in our data has had"

// missWords word an answer to what eliminates a team.
var missWords = clinchingAnswerWords{yes: "Eliminated", no: "Still in it"}

var clinchWords = clinchingAnswerWords{yes: "Clinches", no: "Misses out"}

func finishWords(place int) clinchingAnswerWords {
	return clinchingAnswerWords{yes: "Finishes " + ordinalRank(place), no: "Can’t finish " + ordinalRank(place)}
}

func clinchingAnswerRow(answers scenarios.Answers, row scenarios.AnswerRow, words clinchingAnswerWords, teams map[string]string, games map[string]cache.Game) clinchingAnswerView {
	view := clinchingAnswerView{Own: ownResultParts(answers, row.Own, teams, games)}
	answer := row.Answer
	switch answer.Kind {
	case scenarios.AnswerYes:
		view.Result = words.yes
	case scenarios.AnswerNo:
		view.Result = words.no
		if len(answer.Assumed) > 0 {
			view.Result = recordOnly
		}
	case scenarios.AnswerMany:
		view.Result = fmt.Sprintf("Depends on results for %d teams", answer.Matter)
		if row.Chance != nil {
			// A zero share of a finite simulation is rare, not impossible.
			view.Result = fmt.Sprintf("%s chance; depends on results for %d teams", likelihoodText(max(*row.Chance, 1e-9), false), answer.Matter)
		}
	case scenarios.AnswerNeeds:
		view.Result = words.yes + " if"
		if shared, ok := sharedMatchParts(answer, teams, games); ok {
			view.Needs = append(view.Needs, clinchingCondition{Parts: shared})
			break
		}
		switch n := len(answer.Rivals); {
		case n == 1:
		case answer.Need == n:
			view.Result += " all of"
		case answer.Need == 1:
			view.Result += " any of"
		default:
			view.Result += fmt.Sprintf(" at least %d of", answer.Need)
		}
		for _, rival := range answer.Rivals {
			view.Needs = append(view.Needs, clinchingCondition{Parts: rivalLimitParts(rival, answers.TeamID, teams, games)})
		}
	}
	view.Details = answerTiebreakDetails(answer, answers.TeamID, teams)
	return view
}

// sharedMatchParts words an answer whose two rivals only have to get one
// result against each other: "NC draws vs DEN", not a limit for each.
func sharedMatchParts(answer scenarios.Answer, teams map[string]string, games map[string]cache.Game) ([]scenarioRequirementPart, bool) {
	if len(answer.Rivals) != 2 || answer.Need != 2 {
		return nil, false
	}
	requirement := scenarioRequirement{Mask: 1<<len(scenarioOutcomes) - 1}
	for i, rival := range answer.Rivals {
		if len(rival.GameIDs) != 1 || rival.Tiebreak != nil || (i > 0 && rival.GameIDs[0] != requirement.GameID) {
			return nil, false
		}
		requirement.GameID = rival.GameIDs[0]
		for outcome := range scenarioOutcomes {
			points := scenarioPoints(outcome, rival.RivalID, games[requirement.GameID])
			if (rival.Ahead && points < rival.Points) || (!rival.Ahead && points > rival.Points) {
				requirement.Mask &^= 1 << outcome
			}
		}
	}
	return requirementParts(requirement, answer.Rivals[0].RivalID, teams, games), true
}

// ownResultParts names a row's results: "Win both (vs WAS, at LOU)", "Win
// one, draw one (…)" when the order doesn't matter, or each match's result.
func ownResultParts(answers scenarios.Answers, own [][]clinching.Outcome, teams map[string]string, games map[string]cache.Game) []scenarioRequirementPart {
	if len(answers.GameIDs) == 0 {
		return []scenarioRequirementPart{{Text: "With these results"}}
	}
	result := func(match int, outcome clinching.Outcome) int {
		return scenarioPoints(slices.Index(scenarioOutcomes, outcome), answers.TeamID, games[answers.GameIDs[match]])
	}
	verbs := map[int]string{3: "win", 1: "draw", 0: "lose"}
	first := own[0]
	count := map[int]int{}
	for i, outcome := range first {
		count[result(i, outcome)]++
	}
	n := len(first)
	summary := ""
	switch {
	case n > 1 && len(count) == 1:
		for points := range count {
			summary = verbs[points] + " " + strings.Replace(allMatches(n), "both matches", "both", 1)
		}
	case n == 1:
		names := []string{}
		for _, results := range own {
			names = append(names, verbs[result(0, results[0])])
		}
		summary = strings.Join(names, " or ")
	case n == 2 && len(own) == 2:
		parts := []string{}
		for _, points := range []int{3, 1, 0} {
			if count[points] > 0 {
				parts = append(parts, verbs[points]+" one")
			}
		}
		summary = strings.Join(parts, ", ")
	}
	if summary != "" {
		return append([]scenarioRequirementPart{{Text: capitalize(summary)}}, rivalFixtureParts(answers.GameIDs, answers.TeamID, teams, games)...)
	}
	parts := []scenarioRequirementPart{}
	for alternative, results := range own {
		for i, outcome := range results {
			verb := verbs[result(i, outcome)]
			switch {
			case len(parts) == 0:
				parts = append(parts, scenarioRequirementPart{Text: capitalize(verb)})
			case i == 0 && alternative > 0:
				parts = append(parts, scenarioRequirementPart{Text: "; or " + verb, NoSpaceBefore: true})
			default:
				parts = append(parts, scenarioRequirementPart{Text: ", " + verb, NoSpaceBefore: true})
			}
			parts = append(parts, rivalFixtureParts(answers.GameIDs[i:i+1], answers.TeamID, teams, games)...)
		}
	}
	return parts
}

func capitalize(text string) string {
	if text == "" {
		return text
	}
	return strings.ToUpper(text[:1]) + text[1:]
}

// rivalLimitParts words one rival's limit: "WAS draws or loses vs CHI". A
// tiebreak at the limit becomes the margin it takes: "If POR wins at HOU, its
// margin and KC’s add up to 6 or less".
func rivalLimitParts(limit scenarios.RivalLimit, teamID string, teams map[string]string, games map[string]cache.Game) []scenarioRequirementPart {
	n, points := len(limit.GameIDs), limit.Points
	rival := teamPart(limit.RivalID, teams)
	fixtures := rivalFixtureParts(limit.GameIDs, limit.RivalID, teams, games)
	with := func(text string) []scenarioRequirementPart {
		return append([]scenarioRequirementPart{rival, {Text: text}}, fixtures...)
	}
	if limit.Tiebreak == nil {
		return with(limitText(limit.Ahead, points, n))
	}
	clause := tiebreakWords{Tiebreak: *limit.Tiebreak, team: teamID, rival: limit.RivalID, teams: teams}.holds(!limit.Ahead)
	if n == 0 {
		return clause.parts("", teams)
	}
	// after joins the clause to what the rival does, whose name it drops.
	after := func(parts []scenarioRequirementPart, join string) []scenarioRequirementPart {
		parts = append(parts, scenarioRequirementPart{Text: join, NoSpaceBefore: true})
		if clause.Subject == limit.RivalID && !clause.Possessive {
			return append(parts, clause.Rest...)
		}
		return append(parts, clause.parts(limit.RivalID, teams)...)
	}
	record := recordText(points, n)
	switch {
	case (!limit.Ahead && points == 3*n) || (limit.Ahead && points == 0):
		// Any other results do; only this record leaves a margin to meet.
		if n == 1 {
			parts := append([]scenarioRequirementPart{{Text: "If"}}, with(record)...)
			return append(append(parts, scenarioRequirementPart{Text: ",", NoSpaceBefore: true}), clause.parts(limit.RivalID, teams)...)
		}
		return after(with(map[bool]string{false: "doesn’t win ", true: "doesn’t lose "}[limit.Ahead]+allOf(n)), ", or does but")
	case points == 0 || points == 3*n:
		return after(with(record), ", and")
	}
	// Fewer points do, or more when the rival must finish ahead.
	step, join := -1, " but"
	if limit.Ahead {
		step, join = 1, " and"
	}
	next := points + step
	if next == 3*n-1 {
		next += step
	}
	if points != 0 && n > 1 {
		record = fmt.Sprintf("earns %d", points)
	}
	return after(with(limitText(limit.Ahead, next, n)), ", or "+record+join)
}

// limitText says what a rival with a plain limit may do.
func limitText(ahead bool, points, n int) string {
	switch {
	case n == 0:
		return "finishes level on points"
	case points == 0 || points == 3*n:
		return recordText(points, n) + map[bool]string{true: " matches"}[n > 1]
	case n == 1 && ahead:
		return "wins or draws"
	case n == 1:
		return "draws or loses"
	case !ahead && points >= 3*n-2:
		return "doesn’t win " + allMatches(n)
	case ahead:
		return "earns at least " + pointsText(points)
	}
	return "earns at most " + pointsText(points)
}
