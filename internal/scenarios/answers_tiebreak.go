package scenarios

import "cmp"

// ScoreRecord is the most lopsided result and the most goals by one team in
// past matches. The zero value means no record is known.
type ScoreRecord struct{ Margin, Goals int }

// LevelRule is the tiebreaker that separates two teams level on points and
// goal difference.
type LevelRule string

const (
	LevelWins       LevelRule = "wins"
	LevelGoals      LevelRule = "goals"
	LevelHeadToHead LevelRule = "head-to-head"
)

// Tiebreak works out what separates the team from a rival level with it on
// points, as the goal difference the rival gains on the team over both teams'
// remaining matches.
type Tiebreak struct {
	// Gain is the most the rival can gain with the team still ahead. At the
	// gain that leaves them level it goes by the usual order, when Undecided.
	Gain                                    int
	TeamGoalDifference, RivalGoalDifference int
	TeamGoals, RivalGoals                   int
	// Rule separates the two when they finish level on goal difference.
	Rule LevelRule
	// Undecided means either could be ahead when they finish level, so Gain
	// has an exception there.
	Undecided bool
	// HeadToHead is 1 when the team wins it, -1 when the rival does, and 0
	// when it could be among three teams, isn't settled, or is level.
	HeadToHead int
	// GoalsOnly means these results always leave them level on goal
	// difference, so only goals scored can separate them.
	GoalsOnly bool
	// FewestGoals is how many goals the team that is usually behind must score
	// to finish ahead when level on goal difference. It is set only when that
	// takes a scoreline outside the record.
	FewestGoals int
	// Single means neither team has more than one match left, whose results
	// (1 win, 0 draw or no match, -1 loss) are Own and Rival. Shared means
	// they play each other.
	Single, Shared bool
	Own, Rival     int
}

// LevelGain is the gain that leaves the two level on goal difference.
func (t Tiebreak) LevelGain() int { return t.TeamGoalDifference - t.RivalGoalDifference }

// GoalsMargin is the most the rival can outscore the team by with the team
// still ahead, when GoalsOnly.
func (t Tiebreak) GoalsMargin() int {
	if t.HeadToHead > 0 {
		return t.TeamGoals - t.RivalGoals
	}
	return t.TeamGoals - t.RivalGoals - 1
}

// tiebreakOrder is how the target and one rival are ordered if they finish
// level on points. An assumed verdict is the only one that scorelines within
// the record give; past marks that a bigger gain, and not only a level one,
// gives the other.
type tiebreakOrder struct {
	rivalID string
	gameIDs []string
	verdict pairVerdict
	assumed bool
	past    bool
	detail  Tiebreak
}

// eachLevel fixes every set of the rival's free results that leaves it level
// on points with the target.
func (b *answerBuilder) eachLevel(rival answerRival, visit func()) {
	s := b.season
	var walk func(int)
	walk = func(i int) {
		if i == len(rival.free) {
			if s.points[rival.team] == s.points[s.target] {
				visit()
			}
			return
		}
		for outcome := range int8(3) {
			s.set(rival.free[i], outcome)
			walk(i + 1)
			s.clear(rival.free[i])
		}
	}
	walk(0)
}

// canFinishLevel reports whether the rival can stay level with the target
// through goals scored, so that head-to-head decides.
func (b *answerBuilder) canFinishLevel(rival answerRival) bool {
	level := false
	b.eachLevel(rival, func() {
		_, ok := b.season.level(rival.team)
		level = level || ok
	})
	return level
}

// foundOrders are the orders some scorelines give: the target ahead, the rival
// ahead, or a tie the cached rules cannot prove either way.
type foundOrders struct{ ahead, behind, unproved bool }

func (o *foundOrders) add(other foundOrders) {
	o.ahead, o.behind, o.unproved = o.ahead || other.ahead, o.behind || other.behind, o.unproved || other.unproved
}

// tiebreak decides the order of two teams level on points. An order that
// takes a scoreline outside the record is assumed not to happen.
func (b *answerBuilder) tiebreak(rival answerRival, multiway bool) tiebreakOrder {
	s := b.season
	t := s.target
	out := tiebreakOrder{rivalID: s.teamIDs[rival.team], gameIDs: b.ids(rival.free), verdict: pairEither}
	out.detail = Tiebreak{
		TeamGoalDifference: s.gdNow[t], RivalGoalDifference: s.gdNow[rival.team],
		TeamGoals: s.gfNow[t], RivalGoals: s.gfNow[rival.team],
	}
	possible, recorded, recordedLevel := foundOrders{}, foundOrders{}, foundOrders{}
	settled := []levelOrder{}
	low, high := gainBound{}, gainBound{}
	first := true
	b.eachLevel(rival, func() {
		ahead, behind, unproved := s.possibleOrders(rival.team, multiway)
		possible.add(foundOrders{ahead, behind, unproved})
		settled = append(settled, b.levelOrder(rival.team, multiway))
		all, level := b.recordedOrders(rival.team, multiway)
		recorded.add(all)
		recordedLevel.add(level)
		counts := s.pairCounts(rival.team)
		l, h := counts.rivalGain()
		if first {
			low, high = l, h
		} else {
			low, high = low.outer(l, -1), high.outer(h, 1)
		}
		first = false
		out.detail.Own, out.detail.Rival, out.detail.Shared, out.detail.Single = counts.single()
	})
	switch {
	case !possible.behind && !possible.unproved:
		out.verdict = pairAhead
		return out
	case !possible.ahead && !possible.unproved:
		out.verdict = pairBehind
		return out
	}
	b.settle(&out.detail, settled, recordedLevel, recorded)
	lead := out.detail.LevelGain()
	if !low.open && !high.open && low.at == lead && high.at == lead && out.detail.Rule == LevelGoals {
		out.detail.GoalsOnly = true
		out.detail.Undecided = out.detail.HeadToHead == 0
	}
	switch {
	case recorded.unproved || recorded.ahead == recorded.behind:
		return out
	case recorded.ahead:
		out.verdict, out.assumed = pairAhead, true
		out.past = high.open || high.at > lead || (high.at == lead && !out.detail.Undecided)
	default:
		out.verdict, out.assumed = pairBehind, true
		out.past = low.open || low.at < lead || (low.at == lead && !out.detail.Undecided)
	}
	return out
}

// levelOrder is how two teams are separated with their results fixed, once
// level on goal difference. order is 0 when scores still decide.
type levelOrder struct {
	order      int
	rule       LevelRule
	headToHead int
}

func (b *answerBuilder) levelOrder(rival int, multiway bool) levelOrder {
	s := b.season
	t := s.target
	if wins := cmp.Compare(s.wins[t], s.wins[rival]); wins != 0 {
		return levelOrder{order: wins, rule: LevelWins}
	}
	counts := s.pairCounts(rival)
	out := levelOrder{rule: LevelGoals}
	goalsNow := s.h2hGoals[t][rival] - s.h2hGoals[rival][t]
	if !multiway {
		out.headToHead = cmp.Compare(s.headToHeadPoints(t, rival), s.headToHeadPoints(rival, t))
		if out.headToHead == 0 && counts.cw+counts.cl == 0 {
			out.headToHead = cmp.Compare(goalsNow, 0)
		}
	}
	if counts.onlyHeadToHead() {
		// Their margins against each other add twice to goal difference and
		// once to goals scored, so finishing level on one fixes the other.
		margin := (s.gdNow[rival] - s.gdNow[t]) / 2
		if goals := cmp.Compare(s.gfNow[t]-s.gfNow[rival]+margin, 0); goals != 0 {
			out.order = goals
			return out
		}
		if !multiway && out.headToHead == 0 {
			out.headToHead = cmp.Compare(goalsNow+margin, 0)
		}
		out.order, out.rule = out.headToHead, LevelHeadToHead
	}
	return out
}

// settle sets what happens when the two finish level on goal difference, and
// so the most the rival can gain with the target still ahead.
func (b *answerBuilder) settle(detail *Tiebreak, settled []levelOrder, recordedLevel, recorded foundOrders) {
	first := settled[0]
	detail.Rule, detail.HeadToHead = first.rule, first.headToHead
	detail.Undecided = first.order == 0
	usual := first.order
	for _, other := range settled[1:] {
		if other.order != first.order {
			detail.Undecided = true
		}
		if other.rule != first.rule {
			detail.Rule = LevelWins // the sets of results differ in wins
		}
		if other.headToHead != first.headToHead {
			detail.HeadToHead = 0
		}
	}
	if detail.Undecided {
		lead := cmp.Compare(detail.TeamGoals, detail.RivalGoals)
		usual = cmp.Or(lead, detail.HeadToHead, -1)
		oneWay := !recordedLevel.unproved && recordedLevel.ahead != recordedLevel.behind
		switch {
		case oneWay && recordedLevel.ahead:
			usual = 1
		case oneWay:
			usual = -1
		case recorded.ahead && !recorded.behind && !recorded.unproved:
			usual = 1
		case recorded.behind && !recorded.ahead && !recorded.unproved:
			usual = -1
		}
		// The winner of one match against a beaten rival needs at least this
		// many goals, as the loser may score none.
		if oneWay && detail.Single && !detail.Shared && detail.Rule == LevelGoals && detail.Own == -usual && detail.Rival == usual {
			need := usual * (detail.TeamGoals - detail.RivalGoals)
			if detail.HeadToHead != -usual {
				need++
			}
			if need > b.request.Record.Goals {
				detail.FewestGoals = need
			}
		}
	}
	detail.Gain = detail.LevelGain()
	if usual < 0 {
		detail.Gain--
	}
}

// gainBound is the least or most the rival can gain. open means no limit.
type gainBound struct {
	at   int
	open bool
}

// outer widens a bound toward side to cover other.
func (g gainBound) outer(other gainBound, side int) gainBound {
	if g.open || other.open {
		return gainBound{open: true}
	}
	if side*other.at > side*g.at {
		return other
	}
	return g
}

// rivalGain bounds what the rival gains on the target over any scores.
func (c pairCounts) rivalGain() (low, high gainBound) {
	up, down := c.al+c.bw+2*c.cl, c.aw+c.bl+2*c.cw
	low, high = gainBound{at: up - down}, gainBound{at: up - down}
	low.open, high.open = down > 0, up > 0
	return low, high
}

// single gives the two results when neither team has more than one match.
func (c pairCounts) single() (own, rival int, shared, ok bool) {
	own, rival = c.aw+c.cw-c.al-c.cl, c.bw+c.cl-c.bl-c.cw
	shared = c.cw+c.cl+c.cd > 0
	mine, theirs := c.aw+c.al+c.ad+c.cw+c.cl+c.cd, c.bw+c.bl+c.bd+c.cw+c.cl+c.cd
	if mine > 1 || theirs > 1 {
		return 0, 0, false, false
	}
	return own, rival, shared, true
}

// possibleOrders reports which orders some scoreline gives, with both teams'
// results fixed. A multiway tie leaves head-to-head unproved.
func (s *seasonState) possibleOrders(rival int, multiway bool) (ahead, behind, unproved bool) {
	lr, ok := s.level(rival)
	if !ok {
		switch s.pair(rival) {
		case pairAhead:
			return true, false, false
		case pairBehind:
			return false, true, false
		default:
			return true, true, false
		}
	}
	ahead, behind = lr.ahead, lr.behind
	points := s.headToHeadPoints(s.target, rival) - s.headToHeadPoints(rival, s.target)
	switch {
	case multiway:
		return ahead, behind, true
	case points > 0:
		return true, behind, false
	case points < 0:
		return ahead, true, false
	}
	return ahead || lr.h2hHigh > 0, behind || lr.h2hLow < 0, lr.h2hLow <= 0 && lr.h2hHigh >= 0
}

// goalGain is what remaining matches add to the target's lead over a rival in
// goal difference, goals scored and head-to-head goals.
type goalGain struct{ difference, scored, headToHead int }

// recordedOrders finds every order that scorelines within the record give with
// both teams' results fixed, and those where they finish level on goal
// difference. Without a record it finds none.
func (b *answerBuilder) recordedOrders(rival int, multiway bool) (all, level foundOrders) {
	s := b.season
	if b.request.Record.Margin < 1 || b.request.Record.Goals < 1 {
		return all, level
	}
	t := s.target
	gains := map[goalGain]struct{}{{}: {}}
	games := append([]int(nil), s.teamGames[t]...)
	for _, i := range s.teamGames[rival] {
		if game := s.games[i]; game.home != t && game.away != t {
			games = append(games, i)
		}
	}
	for _, i := range games {
		match := b.matchGains(i, rival)
		next := make(map[goalGain]struct{}, len(gains)*4)
		for x := range gains {
			for y := range match {
				next[goalGain{x.difference + y.difference, x.scored + y.scored, x.headToHead + y.headToHead}] = struct{}{}
			}
		}
		gains = next
	}
	points := s.headToHeadPoints(t, rival) - s.headToHeadPoints(rival, t)
	for gain := range gains {
		difference := s.gdNow[t] - s.gdNow[rival] + gain.difference
		lead := cmp.Or(difference, s.wins[t]-s.wins[rival], s.gfNow[t]-s.gfNow[rival]+gain.scored)
		if lead == 0 && !multiway {
			lead = cmp.Or(points, s.h2hGoals[t][rival]-s.h2hGoals[rival][t]+gain.headToHead)
		}
		found := foundOrders{ahead: lead > 0, behind: lead < 0, unproved: lead == 0}
		all.add(found)
		if difference == 0 {
			level.add(found)
		}
	}
	return all, level
}

// matchGains is every gain from one match with its fixed result and a
// scoreline within the record.
func (b *answerBuilder) matchGains(index, rival int) map[goalGain]struct{} {
	s := b.season
	game, record := s.games[index], b.request.Record
	out := map[goalGain]struct{}{}
	for home := range record.Goals + 1 {
		for away := range record.Goals + 1 {
			result := int8(1 - cmp.Compare(home, away)) // #nosec G115 -- 0, 1 or 2.
			if result != s.outcome[index] || home-away > record.Margin || away-home > record.Margin {
				continue
			}
			gain := goalGain{}
			for _, side := range []struct{ team, scored, allowed int }{{game.home, home, away}, {game.away, away, home}} {
				switch side.team {
				case s.target:
					gain.difference += side.scored - side.allowed
					gain.scored += side.scored
				case rival:
					gain.difference -= side.scored - side.allowed
					gain.scored -= side.scored
				}
			}
			if (game.home == s.target && game.away == rival) || (game.away == s.target && game.home == rival) {
				gain.headToHead = gain.scored
			}
			out[gain] = struct{}{}
		}
	}
	return out
}
