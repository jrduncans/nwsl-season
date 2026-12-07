package app

import (
	"database/sql"
	"fmt"
	"math"
	"slices"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func TestExploreTrendBenchmarksWeightsDirectionTiesAndCoverage(t *testing.T) {
	zero, one, three := 0.0, 1.0, 3.0
	teams := []exploreTeamRecord{
		{ID: "a", Name: "Alpha", Matches: []exploreMatchRecord{
			{Values: [4]exploreTeamValues{{Actual: 4, Expected: &three}, {Actual: 0, Expected: &zero}, {}, {Actual: 3, Expected: &one}}},
		}},
		{ID: "b", Name: "Bravo", Matches: []exploreMatchRecord{
			{Values: [4]exploreTeamValues{{Actual: 1, Expected: &one}, {Actual: 2, Expected: &one}, {}, {Actual: 1, Expected: &zero}}},
			{Values: [4]exploreTeamValues{{Actual: 3}, {Actual: 0}, {}, {Actual: 3, Expected: &three}}},
		}},
	}
	mean := exploreTrendMeanFor(teams, 0, false)
	if mean.Value == nil || math.Abs(*mean.Value-8.0/3) > 1e-12 || mean.Count != 3 || mean.Total != 3 {
		t.Fatalf("match-weighted mean = %+v", mean)
	}
	expected := exploreTrendMeanFor(teams, 0, true)
	if expected.Value == nil || *expected.Value != 2 || expected.Count != 2 || expected.Total != 3 {
		t.Fatalf("available-xG mean = %+v", expected)
	}
	points := exploreTrendMeanFor(teams, 3, true)
	if points.Value == nil || math.Abs(*points.Value-4.0/3) > 1e-12 || points.Count != 3 {
		t.Fatalf("independent xPoints mean = %+v", points)
	}
	for _, measure := range []int{0, 1, 3} {
		holders := exploreTrendBestTeams(teams, measure, false, 2)
		if len(holders) != 1 || holders[0].ID != "a" {
			t.Fatalf("direction for metric %d: %+v", measure, holders)
		}
	}
	if holders := exploreTrendBestTeams(teams, 0, true, 2); holders != nil {
		t.Fatalf("partial xG cannot identify league best: %+v", holders)
	}
	if holders := exploreTrendBestTeams(teams, 3, true, 2); len(holders) != 1 || holders[0].ID != "b" {
		t.Fatalf("complete xPoints must remain usable: %+v", holders)
	}
	teams[1].Matches[0].Values[0].Actual = 5
	teams[1].Matches[1].Values[0].Actual = 3
	if holders := exploreTrendBestTeams(teams, 0, false, 2); len(holders) != 2 {
		t.Fatalf("tied holders = %+v", holders)
	}
	teams[1].Matches[1].Values[0].Actual += .00001
	if holders := exploreTrendBestTeams(teams, 0, false, 2); len(holders) != 1 || holders[0].ID != "b" {
		t.Fatalf("must compare before rounding: %+v", holders)
	}
	if holders := exploreTrendBestTeams(teams, 0, false, 3); holders != nil {
		t.Fatal("unplayed league team must withhold best")
	}
}

func exploreBenchmarkArchive(t *testing.T, year string, active bool) []cache.HistoricalSeason {
	t.Helper()
	lifecycle := cache.SourceScopeCompleted
	if active {
		lifecycle = cache.SourceScopeActive
	}
	archive := testArchive(t, map[string]archiveState{year: {Lifecycle: lifecycle}})
	data := &archive[0].Data
	data.Games = nil
	for i := range 10 {
		data.Teams = append(data.Teams, standings.Team{ID: fmt.Sprintf("team-%d", i), Name: fmt.Sprintf("Team %d", i)})
	}
	for i := range 10 {
		for j := i + 1; j < 10; j++ {
			data.Games = append(data.Games, cache.Game{ASAID: fmt.Sprintf("%d-%d", i, j), Season: year, Stage: "Regular Season", Status: fixtures.CompletedStatus,
				HomeTeamID: data.Teams[i].ID, AwayTeamID: data.Teams[j].ID, HomeScore: sql.NullInt64{Int64: int64(10 - i), Valid: true}, AwayScore: sql.NullInt64{Int64: 0, Valid: true}})
		}
	}
	return archive
}

// The home playoff average groups the season's hosts: the top two seeds in
// 2016–2019 and the top four from 2021.
func TestExploreTrendBenchmarksSeasonGroupsAndFallback(t *testing.T) {
	for year, homePlaces := range map[string]int{"2016": 2, "2021": 4, "2026": 4} {
		archive := exploreBenchmarkArchive(t, year, false)
		summaries, err := history.SummarizeScoring(archive)
		if err != nil {
			t.Fatal(err)
		}
		teams, err := exploreTeams(nil, summaries, archive, nil)
		if err != nil {
			t.Fatal(err)
		}
		season := teams.TeamSeasons[0]
		if len(season.Benchmarks) != 5 {
			t.Fatalf("benchmarks = %+v", season.Benchmarks)
		}
		league := season.Benchmarks[0]
		wantTop4, wantShield := "Home playoff average", "Shield winner"
		if season.Benchmarks[2].Label != wantTop4 || season.Benchmarks[3].Label != wantShield {
			t.Fatalf("comparison labels = %q / %q", season.Benchmarks[2].Label, season.Benchmarks[3].Label)
		}
		if *league.Means[0][0].Value != *league.Means[1][0].Value {
			t.Fatal("league scored and allowed must share the exact same benchmark")
		}
		for _, benchmark := range season.Benchmarks {
			count := map[string]int{"league": 10, "playoff": archive[0].Entry.PlayoffPlaces, "top-four": homePlaces, "shield": 1}[benchmark.Key]
			if benchmark.Key == "best" {
				continue
			}
			mean := benchmark.Means[0][0]
			if mean.Value == nil || len(mean.Names) != count || mean.Total != count*9 {
				t.Fatalf("%s %s: %+v", year, benchmark.Key, mean)
			}
			if benchmark.Key == "shield" && !slices.Equal(mean.Names, []string{"Team 0"}) {
				t.Fatalf("Shield favorite/winner = %+v", mean)
			}
		}
	}
}

func TestExploreTrendBenchmarksWithholdUnresolvedGroups(t *testing.T) {
	archive := exploreBenchmarkArchive(t, "2026", false)
	for i := range archive[0].Data.Games {
		archive[0].Data.Games[i].HomeScore.Int64 = 0
	}
	summaries, err := history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	teams, err := exploreTeams(nil, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	for _, benchmark := range teams.TeamSeasons[0].Benchmarks {
		if slices.Contains([]string{"playoff", "top-four", "shield"}, benchmark.Key) && (benchmark.Means[0][0].Value != nil || !strings.Contains(benchmark.Note, "tie")) {
			t.Fatalf("arbitrary standings order certified group: %+v", benchmark)
		}
	}
	// Historical rules are not inferred from the current season. Even a tie
	// resolved by 2026's goal-difference order cannot certify an older cut line.
	archive = exploreBenchmarkArchive(t, "2016", false)
	for i := range archive[0].Data.Games {
		game := &archive[0].Data.Games[i]
		if game.HomeTeamID == "team-3" && game.AwayTeamID == "team-4" {
			game.HomeScore.Int64, game.AwayScore.Int64 = 0, 0
		}
	}
	summaries, err = history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	teams, err = exploreTeams(nil, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	if teams.TeamSeasons[0].Benchmarks[1].Means[0][0].Value != nil {
		t.Fatal("historical points tie at playoff cut needs verified historical rules")
	}
}
