package server

import (
	"context"
	"errors"
	"log/slog"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/app"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/syncer"
)

func TestForecastInputsChanged(t *testing.T) {
	tests := []struct {
		name string
		run  cache.SyncRun
		want bool
	}{
		{name: "unchanged", run: cache.SyncRun{}, want: false},
		{name: "team inserted", run: cache.SyncRun{TeamsInserted: 1}, want: true},
		{name: "team updated", run: cache.SyncRun{TeamsUpdated: 1}, want: true},
		{name: "game inserted", run: cache.SyncRun{GamesInserted: 1}, want: true},
		{name: "game updated", run: cache.SyncRun{GamesUpdated: 1}, want: true},
		{name: "game deleted", run: cache.SyncRun{GamesDeleted: 1}, want: true},
		{name: "xg inserted", run: cache.SyncRun{XGRun: &cache.XGSyncRun{RowsInserted: 1}}, want: true},
		{name: "xg updated", run: cache.SyncRun{XGRun: &cache.XGSyncRun{RowsUpdated: 1}}, want: true},
		{name: "xg unchanged", run: cache.SyncRun{XGRun: &cache.XGSyncRun{RowsUnchanged: 1}}, want: false},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			if got := forecastInputsChanged(test.run); got != test.want {
				t.Errorf("forecastInputsChanged(%+v) = %t, want %t", test.run, got, test.want)
			}
		})
	}
}

func TestForecastWarmingRunnerUsesCurrentPlayoffsAndThreeRegularSeasons(t *testing.T) {
	runner := forecastWarmingRunner{currentSeason: "2026", currentStage: "Regular Season"}
	for _, test := range []struct {
		season, stage string
		want          bool
	}{
		{"2026", "Regular Season", true},
		{"2026", "Playoffs", true},
		{"2026", "Challenge Cup Final", false},
		{"2025", "Regular Season", true},
		{"2024", "Regular Season", true},
		{"2023", "Regular Season", false},
		{"2025", "Playoffs", false},
	} {
		if got := runner.forecastInputsForScope(test.season, test.stage); got != test.want {
			t.Errorf("forecastInputsForScope(%q, %q) = %t, want %t", test.season, test.stage, got, test.want)
		}
	}
}

type fakeSyncService struct {
	run    cache.SyncRun
	result syncer.OperationResult
}

func (s fakeSyncService) Execute(context.Context, syncer.Operation) (syncer.OperationResult, error) {
	return s.result, nil
}

func (s fakeSyncService) Run(context.Context, syncer.RunOptions) (cache.SyncRun, error) {
	return s.run, nil
}

func (s fakeSyncService) Recalculate(context.Context, syncer.RecalculateOptions) (cache.SyncRun, error) {
	return s.run, nil
}

// archiveCountingStore counts archive reads; its season reads fail, so
// forecast warming does nothing.
type archiveCountingStore struct{ archiveReads atomic.Int32 }

func (s *archiveCountingStore) HistoricalRegularSeasons(context.Context) ([]cache.HistoricalSeason, error) {
	s.archiveReads.Add(1)
	return nil, nil
}

func (*archiveCountingStore) Season(context.Context, string, string) (cache.SeasonData, error) {
	return cache.SeasonData{}, errors.New("no season")
}

func (*archiveCountingStore) Status(context.Context, string, string) (cache.Status, error) {
	return cache.Status{}, errors.New("no status")
}

// Both runner paths refresh the archive caches whenever stored rows changed,
// including changes no forecast input reflects, and only then.
func TestForecastWarmingRunnerRefreshesArchiveOnStoredRowChanges(t *testing.T) {
	deleted := &cache.SourceRefreshAudit{RowsDeleted: 1}
	for _, test := range []struct {
		name   string
		run    cache.SyncRun
		result syncer.OperationResult
		want   int32
	}{
		{name: "nothing changed", want: 0},
		{name: "run stored rows only", run: cache.SyncRun{StoredRowsChanged: true}, want: 1},
		{name: "run forecast inputs", run: cache.SyncRun{GamesInserted: 1}, want: 1},
		{name: "execute stored rows only", result: syncer.OperationResult{TeamAudit: deleted}, want: 1},
	} {
		t.Run(test.name, func(t *testing.T) {
			store := &archiveCountingStore{}
			runner := forecastWarmingRunner{
				service:     fakeSyncService{run: test.run, result: test.result},
				application: app.NewApplication(store, app.Options{CurrentSeason: "2026", Stage: "Regular Season", ForecastIterations: 1}),
				logger:      slog.New(slog.DiscardHandler), currentSeason: "2026", currentStage: "Regular Season",
			}
			if strings.HasPrefix(test.name, "execute") {
				if _, err := runner.Execute(context.Background(), syncer.Operation{Season: "2026", Stage: "Regular Season"}); err != nil {
					t.Fatal(err)
				}
			} else if _, err := runner.Run(context.Background(), syncer.RunOptions{Season: "2026", Stage: "Regular Season"}); err != nil {
				t.Fatal(err)
			}
			if got := store.archiveReads.Load(); got != test.want {
				t.Fatalf("archive reads = %d, want %d", got, test.want)
			}
		})
	}
}
