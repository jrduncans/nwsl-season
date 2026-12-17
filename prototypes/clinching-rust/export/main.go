// Command export is part of a throwaway prototype (see ../README.md). It runs
// today's Go matchday search at cutoffs of the 2026 season and writes the
// inputs and full answers for the Rust version to check itself against.
package main

import (
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"math/rand"
	"os"
	"runtime"
	"sync"
	"time"

	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

type source struct {
	Teams []struct {
		ID           string `json:"id"`
		Abbreviation string `json:"abbreviation"`
	} `json:"teams"`
	Games []struct {
		ID         string `json:"id"`
		Home       string `json:"home"`
		Away       string `json:"away"`
		HomeScore  *int   `json:"home_score"`
		AwayScore  *int   `json:"away_score"`
		Matchday   int    `json:"matchday"`
		KickoffUTC string `json:"kickoff_utc"`
	} `json:"games"`
}

// game: result is 0 home win, 1 draw, 2 away win, or -1; slate is the
// position in the matchday, or -1.
type game struct {
	Home   int `json:"home"`
	Away   int `json:"away"`
	Result int `json:"result"`
	Slate  int `json:"slate"`
}

// clause is one allowed-outcome mask per slate match: 1 home, 2 draw, 4 away.
type answer struct {
	Team              int     `json:"team"`
	TopK              int     `json:"top_k"`
	State             string  `json:"state"`
	Limited           bool    `json:"limited"`
	Certified         int     `json:"certified"`
	Unresolved        int     `json:"unresolved"`
	Clauses           [][]int `json:"clauses"`
	TracksElimination bool    `json:"tracks_elimination"`
	AlreadyEliminated bool    `json:"already_eliminated"`
	Elimination       [][]int `json:"elimination"`
}

type cutoff struct {
	Name    string    `json:"name"`
	Teams   []string  `json:"teams"`
	Games   []game    `json:"games"`
	TopKs   []int     `json:"top_ks"`
	Answers []answer  `json:"answers"`
	TeamMS  []float64 `json:"go_team_ms"`
}

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func main() {
	out := flag.String("out", "data.json", "output file")
	limit := flag.Duration("limit", 60*time.Second, "time limit per team")
	workers := flag.Int("workers", runtime.NumCPU()-2, "teams searched at once")
	first := flag.Int("first", 1, "first matchday cutoff")
	last := flag.Int("last", 26, "last matchday cutoff")
	shuffles := flag.Int("shuffles", 0, "seasons with shuffled scores, instead of the real one")
	flag.Parse()

	raw, err := os.ReadFile("testdata/season-2026.json")
	check(err)
	var season source
	check(json.Unmarshal(raw, &season))
	cutoffs := []cutoff{}
	for seed := range max(1, *shuffles) {
		if *shuffles > 0 {
			rng := rand.New(rand.NewSource(int64(seed))) // #nosec G404 -- a fixed seed makes each shuffled season repeatable.
			rng.Shuffle(len(season.Games), func(i, j int) {
				a, b := &season.Games[i], &season.Games[j]
				a.HomeScore, b.HomeScore = b.HomeScore, a.HomeScore
				a.AwayScore, b.AwayScore = b.AwayScore, a.AwayScore
			})
		}
		for matchday := *first; matchday <= *last; matchday++ {
			name := fmt.Sprintf("2026 after %d", matchday)
			if *shuffles > 0 {
				name = fmt.Sprintf("shuffle %d after %d", seed, matchday)
			}
			c := run(season, matchday, name, *limit, *workers)
			cutoffs = append(cutoffs, c)
			limited := 0
			total := 0.0
			for _, a := range c.Answers {
				if a.Limited {
					limited++
				}
			}
			for _, ms := range c.TeamMS {
				total += ms
			}
			fmt.Printf("%-22s go total %8.0f ms, %d answers cut short\n", c.Name, total, limited)
		}
	}
	encoded, err := json.Marshal(cutoffs)
	check(err)
	check(os.WriteFile(*out, encoded, 0o600))
}

func run(season source, matchday int, name string, limit time.Duration, workers int) cutoff {
	c := cutoff{Name: name}
	index := map[string]int{}
	teams := []standings.Team{}
	for i, team := range season.Teams {
		index[team.ID] = i
		teams = append(teams, standings.Team{ID: team.ID})
		c.Teams = append(c.Teams, team.Abbreviation)
	}
	games, scheduled, order := []standings.Game{}, []scenarios.ScheduledGame{}, []string{}
	for _, v := range season.Games {
		g := standings.Game{ID: v.ID, HomeTeamID: v.Home, AwayTeamID: v.Away, Status: fixtures.PreMatchStatus}
		if v.Matchday <= matchday {
			g.Status, g.HomeScore, g.AwayScore = standings.CompletedStatus, v.HomeScore, v.AwayScore
		} else {
			order = append(order, v.ID)
		}
		kickoff, err := fixtures.ParseKickoff(v.KickoffUTC)
		check(err)
		day := v.Matchday
		games = append(games, g)
		scheduled = append(scheduled, scenarios.ScheduledGame{ID: g.ID, Status: g.Status, HomeTeamID: g.HomeTeamID, AwayTeamID: g.AwayTeamID, HomeScore: g.HomeScore, AwayScore: g.AwayScore, KickoffUTC: kickoff, Matchday: &day})
	}
	slate, err := scenarios.DefineSlate(scheduled)
	check(err)
	position := map[string]int{}
	for i, id := range slate.FixtureIDs {
		position[id] = i
	}
	for _, g := range games {
		v := game{Home: index[g.HomeTeamID], Away: index[g.AwayTeamID], Result: -1, Slate: -1}
		if g.Status == standings.CompletedStatus {
			switch {
			case *g.HomeScore > *g.AwayScore:
				v.Result = 0
			case *g.HomeScore == *g.AwayScore:
				v.Result = 1
			default:
				v.Result = 2
			}
		} else if at, ok := position[g.ID]; ok {
			v.Slate = at
		}
		c.Games = append(c.Games, v)
	}
	rules, ok := competition.ForSeason("2026", "Regular Season")
	if !ok {
		panic("no 2026 rules")
	}
	for _, a := range rules.Achievements {
		c.TopKs = append(c.TopKs, a.TopK)
	}

	masks := func(clauses []scenarios.Clause) [][]int {
		out := [][]int{}
		for _, clause := range clauses {
			row := make([]int, len(slate.FixtureIDs))
			for i := range row {
				row[i] = 7
			}
			for _, condition := range clause.Conditions {
				mask := 0
				for _, outcome := range condition.AllowedOutcomes {
					mask |= map[clinching.Outcome]int{clinching.HomeWin: 1, clinching.Draw: 2, clinching.AwayWin: 4}[outcome]
				}
				row[position[condition.GameID]] = mask
			}
			out = append(out, row)
		}
		return out
	}
	perTeam := make([][]answer, len(teams))
	c.TeamMS = make([]float64, len(teams))
	slots := make(chan struct{}, workers)
	var group sync.WaitGroup
	for i, team := range teams {
		group.Go(func() {
			slots <- struct{}{}
			defer func() { <-slots }()
			evaluator, err := clinching.NewEvaluator(teams, games, order)
			check(err)
			ctx, cancel := context.WithTimeout(context.Background(), limit)
			defer cancel()
			started := time.Now()
			baselines := map[competition.AchievementID]clinching.AchievementResult{}
			for _, a := range rules.Achievements {
				baselines[a.ID], err = evaluator.EvaluateStatus(context.Background(), team.ID, a, nil)
				check(err)
			}
			results, err := scenarios.GenerateBatch(ctx, scenarios.BatchRequest{Evaluator: evaluator, Teams: teams, Games: games, Slate: slate, TargetTeamID: team.ID, Achievements: rules.Achievements, Baselines: baselines})
			check(err)
			c.TeamMS[i] = float64(time.Since(started).Microseconds()) / 1000
			for _, a := range rules.Achievements {
				r := results[a.ID]
				perTeam[i] = append(perTeam[i], answer{Team: i, TopK: a.TopK, State: string(r.State), Limited: r.BudgetLimited(), Certified: r.CertifiedAssignments, Unresolved: r.UnresolvedAssignments, Clauses: masks(r.Clauses), TracksElimination: a.ID == competition.AchievementPlayoffs, AlreadyEliminated: r.AlreadyEliminated, Elimination: masks(r.EliminationClauses)})
			}
		})
	}
	group.Wait()
	for _, answers := range perTeam {
		c.Answers = append(c.Answers, answers...)
	}
	return c
}
