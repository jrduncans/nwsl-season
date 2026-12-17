package scenarios

import (
	"cmp"
	"context"
	"encoding/json"
	"fmt"
	"math/bits"
	"slices"
	"sort"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// How much a clinching answer may say. docs/clinching-logic-guide.md "Choosing
// the limits" has the evidence.
const (
	// MaxAnswerRivals is how many rivals a season-outcome answer may list.
	MaxAnswerRivals = 3
	// MaxFinishRivals is how many conditions on other teams an exact finish
	// may have.
	MaxFinishRivals = 3
)

// Bounds on the matches one team may have left. Answers apply in the last two
// matchdays, so real slates stay well inside them.
const (
	maxAnswerOwnMatches   = 4
	maxAnswerRivalMatches = 5
)

// AnswerRequest asks what one team needs from the rest of the season.
type AnswerRequest struct {
	Teams        []standings.Team
	Games        []standings.Game
	TargetTeamID string
	Achievements []competition.Achievement
	// Places is how many exact finishes to answer, from first.
	Places int
	// Fixed assumes results of remaining matches. Their scores stay open.
	Fixed map[string]clinching.Outcome
	// Record bounds the scorelines an answer plans for. A tiebreak order that
	// takes any other is named as an exception. Without a record every
	// tiebreak that could go either way is a condition.
	Record ScoreRecord
	// Complete answers the season outcomes with no limit on rivals, and adds
	// each outcome's Misses. One matchday's results always fit one list.
	Complete bool
	// Finishes are the target's simulated finishes under the same Fixed
	// results. Without them every chance is nil.
	Finishes []FinishShare
}

// FinishShare is the share of simulated seasons in which the target finished
// in Place (zero outside the playoffs) with Own as its remaining results.
type FinishShare struct {
	Place      int
	OpponentID string
	Own        map[string]clinching.Outcome
	Share      float64
}

// Answers is everything a team's clinching page says about its results.
type Answers struct {
	TeamID string
	// GameIDs are the team's remaining matches without an assumed result, in
	// kickoff order. Own results are listed in the same order.
	GameIDs  []string
	Lines    []LineAnswer
	Finishes []FinishAnswer
}

// LineState says whether a season outcome is already decided.
type LineState string

const (
	LineClinched   LineState = "clinched"
	LineImpossible LineState = "impossible"
	LineOpen       LineState = "open"
)

// LineAnswer answers one season outcome, with a row for each of the team's
// own results. A settled state is proved without any assumption.
type LineAnswer struct {
	Achievement competition.Achievement
	State       LineState
	Chance      *float64
	Rows        []AnswerRow
	// Misses answers the opposite question for a Complete request: what rules
	// the outcome out.
	Misses []AnswerRow
}

// FinishAnswer answers one exact finish that is still possible. Rows is set
// only when every own result that can reach the finish has a short, exact
// answer, so a partial list of ways is never shown. Rare then lists the other
// own results that reach it only through an assumed tiebreak going the other way.
type FinishAnswer struct {
	Place      int
	Chance     *float64
	Opponents  []OpponentShare
	Rows, Rare []AnswerRow
}

// OpponentShare is a first-round opponent's chance given the finish.
type OpponentShare struct {
	TeamID string
	Share  float64
}

// AnswerRow is the answer for one or more sets of own results. Sets share a
// row only when they earn the same points and have the same answer.
type AnswerRow struct {
	Own [][]clinching.Outcome
	// Chance is the chance of the outcome given these own results.
	Chance *float64
	Answer Answer
}

// AnswerKind is the shape of an answer.
type AnswerKind string

const (
	AnswerYes   AnswerKind = "yes"
	AnswerNo    AnswerKind = "no"
	AnswerNeeds AnswerKind = "needs"
	// AnswerMany means more rivals matter than an answer may list.
	AnswerMany AnswerKind = "many"
)

// Answer says whether the team gets the outcome. AnswerNeeds holds when at
// least Need of Rivals hold, and is exact given Assumed. AnswerMany assumes
// nothing: its chance comes from simulated scores.
type Answer struct {
	Kind   AnswerKind
	Need   int
	Rivals []RivalLimit
	// Matter is how many rivals can change an AnswerMany.
	Matter  int
	Assumed []AssumedTiebreak
}

// RivalLimit is one rival's limit: it must finish behind the team, taking at
// most Points from GameIDs, or ahead of it, taking at least Points. GameIDs
// are its remaining matches other than against the team and assumed ones.
type RivalLimit struct {
	RivalID string
	GameIDs []string
	Ahead   bool
	Points  int
	// Tiebreak is set when taking exactly Points leaves the two level and
	// either could win the tiebreak, which must then go the same way.
	Tiebreak *Tiebreak
}

// AssumedTiebreak is a tiebreak order an answer takes for granted, because the
// other takes a scoreline outside the record. The two finish level when the
// rival takes Points from GameIDs.
type AssumedTiebreak struct {
	RivalID   string
	GameIDs   []string
	Points    int
	TeamAhead bool
	// Past means a bigger gain in goal difference gives the other order, not
	// only finishing level.
	Past     bool
	Tiebreak Tiebreak
}

// Answer works out what the target needs for each season outcome and exact
// finish. It is exact over every combination of remaining results, including
// rivals playing each other.
func (r AnswerRequest) Answer(ctx context.Context) (Answers, error) {
	if r.Places < 0 || r.Places > len(r.Teams) {
		return Answers{}, fmt.Errorf("invalid number of finishes %d", r.Places)
	}
	for _, achievement := range r.Achievements {
		if achievement.ID == "" || achievement.TopK < 1 || achievement.TopK > len(r.Teams) {
			return Answers{}, fmt.Errorf("invalid season outcome %q", achievement.ID)
		}
		if r.Finishes != nil && achievement.TopK > r.Places {
			return Answers{}, fmt.Errorf("simulated finishes do not cover %q", achievement.ID)
		}
	}
	s, err := newSeasonState(ctx, r.Teams, r.Games, r.TargetTeamID)
	if err != nil {
		return Answers{}, err
	}
	b := answerBuilder{request: r, season: s, kickoff: map[string]standings.Game{}}
	for _, game := range r.Games {
		b.kickoff[game.ID] = game
	}
	b.order = make([]int, len(s.teamIDs))
	for i := range b.order {
		b.order[i] = i
	}
	slices.SortFunc(b.order, func(x, y int) int {
		return cmp.Or(cmp.Compare(s.points[y], s.points[x]), cmp.Compare(s.gdNow[y], s.gdNow[x]), cmp.Compare(s.gfNow[y], s.gfNow[x]), cmp.Compare(s.teamIDs[x], s.teamIDs[y]))
	})
	if err := b.fix(); err != nil {
		return Answers{}, err
	}
	return b.build()
}

type answerBuilder struct {
	request AnswerRequest
	season  *seasonState
	kickoff map[string]standings.Game
	// order lists teams as the table stands, for a stable list of rivals.
	order []int
	own   []int
}

func (b *answerBuilder) fix() error {
	index := map[string]int{}
	for i, game := range b.season.games {
		index[game.id] = i
	}
	for id, outcome := range b.request.Fixed {
		i, ok := index[id]
		value := slices.Index([]clinching.Outcome{clinching.HomeWin, clinching.Draw, clinching.AwayWin}, outcome)
		if !ok || value < 0 {
			return fmt.Errorf("invalid assumed result %q for match %q", outcome, id)
		}
		b.season.set(i, int8(value)) // #nosec G115 -- value is 0, 1 or 2.
	}
	b.own = b.free(b.season.target)
	if len(b.own) > maxAnswerOwnMatches {
		return fmt.Errorf("team has %d matches left", len(b.own))
	}
	return nil
}

// free is a team's matches with no result yet, in kickoff order.
func (b *answerBuilder) free(team int) []int {
	s := b.season
	out := []int{}
	for _, i := range s.teamGames[team] {
		if s.outcome[i] < 0 {
			out = append(out, i)
		}
	}
	slices.SortFunc(out, func(x, y int) int {
		return cmp.Or(b.kickoff[s.games[x].id].Kickoff.Compare(b.kickoff[s.games[y].id].Kickoff), cmp.Compare(s.games[x].id, s.games[y].id))
	})
	return out
}

func (b *answerBuilder) ids(games []int) []string {
	out := make([]string, len(games))
	for i, game := range games {
		out[i] = b.season.games[game].id
	}
	return out
}

// answerCase is one set of own results with every way the rest can go.
type answerCase struct {
	own    []clinching.Outcome
	points int
	// ahead counts teams certain to finish ahead of the target.
	ahead  int
	rivals []answerRival
	worlds []answerWorld
}

func (b *answerBuilder) build() (Answers, error) {
	s := b.season
	out := Answers{TeamID: b.request.TargetTeamID, GameIDs: b.ids(b.own)}
	cases := []answerCase{}
	var visit func(int) error
	visit = func(i int) error {
		if i == len(b.own) {
			if err := s.ctx.Err(); err != nil {
				return err
			}
			c, err := b.newCase()
			cases = append(cases, c)
			return err
		}
		game := s.games[b.own[i]]
		for _, outcome := range []int8{0, 1, 2} {
			if game.away == s.target {
				outcome = 2 - outcome // wins first, then draws, then losses
			}
			s.set(b.own[i], outcome)
			err := visit(i + 1)
			s.clear(b.own[i])
			if err != nil {
				return err
			}
		}
		return nil
	}
	if err := visit(0); err != nil {
		return Answers{}, err
	}
	// Best results first, keeping different ways to earn the same points together.
	slices.SortStableFunc(cases, func(x, y answerCase) int { return cmp.Compare(y.points, x.points) })
	for _, achievement := range b.request.Achievements {
		out.Lines = append(out.Lines, b.line(cases, achievement))
	}
	for place := 1; place <= b.request.Places; place++ {
		if finish, possible := b.finish(cases, place); possible {
			out.Finishes = append(out.Finishes, finish)
		}
	}
	return out, nil
}

// question is the number of teams that may finish ahead of the target.
type question struct {
	low, high int
	signed    bool
	limit     int
	// past asks for rivals finishing ahead, as missing an outcome does.
	past bool
}

func (q question) holds(ahead int) bool { return ahead >= q.low && ahead <= q.high }

func (b *answerBuilder) line(cases []answerCase, achievement competition.Achievement) LineAnswer {
	q := question{high: achievement.TopK - 1, limit: MaxAnswerRivals}
	line := LineAnswer{Achievement: achievement, State: LineOpen, Chance: b.chance(q, nil)}
	can, canMiss := false, false
	for _, c := range cases {
		hit, miss := c.reachable(q)
		can, canMiss = can || hit, canMiss || miss
	}
	switch {
	case !canMiss:
		line.State = LineClinched
	case !can:
		line.State = LineImpossible
	}
	if b.request.Complete {
		q.limit = len(b.order)
		misses := question{low: achievement.TopK, high: len(b.order) - 1, limit: q.limit, past: true}
		line.Misses = b.rows(cases, misses)
	}
	line.Rows = b.rows(cases, q)
	return line
}

func (b *answerBuilder) finish(cases []answerCase, place int) (FinishAnswer, bool) {
	q := question{low: place - 1, high: place - 1, signed: true, limit: MaxFinishRivals}
	possible := false
	for _, c := range cases {
		hit, _ := c.reachable(q)
		possible = possible || hit
	}
	if !possible {
		return FinishAnswer{}, false
	}
	finish := FinishAnswer{Place: place, Chance: b.chance(q, nil), Opponents: b.opponents(place)}
	var rows, rare []AnswerRow
	for _, row := range b.rows(cases, q) {
		switch {
		case row.Answer.Kind == AnswerMany:
			return finish, true
		case row.Answer.Kind != AnswerNo:
			rows = append(rows, row)
		case len(row.Answer.Assumed) > 0:
			rare = append(rare, row)
		}
	}
	finish.Rows, finish.Rare = rows, rare
	return finish, true
}

func (b *answerBuilder) rows(cases []answerCase, q question) []AnswerRow {
	type key struct {
		points int
		answer string
	}
	rows := []AnswerRow{}
	index := map[key]int{}
	for _, c := range cases {
		answer := c.answer(q)
		k := key{points: c.points, answer: answer.key()}
		i, ok := index[k]
		if !ok {
			i = len(rows)
			index[k] = i
			rows = append(rows, AnswerRow{Answer: answer})
		}
		rows[i].Own = append(rows[i].Own, c.own)
	}
	for i := range rows {
		rows[i].Chance = b.chance(q, rows[i].Own)
	}
	return rows
}

// key identifies what an answer says.
func (a Answer) key() string {
	data, _ := json.Marshal(a)
	return string(data)
}

// chance is the share of simulated seasons meeting q, among those with one of
// the given own results, or among all of them when own is nil. It is nil when
// no simulated season has those results.
func (b *answerBuilder) chance(q question, own [][]clinching.Outcome) *float64 {
	ids := b.ids(b.own)
	hit, total := 0.0, 0.0
	for _, finish := range b.request.Finishes {
		if own != nil && !slices.ContainsFunc(own, func(results []clinching.Outcome) bool {
			for i, id := range ids {
				if finish.Own[id] != results[i] {
					return false
				}
			}
			return true
		}) {
			continue
		}
		total += finish.Share
		if finish.Place > 0 && q.holds(finish.Place-1) {
			hit += finish.Share
		}
	}
	if total == 0 {
		return nil
	}
	value := hit / total
	return &value
}

func (b *answerBuilder) opponents(place int) []OpponentShare {
	shares, total := map[string]float64{}, 0.0
	for _, finish := range b.request.Finishes {
		if finish.Place == place && finish.OpponentID != "" {
			shares[finish.OpponentID] += finish.Share
			total += finish.Share
		}
	}
	out := make([]OpponentShare, 0, len(shares))
	for id, share := range shares {
		out = append(out, OpponentShare{TeamID: id, Share: share / total})
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Share != out[j].Share {
			return out[i].Share > out[j].Share
		}
		return out[i].TeamID < out[j].TeamID
	})
	return out
}

// answerRival is a team that can finish ahead of or behind the target once
// the target's own results are fixed. From its free matches it finishes ahead
// with more than tie points and behind with fewer.
type answerRival struct {
	team  int
	free  []int
	tie   int
	order tiebreakOrder
}

// newCase compares the target, whose results are all fixed, with every team.
func (b *answerBuilder) newCase() (answerCase, error) {
	s := b.season
	c := answerCase{}
	for _, i := range b.own {
		game := s.games[i]
		outcome := s.outcome[i]
		c.own = append(c.own, []clinching.Outcome{clinching.HomeWin, clinching.Draw, clinching.AwayWin}[outcome])
		c.points += []int{0, 1, 3}[teamResult(game, outcome, s.target)+1]
	}
	contenders := []answerRival{}
	levels := 0
	for _, team := range b.order {
		if team == s.target {
			continue
		}
		rival := answerRival{team: team, free: b.free(team), tie: s.points[s.target] - s.points[team]}
		switch {
		case rival.tie < 0:
			c.ahead++
			continue
		case rival.tie > 3*len(rival.free):
			continue
		case len(rival.free) > maxAnswerRivalMatches:
			return c, fmt.Errorf("team %q has %d matches left", s.teamIDs[team], len(rival.free))
		}
		if b.canFinishLevel(rival) {
			levels++
		}
		contenders = append(contenders, rival)
	}
	for _, rival := range contenders {
		// With two or more rivals able to finish level through goals scored,
		// head-to-head could be among three teams, so no pair settles it.
		rival.order = b.tiebreak(rival, levels > 1)
		c.rivals = append(c.rivals, rival)
	}
	c.worlds = b.worlds(c.rivals)
	return c, nil
}

// answerWorld is one way the rest of the season can go, reduced to which
// rivals finish behind the target. flip marks rivals level with it on points
// whose order was assumed, so the other order is possible but unlikely.
type answerWorld struct{ behind, flip uint32 }

// worlds lists every distinct world over all results of the rivals' matches.
// It plays one match at a time and forgets a rival's points once its matches
// are done, so rivals who play each other stay coupled at little cost.
func (b *answerBuilder) worlds(rivals []answerRival) []answerWorld {
	s := b.season
	type state struct {
		world  answerWorld
		points uint64 // four bits per rival still playing
	}
	position := map[int]int{}
	left := make([]int, len(rivals))
	games := []int{}
	for i, rival := range rivals {
		position[rival.team] = i
		left[i] = len(rival.free)
		for _, game := range rival.free {
			if !slices.Contains(games, game) {
				games = append(games, game)
			}
		}
	}
	states := map[state]struct{}{{}: {}}
	settle := func(i int) {
		rival, bit, shift := rivals[i], uint32(1)<<i, 4*i
		next := make(map[state]struct{}, len(states))
		for st := range states {
			points := int(st.points >> shift & 15) // #nosec G115 -- masked to four bits.
			st.points &^= 15 << shift
			ahead := st
			behind := st
			behind.world.behind |= bit
			switch {
			case points < rival.tie:
				next[behind] = struct{}{}
			case points > rival.tie:
				next[ahead] = struct{}{}
			default:
				verdict := rival.order.verdict
				if rival.order.assumed {
					ahead.world.flip |= bit
					behind.world.flip |= bit
				}
				if verdict != pairBehind {
					next[behind] = struct{}{}
				}
				if verdict != pairAhead {
					next[ahead] = struct{}{}
				}
			}
		}
		states = next
	}
	for i := range rivals {
		if left[i] == 0 {
			settle(i)
		}
	}
	for len(games) > 0 {
		// Prefer a match that finishes off a rival already under way.
		pick, fewest := 0, 99
		for i, game := range games {
			remaining := 0
			for _, team := range []int{s.games[game].home, s.games[game].away} {
				if at, ok := position[team]; ok {
					remaining += left[at]
				}
			}
			if remaining < fewest {
				pick, fewest = i, remaining
			}
		}
		game := s.games[games[pick]]
		games = slices.Delete(games, pick, pick+1)
		home, homeIn := position[game.home]
		away, awayIn := position[game.away]
		next := make(map[state]struct{}, 3*len(states))
		for st := range states {
			for outcome := range int8(3) {
				played := st
				if homeIn {
					played.points += []uint64{3, 1, 0}[outcome] << (4 * home)
				}
				if awayIn {
					played.points += []uint64{0, 1, 3}[outcome] << (4 * away)
				}
				next[played] = struct{}{}
			}
		}
		states = next
		for _, side := range []struct {
			at int
			in bool
		}{{home, homeIn}, {away, awayIn}} {
			if side.in {
				if left[side.at]--; left[side.at] == 0 {
					settle(side.at)
				}
			}
		}
	}
	out := make([]answerWorld, 0, len(states))
	for st := range states {
		out = append(out, st.world)
	}
	slices.SortFunc(out, func(x, y answerWorld) int {
		return cmp.Or(cmp.Compare(x.behind, y.behind), cmp.Compare(x.flip, y.flip))
	})
	return out
}

func (c answerCase) aheadIn(w answerWorld) int {
	return c.ahead + len(c.rivals) - bits.OnesCount32(w.behind)
}

// reachable reports whether the outcome can happen, and can fail to, with no
// tiebreak order assumed.
func (c answerCase) reachable(q question) (hit, miss bool) {
	for _, w := range c.worlds {
		ahead := c.aheadIn(w)
		low, high := ahead-bits.OnesCount32(w.flip&^w.behind), ahead+bits.OnesCount32(w.flip&w.behind)
		for n := low; n <= high; n++ {
			if q.holds(n) {
				hit = true
			} else {
				miss = true
			}
		}
	}
	return hit, miss
}

func (c answerCase) answer(q question) Answer {
	out := Answer{Assumed: c.assumptions(q)}
	hit, miss := false, false
	for _, w := range c.worlds {
		if q.holds(c.aheadIn(w)) {
			hit = true
		} else {
			miss = true
		}
	}
	switch {
	case !miss:
		out.Kind = AnswerYes
		return out
	case !hit:
		out.Kind = AnswerNo
		return out
	}
	if need, rivals, ok := c.fit(q); ok {
		out.Kind, out.Need, out.Rivals = AnswerNeeds, need, rivals
		return out
	}
	return Answer{Kind: AnswerMany, Matter: c.matter(q)}
}

// assumptions lists the assumed orders that, if wrong, would change the
// answer in some world.
func (c answerCase) assumptions(q question) []AssumedTiebreak {
	var used uint32
	for _, w := range c.worlds {
		if w.flip == 0 {
			continue
		}
		ahead := c.aheadIn(w)
		up, down := w.flip&w.behind, w.flip&^w.behind
		holds := q.holds(ahead)
		for n := 1; n <= bits.OnesCount32(up); n++ {
			if q.holds(ahead+n) != holds {
				used |= up
			}
		}
		for n := 1; n <= bits.OnesCount32(down); n++ {
			if q.holds(ahead-n) != holds {
				used |= down
			}
		}
	}
	var out []AssumedTiebreak
	for i, rival := range c.rivals {
		if used&(1<<i) != 0 {
			out = append(out, AssumedTiebreak{
				RivalID: rival.order.rivalID, GameIDs: rival.order.gameIDs, Points: rival.tie,
				TeamAhead: rival.order.verdict == pairAhead, Past: rival.order.past, Tiebreak: rival.order.detail,
			})
		}
	}
	return out
}

// fit looks for the fewest rivals that decide the answer in every world, with
// one flat rule: all of, any of, or at least some number of them. A finish
// may also need a rival to finish ahead. Ties go to the list with the fewest
// tiebreak conditions, then the one nearest the top of the table.
func (c answerCase) fit(q question) (int, []RivalLimit, bool) {
	for size := 1; size <= min(q.limit, len(c.rivals)); size++ {
		bestCost := -1
		bestNeed, bestRivals := 0, []RivalLimit(nil)
		chosen := make([]int, 0, size)
		var choose func(int)
		choose = func(start int) {
			if len(chosen) == size {
				ahead, need, ok := c.rule(q, chosen)
				if !ok {
					return
				}
				limits := make([]RivalLimit, size)
				cost := 0
				for i, at := range chosen {
					limits[i] = c.rivals[at].limit(ahead&(1<<i) != 0)
					if limits[i].Tiebreak != nil {
						cost++
					}
				}
				if bestCost < 0 || cost < bestCost {
					bestCost, bestNeed, bestRivals = cost, need, limits
				}
				return
			}
			for i := start; i < len(c.rivals); i++ {
				chosen = append(chosen, i)
				choose(i + 1)
				chosen = chosen[:len(chosen)-1]
			}
		}
		choose(0)
		if bestCost >= 0 {
			return bestNeed, bestRivals, true
		}
	}
	return 0, nil, false
}

// rule finds a rule over the chosen rivals that gives the answer in every
// world. ahead marks chosen rivals that must finish ahead, not behind.
func (c answerCase) rule(q question, chosen []int) (ahead uint32, need int, ok bool) {
	// What each pattern of chosen rivals behind gives: hit, miss, or neither.
	const hit, miss = 1, 2
	patterns := make([]uint8, 1<<len(chosen))
	for _, w := range c.worlds {
		pattern := 0
		for i, at := range chosen {
			if w.behind&(1<<at) != 0 {
				pattern |= 1 << i
			}
		}
		if q.holds(c.aheadIn(w)) {
			patterns[pattern] |= hit
		} else {
			patterns[pattern] |= miss
		}
		if patterns[pattern] == hit|miss {
			return 0, 0, false
		}
	}
	all := uint32(1)<<len(chosen) - 1
	first, last := uint32(0), uint32(0)
	switch {
	case q.past:
		first, last = all, all
	case q.signed:
		last = all
	}
	// "All of" reads most simply, then "any of", then a count.
	needs := []int{len(chosen), 1}
	for n := len(chosen) - 1; n > 1; n-- {
		needs = append(needs, n)
	}
	for _, need := range needs {
		for ahead := first; ahead <= last; ahead++ {
			matches := true
			for pattern, seen := range patterns {
				holds := bits.OnesCount32(uint32(pattern)^ahead) >= need // #nosec G115 -- at most one bit per rival.
				if (seen == hit && !holds) || (seen == miss && holds) {
					matches = false
					break
				}
			}
			if matches {
				return ahead, need, true
			}
		}
	}
	return 0, 0, false
}

// matter drops every rival that cannot change the answer and counts the rest.
func (c answerCase) matter(q question) int {
	keep := uint32(1)<<len(c.rivals) - 1
	for i := range slices.Backward(c.rivals) {
		trial := keep &^ (1 << i)
		seen := make(map[uint32]bool, len(c.worlds))
		same := true
		for _, w := range c.worlds {
			holds := q.holds(c.aheadIn(w))
			if prior, ok := seen[w.behind&trial]; ok && prior != holds {
				same = false
				break
			}
			seen[w.behind&trial] = holds
		}
		if same {
			keep = trial
		}
	}
	return bits.OnesCount32(keep)
}

// limit states what the rival must do to finish behind the target, or ahead.
func (r answerRival) limit(ahead bool) RivalLimit {
	out := RivalLimit{RivalID: r.order.rivalID, GameIDs: r.order.gameIDs, Ahead: ahead, Points: r.tie}
	matches := len(r.free)
	wrongWay := pairBehind
	step := -1
	if ahead {
		wrongWay, step = pairAhead, 1
	}
	if r.order.verdict == wrongWay {
		out.Points += step
	}
	for !earnable(out.Points, matches) && out.Points > 0 && out.Points < 3*matches {
		out.Points += step
	}
	if r.order.verdict == pairEither && out.Points == r.tie {
		detail := r.order.detail
		out.Tiebreak = &detail
	}
	return out
}

// earnable reports whether some results of n matches earn exactly points.
func earnable(points, n int) bool {
	return points >= 0 && points <= 3*n && points != 3*n-1
}
