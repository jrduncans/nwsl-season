package app

import (
	"context"
	"database/sql"
	"errors"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// cmd/sync writes the cache from its own process and invalidates the edge as
// soon as it finishes. A page the server then renders from what it derived
// before must not be kept at the edge like a current one, since nothing
// invalidates it again.
func TestPagesNoticeAnotherProcessSync(t *testing.T) {
	ctx := context.Background()
	path := t.TempDir() + "/cache.sqlite"
	db, err := cache.Open(ctx, path)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	apptest.Seed(t, db, apptest.ScenarioNames()[0])
	application := NewApplication(db, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 20, EdgeCachePurge: true})
	if err := application.RebuildArchiveCaches(ctx); err != nil {
		t.Fatal(err)
	}
	page := func() *httptest.ResponseRecorder {
		t.Helper()
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season", nil))
		if response.Code != http.StatusOK {
			t.Fatalf("status = %d: %s", response.Code, response.Body.String())
		}
		return response
	}
	requireCache := func(response *httptest.ResponseRecorder, want string) {
		t.Helper()
		if got := response.Header().Get(edgeCacheControlHeader); got != want {
			t.Errorf("%s = %q, want %q", edgeCacheControlHeader, got, want)
		}
	}
	requireCache(page(), edgeCachePurgedExplorePage)

	other, err := cache.Open(ctx, path)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = other.Close() }()
	archive, err := other.HistoricalRegularSeasons(ctx)
	if err != nil {
		t.Fatal(err)
	}
	var team cache.Team
	for _, season := range archive {
		if len(season.Data.Teams) > 0 {
			first := season.Data.Teams[0]
			team = cache.Team{ASAID: first.ID, Name: "Renamed Rovers", ShortName: "Renamed Rovers", Abbreviation: "REN", RawJSON: "{}"}
			break
		}
	}
	sync := func() {
		t.Helper()
		now := time.Now().UTC()
		if _, err := other.UpsertTeams(ctx, []cache.Team{team}, cache.FullRefreshMetadata{Trigger: cache.SourceTriggerCLI, StartedAt: now, FinishedAt: now}); err != nil {
			t.Fatal(err)
		}
		// Rather than wait out the second requests share a revision read.
		application.app.revisionMemo.expire()
	}
	sync()

	stale := page()
	if strings.Contains(stale.Body.String(), team.Name) {
		t.Fatal("the request that noticed the sync waited for the rebuild")
	}
	requireCache(stale, degradedPageCache)
	application.app.exploreCache.wait(t)
	rebuilt := page()
	if !strings.Contains(rebuilt.Body.String(), team.Name) {
		t.Fatal("the rebuilt page is missing the other process's change")
	}
	requireCache(rebuilt, edgeCachePurgedExplorePage)

	// A sync that changes no rows leaves pages cached as usual.
	sync()
	requireCache(page(), edgeCachePurgedExplorePage)
}

// revisionStore is a store whose archive and revision a test moves, as another
// process's sync would.
type movingStore struct {
	archiveHTTPStore
	revision    int64
	revisionErr error
}

func (s *movingStore) Revisions(context.Context) (cache.Revisions, error) {
	return cache.Revisions{Archive: s.revision, Page: strconv.FormatInt(s.revision, 10)}, s.revisionErr
}

// marginArchive is one verified complete prior season, enough for a historical
// score comparison.
func marginArchive() []cache.HistoricalSeason {
	entry := competition.Entry{Season: "2025", Stage: "Regular Season", Inventory: &competition.InventoryExpectation{Teams: 2, GamesPerTeam: 1, Games: 1}}
	game := cache.Game{HomeTeamID: "alpha", AwayTeamID: "bravo", Status: standings.CompletedStatus, HomeScore: sql.NullInt64{Int64: 2, Valid: true}, AwayScore: sql.NullInt64{Valid: true}, KickoffUTC: "2025-10-31 19:00:00 UTC"}
	return []cache.HistoricalSeason{{Entry: entry, Readiness: &cache.SeasonReadinessSnapshot{Completeness: cache.InventoryCompletenessComplete, Scope: cache.SourceScope{Lifecycle: cache.SourceScopeCompleted}}, Data: cache.SeasonData{Games: []cache.Game{game}}}}
}

// The clinching pages' score history is derived from the archive too, and no
// Explore request need reach the server to replace it.
func TestScenarioHistoryNoticesAnotherProcessSync(t *testing.T) {
	store := &movingStore{revision: 1}
	app := &application{store: store}
	history := func() (scenarioHistory, bool) {
		degraded := new(atomic.Bool)
		return app.scenarioHistory(context.WithValue(context.Background(), degradedContextKey{}, degraded), "2026"), degraded.Load()
	}
	if got, degraded := history(); got.Scope != "" || degraded {
		t.Fatalf("history = %+v, degraded=%t, want none from an empty archive", got, degraded)
	}
	store.archive, store.revision = marginArchive(), 2
	app.revisionMemo.expire()
	if _, degraded := history(); !degraded {
		t.Fatal("a comparison the store has changed since was not degraded")
	}
	app.exploreCache.wait(t)
	if got, degraded := history(); got.Scope == "" || degraded {
		t.Fatalf("history = %+v, degraded=%t, want the other process's season", got, degraded)
	}
}

// When the server can't tell whether what it derived is current, pages still
// render but are not cached like current ones.
func TestUnreadableArchiveRevisionDegradesPages(t *testing.T) {
	store := &movingStore{archive: testArchive(t, map[string]archiveState{"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20}})}
	application := NewApplication(store, Options{ForecastIterations: 20})
	if err := application.RebuildArchiveCaches(context.Background()); err != nil {
		t.Fatal(err)
	}
	for _, failure := range []error{nil, errTransientLoad} {
		store.revisionErr = failure
		application.app.revisionMemo.expire()
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/scoring-table", nil))
		want := edgeCacheExplorePage
		if failure != nil {
			want = degradedPageCache
		}
		if response.Code != http.StatusOK || response.Header().Get(edgeCacheControlHeader) != want {
			t.Errorf("revision error %v: status = %d, %s = %q, want %q", failure, response.Code, edgeCacheControlHeader, response.Header().Get(edgeCacheControlHeader), want)
		}
	}
	// A build can't tell what it read, so it fails and keeps the last one.
	if err := application.RebuildArchiveCaches(context.Background()); !errors.Is(err, errTransientLoad) {
		t.Fatalf("rebuild = %v, want the revision failure", err)
	}
}
