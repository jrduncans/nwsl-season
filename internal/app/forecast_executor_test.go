package app

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
	"go.opentelemetry.io/otel"
	"go.opentelemetry.io/otel/attribute"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
)

type telemetryTestModel struct{}

func (telemetryTestModel) Info() forecast.Info { return forecast.Info{ID: "telemetry-test-v1"} }

func (telemetryTestModel) Fit(forecast.FitInput) (forecast.Predictor, error) {
	return nil, errors.New("test model must not be fitted")
}

func TestForecastExecutorCachesSuccessfulResults(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	var calls atomic.Int32
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		calls.Add(1)
		return simulation.Result{Iterations: 7}, nil
	}
	task := forecastTask{key: "fixture-snapshot/model/fixed"}

	for range 2 {
		results, err := executor.results(context.Background(), []forecastTask{task})
		if err != nil {
			t.Fatal(err)
		}
		if len(results) != 1 || results[0].Iterations != 7 {
			t.Fatalf("results = %+v, want cached simulation result", results)
		}
	}
	if got := calls.Load(); got != 1 {
		t.Fatalf("simulation calls = %d, want 1", got)
	}
}

func TestPrecacheForecastsCachesZeroAssumptionResultForEachModel(t *testing.T) {
	data := testSeasonData()
	options := defaultOptions(Options{CurrentSeason: "2026", Rules: testRules(30), ForecastIterations: 20, Location: time.UTC})
	application := newApplicationWithForecastExecutor(fakeStore{season: data}, options, newForecastExecutor(1, time.Second))
	var calls atomic.Int32
	application.app.forecasts.run = func(_ context.Context, request simulation.Request) (simulation.Result, error) {
		if len(request.Fixed) != 0 {
			t.Fatalf("fixed assumptions = %#v, want none", request.Fixed)
		}
		if got, want := request.PlayoffPlaces, playoffPlaces(options.Rules); got != want {
			t.Fatalf("playoff places = %d, want configured current-scope %d", got, want)
		}
		calls.Add(1)
		return simulation.Result{Model: request.Model.Info(), Iterations: request.Iterations}, nil
	}

	if err := application.PrecacheForecasts(context.Background()); err != nil {
		t.Fatal(err)
	}
	if got, want := int(calls.Load()), len(forecast.Catalog()); got != want {
		t.Fatalf("simulation calls = %d, want %d", got, want)
	}

	state := forecaststate.State{Fixed: map[string]simulation.Outcome{}}
	places := playoffPlaces(options.Rules)
	for _, entry := range forecast.Catalog() {
		key := forecastResultKey(data, state, entry.Model.Info().ID, options.ForecastIterations, places, nil)
		if _, found := application.app.forecasts.cache.get(key); !found {
			t.Errorf("cache has no baseline result for %s", entry.Model.Info().ID)
		}
	}
}

func TestPrecacheForecastsWaitsForSlotsHeldByRequests(t *testing.T) {
	options := defaultOptions(Options{CurrentSeason: "2026", Rules: testRules(30), ForecastIterations: 20, Location: time.UTC})
	application := newApplicationWithForecastExecutor(fakeStore{season: testSeasonData()}, options, newForecastExecutor(4, time.Second))
	application.app.forecasts.run = func(_ context.Context, request simulation.Request) (simulation.Result, error) {
		return simulation.Result{Model: request.Model.Info()}, nil
	}
	slots := application.app.forecasts.slots
	for range cap(slots) {
		slots <- struct{}{}
	}
	done := make(chan error, 1)
	go func() { done <- application.PrecacheForecasts(context.Background()) }()
	select {
	case err := <-done:
		t.Fatalf("warming finished with every slot busy: %v", err)
	case <-time.After(20 * time.Millisecond):
	}
	for range cap(slots) {
		<-slots
	}
	if err := <-done; err != nil {
		t.Fatal(err)
	}
	if got, want := application.app.forecasts.cache.len(), len(forecast.Catalog()); got != want {
		t.Fatalf("warmed %d models, want %d", got, want)
	}
}

func TestForecastWarmingStopsWaitingWhenCanceled(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	executor.slots <- struct{}{}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := executor.waitForResults(ctx, []forecastTask{{key: "waiting"}}); !errors.Is(err, context.Canceled) {
		t.Fatalf("error = %v, want canceled", err)
	}
}

func TestForecastWarmingUsesAResultAnotherCallIsComputing(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	started := make(chan struct{})
	release := make(chan struct{})
	var calls atomic.Int32
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		calls.Add(1)
		close(started)
		<-release
		return simulation.Result{Iterations: 7}, nil
	}
	requestDone := make(chan error, 1)
	go func() {
		_, err := executor.results(context.Background(), []forecastTask{{key: "shared"}})
		requestDone <- err
	}()
	<-started
	warmDone := make(chan []simulation.Result, 1)
	go func() {
		results, _ := executor.waitForResults(context.Background(), []forecastTask{{key: "shared"}})
		warmDone <- results
	}()
	time.Sleep(10 * time.Millisecond)
	close(release)
	if err := <-requestDone; err != nil {
		t.Fatal(err)
	}
	if results := <-warmDone; len(results) != 1 || results[0].Iterations != 7 {
		t.Fatalf("warming results = %+v, want the request's result", results)
	}
	if got := calls.Load(); got != 1 {
		t.Fatalf("simulation calls = %d, want 1", got)
	}
}

func TestPrecacheForecastsSkipsUncatalogedConfiguredScope(t *testing.T) {
	store := &recordingStore{season: testSeasonData()}
	application := newApplicationWithForecastExecutor(store, Options{CurrentSeason: "2099", ForecastIterations: 20, Location: time.UTC}, newForecastExecutor(1, time.Second))
	if err := application.PrecacheForecasts(context.Background()); err != nil {
		t.Fatal(err)
	}
	if store.seasonReads != 0 {
		t.Fatalf("precache read uncataloged season %d times", store.seasonReads)
	}
}

func TestForecastExecutorRejectsWorkWhenCapacityIsFull(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	started := make(chan struct{})
	release := make(chan struct{})
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		close(started)
		<-release
		return simulation.Result{}, nil
	}
	finished := make(chan error, 1)
	go func() {
		_, err := executor.results(context.Background(), []forecastTask{{key: "first"}})
		finished <- err
	}()
	<-started
	_, err := executor.results(context.Background(), []forecastTask{{key: "second"}})
	if !errors.Is(err, errForecastOverloaded) {
		t.Fatalf("error = %v, want overload", err)
	}
	close(release)
	if err := <-finished; err != nil {
		t.Fatal(err)
	}
}

func TestForecastExecutorUsesAComputationDeadline(t *testing.T) {
	executor := newForecastExecutor(1, 5*time.Millisecond)
	executor.run = func(ctx context.Context, _ simulation.Request) (simulation.Result, error) {
		<-ctx.Done()
		return simulation.Result{}, ctx.Err()
	}
	_, err := executor.results(context.Background(), []forecastTask{{key: "slow"}})
	if !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("error = %v, want deadline exceeded", err)
	}
}

func TestForecastExecutorBoundsItsResultCache(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) { return simulation.Result{}, nil }
	for index := 0; index <= forecastResultCacheCapacity; index++ {
		if _, err := executor.results(context.Background(), []forecastTask{{key: string(rune(index))}}); err != nil {
			t.Fatal(err)
		}
	}
	if got := executor.cache.len(); got != forecastResultCacheCapacity {
		t.Fatalf("cache entries = %d, want %d", got, forecastResultCacheCapacity)
	}
}

func TestForecastExecutorEvictsTheLeastRecentlyUsedResult(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	var calls atomic.Int32
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		calls.Add(1)
		return simulation.Result{}, nil
	}
	fetch := func(key string) {
		t.Helper()
		if _, err := executor.results(context.Background(), []forecastTask{{key: key}}); err != nil {
			t.Fatal(err)
		}
	}
	for index := range forecastResultCacheCapacity {
		fetch(string(rune(index)))
	}
	fetch(string(rune(0))) // refresh the oldest entry
	fetch("new")           // evicts the next oldest, not the refreshed one
	before := calls.Load()
	fetch(string(rune(0)))
	if calls.Load() != before {
		t.Fatal("recently used entry was evicted")
	}
	fetch(string(rune(1)))
	if calls.Load() != before+1 {
		t.Fatal("least recently used entry was not evicted")
	}
}

func TestForecastExecutorKeepsPinnedBaselinesUnderScenarioTraffic(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	var calls atomic.Int32
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		calls.Add(1)
		return simulation.Result{Iterations: 3}, nil
	}
	executor.pinBaselines([]string{"baseline"})
	if _, err := executor.waitForResults(context.Background(), []forecastTask{{key: "baseline"}}); err != nil {
		t.Fatal(err)
	}
	for index := range 3 * forecastResultCacheCapacity {
		if _, err := executor.results(context.Background(), []forecastTask{{key: "scenario-" + string(rune(index))}}); err != nil {
			t.Fatal(err)
		}
	}
	before := calls.Load()
	if _, err := executor.results(context.Background(), []forecastTask{{key: "baseline"}}); err != nil {
		t.Fatal(err)
	}
	if calls.Load() != before {
		t.Fatal("scenario traffic evicted the pinned baseline")
	}
	if got := executor.cache.len(); got != forecastResultCacheCapacity+1 {
		t.Fatalf("cache entries = %d, want %d", got, forecastResultCacheCapacity+1)
	}

	executor.pinBaselines([]string{"next-baseline"})
	for index := range forecastResultCacheCapacity {
		if _, err := executor.results(context.Background(), []forecastTask{{key: "later-" + string(rune(index))}}); err != nil {
			t.Fatal(err)
		}
	}
	before = calls.Load()
	if _, err := executor.results(context.Background(), []forecastTask{{key: "baseline"}}); err != nil {
		t.Fatal(err)
	}
	if calls.Load() != before+1 {
		t.Fatal("a baseline from a previous revision stayed pinned")
	}
}

func TestForecastExecutorRunsIdenticalConcurrentMissesOnce(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	started := make(chan struct{})
	release := make(chan struct{})
	var calls atomic.Int32
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		if calls.Add(1) == 1 {
			close(started)
		}
		<-release
		return simulation.Result{Iterations: 9}, nil
	}
	const callers = 5
	var group sync.WaitGroup
	errs := make(chan error, callers)
	for range callers {
		group.Go(func() {
			results, err := executor.results(context.Background(), []forecastTask{{key: "same"}})
			if err == nil && results[0].Iterations != 9 {
				err = errors.New("follower did not get the shared result")
			}
			errs <- err
		})
	}
	<-started
	time.Sleep(20 * time.Millisecond)
	close(release)
	group.Wait()
	close(errs)
	for err := range errs {
		if err != nil {
			t.Fatal(err)
		}
	}
	if got := calls.Load(); got != 1 {
		t.Fatalf("simulation calls = %d, want 1 for identical concurrent misses", got)
	}
}

func TestForecastExecutorFollowersShareALeaderFailure(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	started := make(chan struct{})
	release := make(chan struct{})
	boom := errors.New("boom")
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		close(started)
		<-release
		return simulation.Result{}, boom
	}
	leader := make(chan error, 1)
	go func() {
		_, err := executor.results(context.Background(), []forecastTask{{key: "same"}})
		leader <- err
	}()
	<-started
	follower := make(chan error, 1)
	go func() {
		_, err := executor.results(context.Background(), []forecastTask{{key: "same"}})
		follower <- err
	}()
	time.Sleep(20 * time.Millisecond)
	close(release)
	if err := <-leader; !errors.Is(err, boom) {
		t.Fatalf("leader error = %v, want boom", err)
	}
	if err := <-follower; !errors.Is(err, boom) {
		t.Fatalf("follower error = %v, want boom", err)
	}
	// A failure is not cached: the next call calculates again.
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		return simulation.Result{Iterations: 1}, nil
	}
	if results, err := executor.results(context.Background(), []forecastTask{{key: "same"}}); err != nil || results[0].Iterations != 1 {
		t.Fatalf("retry = %+v, %v; want a fresh result", results, err)
	}
}

func TestForecastExecutorFollowerRecalculatesWhenLeaderIsCanceled(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	started := make(chan struct{})
	var calls atomic.Int32
	executor.run = func(ctx context.Context, _ simulation.Request) (simulation.Result, error) {
		if calls.Add(1) == 1 {
			close(started)
			<-ctx.Done()
			return simulation.Result{}, ctx.Err()
		}
		return simulation.Result{Iterations: 4}, nil
	}
	leaderCtx, cancel := context.WithCancel(context.Background())
	leader := make(chan error, 1)
	go func() {
		_, err := executor.results(leaderCtx, []forecastTask{{key: "same"}})
		leader <- err
	}()
	<-started
	follower := make(chan []simulation.Result, 1)
	go func() {
		results, _ := executor.results(context.Background(), []forecastTask{{key: "same"}})
		follower <- results
	}()
	time.Sleep(20 * time.Millisecond)
	cancel()
	if err := <-leader; !errors.Is(err, context.Canceled) {
		t.Fatalf("leader error = %v, want canceled", err)
	}
	if results := <-follower; len(results) != 1 || results[0].Iterations != 4 {
		t.Fatalf("follower results = %+v, want its own recalculation", results)
	}
}

func TestForecastExecutorSharesDuplicateKeysWithinOneCall(t *testing.T) {
	executor := newForecastExecutor(1, time.Second)
	var calls atomic.Int32
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		calls.Add(1)
		return simulation.Result{Iterations: 2}, nil
	}
	results, err := executor.results(context.Background(), []forecastTask{{key: "same"}, {key: "same"}})
	if err != nil {
		t.Fatal(err)
	}
	if calls.Load() != 1 || results[0].Iterations != 2 || results[1].Iterations != 2 {
		t.Fatalf("calls = %d, results = %+v; want one calculation shared by both", calls.Load(), results)
	}
}

func TestForecastExecutorRecordsRunInputs(t *testing.T) {
	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	previous := otel.GetTracerProvider()
	otel.SetTracerProvider(provider)
	t.Cleanup(func() {
		otel.SetTracerProvider(previous)
		_ = provider.Shutdown(context.Background())
	})

	executor := newForecastExecutor(1, time.Second)
	executor.run = func(context.Context, simulation.Request) (simulation.Result, error) {
		return simulation.Result{FixedCount: 2, Remaining: 3}, nil
	}
	request := simulation.Request{
		Model:         telemetryTestModel{},
		Teams:         []standings.Team{{ID: "a"}, {ID: "b"}},
		Games:         []standings.Game{{ID: "finished", Status: standings.CompletedStatus}, {ID: "future-1", Status: simulation.RemainingStatus}, {ID: "future-2", Status: simulation.RemainingStatus}, {ID: "future-3", Status: simulation.RemainingStatus}},
		XGoals:        map[string]forecast.ExpectedGoals{"finished": {}},
		Fixed:         map[string]simulation.Outcome{"future-1": simulation.HomeWin, "future-2": simulation.Draw},
		Iterations:    50000,
		PlayoffPlaces: 8,
	}
	if _, err := executor.results(withForecastTrigger(context.Background(), "post_sync"), []forecastTask{{key: "telemetry", request: request}}); err != nil {
		t.Fatal(err)
	}

	spans := exporter.GetSpans()
	parent := findSpan(t, spans, "forecast.run")
	attributes := spanAttributes(parent)
	if got := attributes["nwsl.forecast.trigger"].AsString(); got != "post_sync" {
		t.Errorf("nwsl.forecast.trigger = %q, want post_sync", got)
	}
	for key, want := range map[string]int{
		"nwsl.forecast.iteration_count":         50000,
		"nwsl.forecast.team_count":              2,
		"nwsl.forecast.fixture_count":           4,
		"nwsl.forecast.completed_fixture_count": 1,
		"nwsl.forecast.remaining_fixture_count": 3,
		"nwsl.forecast.fixed_assumption_count":  2,
		"nwsl.forecast.xg_observation_count":    1,
		"nwsl.forecast.playoff_place_count":     8,
	} {
		if got := int(attributes[key].AsInt64()); got != want {
			t.Errorf("%s = %d, want %d", key, got, want)
		}
	}
	modelIDs := attributes["nwsl.forecast.model_ids"].AsStringSlice()
	if len(modelIDs) != 1 || modelIDs[0] != "telemetry-test-v1" {
		t.Errorf("nwsl.forecast.model_ids = %q, want [telemetry-test-v1]", modelIDs)
	}
	if got := attributes["nwsl.forecast.fixed_assumption_count"].AsInt64(); got != 2 {
		t.Errorf("nwsl.forecast.fixed_assumption_count = %d, want 2", got)
	}
	for _, span := range spans {
		if span.Name == "forecast.simulation" {
			t.Fatal("forecast.simulation should be recorded on forecast.run instead")
		}
	}
}

func findSpan(t *testing.T, spans []tracetest.SpanStub, name string) tracetest.SpanStub {
	t.Helper()
	for _, span := range spans {
		if span.Name == name {
			return span
		}
	}
	t.Fatalf("span %q was not recorded; spans = %#v", name, spans)
	return tracetest.SpanStub{}
}

func spanAttributes(span tracetest.SpanStub) map[string]attribute.Value {
	values := make(map[string]attribute.Value, len(span.Attributes))
	for _, value := range span.Attributes {
		values[string(value.Key)] = value.Value
	}
	return values
}

func TestForecastHandlerSheds503WhenForecastCapacityIsFull(t *testing.T) {
	options := defaultOptions(Options{Rules: testRules(30), ForecastIterations: 20, ForecastConcurrency: 1, Location: time.UTC})
	application := &application{store: fakeStore{season: testSeasonData()}, options: options, forecasts: newForecastExecutor(1, time.Second)}
	application.forecasts.slots <- struct{}{}
	defer func() { <-application.forecasts.slots }()

	response := httptest.NewRecorder()
	application.forecast(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/forecast", nil))
	if response.Code != http.StatusServiceUnavailable {
		t.Fatalf("status = %d, want %d", response.Code, http.StatusServiceUnavailable)
	}
	if got := response.Header().Get("Retry-After"); got != "1" {
		t.Fatalf("Retry-After = %q, want 1", got)
	}
}

func TestForecastHandlerReturns503WhenForecastTimesOut(t *testing.T) {
	options := defaultOptions(Options{Rules: testRules(30), ForecastIterations: 20, ForecastTimeout: 5 * time.Millisecond, Location: time.UTC})
	executor := newForecastExecutor(options.ForecastConcurrency, options.ForecastTimeout)
	executor.run = func(ctx context.Context, _ simulation.Request) (simulation.Result, error) {
		<-ctx.Done()
		return simulation.Result{}, ctx.Err()
	}
	application := &application{store: fakeStore{season: testSeasonData()}, options: options, forecasts: executor}

	response := httptest.NewRecorder()
	application.forecast(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/forecast", nil))
	if response.Code != http.StatusServiceUnavailable {
		t.Fatalf("status = %d, want %d", response.Code, http.StatusServiceUnavailable)
	}
}

func TestForecastCapacityDoesNotBlockOrdinaryRoutes(t *testing.T) {
	options := Options{Rules: testRules(30), ForecastIterations: 20, ForecastConcurrency: 1, Location: time.UTC}
	executor := newForecastExecutor(1, time.Second)
	executor.slots <- struct{}{}
	defer func() { <-executor.slots }()
	handler := newHandlerWithForecastExecutor(fakeStore{season: testSeasonData()}, options, executor)

	for _, path := range []string{"/healthz", "/cache/status", "/seasons/2026/regular-season"} {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
		if response.Code != http.StatusOK {
			t.Errorf("%s status = %d, want %d", path, response.Code, http.StatusOK)
		}
	}
}
