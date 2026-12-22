//go:build e2e

package e2e

import (
	"context"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"go.opentelemetry.io/otel/attribute"

	"github.com/jrduncans/nwsl-season/internal/asatest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/config"
	"github.com/jrduncans/nwsl-season/internal/server"
)

// mountPrefix is the path the app is served under, as behind the production
// reverse proxy.
const mountPrefix = "/nwsl-season"

// currentSeason matches the default NWSL_SYNC_SEASON.
const currentSeason = "2026"

// The fixture is a 16-team double round robin with its first half played.
const (
	fixtureTeams       = 16
	fixtureGames       = fixtureTeams * (fixtureTeams - 1)
	fixturePlayedGames = fixtureGames / 2
)

// fixture is a running app backed by a temporary cache and a fake ASA.
type fixture struct {
	// ASA is the fake ASA API. Its recorded requests show whether a page
	// contacted the source. The static site has none.
	ASA *asatest.Server
	// Server is the composition under test; the scheduler is not started. The
	// static site has none.
	Server *server.Server
	// DBPath is the Go server's cache.
	DBPath string
	// BaseURL is the app's root, including the mount prefix and a trailing
	// slash.
	BaseURL string
	// Season is the current season that newFixture or newStaticFixture serves.
	// Journeys leave it nil and track their own changing copy.
	Season *asatest.Scenario
}

// URL returns the absolute URL for an app path such as "seasons".
func (f *fixture) URL(path string) string { return f.BaseURL + path }

// e2eForecastIterations is the number of simulated seasons per forecast.
// server.Build and every sync that changes forecast inputs warm every catalog
// model; at the production default (50,000) that warming dominated fixture
// setup. Simulations are seeded, so the pages stay deterministic.
const e2eForecastIterations = 1000

// testConfig returns a configuration for the current season's Regular Season
// with a fresh data directory. It sets fields rather than environment
// variables, because parallel tests cannot use t.Setenv.
func testConfig(t testing.TB) config.Config {
	t.Helper()
	cfg, err := config.FromEnvironment()
	if err != nil {
		t.Fatalf("config.FromEnvironment: %v", err)
	}
	cfg.DataDir = t.TempDir()
	cfg.DBPath = filepath.Join(cfg.DataDir, "nwsl-season.sqlite")
	cfg.SyncSeason = currentSeason
	cfg.SyncStage = "Regular Season"
	cfg.SyncTimeout = 30 * time.Second
	return cfg
}

// scenarioHalfSeason is halfSeason on the static site, with the past seasons that
// the season menu links to.
const scenarioHalfSeason = "half-season"

// halfSeason is a 16-team season with half of its games played by today.
//
// The 2026 Regular Season rules require a full inventory (16 teams, 240 games), so
// it is a double round robin: 30 rounds a week apart. Kickoffs are relative to today
// because the Go syncer stamps its operations with real time, and because pages
// depend on the browser's clock. The first round was 105 days ago, so the first 15
// rounds are played and the other half is ahead.
func halfSeason(today time.Time) *asatest.Scenario {
	start := today.UTC().Truncate(24*time.Hour).AddDate(0, 0, -105).Add(19 * time.Hour)
	season := asatest.Season(fixtureTeams, start)
	for i := range season.Games {
		// Season names the games after start's year, which may differ.
		season.Games[i].SeasonName = currentSeason
	}
	return seedPenalties(season.PlayThrough(start.AddDate(0, 0, 105), halfSeasonScore).WithXG(1))
}

// newStaticFixture serves halfSeason from the static site.
func newStaticFixture(t testing.TB) *fixture {
	t.Helper()
	f := openStaticFixture(t, scenarioHalfSeason)
	f.Season = halfSeason(e2eToday())
	return f
}

// openStaticFixture serves a scenario whose matches are dated from e2eToday.
func openStaticFixture(t testing.TB, scenario string) *fixture {
	t.Helper()
	site := startStaticSite(t, scenario, t.TempDir(), e2eToday().Format(time.RFC3339))
	return &fixture{BaseURL: site + "/"}
}

// newFixture fills the Go server's cache with halfSeason, by repeated CheckNow calls
// (see fillCache), and serves its handler under /nwsl-season/.
func newFixture(t testing.TB) *fixture {
	t.Helper()
	fake := asatest.New(t)
	today := time.Now()
	season := halfSeason(today)
	fake.Load(season)

	now := today.UTC().Truncate(24*time.Hour).AddDate(0, 0, -83).Add(19 * time.Hour)
	ctx, end := startSpan(t, "e2e.fixture.build", attribute.String("e2e.fixture", "half_season"))
	defer end()
	cfg := testConfig(t)
	srv, err := server.Build(ctx, cfg, server.Options{
		Logger:             slog.New(slog.NewTextHandler(io.Discard, nil)),
		ASABaseURL:         fake.URL(),
		StartScheduler:     false,
		Now:                func() time.Time { return now },
		ForecastIterations: e2eForecastIterations,
	})
	if err != nil {
		t.Fatalf("server.Build: %v", err)
	}
	t.Cleanup(func() {
		srv.Stop()
		srv.Wait()
		if err := srv.Close(); err != nil {
			t.Errorf("close server: %v", err)
		}
	})
	fillCache(ctx, t, srv, fake)

	mux := http.NewServeMux()
	mux.Handle(mountPrefix+"/", http.StripPrefix(mountPrefix, srv.Handler()))
	web := newBrowserServer(t, mux)

	f := &fixture{ASA: fake, Server: srv, DBPath: cfg.DBPath, BaseURL: web.URL + mountPrefix + "/", Season: season}
	assertXGCoverage(t, cfg.DBPath)
	return f
}

// shared holds the fixture that buildShared makes before any test runs.
var shared struct {
	once     sync.Once
	fixture  *fixture
	err      error
	mu       sync.Mutex
	cleanups []func()
}

// sharedFixture returns one fixture for every test that only reads it: the static
// site with staticPreview set, and otherwise the Go server.
// When a run includes a test in sharedFixtureTests, TestMain builds it before
// any test starts, so that filling its cache doesn't compete with browsers for
// CPU; otherwise it is built on first use. Go's fake ASA's
// requests are reset after the fill, so assertNoASARequests covers every
// reader.
func sharedFixture(t *testing.T) *fixture {
	t.Helper()
	testContext(t)
	ensureShared()
	if shared.fixture == nil {
		t.Fatalf("the shared fixture failed to build: %v", shared.err)
	}
	return shared.fixture
}

// sharedFixtureTests lists the top-level tests that call sharedFixture.
// Missing one only makes a filtered run build the fixture later.
var sharedFixtureTests = []string{"TestPages", "TestJ1CacheOnlyPages", "TestColorThemes"}

// runsSharedFixtureTest reports whether the -run pattern selects a test in
// sharedFixtureTests, matching top-level names only.
func runsSharedFixtureTest(pattern string) bool {
	if pattern == "" {
		return true
	}
	top, _, _ := strings.Cut(pattern, "/")
	re, err := regexp.Compile(top)
	if err != nil {
		return false
	}
	return slices.ContainsFunc(sharedFixtureTests, re.MatchString)
}

// ensureShared builds the shared fixture once; concurrent callers wait for it.
func ensureShared() { shared.once.Do(buildShared) }

// buildShared builds the shared fixture. closeShared releases it.
func buildShared() {
	ctx, span := tracer().Start(suiteCtx, "e2e.shared_fixture")
	defer span.End()
	tb := &suiteTB{ctx: ctx}
	defer func() {
		if failure := recover(); failure != nil {
			if _, ok := failure.(suiteFailure); !ok {
				panic(failure)
			}
		}
		shared.err = tb.err()
		if shared.err != nil {
			shared.fixture = nil
		}
	}()
	if staticPreview != "" {
		shared.fixture = newStaticFixture(tb)
		return
	}
	f := newFixture(tb)
	if len(f.ASA.Requests()) == 0 {
		tb.Fatal("CheckNow made no requests to the fake ASA; the cache was not filled from it")
	}
	f.ASA.ResetRequests()
	shared.fixture = f
}

// closeShared releases what buildShared built, newest first. TestMain calls
// it after every test has finished.
func closeShared() {
	shared.mu.Lock()
	cleanups := shared.cleanups
	shared.cleanups = nil
	shared.mu.Unlock()
	for i := len(cleanups) - 1; i >= 0; i-- {
		cleanups[i]()
	}
}

// suiteTB is the testing.TB that buildShared builds with, outside any test.
// Its cleanups and temporary directories last until closeShared; failures are
// collected for sharedFixture to report. It implements only what fixture
// construction uses: the embedded nil TB panics on anything else.
type suiteTB struct {
	testing.TB
	ctx      context.Context // carries the shared fixture's span
	mu       sync.Mutex
	failures []string
}

// suiteFailure unwinds buildShared after a Fatal.
type suiteFailure struct{}

func (*suiteTB) Helper() {}

func (s *suiteTB) Errorf(format string, args ...any) {
	message := fmt.Sprintf(format, args...)
	fmt.Fprintln(os.Stderr, "shared fixture:", message)
	s.mu.Lock()
	defer s.mu.Unlock()
	s.failures = append(s.failures, message)
}

func (s *suiteTB) Fatalf(format string, args ...any) {
	s.Errorf(format, args...)
	panic(suiteFailure{})
}

func (s *suiteTB) Fatal(args ...any) { s.Fatalf("%s", fmt.Sprint(args...)) }

func (s *suiteTB) err() error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if len(s.failures) == 0 {
		return nil
	}
	return errors.New(strings.Join(s.failures, "; "))
}

func (*suiteTB) Cleanup(f func()) {
	shared.mu.Lock()
	defer shared.mu.Unlock()
	shared.cleanups = append(shared.cleanups, f)
}

func (s *suiteTB) TempDir() string {
	dir, err := os.MkdirTemp("", "nwsl-e2e-shared-")
	if err != nil {
		s.Fatalf("create shared temporary directory: %v", err)
	}
	s.Cleanup(func() { _ = os.RemoveAll(dir) })
	return dir
}

// seedPenalties gives some completed games a converted penalty so the
// non-penalty basis in Explore and history, and the fixture npxG lines, differ
// from their all-shots values.
func seedPenalties(season *asatest.Scenario) *asatest.Scenario {
	for i, game := range season.Games {
		if game.Status != "FullTime" || game.HomeScore == nil || game.AwayScore == nil {
			continue
		}
		switch {
		case i%5 == 0 && *game.HomeScore > 0:
			season.WithPenalty(game.GameID, asatest.PenaltyPattern{HomeXG: .76, HomeGoals: 1, HomeShots: 1})
		case i%7 == 3 && *game.AwayScore > 0:
			season.WithPenalty(game.GameID, asatest.PenaltyPattern{AwayXG: .76, AwayGoals: 1, AwayShots: 1})
		}
	}
	return season
}

// maxFillChecks bounds fillCache. The fixture needs about ten checks.
const maxFillChecks = 40

// fillCache runs CheckNow until a check makes no further ASA request. Each
// check is bounded by the scheduler's per-tick source request budget (3 by
// default), and the planner works through the archived seasons' inventories
// before the current season's initial xG load. A single CheckNow therefore
// loads only games and teams, leaving every page without xG.
func fillCache(ctx context.Context, t testing.TB, srv *server.Server, fake *asatest.Server) {
	t.Helper()
	for range maxFillChecks {
		before := len(fake.Requests())
		if err := srv.CheckNow(ctx); err != nil {
			t.Fatalf("CheckNow: %v", err)
		}
		if len(fake.Requests()) == before {
			return
		}
	}
	t.Fatalf("the cache was still loading after %d CheckNow calls", maxFillChecks)
}

// assertXGCoverage checks the fixture cache directly so page layout changes
// cannot weaken the guarantee that every completed match has xG available.
func assertXGCoverage(t testing.TB, path string) {
	t.Helper()
	db, err := cache.Open(context.Background(), path)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	data, err := db.Season(context.Background(), currentSeason, "Regular Season")
	if err != nil {
		t.Fatal(err)
	}
	available := 0
	for _, xg := range data.XGoals {
		if xg.Availability == cache.XGAvailable {
			available++
		}
	}
	if available != fixturePlayedGames {
		t.Fatalf("fixture xG available for %d matches, want %d", available, fixturePlayedGames)
	}
}
