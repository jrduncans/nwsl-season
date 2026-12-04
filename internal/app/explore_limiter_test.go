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

// waitForBusySlots waits until n Explore render slots are taken.
func waitForBusySlots(t *testing.T, limiter *exploreLimiter, n int) {
	t.Helper()
	deadline := time.Now().Add(5 * time.Second)
	for len(limiter.slots) < n {
		if time.Now().After(deadline) {
			t.Fatalf("busy slots = %d, want %d", len(limiter.slots), n)
		}
		time.Sleep(time.Millisecond)
	}
}

func TestExploreRendersAreLimited(t *testing.T) {
	for _, path := range []string{"/explore", "/explore/scoring-trend", exploreDataPath + "shared.json"} {
		t.Run(path, func(t *testing.T) {
			store := &blockingArchiveStore{entered: make(chan struct{}, 4), release: make(chan struct{})}
			application := NewApplication(store, Options{ExploreConcurrency: 2, exploreWait: 20 * time.Millisecond, ForecastIterations: 20})

			// The first request reads the archive; the second waits for that
			// build. Both hold a slot.
			var wg sync.WaitGroup
			for range 2 {
				wg.Go(func() {
					application.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, path, nil))
				})
			}
			<-store.entered
			waitForBusySlots(t, application.app.exploreLimiter, 2)

			response := httptest.NewRecorder()
			application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
			if response.Code != http.StatusTooManyRequests {
				t.Fatalf("status with every slot busy = %d, want %d", response.Code, http.StatusTooManyRequests)
			}
			if got := response.Header().Get("Retry-After"); got == "" {
				t.Fatal("Retry-After is missing from the refusal")
			}
			if got := response.Header().Get("Cache-Control"); got != cacheControlNoStore {
				t.Fatalf("Cache-Control = %q, want %q", got, cacheControlNoStore)
			}

			close(store.release)
			wg.Wait()
			select {
			case <-store.entered:
				t.Fatal("concurrent requests read the archive more than once")
			default:
			}

			// Freed slots admit the next request, which reuses the snapshot.
			response = httptest.NewRecorder()
			application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
			if response.Code != http.StatusOK {
				t.Fatalf("status after the slots freed = %d, want %d", response.Code, http.StatusOK)
			}
			select {
			case <-store.entered:
				t.Fatal("a request read the archive again instead of reusing the snapshot")
			default:
			}
		})
	}
}

func TestExploreRequestWaitsForASlot(t *testing.T) {
	store := &blockingArchiveStore{entered: make(chan struct{}, 2), release: make(chan struct{})}
	application := NewApplication(store, Options{ExploreConcurrency: 1, exploreWait: 5 * time.Second, ForecastIterations: 20})

	first := make(chan struct{})
	go func() {
		application.ServeHTTP(httptest.NewRecorder(), httptest.NewRequest(http.MethodGet, "/explore", nil))
		close(first)
	}()
	<-store.entered

	second := make(chan int)
	go func() {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore", nil))
		second <- response.Code
	}()
	close(store.release)
	<-first
	if code := <-second; code != http.StatusOK {
		t.Fatalf("status of a request that got a slot within the wait = %d, want %d", code, http.StatusOK)
	}
}
