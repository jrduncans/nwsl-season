package app

import (
	"context"
	"net/http"
	"net/http/httptest"
	"sync"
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

func TestExploreRendersAreLimited(t *testing.T) {
	for _, path := range []string{"/explore", "/explore/scoring-trend", exploreDataPath + "shared.json"} {
		t.Run(path, func(t *testing.T) {
			store := &blockingArchiveStore{entered: make(chan struct{}, 4), release: make(chan struct{})}
			handler := NewHandlerWithOptions(store, Options{ExploreConcurrency: 2, exploreWait: 20 * time.Millisecond, ForecastIterations: 20})

			var wg sync.WaitGroup
			for range 2 {
				wg.Go(func() {
					handler.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, path, nil))
				})
			}
			for range 2 {
				<-store.entered
			}

			response := httptest.NewRecorder()
			handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
			if response.Code != http.StatusTooManyRequests {
				t.Fatalf("status with every slot busy = %d, want %d", response.Code, http.StatusTooManyRequests)
			}
			if got := response.Header().Get("Retry-After"); got == "" {
				t.Fatal("Retry-After is missing from the refusal")
			}
			if got := response.Header().Get("Cache-Control"); got != cacheControlNoStore {
				t.Fatalf("Cache-Control = %q, want %q", got, cacheControlNoStore)
			}
			select {
			case <-store.entered:
				t.Fatal("a refused request read the archive")
			default:
			}

			close(store.release)
			wg.Wait()

			// Freed slots admit the next request.
			admitted := make(chan struct{})
			go func() {
				handler.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, path, nil))
				close(admitted)
			}()
			<-store.entered
			<-admitted
		})
	}
}

func TestExploreRequestWaitsForASlot(t *testing.T) {
	store := &blockingArchiveStore{entered: make(chan struct{}, 2), release: make(chan struct{})}
	handler := NewHandlerWithOptions(store, Options{ExploreConcurrency: 1, exploreWait: 5 * time.Second, ForecastIterations: 20})

	first := make(chan struct{})
	go func() {
		handler.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, "/explore", nil))
		close(first)
	}()
	<-store.entered

	second := make(chan int)
	go func() {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore", nil))
		second <- response.Code
	}()
	close(store.release)
	<-first
	<-store.entered
	if code := <-second; code == http.StatusTooManyRequests {
		t.Fatal("a request that got a slot within the wait was refused")
	}
}
