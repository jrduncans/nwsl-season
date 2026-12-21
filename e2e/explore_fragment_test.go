//go:build e2e

package e2e

import (
	"net/http"
	"net/url"
	"reflect"
	"regexp"
	"strings"
	"testing"
	"time"

	playwright "github.com/mxschmitt/playwright-go"

	"github.com/jrduncans/nwsl-season/internal/apptest"
)

// assertAddress fails unless the page's address has the path suffix and the
// fragment's choices given, in any order, and no query.
func assertAddress(t *testing.T, page playwright.Page, what, path, fragment string) {
	t.Helper()
	parsed, err := url.Parse(page.URL())
	if err != nil {
		t.Fatalf("parse %s: %v", page.URL(), err)
	}
	got, _ := url.ParseQuery(parsed.Fragment)
	want, _ := url.ParseQuery(fragment)
	if !strings.HasSuffix(parsed.Path, path) || !reflect.DeepEqual(got, want) || parsed.RawQuery != "" {
		t.Errorf("%s: address %s, want path ending %q, fragment %q and no query", what, page.URL(), path, fragment)
	}
}

// teamGapChart is the Gap to expected chart's labels and values.
func teamGapChart(t *testing.T, page playwright.Page) string {
	t.Helper()
	var data string
	evalJSON(t, page, `() => { const chart = Chart.getChart(document.querySelector('[data-chart="team-gap"]')); return JSON.stringify([chart.data.labels, chart.data.datasets.map((set) => set.data)]); }`, nil, &data)
	return data
}

// TestExploreFragmentStateRoundTrips changes a display and a season in place,
// with no request, then checks that the address holds them (the season in the
// path, the display in the fragment), that reload, Back and Forward restore
// each step, and that the address opened in a new page draws the same chart.
func TestExploreFragmentStateRoundTrips(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore")
	expect := playwright.NewPlaywrightAssertions()
	assertDisplay := func(what, display, season string) {
		t.Helper()
		if err := expect.Locator(page.Locator(".explore-subviews:not([hidden]) [data-team-display="+display+"]")).ToHaveAttribute("aria-current", "page"); err != nil {
			t.Errorf("%s: display %s not current: %v", what, display, err)
		}
		if err := expect.Locator(page.Locator("[data-team-season]")).ToHaveValue(season); err != nil {
			t.Errorf("%s: season: %v", what, err)
		}
	}

	done := expectInPlace(t, page, "changing the display and season")
	if err := page.Locator(".explore-subviews:not([hidden]) [data-team-display=gap]").Click(); err != nil {
		t.Fatalf("open Gap to expected: %v", err)
	}
	assertAddress(t, page, "after the display", "/explore", "display=gap")
	chooseOption(t, page, "[data-team-season]", "2025")
	assertAddress(t, page, "after the season", "/explore/2025", "display=gap")
	if err := settle(page); err != nil {
		t.Fatal(err)
	}
	done()
	assertDisplay("after the changes", "gap", "2025")
	if err := expect.Page(page).ToHaveTitle(regexp.MustCompile(`^2025 NWSL`)); err != nil {
		t.Errorf("title names the season: %v", err)
	}
	drawn := teamGapChart(t, page)

	if _, err := page.Reload(); err != nil {
		t.Fatalf("reload: %v", err)
	}
	if err := settle(page); err != nil {
		t.Fatal(err)
	}
	assertAddress(t, page, "after reload", "/explore/2025", "display=gap")
	assertDisplay("after reload", "gap", "2025")

	for _, step := range []struct{ path, fragment, display, season string }{
		{"/explore", "display=gap", "gap", "2026"},
		{"/explore", "", "chart", "2026"},
	} {
		if _, err := page.GoBack(); err != nil {
			t.Fatalf("back: %v", err)
		}
		if err := settle(page); err != nil {
			t.Fatal(err)
		}
		assertAddress(t, page, "after Back", step.path, step.fragment)
		assertDisplay("after Back to "+page.URL(), step.display, step.season)
	}
	for range 2 {
		if _, err := page.GoForward(); err != nil {
			t.Fatalf("forward: %v", err)
		}
	}
	if err := settle(page); err != nil {
		t.Fatal(err)
	}
	assertAddress(t, page, "after Forward", "/explore/2025", "display=gap")
	assertDisplay("after Forward", "gap", "2025")

	shared := newPage(t, Mobile)
	visit(t, shared, page.URL())
	if got := teamGapChart(t, shared); got != drawn {
		t.Errorf("the shared link drew\n%s\nwant\n%s", got, drawn)
	}
}

// TestExploreSortsStayOutOfTheAddress sorts a table: reload and Back keep the
// sort through history state, but the address, and so a shared link, doesn't
// carry it.
func TestExploreSortsStayOutOfTheAddress(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore#display=table")
	expect := playwright.NewPlaywrightAssertions()
	header := page.Locator(`th:has([data-team-sort="for-actual"])`)
	if err := page.Locator(`[data-team-sort="for-actual"]`).Click(); err != nil {
		t.Fatalf("sort: %v", err)
	}
	if err := expect.Locator(header).ToHaveAttribute("aria-sort", "descending"); err != nil {
		t.Fatalf("sorted header: %v", err)
	}
	assertAddress(t, page, "after sorting", "/explore", "display=table")
	if got := queryOf(t, page); got.Get("team-sort") != "for-actual" {
		t.Errorf("history state lost the sort: %v", got)
	}
	if _, err := page.Reload(); err != nil {
		t.Fatalf("reload: %v", err)
	}
	if err := settle(page); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(header).ToHaveAttribute("aria-sort", "descending"); err != nil {
		t.Errorf("reload lost the sort: %v", err)
	}
	shared := explorePage(t, base, Desktop, "explore#display=table")
	if err := expect.Locator(shared.Locator(`th:has([data-team-sort="for-actual"])`)).Not().ToHaveAttribute("aria-sort", "descending"); err != nil {
		t.Errorf("a shared link carried the sort: %v", err)
	}
}

// pendingAtParse records, when the document finishes parsing and before
// explore.js has drawn anything, whether the root is marked pending and
// whether the shown panel is visible.
const pendingAtParse = `document.addEventListener('DOMContentLoaded', () => {
	const root = document.querySelector('[data-explore]');
	const panel = root?.querySelector('[data-panel]:not([hidden])');
	window.__pendingAtParse = {pending: !!root?.hasAttribute('data-pending'), visibility: panel ? getComputedStyle(panel).visibility : ''};
});`

// TestExplorePendingHidesTheDefaultUntilDrawn checks that a link with choices
// never shows the server's default render: the page stays hidden until
// explore.js draws the selection, and shows the default after 5 seconds if
// the script never runs.
func TestExplorePendingHidesTheDefaultUntilDrawn(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()
	for _, tc := range []struct {
		path    string
		pending bool
		title   string
	}{
		{"explore/parity", false, "Teams in 2025"},
		{"explore/parity#season=2026", true, "Teams in 2026"},
	} {
		t.Run(tc.path, func(t *testing.T) {
			page := newPage(t, Desktop)
			if err := page.AddInitScript(playwright.Script{Content: playwright.String(pendingAtParse)}); err != nil {
				t.Fatal(err)
			}
			visit(t, page, base+tc.path)
			var atParse struct {
				Pending    bool
				Visibility string
			}
			evalJSON(t, page, `() => window.__pendingAtParse`, nil, &atParse)
			if atParse.Pending != tc.pending || (atParse.Visibility == "hidden") != tc.pending {
				t.Errorf("at parse: %+v, want pending %v and hidden while pending", atParse, tc.pending)
			}
			if err := expect.Locator(page.Locator("[data-parity-strip-title]")).ToContainText(tc.title); err != nil {
				t.Errorf("drawn strip: %v", err)
			}
			if err := expect.Locator(page.Locator("[data-parity-strip-title]")).ToBeVisible(); err != nil {
				t.Errorf("drawn page hidden: %v", err)
			}
		})
	}

	t.Run("without explore.js", func(t *testing.T) {
		page := newPage(t, Desktop)
		if err := page.Route("**/static/explore.*", func(route playwright.Route) {
			_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(200), ContentType: playwright.String("text/javascript"), Body: []byte("")})
		}); err != nil {
			t.Fatal(err)
		}
		if _, err := page.Goto(base+"explore/parity#season=2026", playwright.PageGotoOptions{WaitUntil: playwright.WaitUntilStateLoad}); err != nil {
			t.Fatal(err)
		}
		title := page.Locator("[data-parity-strip-title]")
		if err := expect.Locator(title).ToBeHidden(); err != nil {
			t.Errorf("the default showed before the fallback: %v", err)
		}
		if err := expect.Locator(title).ToBeVisible(playwright.LocatorAssertionsToBeVisibleOptions{Timeout: playwright.Float(10000)}); err != nil {
			t.Errorf("the fallback never revealed the page: %v", err)
		}
		if err := expect.Locator(title).ToHaveText("Teams in 2025"); err != nil {
			t.Errorf("fallback strip: %v", err)
		}
		// The page never finishes loading its payloads; close it so cleanup
		// doesn't wait for it to settle.
		if err := page.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

// TestExploreLegacyQueryLinksMoveToTheFragment opens links from before the
// fragment: explore.js moves their choices into the path and fragment in
// place, and draws them.
func TestExploreLegacyQueryLinksMoveToTheFragment(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()
	for _, tc := range []struct{ query, path, fragment string }{
		{"explore?season=2025&display=gap", "/explore/2025", "display=gap"},
		{"explore?view=team-history&team=" + teamGotham + "&measure=points", "/explore/season-by-season/gotham-fc", "measure=points"},
		{"explore/head-to-head/gotham-fc?h2h-series=both&opponent=" + seattleH2H, "/explore/head-to-head/gotham-fc/seattle-reign", "h2h-series=both"},
		{"explore?metric=gap", "/explore/scoring-trend", "metric=gap"},
	} {
		t.Run(tc.query, func(t *testing.T) {
			page := explorePage(t, base, Mobile, tc.query)
			assertAddress(t, page, tc.query, tc.path, tc.fragment)
			// Moving the address mustn't move where the footer's time is read from.
			assertLastFetched(t, page, time.Local)
			// The new page's history holds about:blank and this page.
			if length, err := page.Evaluate(`() => history.length`); err != nil || length != 2 {
				t.Errorf("history length %v (%v), want the old link replaced", length, err)
			}
		})
	}
	page := explorePage(t, base, Mobile, "explore?view=team-history&team="+teamGotham+"&measure=points")
	if err := expect.Locator(page.Locator("[data-history-team-name]")).ToContainText("Gotham FC"); err != nil {
		t.Errorf("converted team: %v", err)
	}
}

// TestExploreKeepsItsOwnViewWhenDataFails checks that a page whose data can't
// load says so, still shows its own view's tables, and links the other views.
func TestExploreKeepsItsOwnViewWhenDataFails(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := newPageWith(t, pageOptions{Viewport: Mobile, ExpectedErrorURL: func(rawURL string) bool { return strings.Contains(rawURL, "/explore/data/") }})
	if err := page.Route("**/explore/data/views.*", func(route playwright.Route) {
		_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(http.StatusNotFound)})
	}); err != nil {
		t.Fatal(err)
	}
	visit(t, page, base+"explore/scoring-table")
	expect := playwright.NewPlaywrightAssertions()
	// explore-start.js looks for a missing file twice more, two seconds apart.
	patient := playwright.LocatorAssertionsToBeVisibleOptions{Timeout: playwright.Float(15_000)}
	if err := expect.Locator(page.Locator("[data-explore-unavailable]")).ToBeVisible(patient); err != nil {
		t.Errorf("no warning: %v", err)
	}
	if err := expect.Locator(page.Locator("[data-panel=table] tbody tr").First()).ToBeVisible(); err != nil {
		t.Errorf("the page's own table is gone: %v", err)
	}
	click(t, page.Locator("[data-view-choice=parity]"))
	if err := expect.Locator(page.Locator("[data-panel=parity]")).ToBeVisible(); err != nil {
		t.Errorf("the link to another view doesn't work: %v", err)
	}
}
