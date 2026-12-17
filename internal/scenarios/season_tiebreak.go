package scenarios

import "cmp"

type pairVerdict uint8

const (
	pairBehind pairVerdict = iota
	pairAhead
	// pairEither means the scores decide.
	pairEither
)

// infinity stands in for an unbounded margin. Sums of a few of them stay far
// from overflow and compare correctly with any real goal count.
const infinity = 1 << 40

// pair compares the target with a rival that cannot finish level with it on
// goal difference, wins and goals scored, so head-to-head never applies (see
// level for the others). The remaining matches split into the target's other
// matches (A), the rival's other matches (B) and their matches against each
// other (C). A win is a margin of 1 or more, a draw exactly 0 with equal
// goals, and a loss -1 or less, so the goal-difference gain g is the sum of
// A's margins, minus B's, plus twice C's.
func (s *seasonState) pair(rival int) pairVerdict {
	t := s.target
	dW := s.wins[t] - s.wins[rival]
	counts := s.pairCounts(rival)
	d0 := s.gdNow[t] - s.gdNow[rival]
	if counts.onlyHeadToHead() {
		low, high := counts.headToHeadMargins()
		return headToHeadOnly(d0, dW, s.gfNow[t]-s.gfNow[rival], low, high)
	}
	gaps := counts.gains()
	minimum := -d0 + 1 // a goal-difference gain that finishes strictly ahead
	if dW > 0 {
		minimum = -d0 // level goal difference, then more wins
	}
	return verdictOf(gaps.anyAtLeast(minimum), !gaps.allAtLeast(minimum))
}

// levelRival is a rival that can finish level with the target through goals
// scored. ahead and behind say whether the target can also finish ahead of it
// or behind it before head-to-head. Once level, the head-to-head goal
// difference between the two lies in [h2hLow, h2hHigh].
type levelRival struct {
	ahead, behind   bool
	h2hLow, h2hHigh int
}

// level reports whether a rival can finish level with the target on goal
// difference, wins and goals scored, and if so describes what else can happen.
// Wins must already be equal.
func (s *seasonState) level(rival int) (levelRival, bool) {
	t := s.target
	if s.wins[t] != s.wins[rival] {
		return levelRival{}, false
	}
	counts := s.pairCounts(rival)
	d0 := s.gdNow[t] - s.gdNow[rival]
	f0 := s.gfNow[t] - s.gfNow[rival]
	h0 := s.h2hGoals[t][rival] - s.h2hGoals[rival][t]
	low, high := counts.headToHeadMargins()
	if counts.onlyHeadToHead() {
		// Every gain follows the margin sum m of their matches against each
		// other: goal difference 2m and goals scored m. Level needs one m.
		if d0 != 2*f0 || -f0 < low || -f0 > high {
			return levelRival{}, false
		}
		m := -f0
		return levelRival{ahead: high >= m+1, behind: low <= m-1, h2hLow: h0 + m, h2hHigh: h0 + m}, true
	}
	if !counts.gains().contains(-d0) {
		return levelRival{}, false
	}
	lr := levelRival{ahead: true, behind: true, h2hLow: h0, h2hHigh: h0}
	if counts.cw+counts.cl > 0 {
		lr.h2hLow, lr.h2hHigh = h0+low, h0+high
	}
	return lr, true
}

// headToHeadPoints is the points team earned against opponent in completed
// matches and fixed outcomes.
func (s *seasonState) headToHeadPoints(team, opponent int) int {
	points := s.h2hPoints[team][opponent]
	for _, index := range s.teamGames[team] {
		game := s.games[index]
		if (game.home == opponent || game.away == opponent) && s.outcome[index] >= 0 {
			points += []int{0, 1, 3}[teamResult(game, s.outcome[index], team)+1]
		}
	}
	return points
}

// pairCounts tallies the target's and a rival's fixed remaining results:
// the target's other matches (a), the rival's other matches (b) and their
// matches against each other (c), as wins, losses and draws from the
// target's or rival's side.
type pairCounts struct {
	aw, al, ad, bw, bl, bd, cw, cl, cd int
}

func (s *seasonState) pairCounts(rival int) pairCounts {
	t := s.target
	c := pairCounts{}
	for _, index := range s.teamGames[t] {
		game := s.games[index]
		result := teamResult(game, s.outcome[index], t)
		if game.home == rival || game.away == rival {
			switch result {
			case 1:
				c.cw++
			case -1:
				c.cl++
			default:
				c.cd++
			}
			continue
		}
		switch result {
		case 1:
			c.aw++
		case -1:
			c.al++
		default:
			c.ad++
		}
	}
	for _, index := range s.teamGames[rival] {
		game := s.games[index]
		if game.home == t || game.away == t {
			continue
		}
		switch teamResult(game, s.outcome[index], rival) {
		case 1:
			c.bw++
		case -1:
			c.bl++
		default:
			c.bd++
		}
	}
	return c
}

// onlyHeadToHead reports whether the pair's only remaining matches are
// against each other.
func (c pairCounts) onlyHeadToHead() bool {
	return c.aw+c.al+c.ad+c.bw+c.bl+c.bd == 0
}

// headToHeadMargins bounds the sum of the target's margins against the rival.
func (c pairCounts) headToHeadMargins() (int, int) {
	low, high := c.cw, -c.cl
	if c.cl > 0 {
		low = -infinity
	}
	if c.cw > 0 {
		high = infinity
	}
	return low, high
}

// otherMargins bounds the target's margins in its other matches minus the
// rival's in theirs; the sum is fixed at 0 when all of them are draws.
func (c pairCounts) otherMargins() (low, high int, variable bool) {
	low, high = c.aw+c.bl, -c.al-c.bw
	if c.al > 0 || c.bw > 0 {
		low = -infinity
	}
	if c.aw > 0 || c.bl > 0 {
		high = infinity
	}
	return low, high, c.aw+c.al+c.bw+c.bl > 0
}

// gains is the set of feasible goal-difference gains for the target.
func (c pairCounts) gains() gainSet {
	loC, hiC := c.headToHeadMargins()
	loAB, hiAB, variable := c.otherMargins()
	if !variable {
		return gainSet{low: 2 * loC, high: 2 * hiC}
	}
	return gainSet{variable: true, low: loAB + 2*loC, high: hiAB + 2*hiC}
}

// headToHeadOnly handles a pair whose only remaining matches are against each
// other and who cannot finish level. Every gain then follows the margin sum m
// of those matches: goal difference 2m and goals scored m.
func headToHeadOnly(d0, dW, f0, low, high int) pairVerdict {
	window := absInt(d0) + absInt(f0) + 4
	ahead, behind := false, false
	for m := max(low, -window); m <= min(high, window); m++ {
		if cmp.Or(d0+2*m, dW, f0+m) > 0 {
			ahead = true
		} else {
			behind = true
		}
	}
	return verdictOf(ahead, behind)
}

func verdictOf(ahead, behind bool) pairVerdict {
	switch {
	case !ahead:
		return pairBehind
	case !behind:
		return pairAhead
	}
	return pairEither
}

// gainSet is the feasible goal-difference gains: every integer in
// [low, high], or only the even ones when just head-to-head margins vary.
type gainSet struct {
	variable  bool
	low, high int
}

func (g gainSet) contains(v int) bool {
	if v < g.low || v > g.high {
		return false
	}
	return g.variable || v%2 == 0
}

func (g gainSet) allAtLeast(v int) bool { return g.low >= v }

func (g gainSet) anyAtLeast(v int) bool {
	if g.high < v {
		return false
	}
	if g.variable {
		return true
	}
	first := max(v, g.low)
	if first%2 != 0 {
		first++
	}
	return first <= g.high
}

// teamResult is 1 for a win, 0 for a draw and -1 for a loss by team.
func teamResult(game seasonGame, outcome int8, team int) int {
	switch {
	case outcome == 1:
		return 0
	case (outcome == 0) == (game.home == team):
		return 1
	}
	return -1
}

func absInt(value int) int {
	if value < 0 {
		return -value
	}
	return value
}
