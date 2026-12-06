package app

import (
	"bytes"
	"context"
	"encoding/gob"
	"errors"
	"fmt"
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
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel"
	otellog "go.opentelemetry.io/otel/log"
	sdklog "go.opentelemetry.io/otel/sdk/log"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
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
				paths = append(paths, exploreDataPath+part+".json", exploreDataPath+part+noBenchmarksSuffix+".json")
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

// A 308 from a renamed team's former slug needs only the snapshot's slugs.
func TestExploreRedirectReusesSnapshot(t *testing.T) {
	exploreTeamSlugs["alpha"] = exploreTeamSlug{Slug: "alpha", Former: []string{"old-alpha"}}
	t.Cleanup(func() { delete(exploreTeamSlugs, "alpha") })
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20}})}
	application := NewApplication(store, Options{ForecastIterations: 20})
	for range 3 {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season/old-alpha", nil))
		if response.Code != http.StatusPermanentRedirect {
			t.Fatalf("status = %d, want %d", response.Code, http.StatusPermanentRedirect)
		}
	}
	if store.archiveCalls != 1 {
		t.Fatalf("archive reads = %d, want 1", store.archiveCalls)
	}
}

// rebuildArchiveCaches, which the scheduler calls after a sync changes stored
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
	if err := application.RebuildArchiveCaches(context.Background()); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(page(), ">2026<") {
		t.Fatal("the refreshed snapshot is missing the new season")
	}
	if store.archiveCalls != 2 {
		t.Fatalf("archive reads = %d, want 2", store.archiveCalls)
	}
}

// wait blocks until no build is running.
func (c *exploreSnapshotCache) wait(t *testing.T) {
	t.Helper()
	c.mu.Lock()
	b := c.building
	c.mu.Unlock()
	if b == nil {
		return
	}
	select {
	case <-b.done:
	case <-time.After(5 * time.Second):
		t.Fatal("build did not finish")
	}
}

// countingBuilds returns a builder that counts its calls and returns what
// next says.
func countingBuilds(next func(n int) (*exploreSnapshot, error)) (exploreSnapshotBuilder, func() int) {
	var mu sync.Mutex
	builds := 0
	return func(context.Context) (*exploreSnapshot, error) {
			mu.Lock()
			builds++
			n := builds
			mu.Unlock()
			return next(n)
		}, func() int {
			mu.Lock()
			defer mu.Unlock()
			return builds
		}
}

// An expired snapshot keeps serving while a background build replaces it.
// After a failed rebuild it keeps serving, and requests start no new build
// for exploreSnapshotRetryDelay.
func TestExploreSnapshotCacheExpiry(t *testing.T) {
	var c exploreSnapshotCache
	start := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	later := start.Add(exploreSnapshotMaxAge)
	retry := later.Add(exploreSnapshotRetryDelay)
	fail := false
	build, builds := countingBuilds(func(n int) (*exploreSnapshot, error) {
		if fail {
			return nil, errors.New("read failed")
		}
		if n == 1 {
			return &exploreSnapshot{builtAt: start}, nil
		}
		return &exploreSnapshot{builtAt: retry}, nil
	})
	first, err := c.get(context.Background(), start, build)
	if err != nil || builds() != 1 {
		t.Fatalf("first get: %v after %d builds", err, builds())
	}
	if got, _ := c.get(context.Background(), later.Add(-time.Second), build); got != first || builds() != 1 {
		t.Fatal("a fresh snapshot was rebuilt")
	}

	fail = true
	if got, err := c.get(context.Background(), later, build); got != first || err != nil {
		t.Fatalf("expired get = %v, %v, want the stale snapshot at once", got, err)
	}
	c.wait(t)
	if got, err := c.get(context.Background(), retry.Add(-time.Second), build); got != first || err != nil {
		t.Fatalf("after a failed rebuild = %v, %v, want the stale snapshot", got, err)
	}
	c.wait(t)
	if builds() != 2 {
		t.Fatalf("builds = %d, want none during the retry delay", builds())
	}

	fail = false
	if got, _ := c.get(context.Background(), retry, build); got != first {
		t.Fatal("the rebuilding request did not get the stale snapshot")
	}
	c.wait(t)
	second, err := c.get(context.Background(), retry, build)
	if err != nil || second == first || builds() != 3 {
		t.Fatalf("expired snapshot was not replaced: %v after %d builds", err, builds())
	}
}

// A snapshot built at a recorded archive revision never expires: requests
// compare that revision with the store's (exploreSnapshot), so a timed rebuild
// would only redo the same work.
func TestExploreSnapshotCacheKeepsSnapshotWithRevision(t *testing.T) {
	var c exploreSnapshotCache
	start := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	build, builds := countingBuilds(func(int) (*exploreSnapshot, error) {
		return &exploreSnapshot{builtAt: start, revision: 593}, nil
	})
	first, err := c.get(context.Background(), start, build)
	if err != nil || builds() != 1 {
		t.Fatalf("first get: %v after %d builds", err, builds())
	}
	if got, err := c.get(context.Background(), start.Add(24*time.Hour), build); got != first || err != nil {
		t.Fatalf("day-old get = %v, %v, want the first snapshot", got, err)
	}
	c.wait(t)
	if builds() != 1 {
		t.Fatalf("builds = %d, want no timed rebuild of a snapshot with a revision", builds())
	}
}

// With no snapshot, a failed build's error answers requests during the retry
// delay without another build; a refresh ignores the delay.
func TestExploreSnapshotCacheRetryDelayWithoutSnapshot(t *testing.T) {
	var c exploreSnapshotCache
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	fail := true
	build, builds := countingBuilds(func(int) (*exploreSnapshot, error) {
		if fail {
			return nil, errors.New("read failed")
		}
		return &exploreSnapshot{builtAt: now}, nil
	})
	for range 3 {
		if _, err := c.get(context.Background(), now, build); err == nil || !strings.Contains(err.Error(), "read failed") {
			t.Fatalf("err = %v, want the build's failure", err)
		}
	}
	if builds() != 1 {
		t.Fatalf("builds = %d, want 1 during the retry delay", builds())
	}
	fail = false
	if err := c.refresh(context.Background(), build); err != nil {
		t.Fatal(err)
	}
	if got, err := c.get(context.Background(), now, build); got == nil || err != nil || builds() != 2 {
		t.Fatalf("after refresh = %v, %v after %d builds", got, err, builds())
	}
}

// While one build runs, requests wait for it rather than starting their own,
// and a failure reaches them only when there is no snapshot to fall back on.
func TestExploreSnapshotCacheBuildsOnce(t *testing.T) {
	var c exploreSnapshotCache
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	release := make(chan struct{})
	build, builds := countingBuilds(func(int) (*exploreSnapshot, error) {
		<-release
		return &exploreSnapshot{builtAt: now}, nil
	})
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
	if builds() != 1 {
		t.Fatalf("builds = %d, want 1", builds())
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

// A build that panics finishes like a failed one: waiting requests get an
// error, the stale snapshot keeps serving, and a later request rebuilds.
func TestExploreSnapshotCacheSurvivesPanics(t *testing.T) {
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	panics := true
	build, builds := countingBuilds(func(int) (*exploreSnapshot, error) {
		if panics {
			panic("broken store")
		}
		return &exploreSnapshot{builtAt: now.Add(exploreSnapshotRetryDelay)}, nil
	})

	var c exploreSnapshotCache
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if _, err := c.get(ctx, now, build); err == nil || ctx.Err() != nil || !strings.Contains(err.Error(), "broken store") {
		t.Fatalf("first build panicked: err = %v, want the panic as an error", err)
	}
	panics = false
	first, err := c.get(ctx, now.Add(exploreSnapshotRetryDelay), build)
	if err != nil || first == nil || builds() != 2 {
		t.Fatalf("rebuild after a panic = %v, %v after %d builds", first, err, builds())
	}

	panics = true
	later := first.builtAt.Add(exploreSnapshotMaxAge)
	if got, err := c.get(ctx, later, build); got != first || err != nil {
		t.Fatalf("expired get = %v, %v", got, err)
	}
	c.wait(t)
	if got, _ := c.get(ctx, later.Add(exploreSnapshotRetryDelay), build); got != first {
		t.Fatal("a panicked rebuild replaced the stale snapshot")
	}
	c.wait(t)
	if builds() != 4 {
		t.Fatalf("builds = %d, want a new build after the panic", builds())
	}
}

// A request that goes away stops waiting without canceling the build, which
// still installs its snapshot for the next request.
func TestExploreSnapshotCacheBuildOutlivesRequest(t *testing.T) {
	var c exploreSnapshotCache
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	release := make(chan struct{})
	var buildErr error
	build, builds := countingBuilds(func(int) (*exploreSnapshot, error) {
		<-release
		return &exploreSnapshot{builtAt: now}, nil
	})
	observed := func(ctx context.Context) (*exploreSnapshot, error) {
		snapshot, err := build(ctx)
		buildErr = ctx.Err()
		return snapshot, err
	}
	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan error, 1)
	go func() {
		_, err := c.get(ctx, now, observed)
		done <- err
	}()
	time.Sleep(10 * time.Millisecond)
	cancel()
	if err := <-done; !errors.Is(err, context.Canceled) {
		t.Fatalf("canceled request err = %v, want context.Canceled", err)
	}
	close(release)
	c.wait(t)
	if buildErr != nil {
		t.Fatalf("the build saw the request's cancellation: %v", buildErr)
	}
	if got, err := c.get(context.Background(), now, observed); got == nil || err != nil || builds() != 1 {
		t.Fatalf("next request = %v, %v after %d builds, want the detached build's snapshot", got, err, builds())
	}
}

// A refresh waits for a running build, whose read may predate the change,
// then reads again; and a build never replaces a snapshot from a build that
// started after it.
func TestExploreSnapshotCacheRefreshOrdering(t *testing.T) {
	var c exploreSnapshotCache
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	release := make(chan struct{})
	requestBuilt := &exploreSnapshot{builtAt: now}
	refreshed := &exploreSnapshot{builtAt: now}
	var running sync.WaitGroup
	running.Go(func() {
		_, _ = c.get(context.Background(), now, func(context.Context) (*exploreSnapshot, error) {
			<-release
			return requestBuilt, nil
		})
	})
	time.Sleep(10 * time.Millisecond)
	refreshDone := make(chan error, 1)
	refreshStarted := make(chan struct{})
	go func() {
		refreshDone <- c.refresh(context.Background(), func(context.Context) (*exploreSnapshot, error) {
			close(refreshStarted)
			return refreshed, nil
		})
	}()
	select {
	case <-refreshStarted:
		t.Fatal("a refresh overlapped a running build")
	case <-time.After(10 * time.Millisecond):
	}
	close(release)
	running.Wait()
	if err := <-refreshDone; err != nil {
		t.Fatal(err)
	}
	if got, _ := c.get(context.Background(), now, nil); got != refreshed {
		t.Fatal("the refresh's snapshot is not current")
	}

	// An older build finishing last leaves the newer snapshot in place.
	c.mu.Lock()
	older := c.startLocked(now)
	c.building = nil
	newer := c.startLocked(now)
	c.mu.Unlock()
	newest := &exploreSnapshot{builtAt: now}
	c.finish(newer, newest, nil)
	c.finish(older, &exploreSnapshot{builtAt: now}, nil)
	if got, _ := c.get(context.Background(), now, nil); got != newest {
		t.Fatal("an older build replaced a newer snapshot")
	}
}

// A rebuild that fails behind a serving snapshot is logged at WARN on its
// own span; a first build that fails the requests waiting for it, at ERROR.
func TestExploreSnapshotBuildFailureSeverity(t *testing.T) {
	spans, logs := captureExploreTelemetry(t)

	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	failing := func(context.Context) (*exploreSnapshot, error) {
		return nil, fmt.Errorf("%w: disk gone", errExploreArchiveLoad)
	}
	var c exploreSnapshotCache
	if _, err := c.get(context.Background(), now, failing); err == nil {
		t.Fatal("first build failure returned no error")
	}
	c.wait(t)
	c.mu.Lock()
	c.snapshot = &exploreSnapshot{builtAt: now}
	c.mu.Unlock()
	if _, err := c.get(context.Background(), now.Add(exploreSnapshotMaxAge), failing); err != nil {
		t.Fatal(err)
	}
	c.wait(t)

	records := logs.named(nwslconv.EventCacheExploreSnapshotBuildException)
	if len(records) != 2 {
		t.Fatalf("build exception logs = %d, want 2", len(records))
	}
	if records[0].Severity() != otellog.SeverityError || records[1].Severity() != otellog.SeverityWarn {
		t.Errorf("severities = %v, %v, want ERROR then WARN", records[0].Severity(), records[1].Severity())
	}
	var builds int
	for _, span := range spans.GetSpans() {
		if span.Name != nwslconv.SpanCacheExploreSnapshotBuild {
			continue
		}
		builds++
		attributes := spanAttributes(span)
		if got := attributes["nwsl.cache.explore_snapshot.trigger"].AsString(); got != nwslconv.CacheExploreSnapshotTriggerRequest {
			t.Errorf("trigger = %q, want request", got)
		}
		if got := attributes["error.type"].AsString(); got != telemetry.ErrorTypeStorageFailure {
			t.Errorf("error.type = %q, want storage_failure", got)
		}
	}
	if builds != 2 {
		t.Fatalf("build spans = %d, want 2", builds)
	}
}

// A refresh failure is WARN while no request waits for it, as at startup,
// and ERROR once requests waiting for it fail.
func TestExploreSnapshotRefreshFailureSeverity(t *testing.T) {
	_, logs := captureExploreTelemetry(t)
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	failing := func(context.Context) (*exploreSnapshot, error) { return nil, errors.New("read failed") }

	var unattended exploreSnapshotCache
	if err := unattended.refresh(context.Background(), failing); err == nil {
		t.Fatal("failed refresh returned no error")
	}

	var awaited exploreSnapshotCache
	release := make(chan struct{})
	refreshed := make(chan error, 1)
	go func() {
		refreshed <- awaited.refresh(context.Background(), func(ctx context.Context) (*exploreSnapshot, error) {
			<-release
			return failing(ctx)
		})
	}()
	waiting := make(chan error, 1)
	for {
		awaited.mu.Lock()
		running := awaited.building != nil
		awaited.mu.Unlock()
		if running {
			break
		}
		time.Sleep(time.Millisecond)
	}
	go func() {
		_, err := awaited.get(context.Background(), now, failing)
		waiting <- err
	}()
	for {
		awaited.mu.Lock()
		waiters := awaited.building.waiters
		awaited.mu.Unlock()
		if waiters == 1 {
			break
		}
		time.Sleep(time.Millisecond)
	}
	close(release)
	if err := <-waiting; err == nil {
		t.Fatal("the waiting request got no error")
	}
	<-refreshed

	records := logs.named(nwslconv.EventCacheExploreSnapshotBuildException)
	if len(records) != 2 {
		t.Fatalf("build exception logs = %d, want 2", len(records))
	}
	if records[0].Severity() != otellog.SeverityWarn || records[1].Severity() != otellog.SeverityError {
		t.Errorf("severities = %v, %v, want WARN then ERROR", records[0].Severity(), records[1].Severity())
	}
}

// captureExploreTelemetry routes spans and logs to in-memory exporters for
// the test.
func captureExploreTelemetry(t *testing.T) (*tracetest.InMemoryExporter, *exploreLogExporter) {
	t.Helper()
	spans := tracetest.NewInMemoryExporter()
	traceProvider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(spans))
	logs := &exploreLogExporter{}
	logProvider := sdklog.NewLoggerProvider(sdklog.WithProcessor(sdklog.NewSimpleProcessor(logs)))
	previousTraces, previousLogs := otel.GetTracerProvider(), otel.GetLoggerProvider()
	otel.SetTracerProvider(traceProvider)
	otel.SetLoggerProvider(logProvider)
	t.Cleanup(func() {
		otel.SetTracerProvider(previousTraces)
		otel.SetLoggerProvider(previousLogs)
		_ = traceProvider.Shutdown(context.Background())
		_ = logProvider.Shutdown(context.Background())
	})
	return spans, logs
}

type exploreLogExporter struct {
	mu      sync.Mutex
	records []sdklog.Record
}

func (e *exploreLogExporter) Export(_ context.Context, records []sdklog.Record) error {
	e.mu.Lock()
	defer e.mu.Unlock()
	for _, record := range records {
		e.records = append(e.records, record.Clone())
	}
	return nil
}

func (*exploreLogExporter) Shutdown(context.Context) error   { return nil }
func (*exploreLogExporter) ForceFlush(context.Context) error { return nil }

func (e *exploreLogExporter) named(name string) []sdklog.Record {
	e.mu.Lock()
	defer e.mu.Unlock()
	var named []sdklog.Record
	for _, record := range e.records {
		if record.EventName() == name {
			named = append(named, record)
		}
	}
	return named
}

// Different payloads encode in parallel, and a failed encode is retried.
func TestExploreSnapshotPartsEncodeInParallel(t *testing.T) {
	s := &exploreSnapshot{parts: map[exploreDataPartKey]*exploreSnapshotPart{}}
	started := make(chan struct{})
	release := make(chan struct{})
	var wg sync.WaitGroup
	wg.Go(func() {
		_, _ = s.part(exploreDataPartKey{part: "a"}, func() (exploreDataPart, error) {
			close(started)
			<-release
			return exploreDataPart{version: "a"}, nil
		})
	})
	<-started
	done := make(chan struct{})
	go func() {
		defer close(done)
		if part, err := s.part(exploreDataPartKey{part: "b"}, func() (exploreDataPart, error) { return exploreDataPart{version: "b"}, nil }); err != nil || part.version != "b" {
			t.Errorf("part b = %+v, %v", part, err)
		}
	}()
	select {
	case <-done:
	case <-time.After(5 * time.Second):
		t.Fatal("encoding b waited for a")
	}
	close(release)
	wg.Wait()

	attempts := 0
	encode := func() (exploreDataPart, error) {
		attempts++
		if attempts == 1 {
			return exploreDataPart{}, errors.New("encode failed")
		}
		return exploreDataPart{version: "c"}, nil
	}
	if _, err := s.part(exploreDataPartKey{part: "c"}, encode); err == nil {
		t.Fatal("failed encode returned no error")
	}
	if part, err := s.part(exploreDataPartKey{part: "c"}, encode); err != nil || part.version != "c" || attempts != 2 {
		t.Fatalf("retried encode = %+v, %v after %d attempts", part, err, attempts)
	}
}

// An encode that panics leaves no entry behind, so the next request encodes
// again instead of failing.
func TestExploreSnapshotPartPanicIsRetried(t *testing.T) {
	s := &exploreSnapshot{parts: map[exploreDataPartKey]*exploreSnapshotPart{}}
	key := exploreDataPartKey{part: "a"}
	func() {
		defer func() {
			if recover() == nil {
				t.Fatal("the encode's panic was swallowed")
			}
		}()
		_, _ = s.part(key, func() (exploreDataPart, error) { panic("broken encode") })
	}()
	if part, err := s.part(key, func() (exploreDataPart, error) { return exploreDataPart{version: "a"}, nil }); err != nil || part.version != "a" {
		t.Fatalf("after a panic = %+v, %v, want a fresh encode", part, err)
	}
}

// A client that goes away while waiting for the first build is logged at
// DEBUG, not answered with a 5xx.
func TestExploreClientDisconnectWhileWaitingIsDebug(t *testing.T) {
	_, logs := captureExploreTelemetry(t)
	store := &blockingArchiveStore{entered: make(chan struct{}, 1), release: make(chan struct{})}
	defer close(store.release)
	application := NewApplication(store, Options{ForecastIterations: 20})
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	response := httptest.NewRecorder()
	application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/scoring-table", nil).WithContext(ctx))
	if response.Code >= http.StatusInternalServerError {
		t.Fatalf("status = %d, want no server error", response.Code)
	}
	records := logs.named(nwslconv.EventHTTPPageLoadException)
	if len(records) != 1 || records[0].Severity() != otellog.SeverityDebug {
		t.Fatalf("page load logs = %d, want one at DEBUG", len(records))
	}
}
