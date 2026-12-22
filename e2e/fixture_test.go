//go:build e2e

package e2e

import (
	"context"
	"errors"
	"fmt"
	"os"
	"regexp"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"
)

// fixture is a running site.
type fixture struct {
	// BaseURL is the site's root, with a trailing slash.
	BaseURL string
	// Games has the regular season in progress, or just over, if openSeason opened it.
	Games []game
}

// URL returns the absolute URL for an app path such as "seasons".
func (f *fixture) URL(path string) string { return f.BaseURL + path }

// openScenario serves a scenario whose matches are dated from e2eToday.
func openScenario(t testing.TB, scenario string) *fixture {
	t.Helper()
	site := startStaticSite(t, scenario, t.TempDir(), e2eToday().Format(time.RFC3339))
	return &fixture{BaseURL: site + "/"}
}

// openSeason serves the scenario that cfg describes. The site is built once, so a test of
// what a result changes opens another scenario, which has the result.
func openSeason(t testing.TB, cfg seasonConfig) *fixture {
	t.Helper()
	f := openScenario(t, cfg.scenario)
	f.Games = cfg.games()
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

// sharedFixture returns one site, of halfSeason, for every test that needs no other.
// When a run includes a test in sharedFixtureTests, TestMain builds it before
// any test starts, so that building it doesn't compete with browsers for
// CPU; otherwise it is built on first use.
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
var sharedFixtureTests = []string{"TestPages", "TestJ1Pages", "TestColorThemes"}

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
	shared.fixture = openSeason(tb, halfSeason())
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
