package syncer

import (
	"context"
	"errors"
	"math"
	"reflect"
	"sync"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/asa"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/lifetime"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"go.opentelemetry.io/otel"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/codes"
	otellog "go.opentelemetry.io/otel/log"
	sdklog "go.opentelemetry.io/otel/sdk/log"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/sdk/trace/tracetest"
)

// Small transport/persistence fixtures use an uncataloged stage, so they do not
// pretend to be a complete historical NWSL regular season.
func TestRunIsIdempotentAndUpdatesGames(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)

	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{
			testGame("game-1", "FullTime", new(1), new(0)),
			testGame("game-2", "PreMatch", nil, nil),
		},
	}
	service := Service{ASA: &client, Store: db}

	first, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if got, want := client.gamesFilters.Status, "Abandoned,FullTime,PreMatch"; got != want {
		t.Fatalf("game status filter = %q, want %q", got, want)
	}
	if first.GamesUpserted != 2 || first.GamesDeleted != 0 {
		t.Fatalf("first run counts = %+v, want 2 upserted and 0 deleted", first)
	}
	if first.TeamsUpserted != 2 || first.TeamsInserted != 2 {
		t.Fatalf("first run team counts = %+v, want recovered catalog counts", first)
	}
	if !first.StoredRowsChanged {
		t.Fatal("first run stored rows without reporting it")
	}
	unchanged, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if unchanged.StoredRowsChanged {
		t.Fatalf("an unchanged run reported stored row changes: %+v", unchanged)
	}

	client.games[0] = testGame("game-1", "FullTime", new(2), new(2))
	client.games[0].LastUpdatedUTC = "2024-11-07 16:57:43 UTC"
	second, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if second.GamesUpserted != 2 || second.GamesDeleted != 0 {
		t.Fatalf("second run counts = %+v, want 2 upserted and 0 deleted", second)
	}
	if !second.StoredRowsChanged {
		t.Fatal("an updated game was not reported as a stored row change")
	}

	count := cachedGameCount(t, ctx, db, "2024", "Test Stage")
	if count != 2 {
		t.Fatalf("cached game count = %d, want 2", count)
	}

	game := cachedGame(t, ctx, db, "2024", "Test Stage", "game-1")
	if !game.HomeScore.Valid || game.HomeScore.Int64 != 2 {
		t.Fatalf("home score = %+v, want 2", game.HomeScore)
	}
	if !game.AwayScore.Valid || game.AwayScore.Int64 != 2 {
		t.Fatalf("away score = %+v, want 2", game.AwayScore)
	}
}

func TestMapGamesUsesKickoffWhenASAOmitLastUpdated(t *testing.T) {
	game := testGame("scheduled-game", "PreMatch", nil, nil)
	game.LastUpdatedUTC = ""

	mapped, err := mapGames(RunOptions{Season: "2024", Stage: "Test Stage"}, []asa.Game{game})
	if err != nil {
		t.Fatal(err)
	}
	if got, want := mapped[0].LastUpdatedUTC, game.DateTimeUTC; got != want {
		t.Fatalf("last updated timestamp = %q, want kickoff fallback %q", got, want)
	}
}

func TestRunRecordsDetailedTelemetry(t *testing.T) {
	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	previous := otel.GetTracerProvider()
	otel.SetTracerProvider(provider)
	t.Cleanup(func() {
		otel.SetTracerProvider(previous)
		_ = provider.Shutdown(context.Background())
	})

	service := Service{ASA: &fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}, Store: newTestDB(t)}
	if _, err := service.Run(context.Background(), RunOptions{
		Season: "2024", Stage: "Test Stage", ExpectedTeams: 2, GamesPerTeam: 1, Trigger: "cli",
	}); err != nil {
		t.Fatal(err)
	}

	span := findTelemetrySpan(t, exporter.GetSpans(), "sync.run")
	attributes := telemetryAttributes(span)
	if got := attributes["nwsl.sync.trigger"].AsString(); got != "cli" {
		t.Errorf("nwsl.sync.trigger = %q, want cli", got)
	}
	if got := attributes["nwsl.sync.games_seen"].AsInt64(); got != 1 {
		t.Errorf("nwsl.sync.games_seen = %d, want 1", got)
	}
	if got := attributes["nwsl.sync.expected_fixture_count"].AsInt64(); got != 1 {
		t.Errorf("nwsl.sync.expected_fixture_count = %d, want 1", got)
	}
	if got := attributes["nwsl.sync.partial_failure"].AsBool(); got {
		t.Error("nwsl.sync.partial_failure = true, want false")
	}
	if got := attributes["nwsl.cache.fixture_snapshot_id"].AsString(); got == "" {
		t.Error("nwsl.cache.fixture_snapshot_id is empty")
	}
}

func TestRunRecordsEachFailureAtItsOwningBoundary(t *testing.T) {
	traceExporter := tracetest.NewInMemoryExporter()
	traceProvider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(traceExporter))
	previousTraceProvider := otel.GetTracerProvider()
	otel.SetTracerProvider(traceProvider)
	logExporter := &syncerLogExporter{}
	logProvider := sdklog.NewLoggerProvider(sdklog.WithProcessor(sdklog.NewSimpleProcessor(logExporter)))
	previousLogProvider := otel.GetLoggerProvider()
	otel.SetLoggerProvider(logProvider)
	t.Cleanup(func() {
		otel.SetLoggerProvider(previousLogProvider)
		_ = logProvider.Shutdown(context.Background())
		otel.SetTracerProvider(previousTraceProvider)
		_ = traceProvider.Shutdown(context.Background())
	})

	service := Service{ASA: &fakeASA{
		teamsErr: errors.New("ASA teams unavailable"),
		games:    []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}, Store: newTestDB(t)}
	if _, err := service.Run(context.Background(), RunOptions{Season: "2024", Stage: "Test Stage"}); err == nil {
		t.Fatal("Run() error = nil, want fetch failure")
	}

	if len(logExporter.records) != 1 {
		t.Fatalf("exception log records = %d, want 1", len(logExporter.records))
	}
	if got := syncerLogAttribute(logExporter.records[0], "nwsl.error.code"); got != "sync.run" {
		t.Errorf("exception code = %q, want sync.run", got)
	}
	if got := syncerLogAttribute(logExporter.records[0], "exception.type"); got != telemetry.ErrorTypeUpstreamFailure {
		t.Errorf("fetch exception type = %q, want %q", got, telemetry.ErrorTypeUpstreamFailure)
	}
	if got := logExporter.records[0].Severity(); got != otellog.SeverityError {
		t.Errorf("fetch exception severity = %v, want ERROR", got)
	}
	span := findTelemetrySpan(t, traceExporter.GetSpans(), "sync.run")
	if span.Status.Code != codes.Error {
		t.Error("sync.run status is not error")
	}
	if got := telemetryAttributes(span)["error.type"].AsString(); got != telemetry.ErrorTypeUpstreamFailure {
		t.Errorf("sync.run error.type = %q, want %q", got, telemetry.ErrorTypeUpstreamFailure)
	}
	if got := telemetryAttributes(span)["nwsl.sync.outcome"].AsString(); got != "failure" {
		t.Errorf("sync.run outcome = %q, want failure", got)
	}

	if _, err := (Service{}).Run(context.Background(), RunOptions{Season: "2024", Stage: "Test Stage"}); err == nil {
		t.Fatal("Run() error = nil, want configuration failure")
	}
	if len(logExporter.records) != 2 {
		t.Fatalf("exception log records after two failed runs = %d, want 2", len(logExporter.records))
	}
	if got := syncerLogAttribute(logExporter.records[1], "nwsl.error.code"); got != "sync.run" {
		t.Errorf("direct failure exception code = %q, want sync.run", got)
	}
	if got := syncerLogAttribute(logExporter.records[1], "exception.type"); got != telemetry.ErrorTypeInvalidArgument {
		t.Errorf("direct failure exception type = %q, want %q", got, telemetry.ErrorTypeInvalidArgument)
	}

	conflictOptions := RunOptions{Season: "2024", Stage: "Test Stage"}
	conflictStore := newTestDB(t)
	acquired, err := conflictStore.TryAcquireSyncLease(context.Background(), leaseKey(conflictOptions), "other-process", time.Now().Add(time.Minute))
	if err != nil {
		t.Fatal(err)
	}
	if !acquired {
		t.Fatal("test lease was not acquired")
	}
	if _, err := (Service{ASA: &fakeASA{}, Store: conflictStore}).Run(context.Background(), conflictOptions); !errors.Is(err, cache.ErrSyncInProgress) {
		t.Fatalf("Run() error = %v, want ErrSyncInProgress", err)
	}
	if len(logExporter.records) != 2 {
		t.Fatalf("expected sync conflict emitted an exception; log records = %d, want 2", len(logExporter.records))
	}
	spans := traceExporter.GetSpans()
	conflictSpan := spans[len(spans)-1]
	if conflictSpan.Name != "sync.run" {
		t.Fatalf("last span = %q, want sync.run", conflictSpan.Name)
	}
	if conflictSpan.Status.Code != codes.Unset {
		t.Errorf("conflict span status = %v, want unset", conflictSpan.Status.Code)
	}
	conflictAttributes := telemetryAttributes(conflictSpan)
	if !conflictAttributes["nwsl.error.expected"].AsBool() {
		t.Error("conflict span error.expected = false, want true")
	}
	if got := conflictAttributes["nwsl.sync.outcome"].AsString(); got != "conflict" {
		t.Errorf("conflict span sync.outcome = %q, want conflict", got)
	}
}

func findTelemetrySpan(t *testing.T, spans []tracetest.SpanStub, name string) tracetest.SpanStub {
	t.Helper()
	for _, span := range spans {
		if span.Name == name {
			return span
		}
	}
	t.Fatalf("span %q was not recorded", name)
	return tracetest.SpanStub{}
}

func telemetryAttributes(span tracetest.SpanStub) map[string]attribute.Value {
	values := make(map[string]attribute.Value, len(span.Attributes))
	for _, value := range span.Attributes {
		values[string(value.Key)] = value.Value
	}
	return values
}

type syncerLogExporter struct {
	records []sdklog.Record
}

func (e *syncerLogExporter) Export(_ context.Context, records []sdklog.Record) error {
	e.records = append(e.records, records...)
	return nil
}

func (*syncerLogExporter) Shutdown(context.Context) error   { return nil }
func (*syncerLogExporter) ForceFlush(context.Context) error { return nil }

func syncerLogAttribute(record sdklog.Record, key string) string {
	value := ""
	record.WalkAttributes(func(attribute attribute.KeyValue) bool {
		if string(attribute.Key) == key {
			value = attribute.Value.AsString()
		}
		return true
	})
	return value
}

func TestEnsureVenueHistorySyncsMissingSeasonsOnce(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := &historyASA{calls: map[string]int{}}
	order := []string{}
	service := Service{ASA: client, Store: db, Qualification: orderedRefresher{order: &order, label: "qualification"}}
	if err := service.EnsureVenueHistory(ctx, "2026", "Test Stage", 2, time.Second); err != nil {
		t.Fatal(err)
	}
	if client.calls["2025"] != 1 || client.calls["2024"] != 1 {
		t.Fatalf("historical calls = %v, want one per season", client.calls)
	}
	if len(order) != 0 {
		t.Fatalf("historical sync ran derived calculations: %v", order)
	}
	if err := service.EnsureVenueHistory(ctx, "2026", "Test Stage", 2, time.Second); err != nil {
		t.Fatal(err)
	}
	if client.calls["2025"] != 1 || client.calls["2024"] != 1 {
		t.Fatalf("ready historical seasons were fetched again: %v", client.calls)
	}
}

func TestRunAutomaticallyPrunesHistoryWhenConfigured(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	service := Service{ASA: &client, Store: db, HistoryRetention: 90 * 24 * time.Hour}

	run, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if run.HistoryPrune == nil {
		t.Fatal("automatic history prune was not run")
	}
	if run.HistoryPruneError != "" {
		t.Fatalf("automatic history prune error = %q", run.HistoryPruneError)
	}
}

func TestRunRefreshesXGBeforeDerivedCalculations(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	order := []string{}
	client := traceASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))}, order: &order, xg: []asa.GameXGoals{{GameID: "game-1", HomeTeamID: "home", AwayTeamID: "away", HomeTeamXGoals: 1.2, AwayTeamXGoals: 0.6}}}
	service := Service{
		ASA:           &client,
		Store:         db,
		Qualification: orderedRefresher{order: &order, label: "qualification"},
		Scenarios:     orderedRefresher{order: &order, label: "scenarios"},
	}
	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}
	if want := []string{"xg", "qualification", "scenarios"}; !reflect.DeepEqual(order, want) {
		t.Fatalf("refresh order = %v, want %v", order, want)
	}
}

func TestRunRefreshesDerivedCalculationsAfterUnchangedInventory(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	order := []string{}
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	service := Service{
		ASA:           &client,
		Store:         db,
		Qualification: orderedRefresher{order: &order, label: "qualification"},
		Scenarios:     orderedRefresher{order: &order, label: "scenarios"},
	}

	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}
	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}
	if want := []string{"qualification", "scenarios", "qualification", "scenarios"}; !reflect.DeepEqual(order, want) {
		t.Fatalf("refresh order = %v, want %v", order, want)
	}
}

func TestMapXGoalsPreservesExpectedPoints(t *testing.T) {
	homePoints, awayPoints := 2.47, .367
	values, err := mapXGoals([]asa.GameXGoals{{GameID: "game-1", HomeTeamID: "home", AwayTeamID: "away", HomeTeamXGoals: 2.36, AwayTeamXGoals: 1.11, HomeXPoints: &homePoints, AwayXPoints: &awayPoints}})
	if err != nil {
		t.Fatal(err)
	}
	if len(values) != 1 || !values[0].HomeXPoints.Valid || !values[0].AwayXPoints.Valid {
		t.Fatalf("mapped values = %+v, want expected points", values)
	}
	if values[0].HomeXPoints.Float64 != homePoints || values[0].AwayXPoints.Float64 != awayPoints {
		t.Fatalf("expected points = %+v, want %.3f / %.3f", values[0], homePoints, awayPoints)
	}
}

func TestMapXGoalsValidatesExpectedPointsRange(t *testing.T) {
	floatPtr := func(value float64) *float64 { return &value }
	game := func(home, away float64) asa.GameXGoals {
		return asa.GameXGoals{GameID: "game-1", HomeTeamID: "home", AwayTeamID: "away", HomeTeamXGoals: 1.2, AwayTeamXGoals: 0.6, HomeXPoints: floatPtr(home), AwayXPoints: floatPtr(away)}
	}

	for _, points := range []struct {
		name       string
		home, away float64
	}{
		{name: "negative", home: -0.01, away: 1},
		{name: "above three", home: 3.01, away: 0},
		{name: "not a number", home: math.NaN(), away: 1},
		{name: "positive infinity", home: math.Inf(1), away: 1},
		{name: "negative infinity", home: math.Inf(-1), away: 1},
	} {
		t.Run(points.name, func(t *testing.T) {
			if _, err := mapXGoals([]asa.GameXGoals{game(points.home, points.away)}); err == nil {
				t.Fatal("mapXGoals succeeded with invalid expected points")
			}
		})
	}

	for _, points := range []struct {
		name       string
		home, away float64
	}{
		{name: "zero", home: 0, away: 0},
		{name: "three", home: 3, away: 3},
	} {
		t.Run(points.name, func(t *testing.T) {
			if _, err := mapXGoals([]asa.GameXGoals{game(points.home, points.away)}); err != nil {
				t.Fatalf("mapXGoals rejected boundary expected points: %v", err)
			}
		})
	}
}

func TestRunInvalidExpectedPointsPreservesLastGoodXGSnapshot(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	homePoints, awayPoints := 2.47, .367
	order := []string{}
	client := traceASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))}, order: &order, xg: []asa.GameXGoals{{GameID: "game-1", HomeTeamID: "home", AwayTeamID: "away", HomeTeamXGoals: 1.2, AwayTeamXGoals: 0.6, HomeXPoints: &homePoints, AwayXPoints: &awayPoints}}}
	service := Service{ASA: &client, Store: db}
	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}

	invalidPoints := 3.01
	client.xg[0].HomeXPoints = &invalidPoints
	run, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage", Force: true})
	if err != nil {
		t.Fatal(err)
	}
	if run.XGError == "" {
		t.Fatal("xG refresh error is empty after invalid expected points")
	}

	season, err := db.Season(ctx, "2024", "Test Stage")
	if err != nil {
		t.Fatal(err)
	}
	if len(season.XGoals) != 1 || season.XGoals[0].HomeXPoints.Float64 != homePoints || season.XGoals[0].AwayXPoints.Float64 != awayPoints {
		t.Fatalf("xG values = %+v, want prior good expected-points snapshot", season.XGoals)
	}
	audits, auditErr := db.SourceRefreshAudits(ctx, cache.SourceResourceGameXG, "2024", "Test Stage")
	if auditErr != nil || len(audits) < 2 || audits[0].Outcome != cache.SourceRefreshFailure {
		t.Fatalf("xG source audits = %+v, err=%v, want generalized failure after success", audits, auditErr)
	}
}

func TestRecalculateUsesCachedFixturesWithoutCallingASA(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	if _, err := (Service{ASA: &client, Store: db}).Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}
	lastSync, err := db.LastAttempt(ctx, "2024", "Test Stage")
	if err != nil {
		t.Fatal(err)
	}

	order := []string{}
	qualificationForced, scenariosForced := false, false
	service := Service{
		Store:         db,
		Qualification: orderedRefresher{order: &order, label: "qualification", forced: &qualificationForced},
		Scenarios:     orderedRefresher{order: &order, label: "scenarios", forced: &scenariosForced},
	}
	run, err := service.Recalculate(ctx, RecalculateOptions{Season: "2024", Stage: "Test Stage", Force: true})
	if err != nil {
		t.Fatal(err)
	}
	if want := []string{"qualification", "scenarios"}; !reflect.DeepEqual(order, want) {
		t.Fatalf("refresh order = %v, want %v", order, want)
	}
	if !run.QualificationRecalculated || !run.ScenarioRecalculated {
		t.Fatalf("recalculation flags = qualification %t scenarios %t, want both true", run.QualificationRecalculated, run.ScenarioRecalculated)
	}
	if !qualificationForced || !scenariosForced {
		t.Fatalf("force flags = qualification %t scenarios %t, want both true", qualificationForced, scenariosForced)
	}
	if client.teamsCalls != 1 || client.gamesCalls != 1 {
		t.Fatalf("ASA calls = teams %d games %d, want unchanged at 1 each", client.teamsCalls, client.gamesCalls)
	}
	after, err := db.LastAttempt(ctx, "2024", "Test Stage")
	if err != nil {
		t.Fatal(err)
	}
	if after == nil || lastSync == nil || after.ID != lastSync.ID {
		t.Fatalf("last sync changed from %+v to %+v", lastSync, after)
	}
}

func TestRecalculateCalculationsOutliveCallerButStopWithOwner(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	if _, err := (Service{ASA: &client, Store: db}).Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}

	owner, stopOwner := context.WithCancel(context.Background())
	defer stopOwner()
	caller, cancelCaller := context.WithTimeout(lifetime.Root(owner), time.Hour)
	defer cancelCaller()
	refresher := blockingRefresher{started: make(chan context.Context, 1)}
	service := Service{Store: db, Qualification: refresher, QualificationTimeout: time.Hour}
	done := make(chan cache.SyncRun, 1)
	go func() {
		run, _ := service.Recalculate(caller, RecalculateOptions{Season: "2024", Stage: "Test Stage", Force: true})
		done <- run
	}()

	calculation := <-refresher.started
	cancelCaller()
	select {
	case <-calculation.Done():
		t.Fatal("the caller's deadline ended a derived calculation")
	case <-time.After(50 * time.Millisecond):
	}
	stopOwner()
	select {
	case run := <-done:
		if run.QualificationError != context.Canceled.Error() {
			t.Fatalf("qualification error = %q, want %q", run.QualificationError, context.Canceled.Error())
		}
	case <-time.After(5 * time.Second):
		t.Fatal("owner shutdown did not stop the derived calculation")
	}
}

func TestRecalculateReportsCurrentDecisionsOnParentSpan(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	if _, err := (Service{ASA: &client, Store: db}).Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}

	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	previous := otel.GetTracerProvider()
	otel.SetTracerProvider(provider)
	t.Cleanup(func() {
		otel.SetTracerProvider(previous)
		_ = provider.Shutdown(context.Background())
	})

	service := Service{
		Store:         db,
		Qualification: currentRefresher{},
		Scenarios:     currentRefresher{},
	}
	if _, err := service.Recalculate(ctx, RecalculateOptions{Season: "2024", Stage: "Test Stage", Trigger: "scheduler", Reason: "preflight"}); err != nil {
		t.Fatal(err)
	}
	spans := exporter.GetSpans()
	if len(spans) != 1 || spans[0].Name != "sync.recalculate" {
		t.Fatalf("spans = %#v, want only sync.recalculate", spans)
	}
	attributes := map[string]attribute.Value{}
	for _, value := range spans[0].Attributes {
		attributes[string(value.Key)] = value.Value
	}
	for key, want := range map[string]string{
		"nwsl.sync.recalculate.reason":           "preflight",
		"nwsl.sync.qualification.outcome":        "current",
		"nwsl.sync.qualification.refresh_reason": "snapshot_current",
		"nwsl.sync.qualification.rules_version":  "rules-v1",
		"nwsl.sync.scenario.outcome":             "current",
		"nwsl.sync.scenario.refresh_reason":      "snapshot_current",
		"nwsl.sync.scenario.rules_version":       "rules-v1",
		"nwsl.sync.scenario.definition_version":  "definition-v1",
	} {
		if got := attributes[key].AsString(); got != want {
			t.Errorf("%s = %q, want %q", key, got, want)
		}
	}
	for key := range map[string]struct{}{
		"nwsl.sync.qualification_recalculated":     {},
		"nwsl.sync.qualification.refresh_required": {},
		"nwsl.sync.scenario_recalculated":          {},
		"nwsl.sync.scenario.refresh_required":      {},
	} {
		if got := attributes[key].AsBool(); got {
			t.Errorf("%s = true, want false", key)
		}
	}
	for key := range map[string]struct{}{
		"nwsl.sync.qualification.snapshot_checked": {},
		"nwsl.sync.qualification.snapshot_found":   {},
		"nwsl.sync.scenario.snapshot_checked":      {},
		"nwsl.sync.scenario.snapshot_found":        {},
	} {
		if got := attributes[key].AsBool(); !got {
			t.Errorf("%s = false, want true", key)
		}
	}
}

func TestRecalculateReportsCalculationLockWait(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	if _, err := (Service{ASA: &client, Store: db}).Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}
	exporter := tracetest.NewInMemoryExporter()
	provider := sdktrace.NewTracerProvider(sdktrace.WithSyncer(exporter))
	previous := otel.GetTracerProvider()
	otel.SetTracerProvider(provider)
	t.Cleanup(func() {
		otel.SetTracerProvider(previous)
		_ = provider.Shutdown(context.Background())
	})

	// Another calculation holds the lock for a while.
	const held = 50 * time.Millisecond
	calculationMu.Lock()
	done := make(chan error, 1)
	go func() {
		_, err := (Service{Store: db, Qualification: currentRefresher{}, Scenarios: currentRefresher{}}).Recalculate(ctx, RecalculateOptions{Season: "2024", Stage: "Test Stage", Trigger: "scheduler", Reason: "preflight"})
		done <- err
	}()
	time.Sleep(held)
	calculationMu.Unlock()
	if err := <-done; err != nil {
		t.Fatal(err)
	}
	spans := exporter.GetSpans()
	if len(spans) != 1 {
		t.Fatalf("spans = %#v, want only sync.recalculate", spans)
	}
	for _, value := range spans[0].Attributes {
		if value.Key == "nwsl.sync.calculation_lock_wait_ms" {
			// The goroutine starts waiting a little after the hold begins.
			if got := value.Value.AsInt64(); got < held.Milliseconds()/2 {
				t.Errorf("calculation lock wait = %dms, want about %dms", got, held.Milliseconds())
			}
			return
		}
	}
	t.Error("sync.recalculate has no nwsl.sync.calculation_lock_wait_ms")
}

func TestRunAllowsConsecutiveSyncs(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)

	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	service := Service{ASA: &client, Store: db}

	first, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if client.teamsCalls != 1 || client.gamesCalls != 1 {
		t.Fatalf("ASA calls after first run = teams %d games %d, want 1 and 1", client.teamsCalls, client.gamesCalls)
	}

	client.games[0] = testGame("game-1", "FullTime", new(3), new(0))
	client.games[0].LastUpdatedUTC = "2024-11-07 16:57:43 UTC"
	second, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if second.ID == first.ID {
		t.Fatalf("second run ID = %d, want a new sync after %d", second.ID, first.ID)
	}
	if client.teamsCalls != 1 || client.gamesCalls != 2 {
		t.Fatalf("ASA calls after second run = teams %d games %d, want 1 and 2", client.teamsCalls, client.gamesCalls)
	}

	game := cachedGame(t, ctx, db, "2024", "Test Stage", "game-1")
	if !game.HomeScore.Valid || game.HomeScore.Int64 != 3 {
		t.Fatalf("home score = %+v, want refreshed score 3", game.HomeScore)
	}
}

func TestRunHardDeletesMissingGamesAfterConfirmingFetch(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{
			testGame("game-1", "FullTime", new(1), new(0)),
			testGame("game-2", "PreMatch", nil, nil),
		},
	}
	clock := time.Date(2026, 1, 1, 12, 0, 0, 0, time.UTC)
	service := Service{ASA: &client, Store: db, Now: func() time.Time { return clock }}

	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}

	client.games = []asa.Game{testGame("game-1", "FullTime", new(1), new(0))}
	clock = clock.Add(time.Hour)
	run, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if run.GamesDeleted != 0 || cachedGameCount(t, ctx, db, "2024", "Test Stage") != 2 {
		t.Fatalf("first omission deleted games = %d", run.GamesDeleted)
	}
	clock = clock.Add(time.Hour)
	run, err = service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if run.GamesDeleted != 1 {
		t.Fatalf("deleted games = %d, want 1", run.GamesDeleted)
	}

	count := cachedGameCount(t, ctx, db, "2024", "Test Stage")
	if count != 1 {
		t.Fatalf("cached game count = %d, want 1", count)
	}
}

func TestRunRejectsIncompleteKnownScheduleAndPreservesExistingRows(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{
			testGame("game-1", "FullTime", new(1), new(0)),
			testGame("game-2", "PreMatch", nil, nil),
		},
	}
	service := Service{ASA: &client, Store: db}
	options := RunOptions{Season: "2024", Stage: "Test Stage", ExpectedTeams: 2, GamesPerTeam: 2}

	if _, err := service.Run(ctx, options); err != nil {
		t.Fatal(err)
	}
	client.games = []asa.Game{testGame("game-1", "FullTime", new(1), new(0))}
	if _, err := service.Run(ctx, options); err == nil {
		t.Fatal("Run() error = nil, want incomplete schedule validation error")
	}
	if client.gamesCalls != 2 {
		t.Fatalf("season game calls = %d, want one request per full operation", client.gamesCalls)
	}

	if count := cachedGameCount(t, ctx, db, "2024", "Test Stage"); count != 2 {
		t.Fatalf("cached game count = %d, want original 2-game schedule preserved", count)
	}
	audits, err := db.SourceRefreshAudits(ctx, cache.SourceResourceGames, "2024", "Test Stage")
	if err != nil {
		t.Fatal(err)
	}
	if len(audits) < 2 || audits[0].Outcome != cache.SourceRefreshFailure {
		t.Fatalf("source audits = %+v, want failed validation attempt", audits)
	}
}

func TestRunRejectsEmptyGamesAndPreservesExistingRows(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	service := Service{ASA: &client, Store: db}

	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}

	client.games = []asa.Game{}
	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err == nil {
		t.Fatal("err = nil, want validation error")
	}

	count := cachedGameCount(t, ctx, db, "2024", "Test Stage")
	if count != 1 {
		t.Fatalf("cached game count = %d, want existing row preserved", count)
	}

	audits, err := db.SourceRefreshAudits(ctx, cache.SourceResourceGames, "2024", "Test Stage")
	if err != nil {
		t.Fatal(err)
	}
	if len(audits) < 2 || audits[0].Outcome != cache.SourceRefreshFailure {
		t.Fatalf("source audits = %+v, want failure", audits)
	}
}

func TestRunRejectsSelfFixtureAndPreservesExistingRows(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	service := Service{ASA: &client, Store: db}

	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}

	selfFixture := testGame("game-2", "FullTime", new(2), new(0))
	selfFixture.AwayTeamID = selfFixture.HomeTeamID
	client.games = []asa.Game{selfFixture}
	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err == nil {
		t.Fatal("err = nil, want self-fixture validation error")
	}

	if count := cachedGameCount(t, ctx, db, "2024", "Test Stage"); count != 1 {
		t.Fatalf("cached game count = %d, want previous fixture set unchanged", count)
	}
	game := cachedGame(t, ctx, db, "2024", "Test Stage", "game-1")
	if !game.HomeScore.Valid || game.HomeScore.Int64 != 1 || !game.AwayScore.Valid || game.AwayScore.Int64 != 0 {
		t.Fatalf("cached game = %+v, want previous successful fixture", game)
	}

	audits, err := db.SourceRefreshAudits(ctx, cache.SourceResourceGames, "2024", "Test Stage")
	if err != nil {
		t.Fatal(err)
	}
	if len(audits) < 2 || audits[0].Outcome != cache.SourceRefreshFailure {
		t.Fatalf("source audits = %+v, want recorded failure", audits)
	}
}

func TestRunRecordsFetchFailureAndPreservesExistingRows(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{
		teams: testTeams(),
		games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))},
	}
	service := Service{ASA: &client, Store: db}

	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err != nil {
		t.Fatal(err)
	}

	client.gamesErr = errors.New("upstream down")
	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err == nil {
		t.Fatal("err = nil, want fetch error")
	}

	count := cachedGameCount(t, ctx, db, "2024", "Test Stage")
	if count != 1 {
		t.Fatalf("cached game count = %d, want existing row preserved", count)
	}
}

func TestRunAllowsSyncAfterFailedAttempt(t *testing.T) {
	ctx := context.Background()
	db := newTestDB(t)
	client := fakeASA{teams: testTeams(), games: []asa.Game{testGame("game-1", "FullTime", new(1), new(0))}}
	service := Service{ASA: &client, Store: db}

	client.teamsErr = errors.New("upstream down")
	if _, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"}); err == nil {
		t.Fatal("first run error = nil, want failure")
	}
	if client.teamsCalls != 1 {
		t.Fatalf("teams calls = %d, want 1", client.teamsCalls)
	}

	client.teamsErr = nil
	run, err := service.Run(ctx, RunOptions{Season: "2024", Stage: "Test Stage"})
	if err != nil {
		t.Fatal(err)
	}
	if run.Outcome != "success" || client.teamsCalls != 2 || client.gamesCalls != 2 {
		t.Fatalf("retry run = %+v; calls teams=%d games=%d, want successful second attempt", run, client.teamsCalls, client.gamesCalls)
	}
}

func cachedGameCount(t *testing.T, ctx context.Context, db *cache.DB, season, stage string) int {
	t.Helper()
	data, err := db.Season(ctx, season, stage)
	if err != nil {
		t.Fatal(err)
	}
	return len(data.Games)
}

func cachedGame(t *testing.T, ctx context.Context, db *cache.DB, season, stage, id string) cache.Game {
	t.Helper()
	data, err := db.Season(ctx, season, stage)
	if err != nil {
		t.Fatal(err)
	}
	for _, game := range data.Games {
		if game.ASAID == id {
			return game
		}
	}
	t.Fatalf("cached game %q not found", id)
	return cache.Game{}
}

func newTestDB(t *testing.T) *cache.DB {
	t.Helper()
	db, err := cache.Open(context.Background(), t.TempDir()+"/cache.sqlite")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := db.Close(); err != nil {
			t.Fatal(err)
		}
	})
	return db
}

type fakeASA struct {
	mu            sync.Mutex
	teams         []asa.Team
	teamsErr      error
	teamsCalls    int
	games         []asa.Game
	gameResponses [][]asa.Game
	gamesErr      error
	gamesCalls    int
	gamesFilters  asa.GamesFilters
	targetGames   map[string][]asa.Game
	targetErrors  map[string]error
	targetCalls   map[string]int
}

type historyASA struct{ calls map[string]int }

func (f *historyASA) Teams(context.Context, asa.TeamsFilters) ([]asa.Team, error) {
	return testTeams(), nil
}

func (f *historyASA) Games(_ context.Context, filters asa.GamesFilters) ([]asa.Game, error) {
	f.calls[filters.SeasonName]++
	game := testGame("game-"+filters.SeasonName, "FullTime", new(2), new(1))
	game.SeasonName = filters.SeasonName
	return []asa.Game{game}, nil
}

func (f *historyASA) GameXGoals(_ context.Context, filters asa.XGoalsFilters) ([]asa.GameXGoals, error) {
	return []asa.GameXGoals{{GameID: "game-" + filters.SeasonName, HomeTeamID: "home", AwayTeamID: "away", HomeTeamXGoals: 1.5, AwayTeamXGoals: .8}}, nil
}

type traceASA struct {
	fakeASA
	order *[]string
	xg    []asa.GameXGoals
}

func (f *traceASA) GameXGoals(context.Context, asa.XGoalsFilters) ([]asa.GameXGoals, error) {
	*f.order = append(*f.order, "xg")
	return f.xg, nil
}

type orderedRefresher struct {
	order  *[]string
	label  string
	forced *bool
}

type currentRefresher struct{}

// blockingRefresher reports its calculation context, then runs until that
// context ends.
type blockingRefresher struct {
	started chan context.Context
}

func (r blockingRefresher) Refresh(ctx context.Context, _ cache.SyncRun, _ []cache.Team, _ []cache.Game, _ bool) (cache.DerivedRefreshResult, error) {
	r.started <- ctx
	<-ctx.Done()
	return cache.DerivedRefreshResult{Recalculated: true, Required: true, Reason: "forced"}, ctx.Err()
}

func (currentRefresher) Refresh(context.Context, cache.SyncRun, []cache.Team, []cache.Game, bool) (cache.DerivedRefreshResult, error) {
	return cache.DerivedRefreshResult{
		Reason: "snapshot_current", SnapshotChecked: true, SnapshotFound: true,
		RulesVersion: "rules-v1", DefinitionVersion: "definition-v1",
	}, nil
}

func (r orderedRefresher) Refresh(_ context.Context, _ cache.SyncRun, _ []cache.Team, _ []cache.Game, force bool) (cache.DerivedRefreshResult, error) {
	*r.order = append(*r.order, r.label)
	if r.forced != nil {
		*r.forced = force
	}
	return cache.DerivedRefreshResult{Recalculated: true, Required: true, Reason: "forced"}, nil
}

func (f *fakeASA) Teams(context.Context, asa.TeamsFilters) ([]asa.Team, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.teamsCalls++
	if f.teamsErr != nil {
		return nil, f.teamsErr
	}
	return f.teams, nil
}

func (f *fakeASA) Games(_ context.Context, filters asa.GamesFilters) ([]asa.Game, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.gamesCalls++
	f.gamesFilters = filters
	if filters.GameID != "" {
		if f.targetCalls == nil {
			f.targetCalls = make(map[string]int)
		}
		f.targetCalls[filters.GameID]++
		if err := f.targetErrors[filters.GameID]; err != nil {
			return nil, err
		}
		return f.targetGames[filters.GameID], nil
	}
	if f.gamesErr != nil {
		return nil, f.gamesErr
	}
	if len(f.gameResponses) > 0 {
		games := f.gameResponses[0]
		f.gameResponses = f.gameResponses[1:]
		return games, nil
	}
	return f.games, nil
}

func testTeams() []asa.Team {
	return []asa.Team{
		{TeamID: "home", TeamName: "Home FC", TeamShortName: "Home", TeamAbbreviation: "HOM", RawJSON: `{"team_id":"home","extra":"kept"}`},
		{TeamID: "away", TeamName: "Away FC", TeamShortName: "Away", TeamAbbreviation: "AWY", RawJSON: `{"team_id":"away"}`},
	}
}

func testGame(id, status string, homeScore, awayScore *int) asa.Game {
	return asa.Game{
		GameID:         id,
		DateTimeUTC:    "2024-11-03 22:30:00 UTC",
		HomeScore:      homeScore,
		AwayScore:      awayScore,
		HomeTeamID:     "home",
		AwayTeamID:     "away",
		SeasonName:     "2024",
		Status:         status,
		LastUpdatedUTC: "2024-11-07 15:57:43 UTC",
		RawJSON:        `{"game_id":"` + id + `","extra":"kept"}`,
	}
}

func TestMapGamesPreservesKnockoutFactsAndRejectsIncompatiblePairs(t *testing.T) {
	extraTime, penalties := false, true
	homePenalties, awayPenalties := 5, 4
	game := testGame("knockout", "FullTime", new(1), new(1))
	game.ExtraTime, game.Penalties = &extraTime, &penalties
	game.HomePenalties, game.AwayPenalties = &homePenalties, &awayPenalties
	mapped, err := mapGames(RunOptions{Season: "2024", Stage: "Test Stage"}, []asa.Game{game})
	if err != nil || len(mapped) != 1 || !mapped[0].ExtraTime.Valid || mapped[0].ExtraTime.Bool || !mapped[0].Penalties.Valid || !mapped[0].Penalties.Bool || !mapped[0].HomePenalties.Valid || mapped[0].HomePenalties.Int64 != 5 || !mapped[0].AwayPenalties.Valid || mapped[0].AwayPenalties.Int64 != 4 {
		t.Fatalf("mapped=%+v,%v", mapped, err)
	}
	zero := 0
	for _, sentinel := range []asa.Game{
		func() asa.Game {
			value := game
			value.Penalties, value.HomePenalties, value.AwayPenalties = nil, &zero, &zero
			return value
		}(),
		func() asa.Game {
			value := game
			no := false
			value.Penalties, value.HomePenalties, value.AwayPenalties = &no, &zero, &zero
			return value
		}(),
	} {
		mapped, err := mapGames(RunOptions{Season: "2024", Stage: "Test Stage"}, []asa.Game{sentinel})
		if err != nil || len(mapped) != 1 || mapped[0].HomePenalties.Valid || mapped[0].AwayPenalties.Valid || mapped[0].RawJSON != sentinel.RawJSON {
			t.Fatalf("sentinel normalization = %+v, %v", mapped, err)
		}
	}
	for _, invalid := range []asa.Game{
		func() asa.Game { value := game; value.HomePenalties, value.AwayPenalties = nil, nil; return value }(),
		func() asa.Game { value := game; falseValue := false; value.Penalties = &falseValue; return value }(),
		func() asa.Game { value := game; value.AwayPenalties = nil; return value }(),
		func() asa.Game { value := game; negative := -1; value.HomePenalties = &negative; return value }(),
		func() asa.Game {
			value := game
			no := false
			value.Penalties, value.HomePenalties, value.AwayPenalties = &no, &zero, new(1)
			return value
		}(),
		func() asa.Game {
			value := game
			value.Penalties, value.HomePenalties, value.AwayPenalties = nil, &zero, new(1)
			return value
		}(),
		func() asa.Game {
			value := game
			no := false
			value.Penalties, value.HomePenalties, value.AwayPenalties = &no, &zero, nil
			return value
		}(),
	} {
		if _, err := mapGames(RunOptions{Season: "2024", Stage: "Test Stage"}, []asa.Game{invalid}); err == nil {
			t.Fatalf("invalid mapped game accepted: %+v", invalid)
		}
	}
}
