package app

import (
	"context"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// blockingArchiveStore holds every archive read until release is closed, so
// a test can keep Explore renders in flight.
type blockingArchiveStore struct {
	archiveHTTPStore
	entered chan struct{}
	release chan struct{}
}

func (s *blockingArchiveStore) HistoricalRegularSeasons(ctx context.Context) ([]cache.HistoricalSeason, error) {
	s.entered <- struct{}{}
	select {
	case <-s.release:
	case <-ctx.Done():
		return nil, ctx.Err()
	}
	return s.archive, nil
}

// fillExploreSlots takes every Explore render slot until the returned
// function frees them.
func fillExploreSlots(application *Application) (free func()) {
	slots := application.app.exploreRenders.slots
	for range cap(slots) {
		slots <- struct{}{}
	}
	return func() {
		for range cap(slots) {
			<-slots
		}
	}
}

func TestExploreRendersAreLimited(t *testing.T) {
	for _, path := range []string{"/explore", "/explore/scoring-trend", exploreDataPath + "shared.json"} {
		t.Run(path, func(t *testing.T) {
			application := NewApplication(&archiveHTTPStore{}, Options{ExploreConcurrency: 2, renderWait: 20 * time.Millisecond, ForecastIterations: 20})
			free := fillExploreSlots(application)

			response := httptest.NewRecorder()
			application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
			if response.Code != http.StatusServiceUnavailable {
				t.Fatalf("status with every slot busy = %d, want %d", response.Code, http.StatusServiceUnavailable)
			}
			if got := response.Header().Get("Retry-After"); got == "" {
				t.Fatal("Retry-After is missing from the refusal")
			}
			if got := response.Header().Get("Cache-Control"); got != cacheControlNoStore {
				t.Fatalf("Cache-Control = %q, want %q", got, cacheControlNoStore)
			}

			free()
			response = httptest.NewRecorder()
			application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
			if response.Code != http.StatusOK {
				t.Fatalf("status after the slots freed = %d, want %d", response.Code, http.StatusOK)
			}
			if got := len(application.app.exploreRenders.slots); got != 0 {
				t.Fatalf("busy slots after the render = %d, want 0", got)
			}
		})
	}
}

// Redirects, unknown paths and invalid selections take no render slot, so
// they answer at once even while every slot is busy.
func TestExploreAnswersWithoutARenderSlot(t *testing.T) {
	application := NewApplication(&archiveHTTPStore{}, Options{ExploreConcurrency: 1, renderWait: time.Minute, ForecastIterations: 20})
	defer fillExploreSlots(application)()
	for _, test := range []struct {
		path string
		want int
	}{
		{"/explore?view=parity", http.StatusPermanentRedirect},
		{"/explore/no-such-view", http.StatusNotFound},
		{"/explore?view=no-such-view", http.StatusBadRequest},
		{"/explore/scoring-trend?penalties=sometimes", http.StatusBadRequest},
		{exploreDataPath + "unknown.json", http.StatusNotFound},
	} {
		t.Run(test.path, func(t *testing.T) {
			response := httptest.NewRecorder()
			done := make(chan struct{})
			go func() {
				application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, test.path, nil))
				close(done)
			}()
			select {
			case <-done:
			case <-time.After(5 * time.Second):
				t.Fatal("the request waited for a render slot")
			}
			if response.Code != test.want {
				t.Fatalf("status = %d, want %d", response.Code, test.want)
			}
		})
	}
}

func TestExploreRequestWaitsForASlot(t *testing.T) {
	application := NewApplication(&archiveHTTPStore{}, Options{ExploreConcurrency: 1, renderWait: 5 * time.Second, ForecastIterations: 20})
	free := fillExploreSlots(application)

	code := make(chan int)
	go func() {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore", nil))
		code <- response.Code
	}()
	time.Sleep(20 * time.Millisecond)
	free()
	if got := <-code; got != http.StatusOK {
		t.Fatalf("status of a request that got a slot within the wait = %d, want %d", got, http.StatusOK)
	}
}
