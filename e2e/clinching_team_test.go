//go:build e2e

package e2e

import (
	"net/http"
	"net/url"
	"regexp"
	"strings"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"
)

// TestPagesClinchingTeam opens a team's page from Next matchday, assumes a
// result there, and keeps it when changing teams.
func TestPagesClinchingTeam(t *testing.T) {
	t.Parallel()
	j := newJourney(t, lateSeason())
	own := j.pendingGameOf(t, teamZero)
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPage(t, vp)
		expect := playwright.NewPlaywrightAssertions()
		visit(t, page, j.URL(stagePath("clinching")+"/team-0"))
		if err := expect.Locator(page.Locator("h1")).ToHaveText("How Team 0 FC can finish"); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".clinching-finish").First()).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		assertNoHorizontalOverflow(t, page)
		if err := page.Locator(".clinching-assume > summary").Click(); err != nil {
			t.Fatal(err)
		}
		selectValue(t, page.Locator("#forecast-fixture"), own.GameID)
		if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Add result", Exact: playwright.Bool(true)}).Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator("#forecast-update-button").Click(); err != nil {
			t.Fatal(err)
		}
		if err := waitForecastURL(page, regexp.MustCompile(`/clinching/team-0#p=`+regexp.QuoteMeta(own.GameID))); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".clinching-assumptions")).ToContainText("Assuming:"); err != nil {
			t.Fatal(err)
		}
		assertNoHorizontalOverflow(t, page)
		if _, err := page.Locator("#clinching-team").SelectOption(playwright.SelectOptionValues{Labels: &[]string{"Team 8 FC"}}); err != nil {
			t.Fatal(err)
		}
		if err := waitForecastURL(page, regexp.MustCompile(`/clinching/team-8#p=`)); err != nil {
			t.Fatalf("changing team lost the assumed result: %v", err)
		}
		if err := expect.Locator(page.Locator(".clinching-assumptions")).ToContainText("Assuming:"); err != nil {
			t.Fatal(err)
		}
		// Going back shows the first team's page, and its picker says so.
		if _, err := page.GoBack(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("#clinching-team option:checked")).ToHaveText("Team 0 FC"); err != nil {
			t.Fatal(err)
		}
		// The control goes to this matchday and, from there, to a team again.
		// Back returns to a page whose control names it.
		if err := page.Locator(`.clinching-view-controls input[value="next-matchday"]`).Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.WaitForURL("**/clinching"); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator(`.clinching-view-controls input[value="team"]`).Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.WaitForURL("**/clinching/team-*"); err != nil {
			t.Fatal(err)
		}
		if _, err := page.GoBack(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(`.clinching-view-controls input[value="next-matchday"]`)).ToBeChecked(); err != nil {
			t.Fatal(err)
		}
	})
}

// TestClinchingTeamBrowserScenarios calculates assumed results in the browser
// without calling /api/, matches the server's HTML, and keeps calculating in
// the browser when switching teams.
func TestClinchingTeamBrowserScenarios(t *testing.T) {
	t.Parallel()
	j := newJourney(t, lateSeason())
	own := j.pendingGameOf(t, teamZero)
	page := newPageWith(t, pageOptions{Viewport: Desktop})
	responses := recordResponses(page)
	expect := playwright.NewPlaywrightAssertions()

	visit(t, page, j.URL(stagePath("clinching")+"/team-0"))
	query := "p=" + url.QueryEscape(own.GameID+":h")
	if _, err := page.Evaluate(`(query) => { location.hash = query; }`, query); err != nil {
		t.Fatal(err)
	}
	if err := waitForecastURL(page, regexp.MustCompile(regexp.QuoteMeta("#"+query)+"$")); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator(".clinching-assumptions")).ToContainText("Assuming:"); err != nil {
		t.Fatal(err)
	}

	var engineLoaded, dataLoaded bool
	for _, response := range responses() {
		if strings.Contains(response, "/api/") {
			t.Errorf("the page asked the scenario endpoint: %s", response)
		}
		engineLoaded = engineLoaded || regexp.MustCompile(`/static/engine\.[0-9a-f]{12}\.wasm$`).MatchString(response)
		dataLoaded = dataLoaded || regexp.MustCompile(`/clinching/data/team\.[0-9a-f]{12}\.json$`).MatchString(response)
	}
	if !engineLoaded || !dataLoaded {
		t.Errorf("loaded engine=%t, clinching data=%t; want both, by version", engineLoaded, dataLoaded)
	}

	// Compare the browser worker's answer against the server's /api/ answer.
	var browser, server string
	evalInto(t, page, `async (query) => (await calculateScenario(query)).text`, query, &browser)
	evalInto(t, page, `async (query) => (await requestScenario(query, scenarioRequest)).text`, query, &server)
	evalInto(t, page, scenarioRootHTML, browser, &browser)
	evalInto(t, page, scenarioRootHTML, server, &server)
	if browser != server {
		at := 0
		for at < min(len(browser), len(server)) && browser[at] == server[at] {
			at++
		}
		t.Errorf("the browser drew %q where the server drew %q",
			browser[at:min(at+200, len(browser))], server[at:min(at+200, len(server))])
	}

	// Switching teams keeps the assumed result and calculates in the browser.
	after := recordResponses(page)
	if _, err := page.Locator("#clinching-team").SelectOption(playwright.SelectOptionValues{Labels: &[]string{"Team 8 FC"}}); err != nil {
		t.Fatal(err)
	}
	if err := waitForecastURL(page, regexp.MustCompile(`/clinching/team-8#`+regexp.QuoteMeta(query)+`$`)); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator(".clinching-assumptions")).ToContainText("Assuming:"); err != nil {
		t.Fatal(err)
	}
	for _, response := range after() {
		if strings.Contains(response, "/api/") {
			t.Errorf("changing team asked the scenario endpoint: %s", response)
		}
	}
}

// TestClinchingTeamBrowserFallback falls back to /api/ when engine.wasm cannot
// be loaded.
func TestClinchingTeamBrowserFallback(t *testing.T) {
	t.Parallel()
	j := newJourney(t, lateSeason())
	own := j.pendingGameOf(t, teamZero)
	page := newPageWith(t, pageOptions{Viewport: Desktop, ExpectedErrorURL: func(raw string) bool {
		return strings.Contains(raw, "/static/engine.")
	}})
	if err := page.Context().Route("**/static/engine.*", func(route playwright.Route) {
		_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(http.StatusNotFound)})
	}); err != nil {
		t.Fatal(err)
	}
	responses := recordResponses(page)
	visit(t, page, j.URL(stagePath("clinching")+"/team-0"))
	if err := page.Locator(".clinching-assume > summary").Click(); err != nil {
		t.Fatal(err)
	}
	selectValue(t, page.Locator("#forecast-fixture"), own.GameID)
	if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Add result", Exact: playwright.Bool(true)}).Click(); err != nil {
		t.Fatal(err)
	}
	if err := page.Locator("#forecast-update-button").Click(); err != nil {
		t.Fatal(err)
	}
	if err := waitForecastURL(page, regexp.MustCompile(`/clinching/team-0#p=`+regexp.QuoteMeta(own.GameID))); err != nil {
		t.Fatal(err)
	}
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator(".clinching-assumptions")).ToContainText("Assuming:"); err != nil {
		t.Fatal(err)
	}
	var usedAPI bool
	for _, response := range responses() {
		usedAPI = usedAPI || strings.Contains(response, "/api/seasons/2026/regular-season/clinching/team-0?")
	}
	if !usedAPI {
		t.Errorf("expected fallback to /api/ when engine.wasm fails; got responses %v", responses())
	}
}
