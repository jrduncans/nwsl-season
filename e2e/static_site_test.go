//go:build e2e

package e2e

import (
	"encoding/json"
	"net/http"
	"regexp"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	playwright "github.com/mxschmitt/playwright-go"
)

const staticStandings = "/seasons/2016/regular-season"

// staticCupFinal is a made-up final of the current season that hasn't been
// played. The test program adds it for what a stage with matches left does.
const staticCupFinal = "/seasons/2026/challenge-cup-final"

// TestStaticSite covers how the site answers addresses, and what it leaves to the browser
// because a page can't know the time it's read at.
func TestStaticSite(t *testing.T) {
	t.Parallel()
	site := startStaticSite(t)
	expect := playwright.NewPlaywrightAssertions()

	t.Run("redirects", func(t *testing.T) {
		t.Parallel()
		page := newPage(t, Desktop)
		for from, to := range map[string]string{
			"/": staticStandings,
			// Cloudflare drops a last slash.
			"/community/":                         "/community",
			staticStandings + "/model-evaluation": "/model-evaluation",
			// A wildcard rule. Browsers carry what follows the # along.
			staticStandings + "/clinching/portland-thorns#pick=1": staticStandings + "#pick=1",
		} {
			visit(t, page, site+from)
			if got := page.URL(); got != site+to {
				t.Errorf("%s led to %s, want %s", from, got, site+to)
			}
		}
	})

	t.Run("fetch time", func(t *testing.T) {
		t.Parallel()
		const zone = "Asia/Tokyo"
		location, err := time.LoadLocation(zone)
		if err != nil {
			t.Fatal(err)
		}
		page := newPageWith(t, pageOptions{Viewport: Desktop, Timezone: zone})
		visit(t, page, site+staticStandings)
		assertLastFetched(t, page, location)
	})

	// A page can't know when it's built whether a result is late, so
	// last-fetched.js reads the stage's kickoffs from /last-fetched.json.
	t.Run("late results", func(t *testing.T) {
		t.Parallel()
		kickoff := staticUnplayedKickoff(t, site, "2026/challenge-cup-final")
		for _, test := range []struct {
			name   string
			after  time.Duration
			hidden bool
		}{
			{"while the match may still be on", 2 * time.Hour, true},
			{"once the match should have finished", 3 * time.Hour, false},
			{"once the match was likely postponed", 73 * time.Hour, true},
		} {
			for _, path := range []string{staticCupFinal, staticCupFinal + "/fixtures"} {
				page := newPageWith(t, pageOptions{Viewport: Desktop, OwnClock: true})
				if err := page.Clock().Install(playwright.ClockInstallOptions{Time: kickoff.Add(test.after).UnixMilli()}); err != nil {
					t.Fatalf("install clock: %v", err)
				}
				visit(t, page, site+path)
				// The script shows the fetch time and decides on the notice at once.
				if err := expect.Locator(page.Locator("[data-last-fetched]")).ToBeVisible(); err != nil {
					t.Fatal(err)
				}
				notice := expect.Locator(page.Locator("[data-results-due-in]"))
				err := notice.ToBeVisible()
				if test.hidden {
					err = notice.ToBeHidden()
				}
				if err != nil {
					t.Errorf("%s, %s: %v", path, test.name, err)
				}
			}
		}
		// A finished stage has no notice.
		page := newPage(t, Desktop)
		visit(t, page, site+staticStandings)
		if err := expect.Locator(page.Locator("[data-results-due-in]")).ToHaveCount(0); err != nil {
			t.Error(err)
		}
	})

	// Explore's data files have versions in their names, which the pages find in
	// current.json. A view that explore.js opens has its own page to come back to.
	t.Run("explore", func(t *testing.T) {
		t.Parallel()
		page := newPage(t, Desktop)
		visit(t, page, site+"/explore/scoring-trend")
		drawn := func(view string) {
			t.Helper()
			if err := expect.Locator(page.Locator(`canvas[data-chart="` + view + `"]`)).ToBeVisible(); err != nil {
				t.Fatalf("%s: %v", view, err)
			}
			if err := expect.Locator(page.Locator("[data-explore-unavailable]")).ToBeHidden(); err != nil {
				t.Fatalf("%s: %v", view, err)
			}
		}
		drawn("trend")
		if err := page.Locator(`[data-group-choice="profile"]`).Click(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Page(page).ToHaveURL(site + "/explore/rankings"); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator(`[data-view-choice="season-trend"]`).Click(); err != nil {
			t.Fatal(err)
		}
		drawn("season-trend")
		if _, err := page.Locator("[data-trend-team]").SelectOption(playwright.SelectOptionValues{Labels: &[]string{"Washington Spirit"}}); err != nil {
			t.Fatal(err)
		}
		const spirit = "/explore/match-by-match/washington-spirit"
		if err := expect.Page(page).ToHaveURL(site + spirit); err != nil {
			t.Fatal(err)
		}
		visit(t, page, site+spirit)
		drawn("season-trend")
		if err := expect.Locator(page.Locator("[data-trend-team-name]")).ToHaveText("Washington Spirit"); err != nil {
			t.Error(err)
		}
		if err := page.Locator(`[data-view-choice="head-to-head"]`).Click(); err != nil {
			t.Fatal(err)
		}
		drawn("head-to-head")
		if _, err := page.Locator("[data-h2h-opponent]").SelectOption(playwright.SelectOptionValues{Values: &[]string{"Pk5LeeNqOW"}}); err != nil {
			t.Fatal(err)
		}
		const pair = "/explore/head-to-head/washington-spirit/portland-thorns"
		if err := expect.Page(page).ToHaveURL(site + pair); err != nil {
			t.Fatal(err)
		}
		visit(t, page, site+pair)
		drawn("head-to-head")
		if err := expect.Page(page).ToHaveTitle(regexp.MustCompile("^Washington Spirit vs Portland Thorns FC")); err != nil {
			t.Error(err)
		}
	})

	// A new version of the site takes a few seconds to reach all of Cloudflare, so
	// current.json can name a data file that isn't there yet.
	t.Run("explore data that is late", func(t *testing.T) {
		t.Parallel()
		isData := func(url string) bool { return strings.Contains(url, "/explore/data/") }
		page := newPageWith(t, pageOptions{Viewport: Desktop, ExpectedErrorURL: isData})
		var versions atomic.Int32
		if err := page.Route("**/explore/data/current.json", func(route playwright.Route) {
			versions.Add(1)
			_ = route.Continue()
		}); err != nil {
			t.Fatal(err)
		}
		// Each is missing the first time.
		for _, file := range []string{"all", "non-penalty"} {
			var asked atomic.Bool
			if err := page.Route("**/explore/data/"+file+".*.json", func(route playwright.Route) {
				if asked.Swap(true) {
					_ = route.Continue()
					return
				}
				_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(http.StatusNotFound)})
			}); err != nil {
				t.Fatal(err)
			}
		}
		if _, err := page.Goto(site + "/explore/scoring-trend"); err != nil {
			t.Fatal(err)
		}
		patient := playwright.LocatorAssertionsToHaveAttributeOptions{Timeout: playwright.Float(15_000)}
		if err := expect.Locator(page.Locator("[data-explore]")).ToHaveAttribute("data-other-basis", "ready", patient); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(`canvas[data-chart="trend"]`)).ToBeVisible(); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(page.Locator("[data-explore-unavailable]")).ToBeHidden(); err != nil {
			t.Error(err)
		}
		// Only the files that must match each other need their names read again.
		if got := versions.Load(); got != 2 {
			t.Errorf("read current.json %d times, want 2", got)
		}
	})

	// One file answers every unknown address, so its links can't depend on how
	// deep the address is. newPage fails the test if a style or script is missing.
	t.Run("unknown address", func(t *testing.T) {
		t.Parallel()
		unknown := site + "/seasons/2016/no/such/page"
		page := newPageWith(t, pageOptions{Viewport: Mobile, ExpectedErrorURL: func(url string) bool { return url == unknown }})
		response, err := page.Goto(unknown)
		if err != nil {
			t.Fatal(err)
		}
		if response.Status() != http.StatusNotFound {
			t.Errorf("status = %d", response.Status())
		}
		if err := expect.Locator(page.Locator("h1")).ToHaveText("Page not found"); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)
		if err := page.Locator(".error-card a").Click(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Page(page).ToHaveURL(site + staticStandings); err != nil {
			t.Error(err)
		}
	})

	// A finished season's match pages have the outlook too.
	t.Run("past match outlook", func(t *testing.T) {
		t.Parallel()
		page := newPage(t, Desktop)
		visit(t, page, site+staticStandings+"/fixtures")
		if err := page.Locator(`a[href^="matches/"]`).First().Click(); err != nil {
			t.Fatal(err)
		}
		for _, part := range []playwright.Locator{
			page.Locator(".fixture-outlook-model").GetByText("Before kickoff"),
			page.Locator(`[data-stat="Predicted"]`),
			page.Locator(".match-model"),
		} {
			if err := expect.Locator(part).ToBeVisible(); err != nil {
				t.Error(err)
			}
		}
	})
}

// staticUnplayedKickoff is the one unplayed kickoff that /last-fetched.json
// lists for a stage.
func staticUnplayedKickoff(t *testing.T, site, stage string) time.Time {
	t.Helper()
	response, err := http.Get(site + "/last-fetched.json") //nolint:gosec // G107: site is the local test server.
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = response.Body.Close() }()
	var file struct {
		Unfinished map[string][]time.Time `json:"unfinished"`
	}
	if err := json.NewDecoder(response.Body).Decode(&file); err != nil {
		t.Fatal(err)
	}
	if kickoffs := file.Unfinished[stage]; len(kickoffs) == 1 {
		return kickoffs[0]
	}
	t.Fatalf("unplayed kickoffs of %s: %v", stage, file.Unfinished)
	return time.Time{}
}
