package app

import (
	"context"
	"slices"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

var answerTeams = map[string]string{"k": "KC", "w": "WAS", "c": "CHI", "l": "LA"}

func answerGames() map[string]cache.Game {
	return map[string]cache.Game{
		"kw": {ASAID: "kw", HomeTeamID: "k", AwayTeamID: "w", KickoffUTC: "2026-10-24 23:00:00 UTC"},
		"lk": {ASAID: "lk", HomeTeamID: "l", AwayTeamID: "k", KickoffUTC: "2026-11-01 22:00:00 UTC"},
		"wc": {ASAID: "wc", HomeTeamID: "w", AwayTeamID: "c", KickoffUTC: "2026-11-01 22:00:00 UTC"},
		"cl": {ASAID: "cl", HomeTeamID: "c", AwayTeamID: "l", KickoffUTC: "2026-10-24 22:00:00 UTC"},
	}
}

func TestClinchingRivalLimitSentences(t *testing.T) {
	t.Parallel()
	tie := func(gain, own, rival int) *scenarios.Tiebreak {
		return &scenarios.Tiebreak{Gain: gain, Single: true, Own: own, Rival: rival}
	}
	shared := func(gain, own, rival int) *scenarios.Tiebreak {
		return &scenarios.Tiebreak{Gain: gain, Single: true, Shared: true, Own: own, Rival: rival}
	}
	many := func(gain int) *scenarios.Tiebreak { return &scenarios.Tiebreak{Gain: gain} }
	goals := func(lead int) *scenarios.Tiebreak {
		return &scenarios.Tiebreak{GoalsOnly: true, Single: true, TeamGoals: 40 + lead, RivalGoals: 40}
	}
	one, two := []string{"wc"}, []string{"wc", "cl"}
	for _, test := range []struct {
		limit scenarios.RivalLimit
		want  string
	}{
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 0}, "WAS loses vs CHI"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 1}, "WAS draws or loses vs CHI"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 1, Ahead: true}, "WAS wins or draws vs CHI"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Ahead: true}, "WAS wins vs CHI"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 0, Tiebreak: tie(-7, 1, -1)}, "WAS loses vs CHI, and its margin and KC’s add up to 7 or more"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Tiebreak: tie(6, -1, 1)}, "If WAS wins vs CHI, its margin and KC’s add up to 6 or less"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Tiebreak: tie(2, -1, 1)}, "If WAS wins vs CHI, both matches are decided by one goal"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Tiebreak: tie(4, 0, 1)}, "If WAS wins vs CHI, it wins by 4 or less"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Tiebreak: tie(0, 1, 1)}, "If WAS wins vs CHI, KC wins by at least as much as WAS"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Tiebreak: tie(-1, 1, 1)}, "If WAS wins vs CHI, KC wins by more than WAS"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Tiebreak: tie(-3, 1, 1)}, "If WAS wins vs CHI, KC wins by at least 3 more goals than WAS"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 3, Tiebreak: tie(2, 1, 1)}, "If WAS wins vs CHI, it wins by at most 2 goals more than KC"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 1, Tiebreak: tie(-2, 1, 0)}, "WAS loses vs CHI, or draws but KC wins by 2 or more"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 1, Tiebreak: tie(3, -1, 0)}, "WAS loses vs CHI, or draws but KC loses by 3 or less"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 1, Ahead: true, Tiebreak: tie(3, -1, 0)}, "WAS wins vs CHI, or draws and KC loses by 4 or more"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 0, Ahead: true, Tiebreak: tie(-3, 0, -1)}, "If WAS loses vs CHI, it loses by 2 or less"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 0, Tiebreak: tie(1, -1, -1)}, "WAS loses vs CHI, and KC loses by at most 1 goal more than WAS"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 1, Tiebreak: goals(2)}, "WAS loses vs CHI, or draws but doesn’t outscore KC by 2 or more"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: one, Points: 1, Tiebreak: goals(-1)}, "WAS loses vs CHI, or draws but KC outscores WAS by 2 or more"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: []string{}, Points: 0, Tiebreak: shared(7, -1, 1)}, "KC loses by 3 or less"},
		{scenarios.RivalLimit{RivalID: "w", GameIDs: []string{}, Points: 0, Tiebreak: shared(-7, 1, -1)}, "KC wins by 4 or more"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 0}, "CHI loses both matches (vs LA, at WAS)"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 1}, "CHI earns at most 1 point (vs LA, at WAS)"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 4}, "CHI doesn’t win both matches (vs LA, at WAS)"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 4, Tiebreak: many(5)}, "CHI earns at most 3 points (vs LA, at WAS), or earns 4 but gains 5 or less on KC in goal difference"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 1, Tiebreak: many(5)}, "CHI loses both matches (vs LA, at WAS), or earns 1 but gains 5 or less on KC in goal difference"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 6, Tiebreak: many(6)}, "CHI doesn’t win both (vs LA, at WAS), or does but gains 6 or less on KC in goal difference"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 0, Tiebreak: many(1)}, "CHI loses both (vs LA, at WAS), and gains 1 or less on KC in goal difference"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 6, Tiebreak: many(-3)}, "CHI doesn’t win both (vs LA, at WAS), or does but KC gains 3 or more on CHI in goal difference"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 4, Ahead: true, Tiebreak: many(5)}, "CHI wins both matches (vs LA, at WAS), or earns 4 and gains 6 or more on KC in goal difference"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 6, Ahead: true, Tiebreak: many(-1)}, "CHI wins both (vs LA, at WAS), and KC gains nothing on CHI in goal difference"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 4, Ahead: true}, "CHI earns at least 4 points (vs LA, at WAS)"},
		{scenarios.RivalLimit{RivalID: "c", GameIDs: two, Points: 6, Ahead: true}, "CHI wins both matches (vs LA, at WAS)"},
	} {
		if got := partsText(rivalLimitParts(test.limit, "k", answerTeams, answerGames())); got != test.want {
			t.Errorf("limit %+v\n got %q\nwant %q", test.limit, got, test.want)
		}
	}
}

func TestClinchingAnswerRowSentences(t *testing.T) {
	t.Parallel()
	home, draw, away := clinching.HomeWin, clinching.Draw, clinching.AwayWin
	answers := scenarios.Answers{TeamID: "k", GameIDs: []string{"kw", "lk"}}
	limits := []scenarios.RivalLimit{
		{RivalID: "w", GameIDs: []string{"wc"}, Points: 1},
		{RivalID: "c", GameIDs: []string{"wc"}, Points: 1},
		{RivalID: "l", GameIDs: []string{"cl"}, Points: 0},
	}
	chance := .2
	row := func(answer scenarios.Answer, own ...[]clinching.Outcome) scenarios.AnswerRow {
		return scenarios.AnswerRow{Own: own, Answer: answer, Chance: &chance}
	}
	needs := func(need int, rivals ...scenarios.RivalLimit) scenarios.Answer {
		return scenarios.Answer{Kind: scenarios.AnswerNeeds, Need: need, Rivals: rivals}
	}
	for _, test := range []struct {
		row         scenarios.AnswerRow
		words       clinchingAnswerWords
		own, result string
		needs       []string
	}{
		{row(scenarios.Answer{Kind: scenarios.AnswerYes}, []clinching.Outcome{home, away}), clinchWords, "Win both (vs WAS, at LA)", "Clinches", nil},
		{row(scenarios.Answer{Kind: scenarios.AnswerNo}, []clinching.Outcome{home, draw}, []clinching.Outcome{draw, away}), clinchWords, "Win one, draw one (vs WAS, at LA)", "Misses out", nil},
		{row(scenarios.Answer{Kind: scenarios.AnswerNo}, []clinching.Outcome{home, home}), finishWords(4), "Win vs WAS, lose at LA", "Can’t finish 4th", nil},
		{row(scenarios.Answer{Kind: scenarios.AnswerMany, Matter: 5}, []clinching.Outcome{draw, draw}), clinchWords, "Draw both (vs WAS, at LA)", "20% chance; depends on results for 5 teams", nil},
		{row(needs(1, limits[2]), []clinching.Outcome{home, away}), finishWords(3), "Win both (vs WAS, at LA)", "Finishes 3rd if", []string{"LA loses at CHI"}},
		{row(needs(3, limits...), []clinching.Outcome{home, away}), clinchWords, "Win both (vs WAS, at LA)", "Clinches if all of", []string{"WAS draws or loses vs CHI", "CHI draws or loses at WAS", "LA loses at CHI"}},
		{row(needs(1, limits...), []clinching.Outcome{home, away}), clinchWords, "Win both (vs WAS, at LA)", "Clinches if any of", []string{"WAS draws or loses vs CHI", "CHI draws or loses at WAS", "LA loses at CHI"}},
		{row(needs(2, limits...), []clinching.Outcome{home, away}), clinchWords, "Win both (vs WAS, at LA)", "Clinches if at least 2 of", []string{"WAS draws or loses vs CHI", "CHI draws or loses at WAS", "LA loses at CHI"}},
		// Two limits on one match are one result.
		{row(needs(2, limits[:2]...), []clinching.Outcome{home, away}), clinchWords, "Win both (vs WAS, at LA)", "Clinches if", []string{"WAS draws vs CHI"}},
	} {
		view := clinchingAnswerRow(answers, test.row, test.words, answerTeams, answerGames())
		got := []string{}
		for _, condition := range view.Needs {
			need := condition.Parts
			got = append(got, partsText(need))
		}
		if partsText(view.Own) != test.own || view.Result != test.result || !slices.Equal(got, test.needs) {
			t.Errorf("got %q: %q %q\nwant %q: %q %q", partsText(view.Own), view.Result, got, test.own, test.result, test.needs)
		}
	}
	last := scenarios.Answers{TeamID: "k", GameIDs: []string{"lk"}}
	rows := mergedMatchRows(last, []scenarios.AnswerRow{row(scenarios.Answer{Kind: scenarios.AnswerYes}, []clinching.Outcome{away}), row(scenarios.Answer{Kind: scenarios.AnswerYes}, []clinching.Outcome{draw}), row(scenarios.Answer{Kind: scenarios.AnswerNo}, []clinching.Outcome{home})})
	if len(rows) != 2 || partsText(ownResultParts(last, rows[0].Own, answerTeams, answerGames())) != "Win or draw (at LA)" && partsText(ownResultParts(last, rows[0].Own, answerTeams, answerGames())) != "Win or draw at LA" {
		t.Errorf("merged rows = %+v", rows)
	}
}

// TestClinchingMarginSentencesFor2026 reads the hard rows for a home playoff
// game from the real season, with the record before it.
func TestClinchingMarginSentencesFor2026(t *testing.T) {
	t.Parallel()
	rules, ok := competition.ClinchingRules("2026", "Regular Season")
	if !ok {
		t.Fatal("2026 has no clinching rules")
	}
	for _, test := range []struct {
		matchday       int
		team, own      string
		needs          []string
		summary, lines string
	}{
		{27, "KC", "Lose at LOU", []string{"LA loses vs BOS", "If POR wins at HOU, its margin and KC’s add up to 6 or less", "If UTA wins at NJY, its margin and KC’s add up to 6 or less"},
			"Exception: UTA scores 9 or more",
			"KC leads UTA by 6 on goal difference. If they finish level, goals scored decides (KC leads UTA by 8 now). If that’s level too, KC wins on head-to-head."},
		{27, "LA", "Draw vs BOS", []string{"KC loses at LOU"}, "Exception: POR or UTA wins by 12 or more",
			"LA leads UTA by 12 on goal difference. If they finish level, UTA has more wins."},
		{27, "UTA", "Win at NJY", []string{"KC loses at LOU, and its margin and UTA’s add up to 7 or more", "LA loses vs BOS", "If POR wins at HOU, UTA wins by at least as much as POR"},
			"Exceptions: UTA scores 9 or more; or LA draws and UTA wins by 12 or more",
			"UTA and POR are level on goal difference. If they finish level, UTA has more wins."},
		{27, "POR", "Win at HOU", []string{"KC loses at LOU, and its margin and POR’s add up to 7 or more", "LA loses vs BOS", "If UTA wins at NJY, POR wins by more than UTA"},
			"Exception: LA draws and POR wins by 12 or more",
			"KC leads POR by 6 on goal difference. If they finish level, KC has more wins."},
		{26, "KC", "Win one, lose one (vs WAS, at LOU)", []string{"LA earns at most 3 points (vs BAY, vs BOS)", "UTA earns at most 3 points (vs SEA, at NJY), or earns 4 but gains 5 or less on KC in goal difference", "POR doesn’t win both (vs NC, at HOU), or does but gains 6 or less on KC in goal difference"},
			"Exceptions: goal-difference tiebreaks with UTA or LA",
			"Exception: LA earns 4 points and KC gains 5 or more on LA in goal difference. LA leads KC by 5 on goal difference. If they finish level, KC has more wins."},
	} {
		data := clinchingSeasonStore(t, test.matchday).season
		labels, games, id := map[string]string{}, map[string]cache.Game{}, ""
		for _, team := range data.Teams {
			labels[team.ID] = team.Abbreviation
			if team.Abbreviation == test.team {
				id = team.ID
			}
		}
		for _, game := range data.Games {
			games[game.ASAID] = game
		}
		answers, err := clinchingAnswerRequest(data.Teams, standingsGames(data.Games), rules, id, nil, simulation.Result{}, scenarios.ScoreRecord{Margin: 6, Goals: 7}).Answer(context.Background())
		if err != nil {
			t.Fatal(err)
		}
		rows := tonedAnswerRows(answers, mergedMatchRows(answers, answers.Lines[1].Rows), clinchWords, labels, games)
		i := slices.IndexFunc(rows, func(row clinchingTonedRow) bool { return partsText(row.Own) == test.own })
		if i < 0 || rows[i].Details == nil {
			t.Fatalf("%s has no row with details for %q", test.team, test.own)
		}
		needs, lines := []string{}, []string{}
		for _, condition := range rows[i].Needs {
			need := condition.Parts
			needs = append(needs, partsText(need))
		}
		for _, line := range rows[i].Details.Lines {
			lines = append(lines, partsText(line))
		}
		if !slices.Equal(needs, test.needs) || partsText(rows[i].Details.Summary) != test.summary || !slices.Contains(lines, test.lines) {
			t.Errorf("%s %s\n got %q %q %q\nwant %q %q %q", test.team, test.own, needs, partsText(rows[i].Details.Summary), lines, test.needs, test.summary, test.lines)
		}
	}
}

func TestClinchingAnswerRequestUsesForecast(t *testing.T) {
	t.Parallel()
	rules, ok := competition.ClinchingRules("2026", "Regular Season")
	if !ok {
		t.Fatal("2026 has no clinching rules")
	}
	odds := simulation.Result{
		Seedings: map[string][]simulation.SeedingCount{"k": {{Seed: 4, OpponentID: "l", Own: map[string]simulation.Outcome{"kw": simulation.AwayWin}, Probability: .25}}},
	}
	request := clinchingAnswerRequest([]standings.Team{{ID: "k"}}, nil, rules, "k", map[string]simulation.Outcome{"lk": simulation.Draw}, odds, scenarios.ScoreRecord{Margin: 6, Goals: 7})
	if request.Places != 8 || request.Fixed["lk"] != clinching.Draw || request.Record.Goals != 7 {
		t.Fatalf("request = %+v", request)
	}
	if len(request.Finishes) != 1 || request.Finishes[0].Place != 4 || request.Finishes[0].Own["kw"] != clinching.AwayWin || request.Finishes[0].Share != .25 {
		t.Fatalf("finishes = %+v", request.Finishes)
	}
	if _, err := request.Answer(context.Background()); err == nil {
		t.Fatal("assumed a match that isn’t in the season")
	}
}
