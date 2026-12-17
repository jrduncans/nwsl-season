package app

import (
	"fmt"
	"slices"

	"github.com/jrduncans/nwsl-season/internal/scenarios"
)

// clinchingTiebreakDetails names every exception to a row and shows the math
// behind its margins.
type clinchingTiebreakDetails struct {
	Summary []scenarioRequirementPart
	Lines   [][]scenarioRequirementPart
}

// bound compares a number with a limit.
type bound int

const (
	atMost bound = iota
	atLeast
	exactly
)

// flip is the bound on the negated number.
func (b bound) flip() bound {
	switch b {
	case atMost:
		return atLeast
	case atLeast:
		return atMost
	}
	return b
}

func (b bound) text(k int) string {
	switch {
	case b == exactly:
		return fmt.Sprintf("exactly %d", k)
	case b == atMost && k == 1:
		return "1"
	case b == atMost:
		return fmt.Sprintf("%d or less", k)
	}
	return fmt.Sprintf("%d or more", k)
}

// tiebreakClause is a subject team and what it does. Without a subject, Rest
// is the whole clause.
type tiebreakClause struct {
	Subject string
	Rest    []scenarioRequirementPart
	// Possessive means Rest follows "UTA’s", not "UTA".
	Possessive bool
	// SaysResult means the clause already says the subject's result.
	SaysResult bool
}

// parts words the clause, calling the team it "it".
func (c tiebreakClause) parts(it string, teams map[string]string) []scenarioRequirementPart {
	switch {
	case c.Subject == "":
		return c.Rest
	case c.Subject == it && c.Possessive:
		return append([]scenarioRequirementPart{{Text: "its"}}, c.Rest...)
	case c.Subject == it:
		return append([]scenarioRequirementPart{{Text: "it"}}, c.Rest...)
	}
	out := []scenarioRequirementPart{teamPart(c.Subject, teams)}
	if c.Possessive {
		out = append(out, scenarioRequirementPart{Text: "’s", NoSpaceBefore: true})
	}
	return append(out, c.Rest...)
}

// tiebreakWords words one tiebreak between a page's team and a rival.
type tiebreakWords struct {
	scenarios.Tiebreak
	team, rival string
	teams       map[string]string
}

// holds is what puts the team ahead of the rival, or the rival ahead of it.
func (w tiebreakWords) holds(teamAhead bool) tiebreakClause {
	if w.GoalsOnly {
		if teamAhead {
			return w.outscores(w.rival, w.team, atMost, w.GoalsMargin())
		}
		return w.outscores(w.rival, w.team, atLeast, w.GoalsMargin()+1)
	}
	if teamAhead {
		return w.gain(atMost, w.Gain)
	}
	return w.gain(atLeast, w.Gain+1)
}

// gain words a bound on what the rival gains on the team in goal difference.
// With one match each, the margins of those matches say it.
func (w tiebreakWords) gain(b bound, k int) tiebreakClause {
	by := func(team, verb string, b bound, k int) tiebreakClause {
		return tiebreakClause{Subject: team, Rest: []scenarioRequirementPart{{Text: verb + " by " + b.text(k)}}, SaysResult: team == w.rival}
	}
	switch {
	case !w.Single || (w.Own == 0 && w.Rival == 0):
		return w.gains(w.rival, w.team, b, k)
	case w.Shared:
		// A match between the two moves their gap by twice its margin.
		verb := "loses"
		if w.Own > 0 {
			b, k, verb = b.flip(), -k, "wins"
		}
		if b == atLeast {
			k++
		}
		return by(w.team, verb, b, k/2)
	case w.Own == 0 && w.Rival > 0:
		return by(w.rival, "wins", b, k)
	case w.Own == 0:
		return by(w.rival, "loses", b.flip(), -k)
	case w.Rival == 0 && w.Own > 0:
		return by(w.team, "wins", b.flip(), -k)
	case w.Rival == 0:
		return by(w.team, "loses", b, k)
	case w.Own > 0 && w.Rival > 0:
		return w.compare(w.rival, w.team, "wins", b, k)
	case w.Own < 0 && w.Rival < 0:
		return w.compare(w.team, w.rival, "loses", b, k)
	case w.Own > 0:
		b, k = b.flip(), -k
	}
	if b == atMost && k == 2 {
		return tiebreakClause{Rest: []scenarioRequirementPart{{Text: "both matches are decided by one goal"}}}
	}
	return tiebreakClause{Subject: w.rival, Possessive: true, Rest: []scenarioRequirementPart{{Text: "margin and"}, teamPart(w.team, w.teams), {Text: "’s", NoSpaceBefore: true}, {Text: "add up to " + b.text(k)}}}
}

// gains words a bound on what one team gains on another, always as a gain.
func (w tiebreakWords) gains(first, second string, b bound, k int) tiebreakClause {
	if k < 0 || (k == 0 && b == atLeast) {
		first, second, b, k = second, first, b.flip(), -k
	}
	amount := b.text(k)
	switch {
	case k == 0:
		amount = "nothing"
	case k == 1 && b == atMost:
		amount = "1 or less" // unlike a margin, a gain can be nothing
	}
	return tiebreakClause{Subject: first, Rest: []scenarioRequirementPart{{Text: "gains " + amount + " on"}, teamPart(second, w.teams), {Text: "in goal difference"}}}
}

// compare words a bound on how much bigger one team's margin is than
// another's, when both win or both lose.
func (w tiebreakWords) compare(first, second, verb string, b bound, k int) tiebreakClause {
	if k < 0 || (k == 0 && b == atMost) {
		first, second, b, k = second, first, b.flip(), -k
	}
	text := ""
	switch {
	case k == 0 && b == exactly:
		text = "by exactly as much as"
	case k == 0:
		text = "by at least as much as"
	case b == atLeast && k == 1:
		text = "by more than"
	case b == atLeast:
		text = fmt.Sprintf("by at least %d more goals than", k)
	case b == exactly:
		text = fmt.Sprintf("by exactly %s more than", goalsText(k))
	default:
		text = fmt.Sprintf("by at most %s more than", goalsText(k))
	}
	return tiebreakClause{Subject: first, Rest: []scenarioRequirementPart{{Text: verb + " " + text}, teamPart(second, w.teams)}, SaysResult: first == w.rival}
}

func (w tiebreakWords) outscores(first, second string, b bound, k int) tiebreakClause {
	if k < 0 || (k == 0 && b == atLeast) {
		first, second, b, k = second, first, b.flip(), -k
	}
	rest := []scenarioRequirementPart{{Text: "outscores"}, teamPart(second, w.teams), {Text: "by " + b.text(k)}}
	if k == 0 {
		rest = []scenarioRequirementPart{{Text: "doesn’t outscore"}, teamPart(second, w.teams)}
	} else if b == atMost {
		rest = []scenarioRequirementPart{{Text: "doesn’t outscore"}, teamPart(second, w.teams), {Text: fmt.Sprintf("by %d or more", k+1)}}
	}
	return tiebreakClause{Subject: first, Rest: rest}
}

func goalsText(n int) string {
	if n == 1 {
		return "1 goal"
	}
	return fmt.Sprintf("%d goals", n)
}

// tiebreakException is one way the usual order of two level teams fails.
type tiebreakException struct {
	words tiebreakWords
	// points from matches leave the rival level with the team.
	points, matches int
	// assumed is set when the row takes the usual order for granted.
	assumed *scenarios.AssumedTiebreak
}

// clause is what breaks the usual order.
func (e tiebreakException) clause() tiebreakClause {
	w := e.words
	usual := w.Gain == w.LevelGain()
	if e.assumed != nil {
		usual = e.assumed.TeamAhead
	}
	underdog := w.rival
	if !usual {
		underdog = w.team
	}
	switch {
	case w.GoalsOnly && e.assumed != nil:
		return w.holds(!usual)
	case w.GoalsOnly:
		return tiebreakClause{Rest: []scenarioRequirementPart{{Text: "they finish level on goals scored"}}}
	case e.assumed == nil || !e.assumed.Past:
		if w.FewestGoals > 0 {
			return tiebreakClause{Subject: underdog, Rest: []scenarioRequirementPart{{Text: "scores " + atLeast.text(w.FewestGoals)}}, SaysResult: true}
		}
		return w.gain(exactly, w.LevelGain())
	case usual && w.Undecided:
		return w.gain(atLeast, w.LevelGain())
	case usual:
		return w.gain(atLeast, w.Gain+1)
	case w.Undecided:
		return w.gain(atMost, w.LevelGain())
	}
	return w.gain(atMost, w.Gain)
}

// label names the exception with the rival's result: "LA draws and UTA wins by
// 12 or more".
func (e tiebreakException) label() []scenarioRequirementPart {
	clause := e.clause()
	if clause.SaysResult || e.matches == 0 {
		return clause.parts("", e.words.teams)
	}
	parts := append([]scenarioRequirementPart{teamPart(e.words.rival, e.words.teams)}, scenarioRequirementPart{Text: recordText(e.points, e.matches) + " and"})
	if clause.Subject == e.words.rival && !clause.Possessive {
		return append(parts, clause.Rest...)
	}
	return append(parts, clause.parts(e.words.rival, e.words.teams)...)
}

// recordText says how a team takes points from its matches.
func recordText(points, matches int) string {
	switch {
	case matches == 1:
		return map[int]string{3: "wins", 1: "draws", 0: "loses"}[points]
	case points == 3*matches:
		return "wins " + allOf(matches)
	case points == 0:
		return "loses " + allOf(matches)
	}
	return "earns " + pointsText(points)
}

func allOf(matches int) string {
	if matches == 2 {
		return "both"
	}
	return fmt.Sprintf("all %d", matches)
}

// explain shows the numbers behind a margin: the gap now, and what happens if
// the two finish level on it.
func (w tiebreakWords) explain() []scenarioRequirementPart {
	team, rival := teamPart(w.team, w.teams), teamPart(w.rival, w.teams)
	text := func(text string) scenarioRequirementPart { return scenarioRequirementPart{Text: text} }
	stop := scenarioRequirementPart{Text: ".", NoSpaceBefore: true}
	parts := leadParts(team, rival, w.LevelGain(), "on goal difference")
	if w.GoalsOnly {
		parts = append(parts, stop, text("These results keep them level, so goals scored decides"))
		return append(append(append(parts, w.goalsLead()...), stop), w.headToHead()...)
	}
	parts = append(parts, stop, text("If they finish level,"))
	first := team
	if w.Gain != w.LevelGain() {
		first = rival
	}
	switch {
	case !w.Undecided && w.Rule == scenarios.LevelWins:
		return append(parts, first, text("has more wins."))
	case !w.Undecided && w.Rule == scenarios.LevelGoals:
		return append(parts, first, text("has scored more goals."))
	case !w.Undecided:
		return append(parts, first, text("wins on head-to-head."))
	case w.Rule == scenarios.LevelWins:
		parts = append(parts, text("more wins decides, then goals scored"))
	default:
		parts = append(parts, text("goals scored decides"))
	}
	return append(append(append(parts, w.goalsLead()...), stop), w.headToHead()...)
}

// goalsLead is who leads on goals scored, in parentheses.
func (w tiebreakWords) goalsLead() []scenarioRequirementPart {
	parts := leadParts(teamPart(w.team, w.teams), teamPart(w.rival, w.teams), w.TeamGoals-w.RivalGoals, "now")
	parts[0].NoSpaceBefore = true
	return append(append([]scenarioRequirementPart{{Text: "("}}, parts...), scenarioRequirementPart{Text: ")", NoSpaceBefore: true})
}

func (w tiebreakWords) headToHead() []scenarioRequirementPart {
	lead := scenarioRequirementPart{Text: "If that’s level too,"}
	switch w.HeadToHead {
	case 1:
		return []scenarioRequirementPart{lead, teamPart(w.team, w.teams), {Text: "wins on head-to-head."}}
	case -1:
		return []scenarioRequirementPart{lead, teamPart(w.rival, w.teams), {Text: "wins on head-to-head."}}
	}
	return []scenarioRequirementPart{lead, {Text: "head-to-head decides, then disciplinary points."}}
}

func leadParts(team, rival scenarioRequirementPart, lead int, measure string) []scenarioRequirementPart {
	switch {
	case lead > 0:
		return []scenarioRequirementPart{team, {Text: "leads"}, rival, {Text: fmt.Sprintf("by %d %s", lead, measure)}}
	case lead < 0:
		return []scenarioRequirementPart{rival, {Text: "leads"}, team, {Text: fmt.Sprintf("by %d %s", -lead, measure)}}
	}
	return []scenarioRequirementPart{team, {Text: "and"}, rival, {Text: "are level " + measure}}
}

// answerTiebreakDetails collects an answer's exceptions and the numbers behind
// each of its tiebreaks. It is nil when no tiebreak can matter.
func answerTiebreakDetails(answer scenarios.Answer, teamID string, teams map[string]string) *clinchingTiebreakDetails {
	exceptions := []tiebreakException{}
	lines := []tiebreakWords{}
	words := func(rival string, tiebreak scenarios.Tiebreak) tiebreakWords {
		w := tiebreakWords{Tiebreak: tiebreak, team: teamID, rival: rival, teams: teams}
		lines = append(lines, w)
		return w
	}
	for _, rival := range answer.Rivals {
		if rival.Tiebreak == nil {
			continue
		}
		w := words(rival.RivalID, *rival.Tiebreak)
		if rival.Tiebreak.Undecided {
			exceptions = append(exceptions, tiebreakException{words: w, points: rival.Points, matches: len(rival.GameIDs)})
		}
	}
	for _, assumed := range answer.Assumed {
		exceptions = append(exceptions, tiebreakException{words: words(assumed.RivalID, assumed.Tiebreak), points: assumed.Points, matches: len(assumed.GameIDs), assumed: &assumed})
	}
	if len(lines) == 0 {
		return nil
	}
	// Over several matches each exception is a sentence of its own, so two or
	// more move into the details and the summary names the teams.
	long := len(exceptions) > 1 && slices.ContainsFunc(exceptions, func(e tiebreakException) bool { return !e.words.Single })
	details := &clinchingTiebreakDetails{}
	for _, w := range lines {
		line := w.explain()
		if i := slices.IndexFunc(exceptions, func(e tiebreakException) bool { return e.words.rival == w.rival }); long && i >= 0 {
			line = slices.Concat([]scenarioRequirementPart{{Text: "Exception:"}}, exceptions[i].label(), []scenarioRequirementPart{{Text: ".", NoSpaceBefore: true}}, line)
		}
		details.Lines = append(details.Lines, line)
	}
	switch {
	case len(exceptions) == 0:
		details.Summary = []scenarioRequirementPart{{Text: "Tiebreak details"}}
	case len(exceptions) == 1:
		details.Summary = append([]scenarioRequirementPart{{Text: "Exception:"}}, exceptions[0].label()...)
	case long:
		rivals := []string{}
		for _, e := range exceptions {
			rivals = append(rivals, e.words.rival)
		}
		details.Summary = append([]scenarioRequirementPart{{Text: "Exceptions: goal-difference tiebreaks with"}}, teamListParts(rivals, "or", teams)...)
	default:
		details.Summary = exceptionSummary(exceptions, teams)
	}
	return details
}

// teamListParts lists teams: "KC", "KC or LA", "KC, LA, or UTA".
func teamListParts(ids []string, join string, teams map[string]string) []scenarioRequirementPart {
	out := []scenarioRequirementPart{}
	for i, id := range ids {
		if i > 0 && len(ids) > 2 {
			out = append(out, scenarioRequirementPart{Text: ",", NoSpaceBefore: true})
		}
		if i > 0 && i == len(ids)-1 {
			out = append(out, scenarioRequirementPart{Text: join})
		}
		out = append(out, teamPart(id, teams))
	}
	return out
}

// exceptionSummary joins exceptions, naming several teams at once when the
// same thing is true of each: "UTA or POR wins by 12 or more".
func exceptionSummary(exceptions []tiebreakException, teams map[string]string) []scenarioRequirementPart {
	type group struct {
		subjects []string
		rest     []scenarioRequirementPart
		label    []scenarioRequirementPart
	}
	groups := []group{}
	for _, exception := range exceptions {
		clause := exception.clause()
		if clause.SaysResult && clause.Subject != "" {
			if i := slices.IndexFunc(groups, func(g group) bool { return g.rest != nil && partsText(g.rest) == partsText(clause.Rest) }); i >= 0 {
				if !slices.Contains(groups[i].subjects, clause.Subject) {
					groups[i].subjects = append(groups[i].subjects, clause.Subject)
				}
				continue
			}
			groups = append(groups, group{subjects: []string{clause.Subject}, rest: clause.Rest})
			continue
		}
		groups = append(groups, group{label: exception.label()})
	}
	out := []scenarioRequirementPart{{Text: "Exceptions:"}}
	if len(groups) == 1 {
		out[0].Text = "Exception:"
	}
	for i, g := range groups {
		if i > 0 {
			out = append(out, scenarioRequirementPart{Text: "; or", NoSpaceBefore: true})
		}
		out = append(out, g.label...)
		out = append(out, teamListParts(g.subjects, "or", teams)...)
		out = append(out, g.rest...)
	}
	return out
}
