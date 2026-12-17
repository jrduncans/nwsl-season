package app

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
)

func TestScoreRecordRequiresCompleteHistory(t *testing.T) {
	season := cache.HistoricalSeason{Entry: competition.Entry{Season: "2024", Stage: "Regular Season", Inventory: &competition.InventoryExpectation{Teams: 2, GamesPerTeam: 1, Games: 1}}, Readiness: &cache.SeasonReadinessSnapshot{Completeness: cache.InventoryCompletenessComplete, Scope: cache.SourceScope{Lifecycle: cache.SourceScopeCompleted}}, Data: cache.SeasonData{Games: []cache.Game{{HomeTeamID: "a", AwayTeamID: "b", Status: "FullTime", HomeScore: sql.NullInt64{Int64: 6, Valid: true}, AwayScore: sql.NullInt64{Int64: 0, Valid: true}, KickoffUTC: "2024-10-01 19:00:00 UTC"}}}}
	history := marginHistoryBefore(marginSeasons([]cache.HistoricalSeason{season}), "2026")
	if history.Maximum != 6 || history.Goals != 6 || history.Scope != "NWSL regular seasons 2024" || history.Cutoff != "2024-10-01" {
		t.Fatalf("history: %+v", history)
	}
	for _, modify := range []func(*cache.HistoricalSeason){
		func(s *cache.HistoricalSeason) { s.Readiness = nil },
		func(s *cache.HistoricalSeason) { s.Readiness.Completeness = cache.InventoryCompletenessIncomplete },
		func(s *cache.HistoricalSeason) { s.Readiness.Scope.Lifecycle = cache.SourceScopeActive },
		func(s *cache.HistoricalSeason) { s.Data.Games[0].HomeScore.Valid = false },
	} {
		sample := season
		readiness := *season.Readiness
		sample.Readiness = &readiness
		sample.Data.Games = append([]cache.Game(nil), season.Data.Games...)
		modify(&sample)
		if got := marginHistoryBefore(marginSeasons([]cache.HistoricalSeason{sample}), "2026"); got.Scope != "" {
			t.Fatalf("partial history accepted: %+v", got)
		}
	}
}

func TestScenarioHistoryReadsArchiveOncePerRefresh(t *testing.T) {
	store := &archiveHTTPStore{}
	app := &application{store: store}
	ctx := context.Background()

	app.scenarioHistory(ctx, "2026")
	app.scenarioHistory(ctx, "2025")
	app.scenarioHistory(ctx, "2026")
	if store.archiveCalls != 1 {
		t.Fatalf("archive reads = %d, want 1 shared by every season", store.archiveCalls)
	}
	if err := app.rebuildArchiveCaches(ctx); err != nil || store.archiveCalls != 2 {
		t.Fatalf("refresh = %v after %d reads, want one more read", err, store.archiveCalls)
	}

	store.err = errors.New("boom")
	if err := app.rebuildArchiveCaches(ctx); err == nil {
		t.Fatal("failed refresh returned nil")
	}
	if _, _, loaded := app.historyCache.get(); !loaded {
		t.Fatal("failed refresh discarded the previous summary")
	}
}

func TestScenarioHistoryRetriesAfterFailedFirstLoad(t *testing.T) {
	store := &archiveHTTPStore{err: errors.New("boom")}
	app := &application{store: store}
	ctx := context.Background()

	if got := app.scenarioHistory(ctx, "2026"); got.Scope != "" {
		t.Fatalf("history = %+v, want none after a failed read", got)
	}
	app.scenarioHistory(ctx, "2026")
	if store.archiveCalls != 2 {
		t.Fatalf("archive reads = %d, want a failed load retried, not cached", store.archiveCalls)
	}
}

func TestHistoricalMarginIncludesReconciledAwardScores(t *testing.T) {
	entry, _ := competition.Lookup("2021", "Regular Season")
	awards := competition.HistoricalOutcomeOverrides()["2021"].Awards
	// A small balanced inventory isolates the awarded score from played scores.
	entry.Inventory = &competition.InventoryExpectation{Teams: 4, GamesPerTeam: 3, Games: 6}
	reign, portland, spirit := awards[0].Winner, awards[1].Winner, awards[0].Loser
	games := []cache.Game{}
	for _, pair := range [][2]string{{reign, portland}, {reign, "other"}, {portland, "other"}, {spirit, "other"}} {
		games = append(games, cache.Game{HomeTeamID: pair[0], AwayTeamID: pair[1], Status: "FullTime", HomeScore: sql.NullInt64{Valid: true}, AwayScore: sql.NullInt64{Valid: true}, KickoffUTC: "2021-10-31 19:00:00 UTC"})
	}
	season := cache.HistoricalSeason{Entry: entry, Readiness: &cache.SeasonReadinessSnapshot{Completeness: cache.InventoryCompletenessComplete, Scope: cache.SourceScope{Lifecycle: cache.SourceScopeCompleted}}, Data: cache.SeasonData{Games: games}}
	for supplied := 0; supplied <= 2; supplied++ {
		h := marginHistoryBefore(marginSeasons([]cache.HistoricalSeason{season}), "2026")
		if h.Maximum != 3 || h.Scope != "NWSL regular seasons 2021" || h.Cutoff != "2021-10-31" {
			t.Fatalf("%d supplied: %+v", supplied, h)
		}
		if supplied < 2 {
			award := awards[supplied]
			game := cache.Game{HomeTeamID: award.Winner, AwayTeamID: award.Loser, Status: "FullTime", HomeScore: sql.NullInt64{Int64: 3, Valid: true}, AwayScore: sql.NullInt64{Valid: true}, KickoffUTC: "2021-09-12 19:00:00 UTC"}
			season.Data.Games = append(season.Data.Games, game)
		}
	}
	if h := marginHistoryBefore(marginSeasons([]cache.HistoricalSeason{season}), "2021"); h.Scope != "" {
		t.Fatal("comparison includes same season")
	}
}

func TestHistoricalMarginsVerifySharedCachedArchiveCompleteness(t *testing.T) {
	ctx := context.Background()
	db, err := cache.Open(ctx, t.TempDir()+"/cache.sqlite")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = db.Close() })
	apptest.Seed(t, db, apptest.ScenarioThresholds)
	archive, err := db.HistoricalRegularSeasons(ctx)
	if err != nil {
		t.Fatal(err)
	}
	history := marginHistoryBefore(marginSeasons(archive), "2026")
	want := "NWSL regular seasons 2016, 2017, 2018, 2019, 2021, 2022, 2023, 2024, 2025"
	if history.Scope != want || history.Maximum < 3 {
		t.Fatalf("history = %+v", history)
	}
	for i := range archive {
		if archive[i].Entry.Season != "2021" {
			continue
		}
		if archive[i].Readiness.Completeness != cache.InventoryCompletenessComplete || len(archive[i].Data.Games) != 118 {
			t.Fatal("source readiness or cached counts changed")
		}
		// Known awards cannot explain an additional missing ordinary match.
		archive[i].Data.Games = archive[i].Data.Games[1:]
	}
	if got := marginHistoryBefore(marginSeasons(archive), "2026"); strings.Contains(got.Scope, "2021") {
		t.Fatalf("missing fixture accepted: %+v", got)
	}
}

func TestHistoricalMarginInventoryRejectsBalancedPartialSeason(t *testing.T) {
	// Matching per-team counts is insufficient when the entire archive is short.
	season := cache.HistoricalSeason{Entry: competition.Entry{Season: "2024", Stage: "Regular Season"}}
	for i := range 14 {
		season.Data.Games = append(season.Data.Games, cache.Game{HomeTeamID: string(rune('a' + i)), AwayTeamID: string(rune('a' + (i+1)%14))})
	}
	if _, complete := historicalMarginInventory(season); complete {
		t.Fatal("balanced but partial inventory accepted")
	}
	season.Entry.Season = "2099"
	if _, complete := historicalMarginInventory(season); complete {
		t.Fatal("unknown historical inventory accepted")
	}
}
