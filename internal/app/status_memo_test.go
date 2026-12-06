package app

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

type countingStatusStore struct {
	fakeStore
	reads int
	fail  bool
}

func (s *countingStatusStore) Status(ctx context.Context, season, stage string) (cache.Status, error) {
	s.reads++
	if s.fail {
		return cache.Status{}, errors.New("status unavailable")
	}
	return s.fakeStore.Status(ctx, season, stage)
}

func TestCacheStatusSharesOneResponseWithinTheWindow(t *testing.T) {
	store := &countingStatusStore{season: testSeasonData()}
	handler := NewHandler(store)
	get := func(method string) *httptest.ResponseRecorder {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(method, "/cache/status", nil))
		return response
	}

	first := get(http.MethodGet)
	for range 5 {
		get(http.MethodGet)
	}
	head := get(http.MethodHead)
	if store.reads != 1 {
		t.Fatalf("status reads = %d, want 1 for requests in one window", store.reads)
	}
	if first.Code != http.StatusOK || first.Body.Len() == 0 || head.Code != http.StatusOK || head.Body.Len() != 0 {
		t.Fatalf("GET %d with %d bytes, HEAD %d with %d bytes", first.Code, first.Body.Len(), head.Code, head.Body.Len())
	}
	if got := first.Header().Get("Content-Type"); got != "application/json; charset=utf-8" {
		t.Fatalf("Content-Type = %q", got)
	}

	handler.(*Application).NoteCacheWrite()
	get(http.MethodGet)
	if store.reads != 2 {
		t.Fatalf("status reads = %d, want 2 after a cache write", store.reads)
	}

	time.Sleep(statusMemoTTL + 50*time.Millisecond)
	get(http.MethodGet)
	if store.reads != 3 {
		t.Fatalf("status reads = %d, want 3 after the window passed", store.reads)
	}
}

func TestCacheStatusDoesNotKeepFailures(t *testing.T) {
	store := &countingStatusStore{season: testSeasonData(), fail: true}
	handler := NewHandler(store)
	for range 2 {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/cache/status", nil))
		if response.Code != http.StatusInternalServerError {
			t.Fatalf("status = %d, want 500", response.Code)
		}
	}
	if store.reads != 2 {
		t.Fatalf("status reads = %d, want 2: a failure must not be kept", store.reads)
	}
	store.fail = false
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/cache/status", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("status after recovery = %d, want 200", response.Code)
	}
}
