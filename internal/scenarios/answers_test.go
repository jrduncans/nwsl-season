package scenarios

import (
	"context"
	"fmt"
	"math/rand"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// completedSeason is one finished season read back against the answers.
type completedSeason struct {
	outcome map[string]clinching.Outcome
	// place is the number of teams ahead of each team, and tied holds teams
	// that only disciplinary points could separate.
	place map[string]int
	tied  map[string][]string
}

func completeSeason(teams []standings.Team, games []standings.Game, open map[string]bool) completedSeason {
	out := completedSeason{outcome: map[string]clinching.Outcome{}, place: map[string]int{}, tied: map[string][]string{}}
	for _, game := range games {
		if open[game.ID] {
			out.outcome[game.ID] = scoreOutcome(*game.HomeScore, *game.AwayScore)
		}
	}
	for i, row := range standings.Calculate(teams, games, standings.OfficialTotalRules()) {
		out.place[row.Team.ID] = i
		if row.TieBreak.Undetermined {
			out.tied[row.Team.ID] = row.TieBreak.TiedTeamIDs
		}
	}
	return out
}

// pointsFrom is what a rival took from the matches an answer names.
func (c completedSeason) pointsFrom(games map[string]standings.Game) func(RivalLimit) int {
	return func(limit RivalLimit) int {
		total := 0
		for _, id := range limit.GameIDs {
			switch outcome := c.outcome[id]; {
			case outcome == clinching.Draw:
				total++
			case (outcome == clinching.HomeWin) == (games[id].HomeTeamID == limit.RivalID):
				total += 3
			}
		}
		return total
	}
}

// checkSeason compares every published answer with the official table. An
// answer is skipped when the season breaks an order it assumes.
func checkSeason(t *testing.T, a Answers, questions []askedQuestion, season completedSeason, games map[string]standings.Game, levelOnPoints func(string) bool) {
	t.Helper()
	own := make([]clinching.Outcome, len(a.GameIDs))
	for i, id := range a.GameIDs {
		own[i] = season.outcome[id]
	}
	// A tie on disciplinary points has no official order, so an answer must
	// hold with all of the tied teams ahead and with none of them.
	type order struct {
		place int
		ahead func(string) bool
	}
	place := season.place[a.TeamID]
	orders := []order{{place, func(id string) bool { return place < season.place[id] }}}
	if tied := season.tied[a.TeamID]; len(tied) > 0 {
		first := place
		for _, id := range tied {
			first = min(first, season.place[id])
		}
		within := func(id string) bool { return strings.Contains(strings.Join(tied, "|"), id) }
		orders = []order{
			{first, func(id string) bool { return within(id) || place < season.place[id] }},
			{first + len(tied) - 1, func(id string) bool { return !within(id) && place < season.place[id] }},
		}
	}
	for _, q := range questions {
		answer := q.answers[ownKey(own)]
		if answer == nil || answer.Kind == AnswerMany {
			continue
		}
		for _, o := range orders {
			broken := false
			for _, assumed := range answer.Assumed {
				broken = broken || (levelOnPoints(assumed.RivalID) && o.ahead(assumed.RivalID) != assumed.TeamAhead)
			}
			if broken {
				continue
			}
			hit := o.place >= q.low && o.place <= q.high
			if said := answer.says(season.pointsFrom(games), o.ahead); said != hit {
				t.Fatalf("%s %s after %v: answer %+v says %t but %d teams finish ahead", a.TeamID, q.name, own, *answer, said, o.place)
			}
		}
	}
}

func gamesByID(games []standings.Game) map[string]standings.Game {
	out := map[string]standings.Game{}
	for _, game := range games {
		out[game.ID] = game
	}
	return out
}

// TestAnswersHoldForEveryScoreline finishes random small leagues with every
// low scoreline. Few teams and low scores make ties through goals scored
// common, so head-to-head among three teams and disciplinary ties come up.
func TestAnswersHoldForEveryScoreline(t *testing.T) {
	t.Parallel()
	threeWay, stated, exceptions := 0, 0, 0
	for seed := range int64(60) {
		rng := rand.New(rand.NewSource(seed)) // #nosec G404 -- reproducible test leagues.
		f := newSeasonFixture(4)
		pairs := [][2]string{{"A", "B"}, {"C", "D"}, {"A", "C"}, {"B", "D"}, {"A", "D"}, {"B", "C"}}
		for _, pair := range pairs {
			f.played(pair[0], pair[1], rng.Intn(2), rng.Intn(2))
		}
		rng.Shuffle(len(pairs), func(i, j int) { pairs[i], pairs[j] = pairs[j], pairs[i] })
		for _, pair := range pairs[:2+rng.Intn(2)] {
			f.upcoming(pair[0], pair[1])
		}
		open := map[string]bool{}
		for _, i := range f.pending {
			open[f.games[i].ID] = true
		}
		type asked struct {
			answers   Answers
			questions []askedQuestion
		}
		all := []asked{}
		// Half the leagues have a record, which some of the scorelines break.
		record := ScoreRecord{}
		if seed%2 == 1 {
			record = ScoreRecord{Margin: 1, Goals: 1}
		}
		now := map[string]standings.Record{}
		for _, row := range standings.Calculate(f.teams, f.games, standings.OfficialTotalRules()) {
			now[row.Team.ID] = row.Record
		}
		for _, team := range f.teams {
			a, err := AnswerRequest{Complete: seed%3 == 0, Record: record, Teams: f.teams, Games: f.games, TargetTeamID: team.ID, Places: 4, Achievements: []competition.Achievement{{ID: competition.AchievementShield, TopK: 1}, {ID: competition.AchievementPlayoffs, TopK: 2}}}.Answer(context.Background())
			if err != nil {
				t.Fatal(err)
			}
			questions := askedQuestions(a, ownCombinations(len(a.GameIDs)))
			for _, q := range questions {
				for _, answer := range q.answers {
					if answer == nil {
						continue
					}
					if len(answer.Assumed) > 0 && record.Margin == 0 {
						t.Fatalf("seed %d: assumed a tiebreak without a record", seed)
					}
					for _, rival := range answer.Rivals {
						if rival.Tiebreak != nil {
							stated++
						}
					}
				}
			}
			// Only four places exist, so drop the questions beyond them.
			all = append(all, asked{a, slices.Concat(questions[:6], questions[10:])})
		}
		byID := gamesByID(f.games)
		f.eachScoreline(2, func(scores [][2]int, place placement) {
			games := append([]standings.Game(nil), f.games...)
			for j, i := range f.pending {
				home, away := scores[j][0], scores[j][1]
				games[i].Status, games[i].HomeScore, games[i].AwayScore = standings.CompletedStatus, &home, &away
			}
			season := completeSeason(f.teams, games, open)
			records := map[[4]int]int{}
			rows := map[string]standings.TableRow{}
			for _, row := range standings.Calculate(f.teams, games, standings.OfficialTotalRules()) {
				rows[row.Team.ID] = row
				r := row.Record
				records[[4]int{r.Points, r.GoalDifference(), r.Wins, r.GoalsFor}]++
			}
			for _, teams := range records {
				if teams > 2 {
					threeWay++
				}
			}
			for _, team := range all {
				checkSeason(t, team.answers, team.questions, season, byID, func(id string) bool { return rows[id].Record.Points == rows[team.answers.TeamID].Record.Points })
				own := make([]clinching.Outcome, len(team.answers.GameIDs))
				for i, id := range team.answers.GameIDs {
					own[i] = season.outcome[id]
				}
				for _, q := range team.questions {
					if answer := q.answers[ownKey(own)]; answer != nil && checkMargins(t, team.answers, *answer, rows, season, now) {
						exceptions++
					}
				}
			}
		})
	}
	if threeWay == 0 || stated == 0 || exceptions == 0 {
		t.Fatalf("found %d ties of three teams at head-to-head, %d stated tiebreaks and %d exceptions; the leagues test nothing", threeWay, stated, exceptions)
	}
}

// checkMargins compares each tiebreak's worked-out margin with the official
// order of two teams level on points. It reports whether the season took an
// exception the answer names.
func checkMargins(t *testing.T, a Answers, answer Answer, rows map[string]standings.TableRow, season completedSeason, now map[string]standings.Record) (exception bool) {
	t.Helper()
	team := rows[a.TeamID].Record
	check := func(rivalID string, tiebreak Tiebreak, assumed *AssumedTiebreak) {
		rival := rows[rivalID].Record
		if team.Points != rival.Points || rows[a.TeamID].TieBreak.Undetermined {
			return
		}
		ahead := season.place[a.TeamID] < season.place[rivalID]
		gain := (rival.GoalDifference() - now[rivalID].GoalDifference()) - (team.GoalDifference() - now[a.TeamID].GoalDifference())
		if tiebreak.GoalsOnly {
			if gain != tiebreak.LevelGain() {
				t.Fatalf("%s and %s are not level on goal difference: %+v", a.TeamID, rivalID, tiebreak)
			}
			if !tiebreak.Undecided && ahead != (rival.GoalsFor-now[rivalID].GoalsFor-team.GoalsFor+now[a.TeamID].GoalsFor <= tiebreak.GoalsMargin()) {
				t.Fatalf("%s and %s: goals margin is wrong: %+v", a.TeamID, rivalID, tiebreak)
			}
		} else if said := gain <= tiebreak.Gain; said != ahead && (!tiebreak.Undecided || gain != tiebreak.LevelGain()) {
			t.Fatalf("%s and %s: gain %d puts the team ahead %t, not %t: %+v", a.TeamID, rivalID, gain, ahead, said, tiebreak)
		}
		if tiebreak.FewestGoals > 0 && gain == tiebreak.LevelGain() && ahead != (tiebreak.Gain == gain) {
			id, scored := rivalID, rival.GoalsFor
			if tiebreak.Gain != gain {
				id, scored = a.TeamID, team.GoalsFor
			}
			if scored-now[id].GoalsFor < tiebreak.FewestGoals {
				t.Fatalf("%s passed with fewer than %d goals", id, tiebreak.FewestGoals)
			}
		}
		if assumed != nil && ahead != assumed.TeamAhead {
			exception = true
			if !assumed.Past && gain != tiebreak.LevelGain() {
				t.Fatalf("%s and %s: exception past level isn't named: %+v", a.TeamID, rivalID, assumed)
			}
		}
	}
	for _, limit := range answer.Rivals {
		if limit.Tiebreak != nil {
			check(limit.RivalID, *limit.Tiebreak, nil)
		}
	}
	for _, assumed := range answer.Assumed {
		check(assumed.RivalID, assumed.Tiebreak, &assumed)
	}
	return exception
}

// TestAnswersMatchSimulatedSeasons plays 2026 out and checks the answers and
// their margins against the official table. Seasons alternate between likely
// scores and lopsided ones. No season within the record may take an exception.
func TestAnswersMatchSimulatedSeasons(t *testing.T) {
	t.Parallel()
	for _, firstPending := range []int{26, 27} {
		t.Run(fmt.Sprintf("from matchday %d", firstPending), func(t *testing.T) {
			t.Parallel()
			s := loadSeasonAt(t, firstPending)
			open, byID := map[string]bool{}, gamesByID(s.games)
			for id := range s.goals {
				open[id] = true
			}
			now := map[string]standings.Record{}
			for _, row := range standings.Calculate(s.teams, s.games, standings.OfficialTotalRules()) {
				now[row.Team.ID] = row.Record
			}
			answers, questions := map[string]Answers{}, map[string][]askedQuestion{}
			for _, team := range s.teams {
				a := s.answers(t, team.ID, nil)
				answers[team.ID] = a
				questions[team.ID] = askedQuestions(a, ownCombinations(len(a.GameIDs)))
			}
			rng := rand.New(rand.NewSource(1)) // #nosec G404 -- reproducible test seasons.
			sample := func(odds []float64) int {
				u := rng.Float64()
				for goals, p := range odds {
					if u -= p; u < 0 {
						return goals
					}
				}
				return len(odds) - 1
			}
			exceptions := 0
			for round := range 6000 {
				games := append([]standings.Game(nil), s.games...)
				within := true
				for i := range games {
					if open[games[i].ID] {
						home, away := sample(s.goals[games[i].ID].Home), sample(s.goals[games[i].ID].Away)
						switch round % 3 {
						case 1:
							home, away = rng.Intn(8), rng.Intn(8)
						case 2:
							home, away = rng.Intn(20), rng.Intn(20)
						}
						within = within && max(home, away) <= testRecord.Goals && max(home-away, away-home) <= testRecord.Margin
						games[i].Status, games[i].HomeScore, games[i].AwayScore = standings.CompletedStatus, &home, &away
					}
				}
				season := completeSeason(s.teams, games, open)
				rows := map[string]standings.TableRow{}
				for _, row := range standings.Calculate(s.teams, games, standings.OfficialTotalRules()) {
					rows[row.Team.ID] = row
				}
				for _, team := range s.teams {
					a := answers[team.ID]
					checkSeason(t, a, questions[team.ID], season, byID, func(id string) bool { return rows[id].Record.Points == rows[team.ID].Record.Points })
					own := make([]clinching.Outcome, len(a.GameIDs))
					for i, id := range a.GameIDs {
						own[i] = season.outcome[id]
					}
					for _, q := range questions[team.ID] {
						if answer := q.answers[ownKey(own)]; answer != nil && checkMargins(t, a, *answer, rows, season, now) {
							exceptions++
							if within {
								t.Fatalf("%s %s: an exception came up within the record", team.Abbreviation, q.name)
							}
						}
					}
				}
			}
			if exceptions == 0 {
				t.Fatal("no season took an exception; the sample tests nothing")
			}
		})
	}
}

// TestTiebreaksNameTheMarginThatMatters reads decision day's Kansas City, Utah
// and Angel City rows for a home playoff game.
func TestTiebreaksNameTheMarginThatMatters(t *testing.T) {
	t.Parallel()
	s := loadSeasonAt(t, 27)
	row := func(code string, points int) Answer {
		a := s.answers(t, s.codes[code], nil)
		return rowsByPoints(t, s, a, a.Lines[1].Rows)[points][0].Answer
	}
	limit := func(answer Answer, code string) Tiebreak {
		for _, rival := range answer.Rivals {
			if rival.RivalID == s.codes[code] && rival.Tiebreak != nil {
				return *rival.Tiebreak
			}
		}
		t.Fatalf("no tiebreak against %s in %+v", code, answer)
		return Tiebreak{}
	}
	kc := row("KC", 0)
	if por := limit(kc, "POR"); por.Gain != 6 || por.Rule != LevelWins || por.Undecided {
		t.Errorf("KC against POR = %+v", por)
	}
	if uta := limit(kc, "UTA"); uta.Gain != 6 || uta.Rule != LevelGoals || !uta.Undecided || uta.FewestGoals != 9 || uta.HeadToHead != 1 {
		t.Errorf("KC against UTA = %+v", uta)
	}
	if por := limit(row("UTA", 3), "POR"); por.Gain != 0 || por.Undecided {
		t.Errorf("UTA against POR = %+v", por)
	}
	la := row("LA", 1)
	if len(la.Rivals) != 1 || len(la.Assumed) != 2 || !la.Assumed[0].Past || !la.Assumed[1].Past {
		t.Errorf("LA after a draw = %+v", la)
	}
}

// rowsByPoints groups rows by the points the team's own results earn.
func rowsByPoints(t *testing.T, s seasonAt, a Answers, rows []AnswerRow) map[int][]AnswerRow {
	t.Helper()
	byID := gamesByID(s.games)
	out := map[int][]AnswerRow{}
	for _, row := range rows {
		points := 0
		for i, outcome := range row.Own[0] {
			if outcome == clinching.Draw {
				points++
			} else if (outcome == clinching.HomeWin) == (byID[a.GameIDs[i]].HomeTeamID == a.TeamID) {
				points += 3
			}
		}
		out[points] = append(out[points], row)
	}
	return out
}

func TestAnswersForKansasCityAtMatchday25(t *testing.T) {
	t.Parallel()
	s := loadSeasonAt(t, 26)
	kc := s.codes["KC"]
	a := s.answers(t, kc, nil)
	playoffs := rowsByPoints(t, s, a, a.Lines[2].Rows)
	for _, points := range []int{1, 2, 3, 4, 6} {
		if len(playoffs[points]) != 1 || playoffs[points][0].Answer.Kind != AnswerYes || len(playoffs[points][0].Answer.Assumed) != 0 {
			t.Errorf("playoffs with %d points = %+v, want an unconditional yes", points, playoffs[points])
		}
	}
	if playoffs[0][0].Answer.Kind == AnswerYes {
		t.Error("losing both clinches a playoff spot")
	}
	// Winning both while WAS beats neither KC nor CHI is third.
	for _, finish := range a.Finishes {
		if finish.Place != 3 {
			continue
		}
		rows := rowsByPoints(t, s, a, finish.Rows)
		if len(finish.Rows) != 1 || len(rows[6]) != 1 {
			t.Fatalf("third = %+v, want only winning both", finish.Rows)
		}
		rivals := rows[6][0].Answer.Rivals
		if len(rivals) != 1 || rivals[0].RivalID != s.codes["WAS"] || rivals[0].Ahead || rivals[0].Points != 1 || rivals[0].Tiebreak != nil || len(rivals[0].GameIDs) != 1 {
			t.Fatalf("third needs %+v, want WAS to take at most a point from CHI", rivals)
		}
	}
}

func TestAnswersWithAssumedResults(t *testing.T) {
	t.Parallel()
	s := loadSeasonAt(t, 26)
	byID := gamesByID(s.games)
	// Assuming the real matchday 26 results leaves their scores open, so
	// compare only the matches still listed and that the rules ran again.
	fixed := map[string]clinching.Outcome{}
	played := loadSeasonAt(t, 27)
	for _, i := range s.pending[0] {
		game := played.games[i]
		fixed[game.ID] = scoreOutcome(*game.HomeScore, *game.AwayScore)
	}
	a := s.answers(t, s.codes["NJY"], fixed)
	if len(a.GameIDs) != 1 || byID[a.GameIDs[0]].HomeTeamID != s.codes["NJY"] {
		t.Fatalf("remaining matches = %v", a.GameIDs)
	}
	kinds := []AnswerKind{}
	for _, row := range a.Lines[0].Rows {
		kinds = append(kinds, row.Answer.Kind)
	}
	if want := []AnswerKind{AnswerYes, AnswerYes, AnswerNeeds}; !reflect.DeepEqual(kinds, want) {
		t.Fatalf("Shield answers = %v, want %v", kinds, want)
	}
	for _, bad := range []map[string]clinching.Outcome{{"missing": clinching.Draw}, {a.GameIDs[0]: "sideways"}} {
		if _, err := (AnswerRequest{Teams: s.teams, Games: s.games, TargetTeamID: s.codes["NJY"], Achievements: seasonOutcomes, Fixed: bad}).Answer(context.Background()); err == nil {
			t.Errorf("assumed %v without an error", bad)
		}
	}
}

func TestAnswerChancesFollowOwnResults(t *testing.T) {
	t.Parallel()
	s := loadSeasonAt(t, 27)
	team, firstOpp, secondOpp := s.codes["NJY"], s.codes["KC"], s.codes["POR"]
	id := s.answers(t, team, nil).GameIDs[0]
	finish := func(place int, outcome clinching.Outcome, opponent string, share float64) FinishShare {
		return FinishShare{Place: place, OpponentID: opponent, Own: map[string]clinching.Outcome{id: outcome}, Share: share}
	}
	a, err := AnswerRequest{Teams: s.teams, Games: s.games, TargetTeamID: team, Achievements: seasonOutcomes, Places: exactPlaces, Record: testRecord, Finishes: []FinishShare{
		finish(1, clinching.HomeWin, firstOpp, .5), finish(1, clinching.AwayWin, secondOpp, .1), finish(2, clinching.AwayWin, firstOpp, .3),
	}}.Answer(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	shield := a.Lines[0]
	near := func(got *float64, want float64) bool { return got != nil && *got > want-1e-9 && *got < want+1e-9 }
	if !near(shield.Chance, .6/.9) || !near(shield.Rows[0].Chance, 1) || shield.Rows[1].Chance != nil || !near(shield.Rows[2].Chance, .25) {
		t.Fatalf("Shield chances = %+v", shield)
	}
	if got := a.Finishes[0].Opponents; len(got) != 2 || got[0].TeamID != firstOpp || got[0].Share < .83 {
		t.Fatalf("opponents = %+v", got)
	}
}

func scoreOutcome(h, a int) clinching.Outcome {
	if h > a {
		return clinching.HomeWin
	}
	if a > h {
		return clinching.AwayWin
	}
	return clinching.Draw
}
