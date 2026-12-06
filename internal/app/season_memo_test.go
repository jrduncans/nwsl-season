package app

import (
	"context"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// revisionedStore is a recording store that reports a page revision the test
// moves, as a sync would.
type revisionedStore struct {
	recordingStore
	page atomic.Value
}

func (s *revisionedStore) Season(ctx context.Context, season, stage string) (cache.SeasonData, error) {
	s.seasonReads++
	return s.fakeStore.Season(ctx, season, stage)
}

func (s *revisionedStore) Revisions(context.Context) (cache.Revisions, error) {
	return cache.Revisions{Page: s.page.Load().(string)}, nil
}

func TestMatchPageLoadsTheSeasonOncePerRevision(t *testing.T) {
	store := &revisionedStore{season: testSeasonData()}
	store.page.Store("a1")
	application := NewHandlerWithOptions(store, Options{Rules: testRules(30), Location: time.UTC})
	get := func(path string) {
		t.Helper()
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s status = %d: %s", path, response.Code, response.Body.String())
		}
	}

	get("/seasons/2026/regular-season/matches/future-1")
	if store.seasonReads != 1 {
		t.Fatalf("season reads = %d, want 1 for a match page", store.seasonReads)
	}
	// Another page of the same season at the same revision reads nothing.
	get("/seasons/2026/regular-season/matches/future-2")
	get("/seasons/2026/regular-season/fixtures")
	if store.seasonReads != 1 {
		t.Fatalf("season reads = %d, want 1 until the revision changes", store.seasonReads)
	}

	store.page.Store("a2")
	application.(*Application).NoteCacheWrite()
	get("/seasons/2026/regular-season/matches/future-1")
	if store.seasonReads != 2 {
		t.Fatalf("season reads = %d, want 2 after the revision moved", store.seasonReads)
	}
}

func TestSeasonMemoReturnsCopiesCallersCanReorder(t *testing.T) {
	var memo seasonMemo
	data := testSeasonData()
	first, last := data.Games[0].ASAID, data.Games[len(data.Games)-1].ASAID
	memo.put("2026", "Regular Season", "r1", data, nil)

	got, _, ok := memo.get("2026", "Regular Season", "r1")
	if !ok {
		t.Fatal("memo missed at the revision it was stored under")
	}
	got.Games[0], got.Games[len(got.Games)-1] = got.Games[len(got.Games)-1], got.Games[0]
	data.Games[0].ASAID = "mutated by the loader's caller"

	again, _, _ := memo.get("2026", "Regular Season", "r1")
	if again.Games[0].ASAID != first || again.Games[len(again.Games)-1].ASAID != last {
		t.Fatalf("memo changed with a caller's edits: %q ... %q", again.Games[0].ASAID, again.Games[len(again.Games)-1].ASAID)
	}
	if _, _, ok := memo.get("2026", "Regular Season", "r2"); ok {
		t.Fatal("memo answered for a different revision")
	}
}
