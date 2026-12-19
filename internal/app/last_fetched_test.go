package app

import (
	"context"
	"net/http"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

func TestLastFetchedListsSyncedStages(t *testing.T) {
	store := stageStore{{"2026", "Regular Season"}: testSeasonData()}
	for _, purged := range []bool{true, false} {
		handler := NewHandlerWithOptions(store, Options{CurrentSeason: "2026", Location: time.UTC, EdgeCachePurge: purged})
		response := get(t, handler, lastFetchedPath)
		if response.Code != http.StatusOK {
			t.Fatalf("status = %d: %s", response.Code, response.Body.String())
		}
		if got, want := response.Body.String(), `{"2026/regular-season":"2026-07-09T20:00:00Z"}`; got != want {
			t.Errorf("body = %s, want %s", got, want)
		}
		// A sync that changes nothing doesn't purge the edge, so even with
		// purging the file expires quickly.
		if got := response.Header().Get(edgeCacheControlHeader); got != edgeCacheLastFetched {
			t.Errorf("%s = %q, want %q", edgeCacheControlHeader, got, edgeCacheLastFetched)
		}
	}
}

func TestLastFetchedReadFailureIsNotCached(t *testing.T) {
	handler := NewHandlerWithOptions(failingSeasonStore{}, Options{CurrentSeason: "2026", Location: time.UTC, EdgeCachePurge: true})
	response := get(t, handler, lastFetchedPath)
	if response.Code != http.StatusInternalServerError {
		t.Fatalf("status = %d, want %d", response.Code, http.StatusInternalServerError)
	}
	if got := response.Header().Get("Cache-Control"); got != cacheControlNoStore {
		t.Errorf("Cache-Control = %q, want %q", got, cacheControlNoStore)
	}
}

// failingSeasonStore can't read any season.
type failingSeasonStore struct{ stageStore }

func (failingSeasonStore) Season(context.Context, string, string) (cache.SeasonData, error) {
	return cache.SeasonData{}, errTransientLoad
}
