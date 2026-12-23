//go:build e2e

package e2e

import (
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
func openScenario(t *testing.T, scenario string) *fixture {
	t.Helper()
	site := startStaticSite(t, scenario, t.TempDir(), e2eToday().Format(time.RFC3339))
	return &fixture{BaseURL: site + "/"}
}

// openSeason serves the scenario that cfg describes. The site is built once, so a test of
// what a result changes opens another scenario, which has the result.
func openSeason(t *testing.T, cfg seasonConfig) *fixture {
	t.Helper()
	f := openScenario(t, cfg.scenario)
	f.Games = cfg.games()
	return f
}
