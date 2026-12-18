package scenarios

import (
	"cmp"
	"context"
	"fmt"
	"slices"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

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
// finish through the season engine. It is exact over every combination of
// remaining results, including rivals playing each other.
func (r AnswerRequest) Answer(ctx context.Context) (Answers, error) {
	if r.Places < 0 || r.Places > len(r.Teams) {
		return Answers{}, fmt.Errorf("invalid number of finishes %d", r.Places)
	}
	achievements := make([]int, len(r.Achievements))
	for i, achievement := range r.Achievements {
		if achievement.ID == "" || achievement.TopK < 1 || achievement.TopK > len(r.Teams) {
			return Answers{}, fmt.Errorf("invalid season outcome %q", achievement.ID)
		}
		if r.Finishes != nil && achievement.TopK > r.Places {
			return Answers{}, fmt.Errorf("simulated finishes do not cover %q", achievement.ID)
		}
		achievements[i] = achievement.TopK
	}

	teams := slices.Clone(r.Teams)
	slices.SortFunc(teams, func(a, b standings.Team) int { return cmp.Compare(a.ID, b.ID) })
	teamIndex := make(map[string]int, len(teams))
	teamIDs := make([]string, len(teams))
	for i, team := range teams {
		teamIndex[team.ID] = i
		teamIDs[i] = team.ID
	}
	target, ok := teamIndex[r.TargetTeamID]
	if !ok {
		return Answers{}, fmt.Errorf("target team %q not found", r.TargetTeamID)
	}

	var matches []engine.AnswerMatch
	var gameIDs []string
	var pending []standings.Game
	for _, game := range r.Games {
		home, homeOK := teamIndex[game.HomeTeamID]
		away, awayOK := teamIndex[game.AwayTeamID]
		if !homeOK || !awayOK || home == away {
			return Answers{}, fmt.Errorf("game %q has unknown teams", game.ID)
		}
		switch game.Status {
		case standings.CompletedStatus:
			if game.HomeScore == nil || game.AwayScore == nil {
				return Answers{}, fmt.Errorf("completed game %q lacks score", game.ID)
			}
			score := [2]int{*game.HomeScore, *game.AwayScore}
			matches = append(matches, engine.AnswerMatch{Home: home, Away: away, Score: &score})
			gameIDs = append(gameIDs, game.ID)
		case fixtures.PreMatchStatus:
			pending = append(pending, game)
		default:
			return Answers{}, fmt.Errorf("game %q has unsafe status %q", game.ID, game.Status)
		}
	}

	slices.SortFunc(pending, func(a, b standings.Game) int {
		return cmp.Or(a.Kickoff.Compare(b.Kickoff), cmp.Compare(a.ID, b.ID))
	})
	pendingIndex := make(map[string]int, len(pending))
	for i, game := range pending {
		pendingIndex[game.ID] = i
	}
	assumed := make([]engine.Result, len(pending))
	for id, outcome := range r.Fixed {
		i, found := pendingIndex[id]
		if !found || !validOutcome(outcome) {
			return Answers{}, fmt.Errorf("invalid assumed result %q for match %q", outcome, id)
		}
		assumed[i] = engine.Result(outcome)
	}

	var ownIDs []string
	for i, game := range pending {
		home, away := teamIndex[game.HomeTeamID], teamIndex[game.AwayTeamID]
		matches = append(matches, engine.AnswerMatch{Home: home, Away: away, Assumed: assumed[i]})
		gameIDs = append(gameIDs, game.ID)
		if assumed[i] == "" && (home == target || away == target) {
			ownIDs = append(ownIDs, game.ID)
		}
	}

	req := engine.AnswersRequest{
		Teams:        len(teams),
		Matches:      matches,
		Team:         target,
		Achievements: achievements,
		Places:       r.Places,
		Record:       engine.ScoreRecord{Margin: r.Record.Margin, Goals: r.Record.Goals},
		Complete:     r.Complete,
	}

	var opponentIDs []string
	if r.Finishes != nil {
		opponentIndex := map[string]int{}
		for _, finish := range r.Finishes {
			if finish.OpponentID != "" {
				opponentIndex[finish.OpponentID] = 0
			}
		}
		opponentIDs = make([]string, 0, len(opponentIndex))
		for id := range opponentIndex {
			opponentIDs = append(opponentIDs, id)
		}
		slices.Sort(opponentIDs)
		for i, id := range opponentIDs {
			opponentIndex[id] = i
		}
		finishes := make([]engine.FinishShare, len(r.Finishes))
		for i, finish := range r.Finishes {
			var own []engine.Result
			if len(ownIDs) > 0 {
				complete := true
				own = make([]engine.Result, len(ownIDs))
				for j, id := range ownIDs {
					outcome := finish.Own[id]
					if !validOutcome(outcome) {
						complete = false
						break
					}
					own[j] = engine.Result(outcome)
				}
				if !complete {
					own = nil
				}
			}
			var opponent *int
			if finish.OpponentID != "" {
				idx := opponentIndex[finish.OpponentID]
				opponent = &idx
			}
			finishes[i] = engine.FinishShare{
				Place:    finish.Place,
				Opponent: opponent,
				Own:      own,
				Share:    finish.Share,
			}
		}
		req.Finishes = &finishes
	}

	res, err := engine.ClinchingAnswers(ctx, req)
	if err != nil {
		return Answers{}, err
	}
	return fromEngineAnswers(r, res, teamIDs, gameIDs, opponentIDs), nil
}

func validOutcome(outcome clinching.Outcome) bool {
	return outcome == clinching.HomeWin || outcome == clinching.Draw || outcome == clinching.AwayWin
}

func fromEngineAnswers(r AnswerRequest, res engine.Answers, teamIDs, gameIDs, opponentIDs []string) Answers {
	out := Answers{
		TeamID:  r.TargetTeamID,
		GameIDs: mapIDs(res.Games, gameIDs),
	}
	for i, line := range res.Lines {
		converted := LineAnswer{
			Achievement: r.Achievements[i],
			State:       LineState(line.State),
			Chance:      line.Chance,
			Rows:        fromEngineRows(line.Rows, teamIDs, gameIDs, true),
		}
		if r.Complete {
			converted.Misses = fromEngineRows(line.Misses, teamIDs, gameIDs, true)
		}
		out.Lines = append(out.Lines, converted)
	}
	for _, finish := range res.Finishes {
		opponents := make([]OpponentShare, len(finish.Opponents))
		for i, opp := range finish.Opponents {
			opponents[i] = OpponentShare{TeamID: opponentIDs[opp.Team], Share: opp.Share}
		}
		out.Finishes = append(out.Finishes, FinishAnswer{
			Place:     finish.Place,
			Chance:    finish.Chance,
			Opponents: opponents,
			Rows:      fromEngineRows(finish.Rows, teamIDs, gameIDs, false),
			Rare:      fromEngineRows(finish.Rare, teamIDs, gameIDs, false),
		})
	}
	return out
}

func fromEngineRows(rows []engine.AnswerRow, teamIDs, gameIDs []string, nonNilEmpty bool) []AnswerRow {
	if len(rows) == 0 {
		if nonNilEmpty {
			return []AnswerRow{}
		}
		return nil
	}
	out := make([]AnswerRow, len(rows))
	for i, row := range rows {
		own := make([][]clinching.Outcome, len(row.Own))
		for j, combo := range row.Own {
			if len(combo) > 0 {
				outcomes := make([]clinching.Outcome, len(combo))
				for k, res := range combo {
					outcomes[k] = clinching.Outcome(res)
				}
				own[j] = outcomes
			}
		}
		out[i] = AnswerRow{
			Own:    own,
			Chance: row.Chance,
			Answer: fromEngineAnswer(row.Answer, teamIDs, gameIDs),
		}
	}
	return out
}

func fromEngineAnswer(ans engine.Answer, teamIDs, gameIDs []string) Answer {
	out := Answer{
		Kind:   AnswerKind(ans.Kind),
		Need:   ans.Need,
		Matter: ans.Matter,
	}
	if len(ans.Rivals) > 0 {
		out.Rivals = make([]RivalLimit, len(ans.Rivals))
		for i, rival := range ans.Rivals {
			var tb *Tiebreak
			if rival.Tiebreak != nil {
				converted := fromEngineTiebreak(*rival.Tiebreak)
				tb = &converted
			}
			out.Rivals[i] = RivalLimit{
				RivalID:  teamIDs[rival.Rival],
				GameIDs:  mapIDs(rival.Games, gameIDs),
				Ahead:    rival.Ahead,
				Points:   rival.Points,
				Tiebreak: tb,
			}
		}
	}
	if len(ans.Assumed) > 0 {
		out.Assumed = make([]AssumedTiebreak, len(ans.Assumed))
		for i, assumed := range ans.Assumed {
			out.Assumed[i] = AssumedTiebreak{
				RivalID:   teamIDs[assumed.Rival],
				GameIDs:   mapIDs(assumed.Games, gameIDs),
				Points:    assumed.Points,
				TeamAhead: assumed.TeamAhead,
				Past:      assumed.Past,
				Tiebreak:  fromEngineTiebreak(assumed.Tiebreak),
			}
		}
	}
	return out
}

func fromEngineTiebreak(tb engine.Tiebreak) Tiebreak {
	out := Tiebreak{
		Gain:                tb.Gain,
		TeamGoalDifference:  tb.TeamGoalDifference,
		RivalGoalDifference: tb.RivalGoalDifference,
		TeamGoals:           tb.TeamGoals,
		RivalGoals:          tb.RivalGoals,
		Rule:                LevelRule(tb.Rule),
		Undecided:           tb.Undecided,
		HeadToHead:          tb.HeadToHead,
		GoalsOnly:           tb.GoalsOnly,
		FewestGoals:         tb.FewestGoals,
	}
	if tb.Single != nil {
		out.Single = true
		out.Shared = tb.Single.Shared
		out.Own = tb.Single.Own
		out.Rival = tb.Single.Rival
	}
	return out
}

func mapIDs(indices []int, lookup []string) []string {
	out := make([]string, len(indices))
	for i, idx := range indices {
		out[i] = lookup[idx]
	}
	return out
}
