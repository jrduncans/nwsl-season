package app

import (
	"bytes"
	"context"
	"encoding/gob"
	"errors"
	"net/http"
	"net/http/httptest"
	"reflect"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/simulation"
)

// exploreSnapshotFields lists the snapshot's derived data for comparison,
// leaving out its build time and encoding cache.
func exploreSnapshotFields(s *exploreSnapshot) []any {
	return []any{s.archive, s.summaries, s.home, s.teams, s.teamSeasons, s.parity, s.thresholds, s.playoffLines, s.h2h, s.teamPaths}
}

// deepCopyArchive copies an archive through gob, so a test can tell whether
// requests modified the original.
func deepCopyArchive(t *testing.T, archive []cache.HistoricalSeason) []cache.HistoricalSeason {
	t.Helper()
	var buffer bytes.Buffer
	if err := gob.NewEncoder(&buffer).Encode(archive); err != nil {
		t.Fatal(err)
	}
	var copied []cache.HistoricalSeason
	if err := gob.NewDecoder(&buffer).Decode(&copied); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(copied, archive) {
		t.Fatal("the archive copy differs from the original")
	}
	return copied
}

// Every request shares the snapshot, so none may sort, append to or assign
// into its data.
func TestExploreRequestsLeaveSnapshotUnchanged(t *testing.T) {
	archives := map[string]func() []cache.HistoricalSeason{
		"active season": func() []cache.HistoricalSeason {
			return testArchive(t, map[string]archiveState{
				"2024": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20, PenaltySplits: 20},
				"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 2, XGCovered: 19},
				"2026": {Lifecycle: cache.SourceScopeActive, Goals: 2, XGCovered: 20, PenaltySplits: 4},
			})
		},
		"thresholds": func() []cache.HistoricalSeason { return exploreBenchmarkArchive(t, "2025", false) },
		// An active season with a fixture left gets forecast benchmarks,
		// which each request sets on its own copy of the season.
		"forecast": func() []cache.HistoricalSeason {
			archive := exploreBenchmarkArchive(t, "2026", true)
			data := &archive[0].Data
			data.Games = append(data.Games, cache.Game{ASAID: "future", Season: "2026", Stage: "Regular Season", Status: fixtures.PreMatchStatus, HomeTeamID: "team-0", AwayTeamID: "team-1"})
			return archive
		},
	}
	for name, archive := range archives {
		t.Run(name, func(t *testing.T) {
			store := &archiveHTTPStore{archive: archive()}
			executor := newForecastExecutor(1, time.Second)
			executor.run = func(_ context.Context, request simulation.Request) (simulation.Result, error) {
				result := simulation.Result{Model: request.Model.Info(), Iterations: request.Iterations, Remaining: 1}
				for i, team := range request.Teams {
					result.Teams = append(result.Teams, simulation.TeamResult{Team: team, ExpectedPoints: float64(i), ShieldProbability: float64(i) / 100})
				}
				return result, nil
			}
			application := newApplicationWithForecastExecutor(store, Options{ForecastIterations: 20}, executor)
			pristine, err := newExploreSnapshot(deepCopyArchive(t, store.archive), time.Now())
			if err != nil {
				t.Fatal(err)
			}
			shared, err := application.app.exploreSnapshot(context.Background())
			if err != nil {
				t.Fatal(err)
			}
			for i, field := range exploreSnapshotFields(shared) {
				if !reflect.DeepEqual(field, exploreSnapshotFields(pristine)[i]) {
					t.Fatalf("two snapshots of the same archive differ in field %d", i)
				}
			}

			var paths []string
			queries := []string{"", "?penalties=exclude", "?units=total&team-sort=name&team-order=asc", "?team-sort=points-gap&measure=points&season=2025",
				"?history-sort=points-actual&history-order=asc&context=on", "?trend-sort=points&trend-order=asc&series=points", "?h2h-sort=margin&h2h-order=asc&h2h-series=points",
				"?threshold-season=2025&threshold-outcome=shield", "?parity-sort=spread&parity-order=asc", "?team-seasons-display=table&team-seasons-sort=points"}
			for _, group := range exploreViewGroups {
				for _, view := range group.Views {
					for _, query := range queries {
						paths = append(paths, exploreViewPath(view)+query)
					}
				}
			}
			slugs := slices.Sorted(func(yield func(string) bool) {
				for _, slug := range shared.teamPaths.slugs {
					if !yield(slug) {
						return
					}
				}
			})
			for _, slug := range slugs {
				for _, view := range []string{"rankings", "match-by-match", "season-by-season", "head-to-head"} {
					for _, query := range queries {
						paths = append(paths, "/explore/"+view+"/"+slug+query)
					}
				}
				for _, opponent := range slugs {
					paths = append(paths, "/explore/head-to-head/"+slug+"/"+opponent, "/explore/head-to-head/"+slug+"/"+opponent+"?penalties=exclude")
				}
			}
			for _, part := range []string{"shared", "all", "non-penalty"} {
				paths = append(paths, exploreDataPath+part+".json", exploreDataPath+part+".json?benchmarks=off")
			}
			ok := 0
			for _, path := range paths {
				response := httptest.NewRecorder()
				application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
				if response.Code == http.StatusOK {
					ok++
				}
			}
			if ok < 100 {
				t.Fatalf("only %d of %d requests rendered", ok, len(paths))
			}
			if !reflect.DeepEqual(exploreSnapshotFields(shared), exploreSnapshotFields(pristine)) {
				t.Fatal("a request modified the shared snapshot")
			}
			if store.archiveCalls != 1 {
				t.Fatalf("archive reads = %d, want 1 shared by every request", store.archiveCalls)
			}
		})
	}
}

// A 308 to the canonical team path needs only the snapshot's slugs.
func TestExploreRedirectReusesSnapshot(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20}})}
	application := NewApplication(store, Options{ForecastIterations: 20})
	for range 3 {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season?team=alpha", nil))
		if response.Code != http.StatusPermanentRedirect {
			t.Fatalf("status = %d, want %d", response.Code, http.StatusPermanentRedirect)
		}
	}
	if store.archiveCalls != 1 {
		t.Fatalf("archive reads = %d, want 1", store.archiveCalls)
	}
}

// refreshArchive, which the scheduler calls after a sync changes stored
// rows, replaces the snapshot; until then requests keep the old one.
func TestExploreSnapshotRefreshesWithArchive(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20}})}
	application := NewApplication(store, Options{ForecastIterations: 20})
	page := func() string {
		t.Helper()
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/scoring-table", nil))
		if response.Code != http.StatusOK {
			t.Fatalf("status = %d", response.Code)
		}
		return response.Body.String()
	}
	if !strings.Contains(page(), "2025") || strings.Contains(page(), ">2026<") {
		t.Fatal("first snapshot is wrong")
	}
	store.archive = testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20},
		"2026": {Lifecycle: cache.SourceScopeCompleted, Goals: 2, XGCovered: 20},
	})
	if strings.Contains(page(), ">2026<") {
		t.Fatal("a request reread the archive before a refresh")
	}
	if err := application.RefreshArchive(context.Background()); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(page(), ">2026<") {
		t.Fatal("the refreshed snapshot is missing the new season")
	}
	if store.archiveCalls != 2 {
		t.Fatalf("archive reads = %d, want 2", store.archiveCalls)
	}
}

func TestExploreSnapshotCacheExpiry(t *testing.T) {
	var c exploreSnapshotCache
	start := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	builds := 0
	build := func(now time.Time, err error) func(context.Context) (*exploreSnapshot, error) {
		return func(context.Context) (*exploreSnapshot, error) {
			builds++
			if err != nil {
				return nil, err
			}
			return &exploreSnapshot{builtAt: now}, nil
		}
	}
	first, err := c.get(context.Background(), start, build(start, nil))
	if err != nil || builds != 1 {
		t.Fatalf("first get: %v after %d builds", err, builds)
	}
	if got, _ := c.get(context.Background(), start.Add(exploreSnapshotMaxAge-time.Second), build(start, nil)); got != first || builds != 1 {
		t.Fatal("a fresh snapshot was rebuilt")
	}
	// A failed rebuild keeps serving the stale snapshot.
	later := start.Add(exploreSnapshotMaxAge)
	if got, err := c.get(context.Background(), later, build(later, errors.New("read failed"))); got != first || err != nil || builds != 2 {
		t.Fatalf("failed rebuild = %v, %v after %d builds, want the stale snapshot", got, err, builds)
	}
	second, err := c.get(context.Background(), later, build(later, nil))
	if err != nil || second == first || builds != 3 {
		t.Fatalf("expired snapshot was not rebuilt: %v after %d builds", err, builds)
	}
}

// While one request builds, the others wait for that build rather than
// starting their own, and a failure reaches them only when there is no
// snapshot to fall back on.
func TestExploreSnapshotCacheBuildsOnce(t *testing.T) {
	var c exploreSnapshotCache
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	release := make(chan struct{})
	var mu sync.Mutex
	builds := 0
	build := func(context.Context) (*exploreSnapshot, error) {
		mu.Lock()
		builds++
		mu.Unlock()
		<-release
		return &exploreSnapshot{builtAt: now}, nil
	}
	var wg sync.WaitGroup
	results := make([]*exploreSnapshot, 8)
	for i := range results {
		wg.Go(func() {
			results[i], _ = c.get(context.Background(), now, build)
		})
	}
	time.Sleep(10 * time.Millisecond)
	close(release)
	wg.Wait()
	if builds != 1 {
		t.Fatalf("builds = %d, want 1", builds)
	}
	for _, result := range results {
		if result == nil || result != results[0] {
			t.Fatal("waiting requests got a different snapshot")
		}
	}

	var empty exploreSnapshotCache
	if _, err := empty.get(context.Background(), now, func(context.Context) (*exploreSnapshot, error) { return nil, errors.New("read failed") }); err == nil {
		t.Fatal("a failed first build returned no error")
	}
}
