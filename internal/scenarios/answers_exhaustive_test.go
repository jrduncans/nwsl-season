package scenarios

import (
	"context"
	"encoding/json"
	"fmt"
	"math"
	"math/rand"
	"os"
	"slices"
	"strings"
	"sync"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// goalOdds is each side's chance of scoring 0, 1, 2 and so on goals.
type goalOdds struct{ Home, Away []float64 }

// testRecord is the record before 2026.
var testRecord = ScoreRecord{Margin: 6, Goals: 7}

// seasonAt is the real 2026 regular season with matches from one matchday on
// still to play.
type seasonAt struct {
	teams   []standings.Team
	games   []standings.Game
	pending [][]int // indices into games, by matchday
	goals   map[string]goalOdds
	codes   map[string]string
}

func loadSeasonAt(t *testing.T, firstPending int) seasonAt {
	t.Helper()
	data, err := os.ReadFile("../../testdata/season-2026.json")
	if err != nil {
		t.Fatal(err)
	}
	var file struct {
		Teams []struct{ ID, Name, Abbreviation string }
		Games []struct {
			ID, Home, Away string
			HomeScore      int                   `json:"home_score"`
			AwayScore      int                   `json:"away_score"`
			Matchday       int                   `json:"matchday"`
			Kickoff        string                `json:"kickoff_utc"`
			Rates          map[string][2]float64 `json:"rates_from_matchday"`
		}
	}
	if err := json.Unmarshal(data, &file); err != nil {
		t.Fatal(err)
	}
	out := seasonAt{goals: map[string]goalOdds{}, codes: map[string]string{}}
	for _, team := range file.Teams {
		out.teams = append(out.teams, standings.Team{ID: team.ID, Name: team.Name, Abbreviation: team.Abbreviation})
		out.codes[team.Abbreviation] = team.ID
	}
	byDay := map[int][]int{}
	for i, game := range file.Games {
		kickoff, err := fixtures.ParseKickoff(game.Kickoff)
		if err != nil {
			t.Fatal(err)
		}
		home, away := game.HomeScore, game.AwayScore
		g := standings.Game{ID: game.ID, Status: standings.CompletedStatus, HomeTeamID: game.Home, AwayTeamID: game.Away, HomeScore: &home, AwayScore: &away, Kickoff: kickoff}
		if game.Matchday >= firstPending {
			g.Status, g.HomeScore, g.AwayScore = fixtures.PreMatchStatus, nil, nil
			byDay[game.Matchday] = append(byDay[game.Matchday], i)
			rates, ok := game.Rates[fmt.Sprint(firstPending)]
			if !ok {
				t.Fatalf("match %s has no scoring rates", game.ID)
			}
			out.goals[game.ID] = goalOdds{Home: poissonMasses(rates[0]), Away: poissonMasses(rates[1])}
		}
		out.games = append(out.games, g)
	}
	for day := firstPending; len(byDay[day]) > 0; day++ {
		out.pending = append(out.pending, byDay[day])
	}
	return out
}

func poissonMasses(rate float64) []float64 {
	out := []float64{math.Exp(-rate)}
	for goals := 1; goals < 12; goals++ {
		out = append(out, out[goals-1]*rate/float64(goals))
	}
	return out
}

var seasonOutcomes = []competition.Achievement{
	{ID: competition.AchievementShield, TopK: 1},
	{ID: competition.AchievementHomePlayoff, TopK: 4},
	{ID: competition.AchievementPlayoffs, TopK: 8},
}

const exactPlaces = 8

func (s seasonAt) answers(t *testing.T, team string, fixed map[string]clinching.Outcome) Answers {
	t.Helper()
	out, err := AnswerRequest{Teams: s.teams, Games: s.games, TargetTeamID: team, Achievements: seasonOutcomes, Places: exactPlaces, Fixed: fixed, Record: testRecord, Complete: len(s.pending) == 1}.Answer(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	return out
}

// askedQuestion is one season outcome or exact finish, as the test reads the
// published answers: which number of teams ahead is a hit, and what is said
// for each set of own results. A nil answer says nothing is published.
type askedQuestion struct {
	name      string
	low, high int
	answers   map[string]*Answer
	// hits and misses say the outcome can and can fail to happen.
	hits, misses bool
}

func ownKey(own []clinching.Outcome) string { return fmt.Sprint(own) }

func askedQuestions(a Answers, own [][]clinching.Outcome) []askedQuestion {
	out := []askedQuestion{}
	add := func(name string, low, high int, rows []AnswerRow, otherwise *Answer, hits, misses bool) {
		q := askedQuestion{name: name, low: low, high: high, answers: map[string]*Answer{}, hits: hits, misses: misses}
		for _, results := range own {
			q.answers[ownKey(results)] = otherwise
		}
		for i := range rows {
			for _, results := range rows[i].Own {
				q.answers[ownKey(results)] = &rows[i].Answer
			}
		}
		out = append(out, q)
	}
	for _, line := range a.Lines {
		add(string(line.Achievement.ID), 0, line.Achievement.TopK-1, line.Rows, nil, line.State != LineImpossible, line.State != LineClinched)
	}
	finishes := map[int]FinishAnswer{}
	for _, finish := range a.Finishes {
		finishes[finish.Place] = finish
	}
	for place := 1; place <= exactPlaces; place++ {
		finish, possible := finishes[place]
		rows := slices.Concat(finish.Rows, finish.Rare)
		var otherwise *Answer
		switch {
		case !possible:
			otherwise = &Answer{Kind: AnswerNo}
		case len(rows) > 0:
			// A complete answer says the other results can't reach it.
			otherwise = &Answer{Kind: AnswerNo}
		}
		add(fmt.Sprintf("place %d", place), place-1, place-1, rows, otherwise, possible, true)
	}
	for _, line := range a.Lines {
		if line.Misses != nil {
			add("missing "+string(line.Achievement.ID), line.Achievement.TopK, math.MaxInt, line.Misses, nil, line.State != LineClinched, line.State != LineImpossible)
		}
	}
	return out
}

// says evaluates an answer. points is what each rival takes from its matches
// other than against the team, and teamAhead is the tiebreak order.
func (a Answer) says(points func(RivalLimit) int, teamAhead func(string) bool) bool {
	switch a.Kind {
	case AnswerYes:
		return true
	case AnswerNo:
		return false
	}
	held := 0
	for _, rival := range a.Rivals {
		got := points(rival)
		ok := got <= rival.Points
		if rival.Ahead {
			ok = got >= rival.Points
		}
		if got == rival.Points && rival.Tiebreak != nil {
			ok = teamAhead(rival.RivalID) != rival.Ahead
		}
		if ok {
			held++
		}
	}
	return held >= a.Need
}

var allResults = []clinching.Outcome{clinching.HomeWin, clinching.Draw, clinching.AwayWin}

func ownCombinations(matches int) [][]clinching.Outcome {
	out := [][]clinching.Outcome{{}}
	for range matches {
		next := [][]clinching.Outcome{}
		for _, prefix := range out {
			for _, outcome := range allResults {
				next = append(next, append(append([]clinching.Outcome{}, prefix...), outcome))
			}
		}
		out = next
	}
	return out
}

// TestAnswersHoldForEveryCombinationOfResults plays all 3^16 and 3^8 ways the
// 2026 season could end with two matchdays and one matchday left, for every
// team, season outcome and exact finish. Where teams finish level on points,
// the published answer must hold for every order the official table gives
// some scoreline, apart from an order the answer assumes.
func TestAnswersHoldForEveryCombinationOfResults(t *testing.T) {
	t.Parallel()
	for _, firstPending := range []int{26, 27} {
		t.Run(fmt.Sprintf("from matchday %d", firstPending), func(t *testing.T) {
			t.Parallel()
			s := loadSeasonAt(t, firstPending)
			days := make([][]uint64, 2)
			days[1] = []uint64{0}
			for i, games := range s.pending {
				days[i] = s.pointVectors(games)
			}
			var group sync.WaitGroup
			for target := range s.teams {
				group.Go(func() {
					s.checkEveryCombination(t, target, days)
				})
			}
			group.Wait()
		})
	}
}

// pointVectors packs the points each team takes from one matchday, four bits
// a team, for every combination of its results.
func (s seasonAt) pointVectors(games []int) []uint64 {
	index := s.index()
	out := []uint64{0}
	for _, i := range games {
		home, away := 4*index[s.games[i].HomeTeamID], 4*index[s.games[i].AwayTeamID]
		next := make([]uint64, 0, 3*len(out))
		for _, v := range out {
			next = append(next, v+3<<home, v+1<<home+1<<away, v+3<<away)
		}
		out = next
	}
	return out
}

func (s seasonAt) index() map[string]int {
	out := map[string]int{}
	for i, team := range s.teams {
		out[team.ID] = i
	}
	return out
}

func (s seasonAt) pointsNow() []int {
	index := s.index()
	out := make([]int, len(s.teams))
	for _, row := range standings.Calculate(s.teams, s.games, standings.OfficialTotalRules()) {
		out[index[row.Team.ID]] = row.Record.Points
	}
	return out
}

func (s seasonAt) checkEveryCombination(t *testing.T, target int, days [][]uint64) {
	index, now := s.index(), s.pointsNow()
	team := s.teams[target].ID
	a := s.answers(t, team, nil)
	own := ownCombinations(len(a.GameIDs))
	questions := askedQuestions(a, own)
	gameByID := map[string]standings.Game{}
	for _, game := range s.games {
		gameByID[game.ID] = game
	}
	seenHit, seenMiss := make([]bool, len(questions)), make([]bool, len(questions))
	// vectorFor keeps one matchday's combinations where the team's own match
	// has the given result.
	ownPoints := func(id string, outcome clinching.Outcome) uint64 {
		switch {
		case outcome == clinching.Draw:
			return 1
		case (outcome == clinching.HomeWin) == (gameByID[id].HomeTeamID == team):
			return 3
		}
		return 0
	}
	for _, results := range own {
		kept := make([][]uint64, 2)
		kept[1] = slices.Clone(days[1])
		// met is the points each rival takes from the team itself.
		met := make([]int, len(s.teams))
		total := now[target]
		for day, id := range a.GameIDs {
			game := gameByID[id]
			points := ownPoints(id, results[day])
			total += int(points) // #nosec G115 -- points is 0, 1 or 3.
			opponent := game.HomeTeamID
			if opponent == team {
				opponent = game.AwayTeamID
			}
			met[index[opponent]] += []int{3, 1, 0, 0}[points]
			kept[day] = nil
			for _, v := range days[day] {
				if v>>(4*target)&15 == points {
					kept[day] = append(kept[day], v)
				}
			}
		}
		orders := s.possibleOrders(target, a.GameIDs, results)
		// Per pair of teams: how many finish ahead, and which finish level.
		type pairCount struct {
			ahead int
			level uint32
		}
		var counts [8][256]pairCount
		for half := range counts {
			for value := range counts[half] {
				for side := range 2 {
					rival := 2*half + side
					if rival == target || rival >= len(s.teams) {
						continue
					}
					switch points := now[rival] + value>>(4*side)&15; {
					case points > total:
						counts[half][value].ahead++
					case points == total:
						counts[half][value].level |= 1 << rival
					}
				}
			}
		}
		// A rival that can't reach the team's points, or is already past
		// them, stands the same in every combination, so combinations that
		// differ only in its points need checking once.
		settled := uint64(0)
		for rival, points := range now {
			if rival != target && (points > total || points+3*len(s.pending) < total) {
				settled |= 15 << (4 * rival)
			}
		}
		for day := range kept {
			for i := range kept[day] {
				kept[day][i] &^= settled
			}
			slices.Sort(kept[day])
			kept[day] = slices.Compact(kept[day])
		}
		type check struct {
			q       int
			answer  *Answer
			assumed uint32 // rivals whose assumed order is taken as given
			ahead   uint32 // the assumed order puts the team ahead
		}
		checks := []check{}
		for i, q := range questions {
			c := check{q: i, answer: q.answers[ownKey(results)]}
			if c.answer != nil && c.answer.Kind == AnswerMany && len(s.pending) == 1 && !strings.HasPrefix(q.name, "place") {
				t.Errorf("%s %s with %v: a complete answer lists every rival", s.teams[target].Abbreviation, q.name, results)
			}
			if c.answer != nil {
				for _, assumed := range c.answer.Assumed {
					c.assumed |= 1 << index[assumed.RivalID]
					if assumed.TeamAhead {
						c.ahead |= 1 << index[assumed.RivalID]
					}
				}
			}
			checks = append(checks, c)
		}
		for _, first := range kept[0] {
			for _, second := range kept[1] {
				v := first + second
				ahead, level := 0, uint32(0)
				for half := range counts {
					c := &counts[half][v>>(8*half)&255]
					ahead += c.ahead
					level |= c.level
				}
				points := func(r RivalLimit) int {
					at := index[r.RivalID]
					return int(v>>(4*at)&15) - met[at]
				}
				// Every set of level rivals that finish ahead of the team.
				for above := level; ; above = (above - 1) & level {
					possible := true
					for rival := range s.teams {
						if level&(1<<rival) != 0 && !orders.has(rival, v>>(4*rival)&15, above&(1<<rival) == 0) {
							possible = false
							break
						}
					}
					if possible {
						place := ahead + bitsOn(above)
						for _, c := range checks {
							q := &questions[c.q]
							hit := place >= q.low && place <= q.high
							if hit {
								seenHit[c.q] = true
							} else {
								seenMiss[c.q] = true
							}
							if c.answer == nil || c.answer.Kind == AnswerMany {
								continue
							}
							if wrong := (^above ^ c.ahead) & c.assumed & level; wrong != 0 {
								continue
							}
							if said := c.answer.says(points, func(id string) bool { return above&(1<<index[id]) == 0 }); said != hit {
								t.Errorf("%s %s with %v: answer %+v says %t, but %d teams finish ahead (points %016x)", s.teams[target].Abbreviation, q.name, results, *c.answer, said, place, v)
								return
							}
						}
					}
					if above == 0 {
						break
					}
				}
			}
		}
	}
	for i, q := range questions {
		if seenHit[i] != q.hits || (seenMiss[i] != q.misses && q.low != q.high) {
			t.Errorf("%s %s: published can happen %t, can fail %t; found %t, %t", s.teams[target].Abbreviation, q.name, q.hits, q.misses, seenHit[i], seenMiss[i])
		}
	}
}

func bitsOn(v uint32) int {
	n := 0
	for ; v != 0; v &= v - 1 {
		n++
	}
	return n
}

// tiebreakOrders holds, for a rival taking some points, whether a scoreline
// puts the team ahead of it and whether one puts it ahead of the team.
type tiebreakOrders [16][16][2]bool

func (o *tiebreakOrders) has(rival int, points uint64, teamAhead bool) bool {
	if teamAhead {
		return o[rival][points][0]
	}
	return o[rival][points][1]
}

// possibleOrders finds the orders by completing both teams' matches with many
// scorelines and reading the official table. It shares no code with the
// calculation under test.
func (s seasonAt) possibleOrders(target int, gameIDs []string, results []clinching.Outcome) *tiebreakOrders {
	rng := rand.New(rand.NewSource(int64(target))) // #nosec G404 -- reproducible test scorelines.
	out := &tiebreakOrders{}
	fixed := map[string]clinching.Outcome{}
	for i, id := range gameIDs {
		fixed[id] = results[i]
	}
	for rival := range s.teams {
		if rival == target {
			continue
		}
		free := []int{}
		games := []standings.Game{}
		open := []int{}
		for _, game := range s.games {
			mine := game.HomeTeamID == s.teams[target].ID || game.AwayTeamID == s.teams[target].ID
			if !mine && game.HomeTeamID != s.teams[rival].ID && game.AwayTeamID != s.teams[rival].ID {
				continue
			}
			if game.Status != standings.CompletedStatus {
				open = append(open, len(games))
				if !mine {
					free = append(free, len(games))
				}
			}
			games = append(games, game)
		}
		for _, combination := range ownCombinations(len(free)) {
			for i, at := range free {
				fixed[games[at].ID] = combination[i]
			}
			for sample := range 60 {
				for _, at := range open {
					// Small, one-sided and huge scores reach every order.
					spread := []int{1, 2, 3, 40}[sample%4]
					home, away := randomScore(rng, fixed[games[at].ID], spread)
					games[at].Status, games[at].HomeScore, games[at].AwayScore = standings.CompletedStatus, &home, &away
				}
				// The other teams have only their matches against these two,
				// so none of them comes near this tie.
				table := standings.Calculate(s.teams, games, standings.OfficialTotalRules())
				mine := slices.IndexFunc(table, func(row standings.TableRow) bool { return row.Team.ID == s.teams[target].ID })
				theirs := slices.IndexFunc(table, func(row standings.TableRow) bool { return row.Team.ID == s.teams[rival].ID })
				if table[mine].Record.Points != table[theirs].Record.Points {
					break
				}
				gained := s.gained(rival, games, open)
				first, undetermined := mine < theirs, table[mine].TieBreak.Undetermined
				out[rival][gained][0] = out[rival][gained][0] || first || undetermined
				out[rival][gained][1] = out[rival][gained][1] || !first || undetermined
			}
		}
	}
	return out
}

// gained is what a team took from the matches that were open.
func (s seasonAt) gained(team int, games []standings.Game, open []int) int {
	total := 0
	for _, at := range open {
		game := games[at]
		diff := *game.HomeScore - *game.AwayScore
		switch s.teams[team].ID {
		case game.HomeTeamID:
		case game.AwayTeamID:
			diff = -diff
		default:
			continue
		}
		if diff > 0 {
			total += 3
		} else if diff == 0 {
			total++
		}
	}
	return total
}

func randomScore(rng *rand.Rand, outcome clinching.Outcome, spread int) (home, away int) {
	low, margin := rng.Intn(spread+1), 1+rng.Intn(spread)
	switch outcome {
	case clinching.HomeWin:
		return low + margin, low
	case clinching.AwayWin:
		return low, low + margin
	}
	return low, low
}
