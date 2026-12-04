//go:build e2e

package e2e

import (
	"context"
	"encoding/json"
	"fmt"
	"html"
	"io"
	"log/slog"
	"math"
	"net/http"
	"net/url"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/server"
)

// exploreBase serves the application from a cache seeded with an apptest
// scenario, as cmd/preview does, and returns the app root with a trailing
// slash. The scheduler is off and the ASA base URL is unroutable, so nothing
// here can reach ASA.
func exploreBase(t *testing.T, scenario string) string {
	t.Helper()
	return exploreBaseArchive(t, apptest.CacheScenario(t, scenario))
}

func exploreBaseArchive(t *testing.T, archive []cache.HistoricalSeason) string {
	t.Helper()
	cfg := testConfig(t)
	ctx := context.Background()
	db, err := cache.Open(ctx, cfg.DBPath)
	if err != nil {
		t.Fatalf("open cache: %v", err)
	}
	apptest.SeedArchive(t, db, archive)
	if err := db.Close(); err != nil {
		t.Fatalf("close cache: %v", err)
	}
	srv, err := server.Build(ctx, cfg, server.Options{
		Logger:             slog.New(slog.NewTextHandler(io.Discard, nil)),
		ASABaseURL:         "http://127.0.0.1:1",
		ForecastIterations: e2eForecastIterations,
		StartScheduler:     false,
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
	mux := http.NewServeMux()
	mux.Handle(mountPrefix+"/", http.StripPrefix(mountPrefix, srv.Handler()))
	web := newBrowserServer(t, mux)
	return web.URL + mountPrefix + "/"
}

// explorePage opens the Explore page at path (relative to the app root) in a
// browser sized to vp, and waits for its scripts.
func explorePage(t *testing.T, base string, vp viewport, path string) playwright.Page {
	t.Helper()
	page := newPage(t, vp)
	visit(t, page, base+path)
	return page
}

// evalJSON runs fn, a JavaScript function expression, in the page with arg and
// decodes the JSON it returns into out. JSON keeps NaN and Infinity from
// reaching Go as unusable numbers.
func evalJSON(t *testing.T, page playwright.Page, fn string, arg any, out any) {
	t.Helper()
	result, err := page.Evaluate(`async (arg) => JSON.stringify(await (`+fn+`)(arg))`, arg)
	if err != nil {
		t.Fatalf("evaluate on %s: %v\n%s", page.URL(), err, fn)
	}
	text, ok := result.(string)
	if !ok {
		t.Fatalf("evaluate on %s returned %T, want a JSON string", page.URL(), result)
	}
	if err := json.Unmarshal([]byte(text), out); err != nil {
		t.Fatalf("decode %q: %v", text, err)
	}
}

// sharedPayload fetches the Explore page's shared payload outside the
// browser, so tests that count the page's requests can still read it.
func sharedPayload(t *testing.T, page playwright.Page) map[string]any {
	t.Helper()
	var link string
	evalJSON(t, page, `() => new URL(document.querySelector('[data-explore]').dataset.sharedUrl, location.href).href`, nil, &link)
	parsed, err := url.Parse(link)
	if err != nil {
		t.Fatalf("parse %s: %v", link, err)
	}
	if _, registered := browserOrigins.Load(parsed.Scheme + "://" + parsed.Host); !registered {
		t.Fatalf("shared payload %s is not on a fixture server", link)
	}
	response, err := http.Get(link) //nolint:gosec // G107: link is checked against the registered fixture servers above.
	if err != nil {
		t.Fatalf("fetch %s: %v", link, err)
	}
	defer response.Body.Close()
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatalf("decode %s: %v", link, err)
	}
	return payload
}

// exploreSlugs maps each Explore view to its page, /explore/<slug>; the
// default view, teams, is bare /explore (internal/app/explore_views.go).
var exploreSlugs = map[string]string{
	"teams": "", "team-rankings": "rankings", "season-trend": "match-by-match", "team-history": "season-by-season",
	"head-to-head": "head-to-head", "trend": "scoring-trend", "distribution": "goal-distribution",
	"home-advantage": "home-advantage", "parity": "parity", "thresholds": "playoff-thresholds",
	"team-seasons": "team-seasons", "table": "scoring-table",
}

// explorePath turns a selection written as a query, with its view as
// view=<key>, into that view's page relative to the site root.
func explorePath(query string) string {
	values, _ := url.ParseQuery(query)
	key := values.Get("view")
	if key == "" && values.Has("metric") {
		key = "trend" // Scoring trend was once the default view.
	}
	if key == "" {
		key = "teams"
	}
	slug, ok := exploreSlugs[key]
	if !ok {
		return "explore?" + query
	}
	values.Del("view")
	path := "explore"
	if slug != "" {
		path += "/" + slug
	}
	if len(values) == 0 {
		return path
	}
	return path + "?" + values.Encode()
}

// exploreTeamSlugs mirrors the fixed team slugs in
// internal/app/explore_team_paths.go, by slug.
var exploreTeamSlugs = map[string]string{
	"angel-city": "kRQa8JOqKZ", "bay-fc": "315VnJ759x", "boston-breakers": "4wM4Ezg5jB",
	"boston-legacy": "odMX2OJqYL", "chicago-stars": "KPqjw8PQ6v", "denver-summit": "2lqRn34qr0",
	"fc-kansas-city": "kRQaWa15KZ", "houston-dash": "4JMAk47qKg", "kansas-city-current": "4wM4rZdqjB",
	"gotham-fc": "raMyrr25d2", "north-carolina-courage": "zeQZeazqKw", "orlando-pride": "XVqKeVKM01",
	"portland-thorns": "Pk5LeeNqOW", "racing-louisville": "eV5DR6YQKn", "san-diego-wave": "7VqG1lYMvW",
	"seattle-reign": "7vQ7BBzqD1", "utah-royals": "eV5D2w9QKn", "washington-spirit": "aDQ0lzvQEv",
	"western-new-york-flash": "xW5pwDBMg1",
}

// queryOf returns the page's current selection: its query parameters plus
// the view its path names, as view, and the team and opponent a team view's
// path names, as team and opponent, the way explore.js reads them.
func queryOf(t *testing.T, page playwright.Page) url.Values {
	t.Helper()
	parsed, err := url.Parse(page.URL())
	if err != nil {
		t.Fatalf("parse %s: %v", page.URL(), err)
	}
	query := parsed.Query()
	segments := strings.Split(strings.TrimSuffix(parsed.Path, "/"), "/")
	root := slices.Index(segments, "explore")
	if root < 0 {
		return query
	}
	after := segments[root+1:]
	if !query.Has("view") {
		for key, slug := range exploreSlugs {
			if (slug == "" && len(after) == 0) || (len(after) > 0 && slug == after[0]) {
				query.Set("view", key)
			}
		}
	}
	for index, name := range []string{"team", "opponent"} {
		if len(after) > index+1 && !query.Has(name) {
			query.Set(name, exploreTeamSlugs[after[index+1]])
		}
	}
	return query
}

// exploreSiteRoot is the site root of the Explore page open in page.
func exploreSiteRoot(t *testing.T, page playwright.Page) string {
	t.Helper()
	current := page.URL()
	index := strings.LastIndex(current, "/explore")
	if index < 0 {
		t.Fatalf("%s is not an Explore page", current)
	}
	return current[:index+1]
}

// controlValues reads the value of each control, "true" or "false" for a
// checkbox.
func controlValues(t *testing.T, page playwright.Page, selectors []string) map[string]string {
	t.Helper()
	var values map[string]string
	evalJSON(t, page, `(selectors) => Object.fromEntries(selectors.map((selector) => {
		const control = document.querySelector(selector);
		if (!control) return [selector, "<missing>"];
		if (control.tagName === "FIELDSET") return [selector, control.querySelector("input:checked")?.value ?? ""];
		return [selector, control.type === "checkbox" ? String(control.checked) : control.value];
	}))`, selectors, &values)
	return values
}

// chooseOption picks value in the select or segmented control matching
// selector, which fires the same change event a person's choice does.
func chooseOption(t *testing.T, page playwright.Page, selector, value string) {
	t.Helper()
	segment := page.Locator(selector + ` input[type=radio][value="` + value + `"]`)
	if count, err := segment.Count(); err != nil {
		t.Fatalf("find %q in %s: %v", value, selector, err)
	} else if count > 0 {
		if err := segment.Check(); err != nil {
			t.Fatalf("choose %q in %s: %v", value, selector, err)
		}
		return
	}
	if _, err := page.Locator(selector).SelectOption(playwright.SelectOptionValues{Values: &[]string{value}}); err != nil {
		t.Fatalf("choose %q in %s: %v", value, selector, err)
	}
}

// exploreView is one Explore analysis whose controls round-trip through the
// URL.
type exploreView struct {
	name     string
	scenario string
	// path is the starting page, relative to the app root.
	path string
	// controls are the selectors whose values are compared at every step.
	controls []string
	steps    []exploreStep
}

// exploreStep changes one control and names the query parameter that must
// carry the choice.
type exploreStep struct {
	selector, value string
	param           string
	// check, when set, examines the page after the change.
	check func(t *testing.T, page playwright.Page)
}

// historyEntry is the page state after one step: where the URL points and what
// every control shows.
type historyEntry struct {
	url      string
	controls map[string]string
}

// quadrantVisibility returns whether each of the Scored vs allowed chart's
// datasets (Goals, then xG) is shown.
func quadrantVisibility(t *testing.T, page playwright.Page) []bool {
	t.Helper()
	var visible []bool
	evalJSON(t, page, `() => {
		const chart = Chart.getChart(document.querySelector('[data-chart="team-quadrant"]'));
		return chart.data.datasets.map((_, index) => chart.isDatasetVisible(index));
	}`, nil, &visible)
	return visible
}

// ASA team IDs from apptest's sixteen clubs.
const (
	teamGotham   = "raMyrr25d2"
	teamPortland = "Pk5LeeNqOW"
)

func exploreViews() []exploreView {
	return []exploreView{
		{
			name: "team-seasons", scenario: apptest.ScenarioTeamHistory,
			path:     "explore/team-seasons",
			controls: []string{"[data-segmented=team-seasons-measure]", "[data-segmented=team-seasons-rank-by]"},
			steps: []exploreStep{
				{selector: "[data-segmented=team-seasons-measure]", value: "for", param: "team-seasons-measure"},
				{selector: "[data-segmented=team-seasons-rank-by]", value: "expected", param: "team-seasons-rank-by"},
				{selector: "[data-segmented=team-seasons-measure]", value: "points", param: "team-seasons-measure"},
			},
		},
		{
			name: "team-quadrants", scenario: apptest.ScenarioSeasonTrend,
			path:     "explore?display=quadrant",
			controls: []string{"[data-team-season]", "[data-panel=teams] [data-segmented=units]", "[data-segmented=quadrant-data]"},
			steps: []exploreStep{
				{selector: "[data-team-season]", value: "2026", param: "season"},
				{selector: "[data-panel=teams] [data-segmented=units]", value: "total", param: "units"},
				{selector: "[data-segmented=quadrant-data]", value: "both", param: "quadrant-data", check: func(t *testing.T, page playwright.Page) {
					if got := quadrantVisibility(t, page); len(got) != 2 || !got[0] || !got[1] {
						t.Errorf("Goals and xG visibility = %v, want both shown", got)
					}
				}},
				{selector: "[data-segmented=quadrant-data]", value: "xg", param: "quadrant-data", check: func(t *testing.T, page playwright.Page) {
					if got := quadrantVisibility(t, page); len(got) != 2 || got[0] || !got[1] {
						t.Errorf("xG-only visibility = %v, want only xG shown", got)
					}
				}},
			},
		},
		{
			name: "team-rankings", scenario: apptest.ScenarioSeasonTrend,
			path: "explore/rankings",
			controls: []string{
				"[data-team-rankings-controls] [name=season]", "[data-team-rankings-controls] [name=team]", "[data-team-rankings-controls] [data-segmented=units]",
			},
			steps: []exploreStep{
				{selector: "[data-team-rankings-controls] [name=season]", value: "2025", param: "season"},
				{selector: "[data-team-rankings-controls] [name=team]", value: teamGotham, param: "team"},
				{selector: "[data-team-rankings-controls] [data-segmented=units]", value: "total", param: "units"},
				{selector: "[data-team-rankings-controls] [name=team]", value: teamPortland, param: "team"},
			},
		},
		{
			name: "team-history", scenario: apptest.ScenarioTeamHistory,
			path: "explore/season-by-season",
			controls: []string{
				"[data-history-team]", "[data-panel=team-history] [data-segmented=measure]", "[data-panel=team-history] [data-segmented=series]", "[data-history-context]",
			},
			steps: []exploreStep{
				{selector: "[data-history-team]", value: teamGotham, param: "team"},
				{selector: "[data-panel=team-history] [data-segmented=measure]", value: "points", param: "measure"},
				{selector: "[data-panel=team-history] [data-segmented=series]", value: "xg", param: "series"},
				{selector: "[data-panel=team-history] [data-segmented=measure]", value: "for", param: "measure"},
			},
		},
		{
			name: "season-trend", scenario: apptest.ScenarioSeasonTrend,
			path: "explore/match-by-match",
			controls: []string{
				"[data-trend-season]", "[data-trend-team]", "[data-trend-view]", "[data-trend-smoothing]",
				"[data-trend-average-series]", "[data-trend-reference]",
			},
			steps: []exploreStep{
				{selector: "[data-trend-season]", value: "2025", param: "season"},
				{selector: "[data-trend-team]", value: teamGotham, param: "team"},
				{selector: "[data-trend-smoothing]", value: "10", param: "smoothing"},
				{selector: "[data-trend-smoothing]", value: "none", param: "smoothing"},
				{selector: "[data-trend-view]", value: "relative", param: "trend-view"},
				{selector: "[data-trend-average-series]", value: "points", param: "average-series"},
				{selector: "[data-trend-reference]", value: "best", param: "average-reference"},
			},
		},
	}
}

// TestExploreSelectionsRoundTripThroughURL changes each analysis's controls one
// at a time. Every change must reach the URL, Back and Forward must restore the
// URL and the controls exactly, and opening the final URL fresh must show the
// final controls.
func TestExploreSelectionsRoundTripThroughURL(t *testing.T) {
	t.Parallel()
	bases := map[string]string{}
	for _, view := range exploreViews() {
		if _, ok := bases[view.scenario]; !ok {
			bases[view.scenario] = exploreBase(t, view.scenario)
		}
	}
	for _, view := range exploreViews() {
		t.Run(view.name, func(t *testing.T) {
			t.Parallel()
			page := explorePage(t, bases[view.scenario], Desktop, view.path)

			snapshot := func() historyEntry {
				return historyEntry{url: page.URL(), controls: controlValues(t, page, view.controls)}
			}
			history := []historyEntry{snapshot()}
			for _, step := range view.steps {
				chooseOption(t, page, step.selector, step.value)
				if got := queryOf(t, page).Get(step.param); got != step.value {
					t.Fatalf("after choosing %s=%q in %s, URL parameter %s = %q (%s)", step.param, step.value, step.selector, step.param, got, page.URL())
				}
				entry := snapshot()
				if got := entry.controls[step.selector]; got != step.value {
					t.Fatalf("after choosing %q, %s shows %q", step.value, step.selector, got)
				}
				if entry.url == history[len(history)-1].url {
					t.Fatalf("choosing %s=%q left the URL unchanged: %s", step.param, step.value, entry.url)
				}
				if step.check != nil {
					step.check(t, page)
				}
				history = append(history, entry)
			}

			assertEntry := func(direction string, index int) {
				t.Helper()
				got, want := snapshot(), history[index]
				if got.url != want.url {
					t.Errorf("%s to step %d: URL = %s, want %s", direction, index, got.url, want.url)
				}
				for selector, value := range want.controls {
					if got.controls[selector] != value {
						t.Errorf("%s to step %d: %s = %q, want %q", direction, index, selector, got.controls[selector], value)
					}
				}
			}
			for index := len(history) - 2; index >= 0; index-- {
				if _, err := page.GoBack(); err != nil {
					t.Fatalf("back: %v", err)
				}
				assertEntry("back", index)
			}
			for index := 1; index < len(history); index++ {
				if _, err := page.GoForward(); err != nil {
					t.Fatalf("forward: %v", err)
				}
				assertEntry("forward", index)
			}

			// Opening the final URL fresh restores the same controls without
			// relying on in-page history state.
			last := history[len(history)-1]
			visit(t, page, last.url)
			assertEntry("direct load", len(history)-1)
		})
	}
}

// exploreTabs lists every Explore analysis: its group, its tab's link text and
// the query that opens it.
var exploreTabs = []struct{ group, tab, query string }{
	{"Compare teams", "Actual vs expected", "view=teams&display=chart"},
	{"Compare teams", "Gap to expected", "view=teams&display=gap"},
	{"Compare teams", "Outlier plot", "view=teams&display=scatter"},
	{"Compare teams", "Scored vs allowed", "view=teams&display=quadrant"},
	{"Compare teams", "Table", "view=teams&display=table"},
	{"Team profile", "Rankings", "view=team-rankings"},
	{"Team profile", "Match by match", "view=season-trend"},
	{"Team profile", "Season by season", "view=team-history"},
	{"League trends", "Scoring trend", "view=trend"},
	{"League trends", "Goal distribution", "view=distribution"},
	{"League trends", "Home advantage", "view=home-advantage"},
	{"League trends", "Parity", "view=parity"},
	{"League trends", "Team-seasons", "view=team-seasons"},
	{"League trends", "Scoring table", "view=table"},
}

// TestExploreSwitchingAnalysesMakesNoRequests loads Explore once and then
// visits every tab by clicking. Switching analyses reuses the page's single
// data payload, so no document, script, style or fetch request may follow the
// first load. Team logos are images and are exempt.
func TestExploreSwitchingAnalysesMakesNoRequests(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?display=chart")

	requests := watchRequests(page)
	for _, tab := range exploreTabs {
		group := page.Locator(".explore-views").GetByText(tab.group, playwright.LocatorGetByTextOptions{Exact: playwright.Bool(true)})
		if err := group.Click(); err != nil {
			t.Fatalf("open group %q: %v", tab.group, err)
		}
		link := page.Locator(".explore-subviews:not([hidden])").GetByText(tab.tab, playwright.LocatorGetByTextOptions{Exact: playwright.Bool(true)})
		if err := link.Click(); err != nil {
			t.Fatalf("open tab %q: %v", tab.tab, err)
		}
		if err := settle(page); err != nil {
			t.Fatalf("settle after %q: %v", tab.tab, err)
		}
		query := queryOf(t, page)
		for _, pair := range strings.Split(tab.query, "&") {
			key, value, _ := strings.Cut(pair, "=")
			if got := query.Get(key); got != value {
				t.Errorf("after opening %q, URL %s = %q, want %q", tab.tab, key, got, value)
			}
		}
		// Switching in place sets the title the view's own page renders.
		title, err := page.Title()
		if want := serverTitle(t, base+explorePath(tab.query)); err != nil || title != want {
			t.Errorf("after opening %q, the title is %q (%v), want %q", tab.tab, title, err, want)
		}
	}
	requests.assertNone(t, "switching analyses")
}

// requestLog records a page's requests other than images and the site icon.
// Chromium refetches the linked icon (resource type "other") after each
// history.pushState, which is the browser's tab chrome, not the page. Playwright
// delivers events on its own goroutine, so reads and writes take the lock.
type requestLog struct {
	mu      sync.Mutex
	entries []string
}

// watchRequests starts recording page's non-image requests.
func watchRequests(page playwright.Page) *requestLog {
	log := &requestLog{}
	page.On("request", func(request playwright.Request) {
		if request.ResourceType() == "image" || isSiteIcon(request.URL()) {
			return
		}
		log.mu.Lock()
		defer log.mu.Unlock()
		log.entries = append(log.entries, request.ResourceType()+" "+request.URL())
	})
	return log
}

// isSiteIcon reports whether rawURL is one of the icons every page links.
func isSiteIcon(rawURL string) bool {
	parsed, err := url.Parse(rawURL)
	return err == nil && (strings.HasSuffix(parsed.Path, "/static/favicon.svg") || strings.HasSuffix(parsed.Path, "/static/apple-touch-icon.png") || parsed.Path == "/favicon.ico")
}

// assertNone fails if any request was recorded. Team logos are images and are
// not recorded.
func (l *requestLog) assertNone(t *testing.T, what string) {
	t.Helper()
	l.mu.Lock()
	defer l.mu.Unlock()
	if len(l.entries) > 0 {
		t.Errorf("%s made %d request(s), want none: %s", what, len(l.entries), strings.Join(l.entries, ", "))
	}
}

// TestExploreHasNoHorizontalOverflowOnPhone checks every analysis at 390px.
func TestExploreHasNoHorizontalOverflowOnPhone(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Mobile, explorePath(exploreTabs[0].query))
	for _, tab := range exploreTabs {
		t.Run(tab.tab, func(t *testing.T) {
			gotoInPage(t, page, explorePath(tab.query))
			assertNoHorizontalOverflow(t, page)
		})
	}
}

// teamTableColumn returns the text of one column of the Compare teams table,
// in row order. Columns are Team, Played, then Actual, Expected and Gap for
// each of goal differential, goals scored, goals allowed and points.
func teamTableColumn(t *testing.T, page playwright.Page, index int) []string {
	t.Helper()
	var cells []string
	evalJSON(t, page, `(index) => [...document.querySelectorAll('[data-team-rows] tr')]
		.map((row) => row.children[index].textContent.trim())`, index, &cells)
	return cells
}

// gotoInPage moves an open Explore page to another Explore URL the way Back
// and Forward do: it pushes the URL onto the history and fires popstate, so
// the script re-renders from its single data payload without a reload. It is
// cheaper than a fresh page, and the script's own URL handling is the code
// under test either way.
func gotoInPage(t *testing.T, page playwright.Page, path string) {
	t.Helper()
	_, query, _ := strings.Cut(path, "?")
	parsed, _ := url.ParseQuery(query)
	var loadedNonPenalty bool
	evalJSON(t, page, `() => document.querySelector('[data-explore]').dataset.penalties === 'exclude'`, nil, &loadedNonPenalty)
	targetNonPenalty := parsed.Get("penalties") == "exclude" && !isPointsOnlyExploreQuery(parsed)
	if loadedNonPenalty != targetNonPenalty {
		base := exploreSiteRoot(t, page)
		if _, err := page.Goto(base+path, playwright.PageGotoOptions{WaitUntil: playwright.WaitUntilStateLoad}); err != nil {
			t.Fatalf("reload to %s: %v", path, err)
		}
		if err := settle(page); err != nil {
			t.Fatalf("settle after loading %s: %v", path, err)
		}
		return
	}
	if _, err := page.Evaluate(`(target) => {
		history.pushState(null, '', target);
		window.dispatchEvent(new PopStateEvent('popstate'));
	}`, exploreSiteRoot(t, page)+path); err != nil {
		t.Fatalf("move to %s: %v", path, err)
	}
	if err := settle(page); err != nil {
		t.Fatalf("settle after moving to %s: %v", path, err)
	}
}

func isPointsOnlyExploreQuery(query url.Values) bool {
	view := query.Get("view")
	switch view {
	case "parity":
		return true
	case "teams":
		display := query.Get("display")
		return display != "table" && display != "quadrant" && query.Get("measure") == "points"
	case "team-history":
		return query.Get("measure") == "points"
	case "team-seasons":
		return query.Get("team-seasons-measure") == "" || query.Get("team-seasons-measure") == "points"
	case "season-trend":
		return query.Get("trend-view") == "points" || (query.Get("trend-view") == "relative" && (query.Get("average-series") == "points" || query.Get("average-series") == "xpoints"))
	case "head-to-head":
		return query.Get("h2h-series") == "points"
	default:
		return false
	}
}

// markDocument tags the current document so assertSameDocument can tell
// whether the page has since reloaded or navigated to a new document.
func markDocument(t *testing.T, page playwright.Page) {
	t.Helper()
	if _, err := page.Evaluate(`() => { window.__documentMarker = true; }`); err != nil {
		t.Fatalf("mark document: %v", err)
	}
}

// assertSameDocument fails if the page is no longer the document that
// markDocument tagged.
func assertSameDocument(t *testing.T, page playwright.Page, what string) {
	t.Helper()
	marked, err := page.Evaluate(`() => window.__documentMarker === true`)
	if err != nil || marked != true {
		t.Errorf("%s reloaded the page instead of updating it in place (marker %v, error %v)", what, marked, err)
	}
}

// expectInPlace marks the page's document and starts recording requests. The
// function it returns fails the test if the page has since reloaded or made a
// request. Call it before the interaction and defer the result.
func expectInPlace(t *testing.T, page playwright.Page, what string) func() {
	t.Helper()
	requests := watchRequests(page)
	markDocument(t, page)
	return func() {
		t.Helper()
		assertSameDocument(t, page, what)
		requests.assertNone(t, what)
	}
}

// Column positions in the Compare teams table.
const (
	columnTeam      = 0
	columnForActual = 5
	columnForXG     = 6
)

// numericCells parses a table column and counts the cells that read
// "Unavailable" instead of a number.
func numericCells(t *testing.T, cells []string) (values []float64, missing int) {
	t.Helper()
	for _, cell := range cells {
		if cell == "Unavailable" {
			missing++
			continue
		}
		value, err := strconv.ParseFloat(cell, 64)
		if err != nil {
			t.Fatalf("table cell %q is not a number: %v", cell, err)
		}
		values = append(values, value)
	}
	return values, missing
}

func assertSorted(t *testing.T, label string, values []float64, descending bool) {
	t.Helper()
	for i := 1; i < len(values); i++ {
		if (descending && values[i] > values[i-1]) || (!descending && values[i] < values[i-1]) {
			t.Errorf("%s is not sorted (descending=%v): %v", label, descending, values)
			return
		}
	}
	if len(values) > 1 && values[0] == values[len(values)-1] {
		t.Errorf("%s has one value throughout, so sorting proves nothing: %v", label, values)
	}
}

// TestExploreTableSortsBothDirections sorts the Compare teams table through
// its header links. Each header toggles direction, reports aria-sort, and keeps
// teams without expected values last whichever way the column runs.
func TestExploreTableSortsBothDirections(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?display=table&season=2026")
	// The server renders the same sorted table for the header links, so only
	// an unchanged document and no requests prove that the script sorted it.
	defer expectInPlace(t, page, "sorting")()

	ariaSort := func(key string) string {
		t.Helper()
		value, err := page.Locator(`[data-team-sort="` + key + `"]`).Locator("xpath=..").GetAttribute("aria-sort")
		if err != nil {
			t.Fatalf("aria-sort of %s: %v", key, err)
		}
		return value
	}
	click := func(key string) {
		t.Helper()
		if err := page.Locator(`[data-team-sort="` + key + `"]`).Click(); err != nil {
			t.Fatalf("sort by %s: %v", key, err)
		}
	}

	// Goals scored has a full set of values: a first click sorts high to low,
	// a second sorts low to high.
	click("for-actual")
	assertSorted(t, "goals scored, first click", mustNumbers(t, teamTableColumn(t, page, columnForActual)), true)
	if got := ariaSort("for-actual"); got != "descending" {
		t.Errorf("aria-sort after first click = %q, want descending", got)
	}
	if got := queryOf(t, page); got.Get("team-sort") != "for-actual" || got.Get("team-order") != "desc" {
		t.Errorf("URL after first click = %v, want team-sort=for-actual&team-order=desc", got)
	}
	click("for-actual")
	assertSorted(t, "goals scored, second click", mustNumbers(t, teamTableColumn(t, page, columnForActual)), false)
	if got := ariaSort("for-actual"); got != "ascending" {
		t.Errorf("aria-sort after second click = %q, want ascending", got)
	}
	if got := ariaSort("name"); got != "none" {
		t.Errorf("aria-sort of the unsorted Team column = %q, want none", got)
	}

	// The team name sorts A to Z first.
	click("name")
	names := teamTableColumn(t, page, columnTeam)
	for i := 1; i < len(names); i++ {
		if strings.Compare(names[i-1], names[i]) > 0 {
			t.Errorf("team names are not in A to Z order: %v", names)
			break
		}
	}

	// Two teams lack xG in this season. Their expected values sort last in both
	// directions.
	for _, order := range []string{"descending", "ascending"} {
		click("for-expected")
		values, missing := numericCells(t, teamTableColumn(t, page, columnForXG))
		if missing != 2 {
			t.Fatalf("expected goals column has %d unavailable cells, want 2", missing)
		}
		cells := teamTableColumn(t, page, columnForXG)
		if cells[len(cells)-1] != "Unavailable" || cells[len(cells)-2] != "Unavailable" {
			t.Errorf("%s sort does not leave unavailable xG last: %v", order, cells)
		}
		if got := ariaSort("for-expected"); got != order {
			t.Errorf("aria-sort = %q, want %q", got, order)
		}
		assertSorted(t, "expected goals, "+order, values, order == "descending")
	}
}

func mustNumbers(t *testing.T, cells []string) []float64 {
	t.Helper()
	values, missing := numericCells(t, cells)
	if missing > 0 {
		t.Fatalf("column %v has %d unavailable cells", cells, missing)
	}
	return values
}

// inspection is a chart's keyboard and pointer inspection state.
type inspection struct {
	Active []struct {
		DatasetIndex int `json:"datasetIndex"`
		Index        int `json:"index"`
	} `json:"active"`
	TooltipActive int    `json:"tooltipActive"`
	Status        string `json:"status"`
	Pinned        []int  `json:"pinned"`
	// Area is the plot area, which must not move when a tooltip opens or closes.
	Area struct{ Left, Right, Top, Bottom float64 } `json:"area"`
}

func chartInspection(t *testing.T, page playwright.Page, canvas string) inspection {
	t.Helper()
	var state inspection
	evalJSON(t, page, `(selector) => {
		const chart = Chart.getChart(document.querySelector(selector));
		return {
			active: chart.getActiveElements().map((e) => ({datasetIndex: e.datasetIndex, index: e.index})),
			tooltipActive: chart.tooltip.getActiveElements().length,
			status: document.querySelector('[data-chart-status]').textContent,
			pinned: chart.scatterPinnedIndexes ?? chart.quadrantPinnedIndexes ?? [],
			area: {left: chart.chartArea.left, right: chart.chartArea.right, top: chart.chartArea.top, bottom: chart.chartArea.bottom},
		};
	}`, canvas, &state)
	return state
}

// markPoint is a plotted point's position in the page's viewport.
type markPoint struct {
	X, Y float64
	Skip bool
}

// chartGeometry is where a scatter chart's marks and plot area are in the
// viewport.
type chartGeometry struct {
	Area struct{ Left, Right, Top, Bottom float64 }
	// Points holds each dataset's marks in the viewport's coordinates.
	Points [][]markPoint
	Names  []string
}

func scatterGeometry(t *testing.T, page playwright.Page, canvas string) chartGeometry {
	t.Helper()
	var geometry chartGeometry
	evalJSON(t, page, `(selector) => {
		const element = document.querySelector(selector);
		element.scrollIntoView({block: 'center'});
		const chart = Chart.getChart(element);
		const box = element.getBoundingClientRect();
		return {
			area: {left: box.x + chart.chartArea.left, right: box.x + chart.chartArea.right, top: box.y + chart.chartArea.top, bottom: box.y + chart.chartArea.bottom},
			points: chart.data.datasets.map((_, index) => chart.getDatasetMeta(index).data
				.map((p) => ({x: box.x + p.x, y: box.y + p.y, skip: !!p.skip}))),
			names: chart.teamRows.map((row) => row.name),
		};
	}`, canvas, &geometry)
	return geometry
}

// isolatedPoint returns the index of a dataset-0 mark at least 20px from every
// other mark in that dataset, or -1.
func isolatedPoint(marks []markPoint) int {
	for i, mark := range marks {
		if mark.Skip {
			continue
		}
		isolated := true
		for j, other := range marks {
			if i != j && !other.Skip && math.Hypot(mark.X-other.X, mark.Y-other.Y) < 20 {
				isolated = false
				break
			}
		}
		if isolated {
			return i
		}
	}
	return -1
}

// emptySpot returns a point inside the plot area at least minDistance from
// every mark and from the diagonal that runs from the area's bottom left to
// its top right, so a click there lands on neither a team nor a guide marker.
func emptySpot(geometry chartGeometry, minDistance float64) (x, y float64, ok bool) {
	area := geometry.Area
	for py := area.Top + 4; py < area.Bottom-4; py += 6 {
		for px := area.Left + 4; px < area.Right-4; px += 6 {
			free := true
			for _, dataset := range geometry.Points {
				for _, mark := range dataset {
					if !mark.Skip && math.Hypot(mark.X-px, mark.Y-py) < minDistance {
						free = false
					}
				}
			}
			// Distance from the bottom-left to top-right diagonal, assuming a
			// roughly square plot.
			width, height := area.Right-area.Left, area.Bottom-area.Top
			cross := (px-area.Left)*height + (py-area.Bottom)*width
			if free && math.Abs(cross)/math.Hypot(width, height) >= minDistance {
				return px, py, true
			}
		}
	}
	return 0, 0, false
}

// pinScenarios are the two charts that keep a clicked point's details.
var pinScenarios = []struct {
	name, path, canvas, selection, clear string
}{
	{"outlier plot", "explore?display=scatter&season=2025", `[data-chart="team-scatter"]`, "[data-team-scatter-selection]", "[data-team-scatter-clear]"},
	{"scored vs allowed", "explore?display=quadrant&season=2025", `[data-chart="team-quadrant"]`, "[data-team-quadrant-selection]", "[data-team-quadrant-clear]"},
}

// TestExplorePointsInspectAndPinWithKeyboardAndPointer walks the keyboard
// inspection keys, then pins a point, and clears the pin with the Clear
// selection button, Escape and a click on empty plot space.
func TestExplorePointsInspectAndPinWithKeyboardAndPointer(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	for _, scenario := range pinScenarios {
		t.Run(scenario.name, func(t *testing.T) {
			t.Parallel()
			page := explorePage(t, base, Desktop, scenario.path)
			expect := playwright.NewPlaywrightAssertions()
			canvas := page.Locator(scenario.canvas)
			if err := canvas.Focus(); err != nil {
				t.Fatalf("focus chart: %v", err)
			}
			press := func(key string) {
				t.Helper()
				if err := page.Keyboard().Press(key); err != nil {
					t.Fatalf("press %s: %v", key, err)
				}
			}

			resting := chartInspection(t, page, scenario.canvas)

			// Arrow keys step through the marks; Home and End jump to the ends.
			press("Home")
			first := chartInspection(t, page, scenario.canvas)
			if first.Area != resting.Area {
				t.Errorf("plot area moved when the tooltip opened: %+v to %+v", resting.Area, first.Area)
			}
			if len(first.Active) != 1 || first.TooltipActive != 1 || first.Status == "" {
				t.Fatalf("after Home: %+v, want one active mark, an open tooltip and an announcement", first)
			}
			press("ArrowRight")
			second := chartInspection(t, page, scenario.canvas)
			if len(second.Active) != 1 || second.Status == first.Status {
				t.Errorf("after ArrowRight: %+v, want a different mark than %+v", second, first)
			}
			press("End")
			last := chartInspection(t, page, scenario.canvas)
			if len(last.Active) != 1 || last.Active[0] == first.Active[0] {
				t.Errorf("after End: %+v, want the last mark, not %+v", last, first)
			}
			press("ArrowRight")
			if again := chartInspection(t, page, scenario.canvas); len(again.Active) != 1 || again.Active[0] != last.Active[0] {
				t.Errorf("ArrowRight past the end moved to %+v, want to stay on %+v", again.Active, last.Active)
			}
			press("Escape")
			if cleared := chartInspection(t, page, scenario.canvas); len(cleared.Active) != 0 || cleared.TooltipActive != 0 || cleared.Status != "" {
				t.Errorf("after Escape: %+v, want no active mark, no tooltip and no announcement", cleared)
			} else if cleared.Area != resting.Area {
				t.Errorf("plot area moved when the tooltip closed: %+v to %+v", resting.Area, cleared.Area)
			}

			// Hovering an isolated point opens its tooltip; moving away closes it.
			geometry := scatterGeometry(t, page, scenario.canvas)
			target := isolatedPoint(geometry.Points[0])
			if target < 0 {
				t.Fatalf("no isolated point to click among %v", geometry.Points[0])
			}
			hover := geometry.Points[0][target]
			if err := page.Mouse().Move(hover.X, hover.Y); err != nil {
				t.Fatalf("hover: %v", err)
			}
			if hovered := chartInspection(t, page, scenario.canvas); len(hovered.Active) != 1 || hovered.Active[0].Index != target || hovered.TooltipActive != 1 {
				t.Errorf("hovering %s: %+v, want that team's tooltip", geometry.Names[target], hovered)
			} else if hovered.Area != resting.Area {
				t.Errorf("plot area moved under the pointer: %+v to %+v", resting.Area, hovered.Area)
			}
			if err := page.Mouse().Move(2, 2); err != nil {
				t.Fatalf("move away: %v", err)
			}
			if away := chartInspection(t, page, scenario.canvas); len(away.Active) != 0 || away.Area != resting.Area {
				t.Errorf("after moving away: %+v, want no active mark and a fixed plot area", away)
			}

			// Click the point to pin it.
			pin := func() {
				t.Helper()
				geometry := scatterGeometry(t, page, scenario.canvas)
				mark := geometry.Points[0][target]
				if err := page.Mouse().Click(mark.X, mark.Y); err != nil {
					t.Fatalf("click point: %v", err)
				}
				if err := expect.Locator(page.Locator(scenario.selection)).ToBeVisible(); err != nil {
					t.Fatalf("details card after clicking %s: %v", geometry.Names[target], err)
				}
				state := chartInspection(t, page, scenario.canvas)
				if len(state.Pinned) != 1 || state.Pinned[0] != target {
					t.Fatalf("pinned = %v, want [%d] (%s)", state.Pinned, target, geometry.Names[target])
				}
				if err := expect.Locator(page.Locator(scenario.selection)).ToContainText(geometry.Names[target]); err != nil {
					t.Errorf("details card does not name %s: %v", geometry.Names[target], err)
				}
			}
			assertUnpinned := func(how string) {
				t.Helper()
				if err := expect.Locator(page.Locator(scenario.selection)).ToBeHidden(); err != nil {
					t.Errorf("details card still shown after %s: %v", how, err)
				}
				if state := chartInspection(t, page, scenario.canvas); len(state.Pinned) != 0 {
					t.Errorf("pinned = %v after %s, want none", state.Pinned, how)
				}
			}

			pin()
			if err := page.Locator(scenario.clear).Click(); err != nil {
				t.Fatalf("click Clear selection: %v", err)
			}
			assertUnpinned("Clear selection")

			pin()
			press("Escape")
			assertUnpinned("Escape")

			pin()
			geometry = scatterGeometry(t, page, scenario.canvas)
			x, y, ok := emptySpot(geometry, 30)
			if !ok {
				t.Fatalf("no empty plot space in %+v", geometry.Area)
			}
			if err := page.Mouse().Click(x, y); err != nil {
				t.Fatalf("click empty space: %v", err)
			}
			assertUnpinned("a click on empty plot space")
		})
	}
}

// canvasCall is one drawing call recorded while a chart redraws.
type canvasCall struct {
	Op    string    `json:"op"`
	Args  []any     `json:"args"`
	Dash  []float64 `json:"dash"`
	Align string    `json:"align"`
}

// recordDraw redraws the chart on canvas and returns the canvas calls the
// redraw made: lines (moveTo, lineTo, stroke) and text (fillText). It reads
// what the chart paints without comparing pixels.
func recordDraw(t *testing.T, page playwright.Page, canvas string) []canvasCall {
	t.Helper()
	var calls []canvasCall
	evalJSON(t, page, `(selector) => {
		const chart = Chart.getChart(document.querySelector(selector));
		const ctx = chart.ctx;
		const log = [];
		const names = ['moveTo', 'lineTo', 'stroke', 'fillText'];
		for (const name of names) {
			const original = ctx[name];
			ctx[name] = function (...args) {
				log.push({op: name, args: args.filter((arg) => typeof arg === 'number' || typeof arg === 'string'),
					dash: ctx.getLineDash(), align: ctx.textAlign});
				return original.apply(this, args);
			};
		}
		try { chart.draw(); } finally { for (const name of names) delete ctx[name]; }
		return log;
	}`, canvas, &calls)
	return calls
}

// drawnText returns the text each fillText call painted.
func drawnText(calls []canvasCall) []string {
	var texts []string
	for _, call := range calls {
		if call.Op == "fillText" && len(call.Args) > 0 {
			if text, ok := call.Args[0].(string); ok {
				texts = append(texts, text)
			}
		}
	}
	return texts
}

// scaleState is one chart axis.
type scaleState struct {
	Min, Max float64
	Reverse  bool
	// PixelMin and PixelMax are where Min and Max sit on the canvas.
	PixelMin, PixelMax float64
}

// scatterState is what the Outlier plot and Scored vs allowed charts hold: both
// axes and every visible mark's data values.
type scatterState struct {
	X, Y   scaleState
	Points [][]struct{ X, Y *float64 }
	Names  []string
	// Visible says which datasets are shown.
	Visible []bool
}

func scatterChartState(t *testing.T, page playwright.Page, canvas string) scatterState {
	t.Helper()
	var state scatterState
	evalJSON(t, page, `(selector) => {
		const chart = Chart.getChart(document.querySelector(selector));
		const scale = (axis) => ({
			min: axis.min, max: axis.max, reverse: !!axis.options.reverse,
			pixelMin: axis.getPixelForValue(axis.min), pixelMax: axis.getPixelForValue(axis.max),
		});
		return {
			x: scale(chart.scales.x), y: scale(chart.scales.y),
			points: chart.data.datasets.map((dataset) => dataset.data.map((p) => ({x: p.x, y: p.y}))),
			names: chart.teamRows.map((row) => row.name),
			visible: chart.data.datasets.map((_, index) => chart.isDatasetVisible(index)),
		};
	}`, canvas, &state)
	return state
}

// TestExploreOutlierPlotUsesEqualAxesAndParityDiagonal checks every measure in
// both unit modes: the horizontal and vertical axes cover the same range, that
// range holds every point, nonnegative measures stop at zero, and the chart
// paints a dashed line from the range's low corner to its high corner.
func TestExploreOutlierPlotUsesEqualAxesAndParityDiagonal(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?display=scatter&season=2025")
	for _, measure := range []string{"for", "against", "difference", "points"} {
		for _, units := range []string{"per-match", "total"} {
			t.Run(measure+"/"+units, func(t *testing.T) {
				gotoInPage(t, page, "explore?display=scatter&season=2025&measure="+measure+"&units="+units)
				const canvas = `[data-chart="team-scatter"]`
				state := scatterChartState(t, page, canvas)
				if state.X.Min != state.Y.Min || state.X.Max != state.Y.Max {
					t.Errorf("axes differ: x %v to %v, y %v to %v", state.X.Min, state.X.Max, state.Y.Min, state.Y.Max)
				}
				if state.X.Reverse || state.Y.Reverse {
					t.Errorf("Outlier plot reverses an axis: x %v, y %v", state.X.Reverse, state.Y.Reverse)
				}
				if len(state.Points) != 1 || len(state.Points[0]) != 14 {
					t.Fatalf("points = %d datasets, want one with %d teams", len(state.Points), fixtureTeams)
				}
				for i, point := range state.Points[0] {
					if point.X == nil || point.Y == nil {
						t.Fatalf("%s has no point", state.Names[i])
					}
					for _, value := range []float64{*point.X, *point.Y} {
						if value < state.X.Min || value > state.X.Max {
							t.Errorf("%s value %v is outside the axis range %v to %v", state.Names[i], value, state.X.Min, state.X.Max)
						}
					}
				}
				if measure != "difference" && state.X.Min < 0 {
					t.Errorf("a nonnegative measure's axis starts at %v, want zero or more", state.X.Min)
				}
				if measure == "difference" && state.X.Min >= 0 {
					t.Logf("goal differential range %v to %v has no negative values", state.X.Min, state.X.Max)
				}

				var found bool
				calls := recordDraw(t, page, canvas)
				for i := 0; i+2 < len(calls); i++ {
					move, line, stroke := calls[i], calls[i+1], calls[i+2]
					if move.Op != "moveTo" || line.Op != "lineTo" || stroke.Op != "stroke" || len(stroke.Dash) == 0 {
						continue
					}
					// The diagonal runs from (min, min) to (max, max) in data
					// coordinates, so the same pixel positions give each end on
					// both axes.
					near := func(got any, want float64) bool {
						value, ok := got.(float64)
						return ok && math.Abs(value-want) < 0.5
					}
					if len(move.Args) == 2 && len(line.Args) == 2 &&
						near(move.Args[0], state.X.PixelMin) && near(move.Args[1], state.Y.PixelMin) &&
						near(line.Args[0], state.X.PixelMax) && near(line.Args[1], state.Y.PixelMax) {
						found = true
					}
				}
				if !found {
					t.Errorf("no dashed stroke from (min, min) to (max, max) among %d canvas calls", len(calls))
				}
			})
		}
	}
}

// TestExploreScoredVsAllowedReversesTheAllowedAxis checks that goals allowed
// run from high to low on the horizontal axis, so up and right are better, and
// that both axes cover the same range.
func TestExploreScoredVsAllowedReversesTheAllowedAxis(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?display=quadrant&season=2025")
	for _, mode := range []string{"goals", "xg", "both"} {
		t.Run(mode, func(t *testing.T) {
			gotoInPage(t, page, "explore?display=quadrant&season=2025&quadrant-data="+mode)
			const canvas = `[data-chart="team-quadrant"]`
			state := scatterChartState(t, page, canvas)
			if !state.X.Reverse || state.Y.Reverse {
				t.Errorf("reverse: allowed (x) %v, scored (y) %v; want only the allowed axis reversed", state.X.Reverse, state.Y.Reverse)
			}
			if state.X.PixelMax >= state.X.PixelMin {
				t.Errorf("the highest allowed value is at x=%v, the lowest at x=%v; want high values on the left", state.X.PixelMax, state.X.PixelMin)
			}
			if state.Y.PixelMax >= state.Y.PixelMin {
				t.Errorf("the highest scored value is at y=%v, the lowest at y=%v; want high values at the top", state.Y.PixelMax, state.Y.PixelMin)
			}
			if state.X.Min != state.Y.Min || state.X.Max != state.Y.Max {
				t.Errorf("axes differ: allowed %v to %v, scored %v to %v", state.X.Min, state.X.Max, state.Y.Min, state.Y.Max)
			}
			wantVisible := map[string][]bool{"goals": {true, false}, "xg": {false, true}, "both": {true, true}}[mode]
			if fmt.Sprint(state.Visible) != fmt.Sprint(wantVisible) {
				t.Errorf("visible datasets = %v, want %v", state.Visible, wantVisible)
			}
			// The corner captions are drawn with the allowed axis reversed: the
			// left side reads "More allowed".
			var left, right = math.NaN(), math.NaN()
			for _, call := range recordDraw(t, page, canvas) {
				if call.Op != "fillText" || len(call.Args) < 2 {
					continue
				}
				x, _ := call.Args[1].(float64)
				switch call.Args[0] {
				case "More allowed":
					left = x
				case "Fewer allowed":
					right = x
				}
			}
			if math.IsNaN(left) || math.IsNaN(right) || left >= right {
				t.Errorf("More allowed is drawn at x=%v and Fewer allowed at x=%v; want More allowed on the left", left, right)
			}
		})
	}
}

// TestExploreFlagsTeamsWithIncompleteExpectedValues uses the 2026 season, where
// two teams lack xG and four lack xPoints. Each chart names them and draws no
// point or bar for them, and the Gap to expected chart paints the
// "xG incomplete" and "xPoints incomplete" labels.
func TestExploreFlagsTeamsWithIncompleteExpectedValues(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	// One page serves every case; each moves it to a URL in place.
	page := explorePage(t, base, Desktop, "explore?season=2026&display=gap")
	count := func(texts []string, want string) int {
		n := 0
		for _, text := range texts {
			if text == want {
				n++
			}
		}
		return n
	}
	expect := playwright.NewPlaywrightAssertions()
	for _, tc := range []struct {
		measure, label string
		missing        []string
	}{
		{"difference", "xG incomplete", []string{"Boston Legacy FC", "Seattle Reign FC"}},
		{"for", "xG incomplete", []string{"Boston Legacy FC", "Seattle Reign FC"}},
		{"points", "xPoints incomplete", []string{"Bay FC", "Boston Legacy FC", "Seattle Reign FC", "Utah Royals FC"}},
	} {
		t.Run(tc.measure, func(t *testing.T) {
			path := "explore?season=2026&measure=" + tc.measure + "&display="

			gotoInPage(t, page, path+"gap")
			gap := page
			texts := drawnText(recordDraw(t, gap, `[data-chart="team-gap"]`))
			if got := count(texts, tc.label); got != len(tc.missing) {
				t.Errorf("Gap to expected paints %q %d times, want %d (all text: %v)", tc.label, got, len(tc.missing), texts)
			}
			for _, name := range tc.missing {
				if err := expect.Locator(gap.Locator("[data-team-gap-missing]")).ToContainText(name); err != nil {
					t.Errorf("Gap to expected note does not name %s: %v", name, err)
				}
			}
			var gaps []*float64
			evalJSON(t, gap, `() => Chart.getChart(document.querySelector('[data-chart="team-gap"]')).data.datasets[0].data`, nil, &gaps)
			nulls := 0
			for _, value := range gaps {
				if value == nil {
					nulls++
				}
			}
			if nulls != len(tc.missing) || len(gaps) != fixtureTeams {
				t.Errorf("Gap to expected has %d null bars among %d teams, want %d among %d", nulls, len(gaps), len(tc.missing), fixtureTeams)
			}

			gotoInPage(t, page, path+"scatter")
			scatter := page
			state := scatterChartState(t, scatter, `[data-chart="team-scatter"]`)
			if want := fixtureTeams - len(tc.missing); len(state.Points[0]) != want {
				t.Errorf("Outlier plot has %d points, want %d", len(state.Points[0]), want)
			}
			for _, name := range tc.missing {
				if err := expect.Locator(scatter.Locator("[data-team-scatter-missing]")).ToContainText(name); err != nil {
					t.Errorf("Outlier plot note does not name %s: %v", name, err)
				}
				for _, plotted := range state.Names {
					if plotted == name {
						t.Errorf("Outlier plot still plots %s", name)
					}
				}
			}
		})
	}

	t.Run("table", func(t *testing.T) {
		gotoInPage(t, page, "explore?season=2026&display=table")
		if err := expect.Locator(page.Locator("[data-team-warning]")).ToContainText("xG and xPoints"); err != nil {
			t.Errorf("table warning: %v", err)
		}
		_, missing := numericCells(t, teamTableColumn(t, page, columnForXG))
		if missing != 2 {
			t.Errorf("table shows %d unavailable xG values, want 2", missing)
		}
	})

	t.Run("scored vs allowed", func(t *testing.T) {
		gotoInPage(t, page, "explore?season=2026&display=quadrant&quadrant-data=both")
		for _, name := range []string{"Boston Legacy FC", "Seattle Reign FC"} {
			if err := expect.Locator(page.Locator("[data-team-quadrant-missing]")).ToContainText(name); err != nil {
				t.Errorf("Scored vs allowed note does not name %s: %v", name, err)
			}
		}
		state := scatterChartState(t, page, `[data-chart="team-quadrant"]`)
		covered := 0
		for _, point := range state.Points[1] {
			if point.X != nil && point.Y != nil {
				covered++
			}
		}
		if covered != fixtureTeams-2 {
			t.Errorf("Scored vs allowed has %d xG points, want %d", covered, fixtureTeams-2)
		}
	})
}

// TestExploreOutlierPlotExplainsWhenNoTeamHasCompleteXG uses a season in which
// only one game has xG, so no team has complete xG and the Outlier plot has
// nothing to draw.
func TestExploreOutlierPlotExplainsWhenNoTeamHasCompleteXG(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioNoXG)
	page := explorePage(t, base, Desktop, "explore?season=2026&measure=for&display=scatter")
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator("[data-team-scatter-empty]")).ToContainText("No teams have complete xG for this measure yet."); err != nil {
		t.Errorf("Outlier plot empty message: %v", err)
	}
	if err := expect.Locator(page.Locator("[data-team-scatter-chart-wrap]")).ToBeHidden(); err != nil {
		t.Errorf("Outlier plot chart should be hidden: %v", err)
	}
}

// TestExploreShowsEmptyStatesForSeasonsWithoutData selects a season whose
// results are not in the cache, and a team with no results in a season.
func TestExploreShowsEmptyStatesForSeasonsWithoutData(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?season=2024&display=chart")
	expect := playwright.NewPlaywrightAssertions()
	for _, display := range []string{"chart", "gap", "scatter", "quadrant", "table"} {
		t.Run(display, func(t *testing.T) {
			gotoInPage(t, page, "explore?season=2024&display="+display)
			if err := expect.Locator(page.Locator("[data-team-empty]")).ToBeVisible(); err != nil {
				t.Errorf("empty message: %v", err)
			}
			if err := expect.Locator(page.Locator("[data-team-empty]")).ToContainText("No team comparison is available for this season"); err != nil {
				t.Errorf("empty message text: %v", err)
			}
			if err := expect.Locator(page.Locator("[data-team-results]")).ToBeHidden(); err != nil {
				t.Errorf("results are shown for an empty season: %v", err)
			}
		})
	}
	t.Run("rankings", func(t *testing.T) {
		gotoInPage(t, page, "explore/rankings?season=2024")
		if err := expect.Locator(page.Locator("[data-rankings-empty]")).ToBeVisible(); err != nil {
			t.Errorf("empty rankings message: %v", err)
		}
		if err := expect.Locator(page.Locator("[data-rankings-results]")).ToBeHidden(); err != nil {
			t.Errorf("rank cards are shown for an empty season: %v", err)
		}
	})
	t.Run("match by match", func(t *testing.T) {
		gotoInPage(t, page, "explore/match-by-match?season=2024")
		if err := expect.Locator(page.Locator("[data-season-trend-empty]")).ToBeVisible(); err != nil {
			t.Errorf("empty match message: %v", err)
		}
	})
}

// TestExploreSquarePlotsFollowTheViewport checks the Outlier plot and Scored vs
// allowed sizing: both charts are square, grow to the viewport height less the
// page chrome with a 608px floor on desktop, and shrink to fit on a phone.
func TestExploreSquarePlotsFollowTheViewport(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	viewports := []viewport{
		{Name: "short desktop", Width: 1280, Height: 500},
		Desktop,
		{Name: "tall desktop", Width: 1280, Height: 1000},
		Mobile,
	}
	// One page per viewport serves both plots, which it moves between in place.
	pages := map[string]playwright.Page{}
	for _, vp := range viewports {
		pages[vp.Name] = explorePage(t, base, vp, "explore?display=scatter&season=2025")
	}
	for _, plot := range []struct {
		name, path, canvas, wrap string
		// chrome is the vertical space the CSS reserves around the plot.
		chrome float64
	}{
		{"outlier plot", "explore?display=scatter&season=2025", `[data-chart="team-scatter"]`, ".explore-team-scatter-wrap", 72},
		{"scored vs allowed", "explore?display=quadrant&season=2025", `[data-chart="team-quadrant"]`, ".explore-team-quadrant-wrap", 32},
	} {
		for _, vp := range viewports {
			t.Run(plot.name+"/"+vp.Name, func(t *testing.T) {
				page := pages[vp.Name]
				gotoInPage(t, page, plot.path)
				var size struct{ Canvas, Wrap, Parent, Height float64 }
				evalJSON(t, page, `(arg) => {
					const canvas = document.querySelector(arg.canvas);
					const wrap = document.querySelector(arg.wrap);
					const box = canvas.getBoundingClientRect();
					return {canvas: box.width, height: box.height, wrap: wrap.getBoundingClientRect().width, parent: wrap.parentElement.getBoundingClientRect().width};
				}`, map[string]any{"canvas": plot.canvas, "wrap": plot.wrap}, &size)
				if math.Abs(size.Canvas-size.Height) > 1 {
					t.Errorf("plot is %.1f wide and %.1f tall, want square", size.Canvas, size.Height)
				}
				if vp.Width < 600 {
					// The chart card runs to the screen edges on phones, leaving
					// its own padding as the margin.
					if size.Wrap > float64(vp.Width)-24 || size.Wrap < 280 {
						t.Errorf("phone plot is %.1fpx wide in a %dpx viewport, want it to fit with margins", size.Wrap, vp.Width)
					}
					return
				}
				want := math.Min(math.Min(size.Parent, 1200), math.Max(608, float64(vp.Height)-plot.chrome))
				if math.Abs(size.Wrap-want) > 1 {
					t.Errorf("plot is %.1fpx wide in a %dx%d viewport, want %.1f (container %.1f)", size.Wrap, vp.Width, vp.Height, want, size.Parent)
				}
			})
		}
	}
}

// logoLayout is where a scatter chart's visible team logos, marks and plot area
// are, in viewport coordinates.
type logoLayout struct {
	Logos []struct{ Left, Top, Right, Bottom float64 }
	Marks []markPoint
	Area  struct{ Left, Right, Top, Bottom float64 }
	// Radius is the points' drawn radius.
	Radius float64
	Total  int
}

func scatterLogoLayout(t *testing.T, page playwright.Page, canvas, layer string) logoLayout {
	t.Helper()
	var layout logoLayout
	evalJSON(t, page, `(arg) => {
		const element = document.querySelector(arg.canvas);
		const chart = Chart.getChart(element);
		const box = element.getBoundingClientRect();
		const images = [...document.querySelector(arg.layer).querySelectorAll('img')];
		const marks = chart.data.datasets.flatMap((dataset, datasetIndex) => chart.isDatasetVisible(datasetIndex)
			? chart.getDatasetMeta(datasetIndex).data.filter((p) => !p.skip).map((p) => ({x: box.x + p.x, y: box.y + p.y})) : []);
		return {
			logos: images.filter((image) => image.style.visibility === 'visible').map((image) => {
				const r = image.getBoundingClientRect();
				return {left: r.left, top: r.top, right: r.right, bottom: r.bottom};
			}),
			marks,
			area: {left: box.x + chart.chartArea.left, right: box.x + chart.chartArea.right, top: box.y + chart.chartArea.top, bottom: box.y + chart.chartArea.bottom},
			radius: chart.scatterPointRadius,
			total: images.length,
		};
	}`, map[string]any{"canvas": canvas, "layer": layer}, &layout)
	return layout
}

// assertLogoLayout checks the placement rules: logos are 22 to 48px squares
// inside the plot, never overlap each other, and never cover a point.
func assertLogoLayout(t *testing.T, layout logoLayout) {
	t.Helper()
	if len(layout.Logos) < 4 {
		t.Errorf("only %d of %d logos are shown, want at least 4", len(layout.Logos), layout.Total)
	}
	const slack = 0.6
	for i, logo := range layout.Logos {
		width, height := logo.Right-logo.Left, logo.Bottom-logo.Top
		if width < 22-slack || width > 48+slack || math.Abs(width-height) > slack {
			t.Errorf("logo %d is %.1f x %.1f, want a square from 22 to 48px", i, width, height)
		}
		if logo.Left < layout.Area.Left-slack || logo.Right > layout.Area.Right+slack || logo.Top < layout.Area.Top-slack || logo.Bottom > layout.Area.Bottom+slack {
			t.Errorf("logo %d (%v) leaves the plot area %+v", i, logo, layout.Area)
		}
		for j, other := range layout.Logos[i+1:] {
			if logo.Left < other.Right && other.Left < logo.Right && logo.Top < other.Bottom && other.Top < logo.Bottom {
				t.Errorf("logos %d and %d overlap: %v and %v", i, i+1+j, logo, other)
			}
		}
		for _, mark := range layout.Marks {
			if mark.X > logo.Left-layout.Radius+slack && mark.X < logo.Right+layout.Radius-slack &&
				mark.Y > logo.Top-layout.Radius+slack && mark.Y < logo.Bottom+layout.Radius-slack {
				t.Errorf("logo %d (%v) covers the point at (%.1f, %.1f) of radius %.1f", i, logo, mark.X, mark.Y, layout.Radius)
			}
		}
	}
}

// TestExploreTeamLogosAvoidEachOtherAndThePoints checks the logo layout of the
// Outlier plot and Scored vs allowed on a desktop window, after the window is
// resized, and when the logos are turned off.
func TestExploreTeamLogosAvoidEachOtherAndThePoints(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	for _, plot := range []struct{ name, path, canvas, layer, toggle string }{
		{"outlier plot", "explore?display=scatter&season=2025", `[data-chart="team-scatter"]`, "[data-team-scatter-chart-wrap] [data-team-scatter-logo-layer]", "[data-team-scatter-logos]"},
		{"scored vs allowed", "explore?display=quadrant&season=2025&quadrant-data=both", `[data-chart="team-quadrant"]`, "[data-team-quadrant-chart-wrap] [data-team-scatter-logo-layer]", "[data-team-quadrant-logos]"},
	} {
		t.Run(plot.name, func(t *testing.T) {
			t.Parallel()
			page := explorePage(t, base, Desktop, plot.path)
			expect := playwright.NewPlaywrightAssertions()
			// Logo images load asynchronously and the layout reruns when they do.
			if _, err := page.WaitForFunction(`(arg) => [...document.querySelector(arg.layer).querySelectorAll('img')]
				.some((image) => image.style.visibility === 'visible')`, map[string]any{"layer": plot.layer}); err != nil {
				t.Fatalf("no logo became visible: %v", err)
			}
			assertLogoLayout(t, scatterLogoLayout(t, page, plot.canvas, plot.layer))

			if err := page.SetViewportSize(960, 700); err != nil {
				t.Fatalf("resize: %v", err)
			}
			if err := settle(page); err != nil {
				t.Fatalf("settle after resize: %v", err)
			}
			assertLogoLayout(t, scatterLogoLayout(t, page, plot.canvas, plot.layer))

			if err := page.Locator(plot.toggle).Uncheck(); err != nil {
				t.Fatalf("hide logos: %v", err)
			}
			if err := expect.Locator(page.Locator(plot.layer)).ToBeHidden(); err != nil {
				t.Errorf("logo layer after turning logos off: %v", err)
			}
		})
	}
}

// TestExploreSortsScoringAndHistoryTablesInBothDirections sorts the Scoring
// table and the Season by season table in the browser by clicking their
// headers.
func TestExploreSortsScoringAndHistoryTablesInBothDirections(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	column := func(page playwright.Page, rows string, index int) []string {
		t.Helper()
		var cells []string
		evalJSON(t, page, `(arg) => [...document.querySelectorAll(arg.rows)].filter((row) => getComputedStyle(row).display !== 'none').map((row) => row.children[arg.index].textContent.trim())`,
			map[string]any{"rows": rows, "index": index}, &cells)
		return cells
	}

	t.Run("scoring table", func(t *testing.T) {
		t.Parallel()
		page := explorePage(t, base, Desktop, "explore/scoring-table")
		defer expectInPlace(t, page, "sorting the Scoring table")()
		// Matches: 2025 has 182 completed matches and 2026 has 232.
		for _, want := range [][]string{{"232", "182"}, {"182", "232"}} {
			if err := page.Locator(`[data-sort="1"]`).Click(); err != nil {
				t.Fatalf("click Matches header: %v", err)
			}
			if got := column(page, `[data-panel="table"] .explore-table tbody tr`, 1); fmt.Sprint(got) != fmt.Sprint(want) {
				t.Errorf("Matches column = %v, want %v", got, want)
			}
		}
	})

	t.Run("season by season", func(t *testing.T) {
		t.Parallel()
		page := explorePage(t, base, Desktop, "explore/season-by-season")
		defer expectInPlace(t, page, "sorting Season by season")()
		if err := page.Locator(`details[data-history-values] summary`).Click(); err != nil {
			t.Fatalf("open Season table: %v", err)
		}
		link := page.Locator(`[data-history-sort="season"]`)
		for _, want := range [][]string{{"2025", "2026"}, {"2026", "2025"}} {
			if err := link.Click(); err != nil {
				t.Fatalf("click Season header: %v", err)
			}
			if got := historyTableSeasons(t, page); fmt.Sprint(got) != fmt.Sprint(want) {
				t.Errorf("Season column = %v, want %v", got, want)
			}
		}
		if got := queryOf(t, page); got.Get("history-sort") != "season" || got.Get("history-order") != "desc" {
			t.Errorf("URL after two clicks = %v, want history-sort=season&history-order=desc", got)
		}
	})
}

// distributionRows returns each shown Goal distribution table row's cell
// texts; the table also holds the other basis's rows, hidden.
func distributionRows(t *testing.T, page playwright.Page) [][]string {
	t.Helper()
	var rows [][]string
	evalJSON(t, page, `() => [...document.querySelectorAll('[data-distribution-rows] tr')]
		.filter((row) => getComputedStyle(row).display !== 'none').map((row) => [...row.cells].map((cell) => cell.textContent.trim()))`, nil, &rows)
	return rows
}

// distributionSeasons returns the Season column of the distribution table.
func distributionSeasons(t *testing.T, page playwright.Page) string {
	t.Helper()
	var seasons []string
	for _, row := range distributionRows(t, page) {
		seasons = append(seasons, row[0])
	}
	return strings.Join(seasons, ",")
}

// TestExploreGoalDistributionShowsCountsSharesAndBins checks the chart data
// against the table, the bin selector's URL with Back and Forward, keyboard
// inspection of both distribution charts, and table sorting.
func TestExploreGoalDistributionShowsCountsSharesAndBins(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()

	t.Run("chart shares match the table counts", func(t *testing.T) {
		t.Parallel()
		page := explorePage(t, base, Desktop, "explore/goal-distribution?distribution-sort=season&distribution-order=asc")
		var chart struct {
			Labels []string
			Shares [][]float64
		}
		evalJSON(t, page, `() => {
			const chart = Chart.getChart(document.querySelector('[data-chart="distribution"]'));
			return {labels: chart.data.labels, shares: chart.data.datasets.map((dataset) => dataset.data)};
		}`, nil, &chart)
		rows := distributionRows(t, page)
		if len(rows) != 2 || len(chart.Labels) != 2 || len(chart.Shares) != 5 {
			t.Fatalf("rows = %v, chart labels = %v, datasets = %d; want 2 seasons and 5 bins", rows, chart.Labels, len(chart.Shares))
		}
		for season, row := range rows {
			played, err := strconv.ParseFloat(row[1], 64)
			if err != nil {
				t.Fatalf("matches cell %q: %v", row[1], err)
			}
			var total float64
			for bin := range 5 {
				// A cell reads "20 (8.3%)": the count and its share.
				count, share, _ := strings.Cut(row[2+bin], " (")
				wantCount, err := strconv.ParseFloat(count, 64)
				if err != nil {
					t.Fatalf("count cell %q: %v", row[2+bin], err)
				}
				got := chart.Shares[bin][season]
				if math.Abs(got-wantCount/played*100) > 1e-9 {
					t.Errorf("%s, bin %d: chart share %v, want %v of %v matches", row[0], bin, got, wantCount, played)
				}
				if want := fmt.Sprintf("%.1f%%)", got); share != want {
					t.Errorf("%s, bin %d: table share %q, chart share reads %q", row[0], bin, share, want)
				}
				total += got
			}
			if math.Abs(total-100) > 1e-9 {
				t.Errorf("%s: bin shares sum to %v, want 100", row[0], total)
			}
		}
	})

	t.Run("bin selection reaches the URL and survives Back and Forward", func(t *testing.T) {
		t.Parallel()
		page := explorePage(t, base, Desktop, "explore/goal-distribution")
		defer expectInPlace(t, page, "choosing a goal bin")()
		chooseOption(t, page, "[data-segmented=distribution-bin]", "3")
		if got := queryOf(t, page).Get("distribution-bin"); got != "3" {
			t.Fatalf("distribution-bin = %q, want 3", got)
		}
		if err := expect.Locator(page.Locator("[data-distribution-trend-panel]")).ToBeVisible(); err != nil {
			t.Errorf("share-by-season chart for one bin: %v", err)
		}
		if err := expect.Locator(page.Locator("[data-distribution-stacked-panel]")).ToBeHidden(); err != nil {
			t.Errorf("stacked chart still shown for one bin: %v", err)
		}
		if err := expect.Locator(page.Locator("#explore-distribution-title")).ToContainText("3 goals"); err != nil {
			t.Errorf("heading for the 3-goal bin: %v", err)
		}
		var shares []*float64
		evalJSON(t, page, `() => Chart.getChart(document.querySelector('[data-chart="bin-trend"]')).data.datasets[0].data`, nil, &shares)
		// The 3-goal bin is 45 of 182 matches in 2025 and 56 of 232 in 2026.
		var populated []float64
		for _, share := range shares {
			if share != nil {
				populated = append(populated, *share)
			}
		}
		if len(populated) != 2 || math.Abs(populated[0]-45.0/182*100) > 1e-9 || math.Abs(populated[1]-56.0/232*100) > 1e-9 {
			t.Errorf("3-goal shares = %v, want %v and %v", populated, 45.0/182*100, 56.0/232*100)
		}

		chooseOption(t, page, "[data-segmented=distribution-bin]", "0")
		if _, err := page.GoBack(); err != nil {
			t.Fatalf("back: %v", err)
		}
		if got := queryOf(t, page).Get("distribution-bin"); got != "3" {
			t.Errorf("after Back, distribution-bin = %q, want 3", got)
		}
		if got := controlValues(t, page, []string{"[data-segmented=distribution-bin]"})["[data-segmented=distribution-bin]"]; got != "3" {
			t.Errorf("after Back, the selector shows %q, want 3", got)
		}
		if _, err := page.GoBack(); err != nil {
			t.Fatalf("back: %v", err)
		}
		if err := expect.Locator(page.Locator("[data-distribution-stacked-panel]")).ToBeVisible(); err != nil {
			t.Errorf("stacked chart after Back to all totals: %v", err)
		}
		if _, err := page.GoForward(); err != nil {
			t.Fatalf("forward: %v", err)
		}
		if got := controlValues(t, page, []string{"[data-segmented=distribution-bin]"})["[data-segmented=distribution-bin]"]; got != "3" {
			t.Errorf("after Forward, the selector shows %q, want 3", got)
		}
	})

	t.Run("keyboard inspection of both charts", func(t *testing.T) {
		t.Parallel()
		page := explorePage(t, base, Desktop, "explore/goal-distribution")
		assertKeyboardInspection(t, page, `[data-chart="distribution"]`, "of 182 matches")
		chooseOption(t, page, "[data-segmented=distribution-bin]", "2")
		assertKeyboardInspection(t, page, `[data-chart="bin-trend"]`, "2 goals")
	})

	t.Run("table sorts and the sorted URL opens the disclosure", func(t *testing.T) {
		t.Parallel()
		page := explorePage(t, base, Desktop, "explore/goal-distribution")
		defer expectInPlace(t, page, "sorting the distribution table")()
		if err := page.Locator("[data-distribution-values] summary").Click(); err != nil {
			t.Fatalf("open Distribution table: %v", err)
		}
		for _, want := range []struct{ order, seasons string }{{"descending", "2026,2025"}, {"ascending", "2025,2026"}} {
			if err := page.Locator(`[data-distribution-sort="matches"]`).Click(); err != nil {
				t.Fatalf("click Matches header: %v", err)
			}
			if got := distributionSeasons(t, page); got != want.seasons {
				t.Errorf("seasons after sorting %s = %s, want %s", want.order, got, want.seasons)
			}
			if err := expect.Locator(page.Locator(`th:has([data-distribution-sort="matches"])`)).ToHaveAttribute("aria-sort", want.order); err != nil {
				t.Errorf("aria-sort: %v", err)
			}
		}
		if got := queryOf(t, page); got.Get("distribution-sort") != "matches" || got.Get("distribution-order") != "asc" {
			t.Errorf("URL = %v, want distribution-sort=matches&distribution-order=asc", got)
		}
		if _, err := page.GoBack(); err != nil {
			t.Fatalf("back: %v", err)
		}
		if got := distributionSeasons(t, page); got != "2026,2025" {
			t.Errorf("after Back, seasons = %s, want 2025,2026", got)
		}

		// A sorted URL opened directly shows the table already open.
		direct := explorePage(t, base, Desktop, "explore/goal-distribution?distribution-sort=matches&distribution-order=asc")
		if err := expect.Locator(direct.Locator("[data-distribution-values]")).ToHaveAttribute("open", ""); err != nil {
			t.Errorf("disclosure of a directly opened sorted URL: %v", err)
		}
		if got := distributionSeasons(t, direct); got != "2025,2026" {
			t.Errorf("directly opened sorted URL shows seasons %s, want 2026,2025", got)
		}
	})
}

// assertKeyboardInspection focuses the chart and walks Home, ArrowRight, End
// and Escape: a mark becomes active with an open tooltip and an announcement
// that contains wantText, and Escape clears all three.
func assertKeyboardInspection(t *testing.T, page playwright.Page, canvas, wantText string) {
	t.Helper()
	if err := page.Locator(canvas).Focus(); err != nil {
		t.Fatalf("focus %s: %v", canvas, err)
	}
	press := func(key string) {
		t.Helper()
		if err := page.Keyboard().Press(key); err != nil {
			t.Fatalf("press %s on %s: %v", key, canvas, err)
		}
	}
	press("Home")
	first := chartInspection(t, page, canvas)
	if len(first.Active) == 0 || first.TooltipActive == 0 || !strings.Contains(first.Status, wantText) {
		t.Fatalf("%s after Home: %+v, want an active mark, an open tooltip and an announcement containing %q", canvas, first, wantText)
	}
	press("ArrowRight")
	second := chartInspection(t, page, canvas)
	if len(second.Active) == 0 || second.Active[0] == first.Active[0] {
		t.Errorf("%s after ArrowRight: %+v, want a different mark than %+v", canvas, second, first.Active)
	}
	press("End")
	last := chartInspection(t, page, canvas)
	if len(last.Active) == 0 || last.Active[0] == first.Active[0] {
		t.Errorf("%s after End: %+v, want the last mark, not %+v", canvas, last, first.Active)
	}
	// Nothing lies beyond the last mark, so ArrowRight must leave it active.
	press("ArrowRight")
	if beyond := chartInspection(t, page, canvas); len(beyond.Active) == 0 || beyond.Active[0] != last.Active[0] || beyond.Status != last.Status {
		t.Errorf("%s: ArrowRight after End moved to %+v, want to stay on %+v", canvas, beyond.Active, last.Active)
	}
	press("Escape")
	if cleared := chartInspection(t, page, canvas); len(cleared.Active) != 0 || cleared.TooltipActive != 0 || cleared.Status != "" {
		t.Errorf("%s after Escape: %+v, want nothing active", canvas, cleared)
	}
}

// TestExploreChartsInspectWithTheKeyboard walks the keyboard on the charts the
// pin test does not cover: the league trend, the paired-dot and gap-bar team
// charts, Match by match and Season by season.
func TestExploreChartsInspectWithTheKeyboard(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore/scoring-trend")
	for _, chart := range []struct{ name, path, canvas, text string }{
		{"scoring trend", "explore/scoring-trend", `[data-chart="trend"]`, "per match"},
		{"home advantage goals", "explore/home-advantage", `[data-chart="home-goals"]`, "home minus away"},
		{"home advantage points", "explore/home-advantage", `[data-chart="home-points"]`, "home minus away"},
		{"parity", "explore/parity", `[data-chart="parity"]`, "chance level"},
		{"actual vs expected", "explore?display=chart&season=2025", `[data-chart="teams"]`, "played"},
		{"gap to expected", "explore?display=gap&season=2025", `[data-chart="team-gap"]`, "Gap:"},
		{"match by match", "explore/match-by-match?season=2025", `[data-chart="season-trend"]`, ""},
		{"season by season", "explore/season-by-season", `[data-chart="team-history"]`, ""},
	} {
		t.Run(chart.name, func(t *testing.T) {
			gotoInPage(t, page, chart.path)
			assertKeyboardInspection(t, page, chart.canvas, chart.text)
		})
	}
}

// TestExploreDisplaySwitchesRestoreWithBackAndForward moves through the
// Compare teams displays and back, checking the URL, the current tab and which
// plot is shown at each step.
func TestExploreDisplaySwitchesRestoreWithBackAndForward(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?display=chart&season=2025")
	defer expectInPlace(t, page, "switching displays")()
	plots := map[string]string{
		"chart": "[data-team-plot]", "gap": "[data-team-gap-plot]", "scatter": "[data-team-scatter-plot]",
		"quadrant": "[data-team-quadrant-plot]", "table": "[data-team-table]",
	}
	expect := playwright.NewPlaywrightAssertions()
	assertDisplay := func(step, display string) {
		t.Helper()
		if got := queryOf(t, page).Get("display"); got != display {
			t.Errorf("%s: display = %q, want %q", step, got, display)
		}
		if err := expect.Locator(page.Locator("[data-team-display][aria-current=page]").First()).ToHaveAttribute("data-team-display", display); err != nil {
			t.Errorf("%s: current tab: %v", step, err)
		}
		for name, selector := range plots {
			locator := page.Locator("[data-team-results] " + selector).First()
			if name == display {
				if err := expect.Locator(locator).ToBeVisible(); err != nil {
					t.Errorf("%s: the %s plot is not shown: %v", step, name, err)
				}
			} else if err := expect.Locator(locator).ToBeHidden(); err != nil {
				t.Errorf("%s: the %s plot is shown: %v", step, name, err)
			}
		}
	}
	order := []string{"chart", "gap", "scatter", "quadrant", "table"}
	assertDisplay("initial", "chart")
	for _, display := range order[1:] {
		if err := page.Locator(".explore-subviews:not([hidden]) [data-team-display=" + display + "]").Click(); err != nil {
			t.Fatalf("open %s: %v", display, err)
		}
		assertDisplay("forward through "+display, display)
	}
	for i := len(order) - 2; i >= 0; i-- {
		if _, err := page.GoBack(); err != nil {
			t.Fatalf("back: %v", err)
		}
		assertDisplay("back to "+order[i], order[i])
	}
	for _, display := range order[1:] {
		if _, err := page.GoForward(); err != nil {
			t.Fatalf("forward: %v", err)
		}
		assertDisplay("forward to "+display, display)
	}
}

// TestExploreTeamHistoryLeagueContextToggles checks the League context
// checkbox: it reaches the URL, shows the context details, legend and second
// chart, and Back removes them again.
func TestExploreTeamHistoryLeagueContextToggles(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioTeamHistory)
	page := explorePage(t, base, Desktop, "explore/season-by-season")
	defer expectInPlace(t, page, "toggling league context")()
	expect := playwright.NewPlaywrightAssertions()
	assertContext := func(step string, on bool) {
		t.Helper()
		// Off is the default, so the parameter is "off" or absent.
		if got := queryOf(t, page).Get("context"); (got == "on") != on {
			t.Errorf("%s: context = %q, want on = %v", step, got, on)
		}
		if err := expect.Locator(page.Locator("[data-history-context]")).ToBeChecked(playwright.LocatorAssertionsToBeCheckedOptions{Checked: playwright.Bool(on)}); err != nil {
			t.Errorf("%s: checkbox: %v", step, err)
		}
		for _, selector := range []string{"[data-history-context-details]", "[data-history-context-legend]", "[data-history-xg-panel]"} {
			locator := page.Locator(selector)
			if on {
				if err := expect.Locator(locator).ToBeVisible(); err != nil {
					t.Errorf("%s: %s: %v", step, selector, err)
				}
			} else if err := expect.Locator(locator).ToBeHidden(); err != nil {
				t.Errorf("%s: %s: %v", step, selector, err)
			}
		}
	}
	assertContext("initial", false)
	if err := page.Locator("[data-history-context]").Check(); err != nil {
		t.Fatalf("check league context: %v", err)
	}
	assertContext("checked", true)
	if err := page.Locator("[data-history-context]").Uncheck(); err != nil {
		t.Fatalf("uncheck league context: %v", err)
	}
	assertContext("unchecked", false)
	if _, err := page.GoBack(); err != nil {
		t.Fatalf("back: %v", err)
	}
	assertContext("Back to checked", true)
	if _, err := page.GoBack(); err != nil {
		t.Fatalf("back: %v", err)
	}
	assertContext("Back to the start", false)
}

// historyTableSeasons returns the Season column of the Season by season table.
func historyTableSeasons(t *testing.T, page playwright.Page) []string {
	t.Helper()
	texts, err := page.Locator("[data-team-history-rows] tr th").AllTextContents()
	if err != nil {
		t.Fatalf("history table seasons: %v", err)
	}
	return texts
}

// TestExploreWorksWithoutJavaScript turns scripts off and uses what the server
// renders: sortable header links, GET forms with their submit buttons, and the
// full tables.
func TestExploreWorksWithoutJavaScript(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := newPageWith(t, pageOptions{Viewport: Desktop, NoScript: true})
	goTo := func(path string) {
		t.Helper()
		if _, err := page.Goto(base + path); err != nil {
			t.Fatalf("goto %s: %v", path, err)
		}
	}
	expect := playwright.NewPlaywrightAssertions()

	t.Run("compare teams table sorts through links", func(t *testing.T) {
		goTo("explore?display=table&season=2025")
		if err := expect.Locator(page.Locator("[data-team-rows] tr")).ToHaveCount(14); err != nil {
			t.Fatalf("server-rendered table rows: %v", err)
		}
		for _, descending := range []bool{true, false} {
			if err := page.Locator(`[data-team-sort="for-actual"]`).Click(); err != nil {
				t.Fatalf("click sort link: %v", err)
			}
			assertSorted(t, "goals scored", mustNumbers(t, teamTableColumn(t, page, columnForActual)), descending)
			want := "ascending"
			if descending {
				want = "descending"
			}
			if err := expect.Locator(page.Locator(`th:has([data-team-sort="for-actual"])`)).ToHaveAttribute("aria-sort", want); err != nil {
				t.Errorf("aria-sort: %v", err)
			}
		}
	})

	t.Run("compare teams form submits a GET", func(t *testing.T) {
		goTo("explore?display=table&season=2025")
		chooseOption(t, page, "[data-team-season]", "2026")
		chooseOption(t, page, "[data-panel=teams] [data-segmented=units]", "total")
		if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Show comparison"}).Click(); err != nil {
			t.Fatalf("submit: %v", err)
		}
		query := queryOf(t, page)
		for key, want := range map[string]string{"view": "teams", "display": "table", "season": "2026", "units": "total"} {
			if got := query.Get(key); got != want {
				t.Errorf("submitted URL %s = %q, want %q (%s)", key, got, want, page.URL())
			}
		}
		if err := expect.Locator(page.Locator("[data-team-table-caption]")).ToContainText("Totals"); err != nil {
			t.Errorf("table caption after submitting totals: %v", err)
		}
	})

	t.Run("season by season sorts and filters", func(t *testing.T) {
		goTo("explore/season-by-season")
		if got := historyTableSeasons(t, page); len(got) != 2 || got[0] != "2026" || got[1] != "2025" {
			t.Fatalf("default season order = %v, want newest first", got)
		}
		if err := page.Locator(`details[data-history-values] summary`).Click(); err != nil {
			t.Fatalf("open Season table: %v", err)
		}
		if err := page.Locator(`[data-history-sort="season"]`).Click(); err != nil {
			t.Fatalf("click season header: %v", err)
		}
		if got := historyTableSeasons(t, page); len(got) != 2 || got[0] != "2025" || got[1] != "2026" {
			t.Errorf("season order after toggling = %v, want oldest first", got)
		}
		if got := queryOf(t, page); got.Get("history-sort") != "season" || got.Get("history-order") != "asc" {
			t.Errorf("URL after toggling = %v, want history-sort=season&history-order=asc", got)
		}
		chooseOption(t, page, "[data-history-team]", teamGotham)
		if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Show team history"}).Click(); err != nil {
			t.Fatalf("submit: %v", err)
		}
		if err := expect.Locator(page.Locator("[data-history-team-name]")).ToContainText("Gotham FC"); err != nil {
			t.Errorf("history team after submitting: %v", err)
		}
		if got := queryOf(t, page); got.Get("history-order") != "asc" {
			t.Errorf("submitting the form dropped the sort order: %v", got)
		}
	})

	t.Run("rankings form submits a GET", func(t *testing.T) {
		goTo("explore/rankings?season=2025")
		chooseOption(t, page, "[data-team-rankings-controls] [name=team]", teamGotham)
		if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Show rankings"}).Click(); err != nil {
			t.Fatalf("submit: %v", err)
		}
		if err := expect.Locator(page.Locator("[data-rankings-team]")).ToContainText("Gotham FC"); err != nil {
			t.Errorf("rankings team after submitting: %v", err)
		}
		if err := expect.Locator(page.Locator("[data-rankings-cards] .explore-rank-card")).ToHaveCount(6); err != nil {
			t.Errorf("rank cards: %v", err)
		}
	})

	t.Run("parity selects a season with a GET form and links", func(t *testing.T) {
		goTo("explore/parity")
		if err := expect.Locator(page.Locator("[data-parity-strip-title]")).ToHaveText("Teams in 2025"); err != nil {
			t.Fatalf("default strip: %v", err)
		}
		if err := expect.Locator(page.Locator(".explore-parity-list li")).ToHaveCount(14); err != nil {
			t.Errorf("server-rendered strip: %v", err)
		}
		chooseOption(t, page, "[data-parity-season]", "2026")
		chooseOption(t, page, "[data-segmented=parity-series]", "both")
		if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Show season"}).Click(); err != nil {
			t.Fatalf("submit: %v", err)
		}
		if got := queryOf(t, page); got.Get("season") != "2026" || got.Get("parity-series") != "both" || got.Get("view") != "parity" {
			t.Errorf("submitted URL = %v", got)
		}
		if err := expect.Locator(page.Locator("[data-parity-strip-title]")).ToContainText("Teams in 2026 (in progress"); err != nil {
			t.Errorf("strip after submitting: %v", err)
		}
		if err := expect.Locator(page.Locator(".explore-parity-list li").First()).ToContainText("xPPG"); err != nil {
			t.Errorf("strip without xPPG after choosing both: %v", err)
		}
		if err := page.Locator("details[data-parity-values] summary").Click(); err != nil {
			t.Fatalf("open values: %v", err)
		}
		if err := page.Locator(`[data-parity-season-link="2025"]`).Click(); err != nil {
			t.Fatalf("click season link: %v", err)
		}
		if got := queryOf(t, page); got.Get("season") != "2025" || got.Get("parity-series") != "both" {
			t.Errorf("season link URL = %v, want 2025 keeping the series", got)
		}
	})
}

// homeAdvantageSeasons returns the Season column of the Home advantage table.
func homeAdvantageSeasons(t *testing.T, page playwright.Page) []string {
	t.Helper()
	var seasons []string
	evalJSON(t, page, `() => [...document.querySelectorAll('[data-home-rows] tr')].filter((row) => getComputedStyle(row).display !== 'none').map((row) => row.cells[0].textContent.trim())`, nil, &seasons)
	return seasons
}

// TestExploreHomeAdvantageShowsAlignedPanelsAndSortsInPlace checks the two
// small multiples against the table, the zero line, the gap for 2020, and the
// table's in-place sorting with Back and Forward.
func TestExploreHomeAdvantageShowsAlignedPanelsAndSortsInPlace(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioOverview)
	page := explorePage(t, base, Desktop, "explore/home-advantage")

	var state struct {
		Labels []string
		Panels map[string]struct{ Min, Max float64 }
		Data   map[string][][]*float64
		Series map[string][]string
	}
	evalJSON(t, page, `() => {
		const state = {labels: null, panels: {}, data: {}, series: {}};
		for (const name of ['home-goals', 'home-points']) {
			const chart = Chart.getChart(document.querySelector('[data-chart="' + name + '"]'));
			state.labels ??= chart.data.labels;
			if (JSON.stringify(state.labels) !== JSON.stringify(chart.data.labels)) throw new Error('panels do not share an x axis');
			state.panels[name] = {min: chart.scales.y.min, max: chart.scales.y.max};
			state.data[name] = chart.data.datasets.map((dataset) => dataset.data);
			state.series[name] = chart.data.datasets.map((dataset) => dataset.label);
		}
		return {Labels: state.labels, Panels: state.panels, Data: state.data, Series: state.series};
	}`, nil, &state)
	// The seeded cache derives 2026's inventory from the catalog, which these 20
	// matches do not meet, so the active season is not plotted here; the Go
	// tests cover it.
	if len(state.Labels) != 10 || state.Labels[0] != "2016" || state.Labels[9] != "2025" {
		t.Fatalf("shared x axis = %v, want every year from 2016 to 2025", state.Labels)
	}
	for name, panel := range state.Panels {
		if panel.Min > 0 || panel.Max < 0 {
			t.Errorf("%s axis runs %v to %v, want the zero line inside it", name, panel.Min, panel.Max)
		}
		// 2020 has no season, so each series has a gap there and nowhere else.
		for index, series := range state.Data[name] {
			for position, value := range series {
				if (state.Labels[position] == "2020") != (value == nil) {
					t.Errorf("%s series %d at %s = %v, want a gap only in 2020", name, index, state.Labels[position], value)
				}
			}
		}
	}
	if fmt.Sprint(state.Series["home-goals"]) != "[Goals xG]" || fmt.Sprint(state.Series["home-points"]) != "[Points xPoints]" {
		t.Errorf("series = %v", state.Series)
	}
	if rows := homeAdvantageSeasons(t, page); len(rows) != 9 || rows[0] != "2025" || rows[8] != "2016" {
		t.Errorf("table seasons = %v, want nine seasons, newest first", rows)
	}

	defer expectInPlace(t, page, "sorting Home advantage")()
	column := func(index int) []string {
		var cells []string
		evalJSON(t, page, `(index) => [...document.querySelectorAll('[data-home-rows] tr')].filter((row) => getComputedStyle(row).display !== 'none').map((row) => row.cells[index].textContent.trim())`, index, &cells)
		return cells
	}
	if err := page.Locator(`details[data-home-values] summary`).Click(); err != nil {
		t.Fatalf("open values: %v", err)
	}
	for _, descending := range []bool{true, false} {
		if err := page.Locator(`[data-home-sort="goals"]`).Click(); err != nil {
			t.Fatalf("click Goals header: %v", err)
		}
		assertSorted(t, "goals gap", mustNumbers(t, column(2)), descending)
	}
	if got := queryOf(t, page); got.Get("home-sort") != "goals" || got.Get("home-order") != "asc" {
		t.Errorf("URL after two clicks = %v, want home-sort=goals&home-order=asc", got)
	}
	if _, err := page.GoBack(); err != nil {
		t.Fatalf("back: %v", err)
	}
	assertSorted(t, "goals gap after Back", mustNumbers(t, column(2)), true)
	if _, err := page.GoForward(); err != nil {
		t.Fatalf("forward: %v", err)
	}
	assertSorted(t, "goals gap after Forward", mustNumbers(t, column(2)), false)
}

// paritySelection returns the strip's season heading.
func paritySelection(t *testing.T, page playwright.Page) string {
	t.Helper()
	var title string
	evalJSON(t, page, `() => document.querySelector('[data-parity-strip-title]').textContent`, nil, &title)
	return title
}

// TestExploreParitySelectsSeasonsInPlace checks the trend against its table,
// then selects seasons from the table, the select, the chart and the keyboard
// without a data request, and restores each one with Back and Forward.
func TestExploreParitySelectsSeasonsInPlace(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioOverview)
	page := explorePage(t, base, Desktop, "explore/parity")

	var state struct {
		Labels  []string
		Series  []string
		Spread  []*float64
		Chance  []*float64
		Visible []bool
	}
	evalJSON(t, page, `() => {
		const chart = Chart.getChart(document.querySelector('[data-chart="parity"]'));
		return {Labels: chart.data.labels, Series: chart.data.datasets.map((d) => d.label),
			Spread: chart.data.datasets[0].data, Chance: chart.data.datasets[2].data,
			Visible: chart.data.datasets.map((_, i) => chart.isDatasetVisible(i))};
	}`, nil, &state)
	if len(state.Labels) != 10 || state.Labels[0] != "2016" || state.Labels[9] != "2025" {
		t.Fatalf("x axis = %v, want every year from 2016 to 2025", state.Labels)
	}
	if fmt.Sprint(state.Series) != "[PPG spread xPPG spread Chance level]" || fmt.Sprint(state.Visible) != "[true false true]" {
		t.Errorf("series = %v visible %v, want the xPPG spread hidden by default", state.Series, state.Visible)
	}
	for index, year := range state.Labels {
		if (year == "2020") != (state.Spread[index] == nil) || (year == "2020") != (state.Chance[index] == nil) {
			t.Errorf("%s spread %v chance %v, want a gap only in 2020", year, state.Spread[index], state.Chance[index])
		}
	}
	// The overview's 2018 has two teams far behind: its spread clears chance.
	if position := slices.Index(state.Labels, "2018"); *state.Spread[position] <= *state.Chance[position] {
		t.Errorf("2018 spread %v is not above chance %v", *state.Spread[position], *state.Chance[position])
	}
	if got := paritySelection(t, page); got != "Teams in 2025" {
		t.Errorf("default strip = %q, want the newest completed season", got)
	}
	var marks int
	evalJSON(t, page, `() => document.querySelectorAll('[data-parity-strip] svg circle').length`, nil, &marks)
	if marks != 14 {
		t.Errorf("strip marks = %d, want one per team", marks)
	}

	defer expectInPlace(t, page, "selecting a Parity season")()
	if err := page.Locator("details[data-parity-values] summary").Click(); err != nil {
		t.Fatalf("open values: %v", err)
	}
	if err := page.Locator(`[data-parity-season-link="2018"]`).Click(); err != nil {
		t.Fatalf("click 2018: %v", err)
	}
	if got := paritySelection(t, page); got != "Teams in 2018" || queryOf(t, page).Get("season") != "2018" {
		t.Errorf("after the table link: %q, %v", got, queryOf(t, page))
	}
	chooseOption(t, page, "[data-parity-season]", "2024")
	if got := paritySelection(t, page); got != "Teams in 2024" {
		t.Errorf("after the select: %q", got)
	}
	// 2024 has two teams tied on the best PPG; the summary names both.
	var summary string
	evalJSON(t, page, `() => document.querySelector('[data-parity-summary]').textContent`, nil, &summary)
	if !regexp.MustCompile(`from [^()]+, [^()]+ \(2\.85\) down to`).MatchString(summary) {
		t.Errorf("2024 summary = %q, want both tied leaders", summary)
	}

	// Keyboard: Home inspects the first season and Enter selects it.
	canvas := page.Locator(`[data-chart="parity"]`)
	if err := canvas.Focus(); err != nil {
		t.Fatalf("focus chart: %v", err)
	}
	for _, key := range []string{"Home", "Enter"} {
		if err := canvas.Press(key); err != nil {
			t.Fatalf("press %s: %v", key, err)
		}
	}
	if got := paritySelection(t, page); got != "Teams in 2016" {
		t.Errorf("after Home and Enter: %q", got)
	}

	chooseOption(t, page, "[data-segmented=parity-series]", "both")
	evalJSON(t, page, `() => document.querySelectorAll('[data-parity-strip] svg .explore-parity-expected').length`, nil, &marks)
	if marks != 10 {
		t.Errorf("xPPG marks = %d, want one per team", marks)
	}

	for _, step := range []struct {
		back bool
		want string
	}{
		{true, "Teams in 2016"}, {true, "Teams in 2024"}, {true, "Teams in 2018"}, {false, "Teams in 2024"},
	} {
		var err error
		if step.back {
			_, err = page.GoBack()
		} else {
			_, err = page.GoForward()
		}
		if err != nil {
			t.Fatalf("history: %v", err)
		}
		if got := paritySelection(t, page); got != step.want {
			t.Errorf("after %s: %q, want %q", map[bool]string{true: "Back", false: "Forward"}[step.back], got, step.want)
		}
	}
}

// TestExploreSeasonTrendAxesShowAScale checks every Match by match chart and
// smoothing mode at desktop size: each visible panel's y axis must label at
// least two nonzero values inside its bounds. Chart.js's own tick thinning
// once left the per-match Differential axis labelled only at zero. Per-match
// goals are whole numbers, so their labels carry no decimals.
func TestExploreSeasonTrendAxesShowAScale(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore/match-by-match?season=2025")
	for _, view := range []string{"balance", "compare", "difference", "points", "relative"} {
		for _, mode := range []string{"match", "rolling"} {
			t.Run(view+"/"+mode, func(t *testing.T) {
				gotoInPage(t, page, "explore/match-by-match?season=2025&trend-view="+view+"&trend-mode="+mode)
				var axes []struct {
					Name     string
					Min, Max float64
					Ticks    []float64
					Labels   []string
				}
				evalJSON(t, page, `() => ['season-trend', 'season-trend-xg', 'season-points-gap', 'season-margin', 'season-margin-xg'].flatMap((name) => {
					const canvas = document.querySelector('[data-chart="' + name + '"]');
					if (canvas.closest('[hidden]')) return [];
					const y = Chart.getChart(canvas).scales.y;
					return [{Name: name, Min: y.min, Max: y.max, Ticks: y.ticks.map((tick) => tick.value), Labels: y.ticks.map((tick) => tick.label)}];
				})`, nil, &axes)
				if len(axes) == 0 {
					t.Fatal("no visible chart")
				}
				for _, axis := range axes {
					nonzero := 0
					for _, tick := range axis.Ticks {
						if tick < axis.Min-1e-9 || tick > axis.Max+1e-9 {
							t.Errorf("%s tick %v outside [%v, %v]", axis.Name, tick, axis.Min, axis.Max)
						}
						if tick != 0 {
							nonzero++
						}
					}
					if nonzero < 2 {
						t.Errorf("%s axis [%v, %v] labels %v, want at least two nonzero ticks", axis.Name, axis.Min, axis.Max, axis.Labels)
					}
				}
			})
		}
	}
	t.Run("per-match goals use whole-number labels", func(t *testing.T) {
		gotoInPage(t, page, "explore/match-by-match?season=2025&trend-view=balance&series=goals&smoothing=none")
		var labels []string
		evalJSON(t, page, `() => Chart.getChart(document.querySelector('[data-chart="season-margin"]')).scales.y.ticks.map((tick) => tick.label)`, nil, &labels)
		for _, label := range labels {
			if strings.Contains(label, ".") {
				t.Errorf("per-match goal axis labels %v, want whole numbers", labels)
				break
			}
		}
	})
}

func TestExploreSeasonTrendAlwaysShowsBothSeriesAndCarriesSeasonBySeasonChoice(t *testing.T) {
	t.Parallel()
	expect := playwright.NewPlaywrightAssertions()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	for _, carried := range []string{"", "goals", "xg"} {
		name, selection := carried, carried
		if selection == "" {
			name, selection = "default", "both"
		}
		t.Run(name, func(t *testing.T) {
			path := "explore/match-by-match?season=2025"
			if carried != "" {
				path += "&series=" + carried
			}
			page := explorePage(t, base, Mobile, path)
			for _, selector := range []string{"[data-chart=season-trend]", "[data-chart=season-trend-xg]"} {
				if err := expect.Locator(page.Locator(selector)).ToBeVisible(); err != nil {
					t.Errorf("%s is not visible: %v", selector, err)
				}
			}
			if count, err := page.Locator("[data-trend-data-control]").Count(); err != nil || count != 0 {
				t.Fatalf("Match by match Show control count = %d (%v), want 0", count, err)
			}
			if err := expect.Locator(page.Locator("[data-trend-carried-series]")).ToHaveValue(selection); err != nil {
				t.Fatal(err)
			}
			gotoInPage(t, page, path+"&smoothing=none")
			for _, selector := range []string{"[data-chart=season-margin]", "[data-chart=season-margin-xg]"} {
				if err := expect.Locator(page.Locator(selector)).ToBeVisible(); err != nil {
					t.Errorf("%s is not visible in unsmoothed mode: %v", selector, err)
				}
			}
			click(t, page.Locator("[data-view-choice=team-history]"))
			if got := queryOf(t, page); got.Get("series") != carried || got.Get("view") != "team-history" {
				t.Fatalf("Season by season URL = %v, want carried series=%s", got, carried)
			}
			if err := expect.Locator(page.Locator("[data-panel=team-history] [data-segmented=series] input:checked")).ToHaveValue(selection); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestExploreSeasonTrendInspectionNumbersAndResult(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	path := "explore/match-by-match?season=2025&team=kRQa8JOqKZ"
	page := explorePage(t, base, Mobile, path)
	// Angel City's first match is a 2–0 win with 1.10–0.70 xG and 1.54 xPoints.
	// Its second match is a 1–0 win from a penalty: excluding penalties leaves
	// a level goal margin while the official result remains a win.
	cases := []struct {
		view, mode string
		table      []string
		lines      []string
	}{
		{"balance", "match", []string{"3", "1.10", "0.70", "1.54"}, []string{"xG for: 1.10", "xG against: 0.70"}},
		{"balance", "rolling", []string{"3", "1.10", "0.70", "1.54", "2.00", "0.00", "1.10", "0.70"}, []string{"Goals scored: 2.00 per match", "Goals allowed: 0.00 per match", "xG scored: 1.10 per match", "xG allowed: 0.70 per match"}},
		{"compare", "match", []string{"3", "1.10", "0.70", "1.54", "+0.90", "-0.70"}, []string{"Goals: 2–0", "xG for: 1.10", "xG against: 0.70", "Goals for − xG for: +0.90", "Goals against − xG against: -0.70"}},
		{"compare", "rolling", []string{"3", "1.10", "0.70", "1.54", "+0.90", "-0.70", "2.00", "1.10", "0.00", "0.70"}, []string{"Goals scored: 2.00 per match", "xG scored: 1.10 per match", "Goals allowed: 0.00 per match", "xG allowed: 0.70 per match"}},
		{"difference", "match", []string{"3", "1.10", "0.70", "1.54", "2", "0.40"}, []string{"Goal margin: +2", "xG margin: +0.40"}},
		{"difference", "rolling", []string{"3", "1.10", "0.70", "1.54", "2", "0.40", "2.00", "0.40"}, []string{"Goal margin: +2.00 per match", "xG margin: +0.40 per match"}},
		{"points", "match", []string{"3", "1.10", "0.70", "1.54", "+1.46"}, []string{"Points: 3", "xPoints: 1.54", "Points − xPoints: +1.46"}},
		{"points", "rolling", []string{"3", "1.10", "0.70", "1.54", "+1.46", "3.00", "1.54"}, []string{"Points: 3.00 per match", "xPoints: 1.54 per match"}},
		{"relative", "match", []string{"3", "1.10", "0.70", "1.54"}, []string{"Goals scored: 2", "Goals allowed: 0"}},
		{"relative", "rolling", []string{"3", "1.10", "0.70", "1.54", "2.00", "0.00"}, []string{"Goals scored: 2.00 per match", "Goals allowed: 0.00 per match"}},
	}
	check := func(t *testing.T, index int, scoreResult string, wantTable, wantLines []string) {
		t.Helper()
		var charts []struct{ Selector, Title, Lines string }
		evalJSON(t, page, `(index) => ['season-trend', 'season-trend-xg', 'season-points-gap', 'season-margin', 'season-margin-xg'].flatMap(name => {
   const selector = '[data-chart="'+name+'"]', canvas = document.querySelector(selector);
   if (!canvas.getClientRects().length) return [];
   const c = Chart.getChart(canvas), callbacks = c.options.plugins.tooltip.callbacks;
   const items = [{chart:c, dataIndex:index}];
   if (name === 'season-points-gap' || name.startsWith('season-margin')) {
     const r = c.meetings[index];
     return [{selector, title:[r.date,r.venue,r.opponent,r.score,r.result ?? {3:'Win',1:'Draw',0:'Loss'}[r.values[3].actual]].join(' · '), lines:callbacks.label(items[0]).join(' ')}];
   }
   return [{selector, title:callbacks.title(items).join(' '), lines:callbacks.beforeBody(items).join(' ')}];
  })`, index, &charts)
		if len(charts) == 0 {
			t.Fatal("no charts")
		}
		var allLines string
		for _, chart := range charts {
			if !strings.HasSuffix(chart.Title, scoreResult) {
				t.Fatalf("tooltip title: %q, want suffix %q", chart.Title, scoreResult)
			}
			allLines += " " + chart.Lines
			if err := page.Locator(chart.Selector).Focus(); err != nil {
				t.Fatal(err)
			}
			if err := page.Keyboard().Press("Home"); err != nil {
				t.Fatal(err)
			}
			if index == 1 {
				if err := page.Keyboard().Press("ArrowRight"); err != nil {
					t.Fatal(err)
				}
			}
			if got := chartInspection(t, page, chart.Selector); !strings.Contains(got.Status, chart.Title) {
				t.Fatalf("keyboard description: %q, want %q", got.Status, chart.Title)
			}
		}
		for _, line := range wantLines {
			if !regexp.MustCompile(`(?:^| )` + regexp.QuoteMeta(line) + `(?: |$)`).MatchString(allLines) {
				t.Fatalf("tooltip lines %q lack %q", allLines, line)
			}
		}
		var values []string
		evalJSON(t, page, `(index) => [...document.querySelectorAll('[data-trend-rows] tr')[index].cells].slice(6).map(cell => cell.textContent)`, index, &values)
		params := queryOf(t, page)
		if index == 1 && params.Get("penalties") == "exclude" {
			// The official points stay at three; the selected basis is level.
			if len(values) != 7 || values[0] != "3" || values[1] != "0–0" || !slices.Equal(values[len(values)-2:], wantTable) {
				t.Fatalf("non-penalty table values: %v", values)
			}
			return
		}
		if !slices.Equal(values, wantTable) {
			t.Fatalf("table values: %v, want %v", values, wantTable)
		}
	}
	for _, tc := range cases {
		t.Run(tc.view+"/"+tc.mode, func(t *testing.T) {
			gotoInPage(t, page, path+"&trend-view="+tc.view+"&trend-mode="+tc.mode)
			check(t, 0, "2–0 · Win", tc.table, tc.lines)
		})
	}
	t.Run("official result with penalties excluded", func(t *testing.T) {
		visit(t, page, base+path+"&penalties=exclude&trend-view=difference&smoothing=none")
		check(t, 1, "1–0 · Win", []string{"0", "-0.40"}, []string{"Non-penalty goal margin: 0", "npxG margin: -0.40"})
	})
}

func TestExploreSeasonPointsGap(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()
	for _, vp := range []viewport{Desktop, Mobile} {
		page := explorePage(t, base, vp, "explore/match-by-match?season=2025&trend-view=points&smoothing=none")
		assertPointsChart(t, page, `[data-chart="season-points-gap"]`, `[data-trend-points-tiles]`)
		if err := page.Locator("[data-trend-values] summary").Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator("[data-trend-sort=points-gap]").Click(); err != nil {
			t.Fatal(err)
		}
		if queryOf(t, page).Get("trend-order") != "desc" {
			t.Fatal("sort state lost")
		}
		var ordered bool
		evalJSON(t, page, `()=>{const values=[...document.querySelectorAll('[data-trend-rows] tr')].map(r=>Number(r.lastElementChild.textContent));return values.every((v,i)=>!i||v<=values[i-1]);}`, nil, &ordered)
		if !ordered {
			t.Fatal("gap column must sort by exact difference")
		}
		chooseOption(t, page, "[data-trend-smoothing]", "5")
		if queryOf(t, page).Get("trend-sort") != "points-gap" || queryOf(t, page).Get("trend-order") != "desc" {
			t.Fatal("rolling mode lost gap sort")
		}
		if err := expect.Locator(page.Locator("[data-trend-points-tiles]")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("[data-trend-points-panel]")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		var lines bool
		evalJSON(t, page, `()=>{const c=Chart.getChart(document.querySelector('[data-chart="season-trend"]'));return c.data.datasets.length===2&&c.data.datasets.every(d=>d.type==='line');}`, nil, &lines)
		if !lines {
			t.Fatal("rolling points must retain two lines")
		}
		if _, err := page.GoBack(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("[data-trend-points-panel]")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		assertPointsChart(t, page, `[data-chart="season-points-gap"]`, `[data-trend-points-tiles]`)
	}
	// Bay FC's 2026 first home appearance lacks xPoints, even though xG exists.
	page := explorePage(t, base, Mobile, "explore/match-by-match?season=2026&team=315VnJ759x&trend-view=points&smoothing=none")
	assertPointsChart(t, page, `[data-chart="season-points-gap"]`, `[data-trend-points-tiles]`)
	if err := expect.Locator(page.Locator("[data-trend-points-tiles] [data-points-tile=All]")).ToContainText("xPoints incomplete"); err != nil {
		t.Fatal(err)
	}
	var missing bool
	evalJSON(t, page, `()=>{const c=Chart.getChart(document.querySelector('[data-chart="season-points-gap"]'));return c.data.datasets[0].data.some(v=>v===null)&&c.meetings.length===c.getDatasetMeta(0).data.length;}`, nil, &missing)
	if !missing {
		t.Fatal("missing xPoints must retain an empty chart slot")
	}
}

func TestExploreSeasonPointsEmptyAndVenueDates(t *testing.T) {
	t.Parallel()
	archive := apptest.CacheScenario(t, apptest.ScenarioSeasonTrend)
	for i := range archive {
		for j := range archive[i].Data.Games {
			archive[i].Data.Games[j].RawJSON = `{"stadium_id":"unknown"}`
		}
		if archive[i].Entry.Season == "2026" {
			for j := range archive[i].Data.XGoals {
				archive[i].Data.XGoals[j].HomeXPoints.Valid, archive[i].Data.XGoals[j].AwayXPoints.Valid = false, false
			}
		}
	}
	base := exploreBaseArchive(t, archive)
	expect := playwright.NewPlaywrightAssertions()
	for _, vp := range []viewport{Desktop, Mobile} {
		page := explorePage(t, base, vp, "explore/match-by-match?season=2026&trend-view=points&smoothing=none")
		for _, year := range []string{"2026", "2025", "2026"} {
			chooseOption(t, page, "[data-trend-season]", year)
			if year == "2026" {
				if err := expect.Locator(page.Locator("[data-trend-points-empty]")).ToHaveText("No xPoints is available for these matches."); err != nil {
					t.Fatal(err)
				}
				if err := expect.Locator(page.Locator("[data-trend-points-empty]")).ToBeVisible(); err != nil {
					t.Fatal(err)
				}
				for _, selector := range []string{"[data-trend-points-wrap]", "[data-trend-points-hint]"} {
					if err := expect.Locator(page.Locator(selector)).ToBeHidden(); err != nil {
						t.Fatal(err)
					}
				}
			} else {
				if err := expect.Locator(page.Locator("[data-trend-points-empty]")).ToBeHidden(); err != nil {
					t.Fatal(err)
				}
				assertPointsChart(t, page, `[data-chart="season-points-gap"]`, `[data-trend-points-tiles]`)
				if err := expect.Locator(page.Locator("[data-trend-venue-date-unavailable]")).ToBeVisible(); err != nil {
					t.Fatal(err)
				}
				var known bool
				evalJSON(t, page, `()=>{const rows=Chart.getChart(document.querySelector('[data-chart="season-points-gap"]')).meetings;return rows.every(r=>r.venueDateUnavailable && ['Home','Away'].includes(r.venue)) && rows.some(r=>r.venue==='Away');}`, nil, &known)
				if !known {
					t.Fatal("unknown stadium time zones must retain Home/Away designation and encoding")
				}
			}
			assertNoHorizontalOverflow(t, page)
		}
	}
}

func TestExplorePointsOnlySwitchDropsPenaltyBasis(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?measure=for&penalties=exclude")
	expect := playwright.NewPlaywrightAssertions()
	chooseOption(t, page, "[data-panel=teams] [data-segmented=measure]", "points")
	if err := page.WaitForURL("**measure=points**"); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-panel=teams] .penalties-select")).ToBeHidden(); err != nil {
		t.Fatal(err)
	}
	if queryOf(t, page).Has("penalties") {
		t.Fatalf("points-only selection retained penalties: %s", page.URL())
	}
	if err := expect.Locator(page.Locator("[data-points-note=teams]")).ToBeHidden(); err != nil {
		t.Fatal(err)
	}
	chooseOption(t, page, "[data-panel=teams] [data-segmented=measure]", "for")
	if queryOf(t, page).Has("penalties") {
		t.Fatalf("switching back to goals did not use Included: %s", page.URL())
	}
	if err := expect.Locator(page.Locator("[data-panel=teams] .penalties-select")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
}

func TestExplorePointsOnlyNavigationRestoresMixedViewPenaltyControls(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore/parity")
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator("[data-panel=parity] .penalties-select")).ToBeHidden(); err != nil {
		t.Fatal(err)
	}
	gotoInPage(t, page, "explore/home-advantage")
	if err := expect.Locator(page.Locator("[data-panel=home-advantage] .penalties-select")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	var inactiveParityControlRemainsHidden bool
	evalJSON(t, page, `() => document.querySelector('[data-panel=parity] .penalties-select').hidden`, nil, &inactiveParityControlRemainsHidden)
	if !inactiveParityControlRemainsHidden {
		t.Fatal("navigating to Home advantage unexpectedly revealed the inactive Parity control")
	}
	gotoInPage(t, page, "explore?display=table")
	if err := expect.Locator(page.Locator("[data-panel=teams] .penalties-select")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	setPenalties(t, page, "[data-panel=teams] [data-penalties-selector]", true)
	if err := page.WaitForURL("**penalties=exclude**"); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-points-note=teams]")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
}

func TestExplorePointsOnlyPenaltyVisibilityMatchesSelectionMatrix(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore")
	expect := playwright.NewPlaywrightAssertions()
	for _, selection := range apptest.ExplorePointsOnlyCases() {
		path := explorePath(selection.Query)
		gotoInPage(t, page, path)
		locator := page.Locator(selection.Selector)
		if selection.PointsOnly {
			if err := expect.Locator(locator).ToBeHidden(); err != nil {
				t.Fatalf("%s: expected Penalties hidden: %v", path, err)
			}
		} else if err := expect.Locator(locator).ToBeVisible(); err != nil {
			t.Fatalf("%s: expected Penalties visible: %v", path, err)
		}
	}
}

func TestExploreSeasonMarginsPanelsAndCoverage(t *testing.T) {
	t.Parallel()
	expect := playwright.NewPlaywrightAssertions()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	for _, vp := range []viewport{Desktop, Mobile} {
		page := explorePage(t, base, vp, "explore/match-by-match?season=2026&team=odMX2OJqYL&trend-view=difference&smoothing=none")
		defer expectInPlace(t, page, "Margins smoothing and table")()
		assertMarginPanels(t, page, "season-margin", "season-margin-xg")
		if err := expect.Locator(page.Locator("[data-trend-margin-tiles]")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("[data-trend-margin-tiles]")).ToContainText("xG incomplete"); err != nil {
			t.Fatal(err)
		}
		var consistent bool
		evalJSON(t, page, `()=>{
   const chart=Chart.getChart(document.querySelector('[data-chart="season-margin-xg"]'));
   const tiles=[...document.querySelectorAll('[data-trend-margin-tiles] [data-h2h-tile]')], first=tiles[0].getBoundingClientRect();
   return chart.data.datasets[0].data.some(v=>v===null) && tiles.every(tile=>{
    const r=tile.getBoundingClientRect(), rows=chart.meetings.filter(row=>tile.dataset.h2hTile==='All'||row.venue===tile.dataset.h2hTile);
    const covered=rows.filter(row=>NWSLMargins.xgMargin(row)!==null).length;
    return Math.abs(r.top-first.top)<1 && Math.abs(r.width-first.width)<1 && tile.scrollWidth<=tile.clientWidth && (covered===rows.length || tile.textContent.includes('xG '+covered+'/'+rows.length+' matches'));
   });
  }`, nil, &consistent)
		if !consistent {
			t.Fatal("missing xG must retain slots and accurate coverage in three equal tiles")
		}
		for _, name := range []string{"season-margin", "season-margin-xg"} {
			canvas := page.Locator(`[data-chart="` + name + `"]`)
			if err := canvas.Focus(); err != nil {
				t.Fatal(err)
			}
			if err := canvas.Press("Home"); err != nil {
				t.Fatal(err)
			}
			if got := chartInspection(t, page, `[data-chart="`+name+`"]`); !strings.Contains(got.Status, "Goal margin:") || !strings.Contains(got.Status, "xG margin:") {
				t.Fatal(got.Status)
			}
		}
		assertNoHorizontalOverflow(t, page)
		chooseOption(t, page, "[data-trend-view]", "points")
		if err := expect.Locator(page.Locator("[data-trend-points-tiles]")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		chooseOption(t, page, "[data-trend-view]", "difference")
		if err := expect.Locator(page.Locator("[data-trend-points-tiles]")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		chooseOption(t, page, "[data-trend-smoothing]", "5")
		if err := expect.Locator(page.Locator("[data-trend-margin-tiles]")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("[data-trend-goals-title]")).ToHaveText("Margins · 5-match average"); err != nil {
			t.Fatal(err)
		}
		chooseOption(t, page, "[data-trend-smoothing]", "none")
		assertMarginPanels(t, page, "season-margin", "season-margin-xg")
	}
	page := newPageWith(t, pageOptions{Viewport: Mobile, NoScript: true})
	visitStatic(t, page, base+"explore/match-by-match?season=2026&team=odMX2OJqYL&trend-view=difference&smoothing=none")
	if err := expect.Locator(page.Locator("[data-trend-margin-tiles]")).ToContainText("xG incomplete"); err != nil {
		t.Fatal(err)
	}
	if err := page.Locator("[data-trend-values] summary").Click(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-trend-headings]")).ToContainText("Goal margin"); err != nil {
		t.Fatal(err)
	}
	assertNoHorizontalOverflow(t, page)
}

func TestExploreSeasonTrendGoalGapBars(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	for _, vp := range []viewport{Desktop, Mobile} {
		page := explorePage(t, base, vp, "explore/match-by-match?season=2026&team=odMX2OJqYL&trend-view=compare&smoothing=none")
		assertGoalGapPanels(t, page, []string{"season-margin", "season-margin-xg"})
		expect := playwright.NewPlaywrightAssertions()
		if err := expect.Locator(page.Locator("[data-trend-goal-gap-tiles]")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator("[data-trend-values] summary").Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator("[data-trend-sort=allowed-gap]").Click(); err != nil {
			t.Fatal(err)
		}
		if queryOf(t, page).Get("trend-sort") != "allowed-gap" {
			t.Fatal("gap sort lost")
		}
		chooseOption(t, page, "[data-trend-smoothing]", "5")
		if err := expect.Locator(page.Locator("[data-trend-goal-gap-tiles]")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		if queryOf(t, page).Get("trend-sort") != "allowed-gap" {
			t.Fatal("rolling lost gap sort")
		}
		chooseOption(t, page, "[data-trend-smoothing]", "none")
		assertGoalGapPanels(t, page, []string{"season-margin", "season-margin-xg"})
		if err := page.Locator("[data-chart=season-margin-xg]").Press("End"); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("[data-chart-status]")).ToContainText("Goals against − xG against:"); err != nil {
			t.Fatal(err)
		}
	}
}

func TestExploreSeasonTrendOpponentLogos(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	const team = "explore/match-by-match?season=2025&team=kRQa8JOqKZ&smoothing=none&trend-view="
	// logoRow reports each panel's logo row and checks that the row sits under
	// the plot and above the match numbers, one logo centered on each slot.
	logoRow := `(names) => names.map(name => {
   const c=Chart.getChart(document.querySelector('[data-chart="'+name+'"]'));
   const rects=c.opponentLogoRects||[], area=c.chartArea, errors=[];
   rects.forEach(r=>{
    if(Math.abs(r.x+r.width/2-c.scales.x.getPixelForValue(r.index))>0.5) errors.push('logo off its slot');
    if(r.y<area.bottom || r.width>20 || r.height>20) errors.push('logo outside the row');
    if(r.y+r.height>c.yearLabelBaseline-11) errors.push('logo not above the match numbers');
   });
   if(c.yearLabelBaseline>c.height) errors.push('match numbers clipped');
   return {shown: c.opponentLogoRow, wrapped: c.canvas.parentElement.classList.contains('has-opponent-logos'), count: rects.length, matches: c.meetings.length, plot: area.height, errors};
  })`
	type row struct {
		Shown, Wrapped bool
		Count, Matches int
		Plot           float64
		Errors         []string
	}
	views := []struct {
		view   string
		charts []string
	}{
		{"balance", []string{"season-margin", "season-margin-xg"}},
		{"compare", []string{"season-margin", "season-margin-xg"}},
		{"difference", []string{"season-margin", "season-margin-xg"}},
		{"points", []string{"season-points-gap"}},
	}
	page := explorePage(t, base, Desktop, team+"balance")
	for _, v := range views {
		gotoInPage(t, page, team+v.view)
		if _, err := page.WaitForFunction(`(names) => names.every(name => { const c=Chart.getChart(document.querySelector('[data-chart="'+name+'"]')); return c.opponentLogoRects?.length===c.meetings.length; })`, v.charts); err != nil {
			t.Fatalf("%s: logos never drew: %v", v.view, err)
		}
		var got []row
		evalJSON(t, page, logoRow, v.charts, &got)
		for i, panel := range got {
			if !panel.Shown || !panel.Wrapped || panel.Count != panel.Matches || len(panel.Errors) > 0 || panel.Plot != got[0].Plot {
				t.Fatalf("%s %s: desktop logo row: %+v", v.view, v.charts[i], got)
			}
		}
	}
	// Head to head shares the bar chart but has one opponent: no logo row.
	gotoInPage(t, page, "explore/head-to-head")
	var h2h []row
	evalJSON(t, page, logoRow, []string{"head-to-head", "head-to-head-xg"}, &h2h)
	for _, panel := range h2h {
		if panel.Shown || panel.Count != 0 {
			t.Fatalf("head to head drew opponent logos: %+v", h2h)
		}
	}

	phone := explorePage(t, base, Mobile, team+"balance")
	for _, v := range views {
		gotoInPage(t, phone, team+v.view)
		var got []row
		evalJSON(t, phone, logoRow, v.charts, &got)
		for _, panel := range got {
			if panel.Shown || panel.Wrapped || panel.Count != 0 || len(panel.Errors) > 0 {
				t.Fatalf("%s: phone slots are too narrow for logos: %+v", v.view, got)
			}
		}
	}

	// A logo that fails to decode leaves only that opponent's slots blank.
	var opponent string
	evalJSON(t, page, `() => Chart.getChart(document.querySelector('[data-chart="season-points-gap"]')).meetings[0].opponentId`, nil, &opponent)
	failing := newPage(t, Desktop)
	if err := failing.Route(clubLogoPattern, func(route playwright.Route) {
		body := clubLogoPNG
		if strings.HasSuffix(route.Request().URL(), "/"+opponent+".png") {
			body = []byte("not an image")
		}
		_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(200), ContentType: playwright.String("image/png"), Body: body})
	}); err != nil {
		t.Fatal(err)
	}
	visit(t, failing, base+team+"points")
	if _, err := failing.WaitForFunction(`(id) => { const c=Chart.getChart(document.querySelector('[data-chart="season-points-gap"]')); return c.opponentLogoRects?.length===c.meetings.filter(m=>m.opponentId!==id).length; }`, opponent); err != nil {
		t.Fatalf("other opponents' logos never drew: %v", err)
	}
	var partial []row
	evalJSON(t, failing, logoRow, []string{"season-points-gap"}, &partial)
	if !partial[0].Shown || len(partial[0].Errors) > 0 {
		t.Fatalf("a failed logo must blank only its slots: %+v", partial)
	}
}

func TestExploreSeasonBalanceMirroredBars(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()
	for _, vp := range []viewport{Desktop, Mobile} {
		page := explorePage(t, base, vp, "explore/match-by-match?season=2026&team=odMX2OJqYL&smoothing=none")
		defer expectInPlace(t, page, "Scoring balance smoothing and chart switches")()
		for selector, text := range map[string]string{
			"[data-trend-margin-title]":     "Goals",
			"[data-trend-second-title]":     "xG",
			"[data-trend-margin-direction]": "Up: scored · Down: allowed",
			"[data-trend-second-direction]": "Up: xG for · Down: xG allowed",
		} {
			if err := expect.Locator(page.Locator(selector)).ToHaveText(text); err != nil {
				t.Fatal(err)
			}
		}
		var problems []string
		evalJSON(t, page, `() => {
   const errors=[], names=['season-margin','season-margin-xg'];
   const charts=names.map(name=>Chart.getChart(document.querySelector('[data-chart="'+name+'"]')));
   charts.forEach((c,panel)=>{
    if(!c.canvas.getClientRects().length || c.data.datasets.length!==2) {errors.push('two visible mirrored series'); return;}
    const y=c.scales.y, zero=y.getPixelForValue(0);
    if(y.min!==-y.max || y.min!==charts[0].scales.y.min || y.max!==charts[0].scales.y.max) errors.push('shared symmetric axis');
    if(y.ticks.some(t=>Number(t.label)!==Math.abs(t.value))) errors.push('absolute tick labels');
    c.meetings.forEach((row,index)=>{
     const pair=panel?NWSLMargins.xg(row):NWSLMargins.goals(row);
     const bars=c.data.datasets.map((d,side)=>{
      const value=pair[side], bar=c.getDatasetMeta(side).data[index];
      if(d.data[index] !== (value===null?null:side?-value:value)) errors.push('missing or incorrect value');
      if(value!==null && Math.abs(value)*1.15>y.max+1e-9) errors.push('clipped scored/allowed extent');
      if(value===0 && (Math.abs(bar.y-bar.base)<2 || Math.abs((bar.y+bar.base)/2-zero)>1)) errors.push('zero count keeps a centered mark');
      if(value>0 && (Math.abs(bar.base-zero)>1 || (side?bar.y<=zero:bar.y>=zero))) errors.push('bar direction');
      const style=bar.options;
      if(row.venue==='Home' ? style.backgroundColor!=='#1F6FA8' || style.borderWidth!==0 : !(style.backgroundColor instanceof CanvasPattern) || style.borderWidth!==1 || style.borderColor!=='#CF7424') errors.push('venue style on both bars');
      return bar;
     });
     if(bars[0].x!==bars[1].x || bars[0].width!==bars[1].width) errors.push('scored/allowed share slot');
    });
   });
   if(!charts[1].data.datasets.every(d=>d.data.some(v=>v===null))) errors.push('fixture must exercise missing xG');
   const tiles=[...document.querySelectorAll('[data-trend-margin-tiles] [data-h2h-tile]')];
   if(tiles.length!==3 || tiles.some(t=>!t.getClientRects().length || Math.abs(t.getBoundingClientRect().width-tiles[0].getBoundingClientRect().width)>1 || Math.abs(t.getBoundingClientRect().top-tiles[0].getBoundingClientRect().top)>1 || t.scrollWidth>t.clientWidth)) errors.push('three equal visible venue tiles');
   return errors;
  }`, nil, &problems)
		if len(problems) != 0 {
			t.Fatalf("mirrored balance: %v", problems)
		}
		assertNoHorizontalOverflow(t, page)
		if err := expect.Locator(page.Locator("[data-trend-margin-tiles]")).ToContainText("xG incomplete"); err != nil {
			t.Fatal(err)
		}
		for _, name := range []string{"season-margin", "season-margin-xg"} {
			selector := `[data-chart="` + name + `"]`
			canvas := page.Locator(selector)
			if err := canvas.Press("Home"); err != nil {
				t.Fatal(err)
			}
			if got := chartInspection(t, page, selector); !strings.Contains(got.Status, "Match 1 ·") || !strings.Contains(got.Status, "xG for:") || !strings.Contains(got.Status, "xG against:") || !regexp.MustCompile(` · (Win|Draw|Loss)`).MatchString(got.Status) {
				t.Fatalf("full match keyboard description: %+v", got)
			}
			if err := canvas.Press("ArrowRight"); err != nil {
				t.Fatal(err)
			}
			if got := chartInspection(t, page, selector); !strings.Contains(got.Status, "Match 2 ·") {
				t.Fatalf("keyboard must visit each match once: %+v", got)
			}
		}
		// Hit a missing xG slot well below zero: the entire slot, including both
		// halves and empty space, must inspect one match with unavailable xG.
		var hit struct {
			X, Y  float64
			Index int
		}
		evalJSON(t, page, `() => {
   const c=Chart.getChart(document.querySelector('[data-chart="season-margin-xg"]')), index=c.data.datasets[0].data.findIndex(v=>v===null);
   return {x:c.getDatasetMeta(0).data[index].x,y:(c.scales.y.getPixelForValue(0)+c.chartArea.bottom)/2,index};
  }`, nil, &hit)
		canvas := page.Locator("[data-chart=season-margin-xg]")
		if err := canvas.Hover(playwright.LocatorHoverOptions{Position: &playwright.Position{X: hit.X, Y: hit.Y}}); err != nil {
			t.Fatal(err)
		}
		var tooltip []string
		evalJSON(t, page, `() => {
   const c=Chart.getChart(document.querySelector('[data-chart="season-margin-xg"]'));
   return [...c.tooltip.title,...c.tooltip.body.flatMap(b=>b.lines)];
  }`, nil, &tooltip)
		if text := strings.Join(tooltip, " · "); !strings.Contains(text, fmt.Sprintf("Match %d ·", hit.Index+1)) || !strings.Contains(text, "xG for: Unavailable") || !strings.Contains(text, "xG against: Unavailable") {
			t.Fatalf("empty-slot pointer tooltip: %v", tooltip)
		}
		chooseOption(t, page, "[data-trend-smoothing]", "5")
		if err := expect.Locator(page.Locator("[data-trend-margin-tiles]")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		var lines bool
		evalJSON(t, page, `() => ['season-trend','season-trend-xg'].every(name=>{
   const canvas=document.querySelector('[data-chart="'+name+'"]'), c=Chart.getChart(canvas);
   return canvas.getClientRects().length>0 && c.data.datasets.every(d=>d.type==='line');
  })`, nil, &lines)
		if !lines {
			t.Fatal("rolling balance must retain its two line panels")
		}
		chooseOption(t, page, "[data-trend-smoothing]", "none")
		for _, view := range []string{"difference", "compare", "balance"} {
			chooseOption(t, page, "[data-trend-view]", view)
			var count int
			evalJSON(t, page, `() => Chart.getChart(document.querySelector('[data-chart="season-margin"]')).data.datasets.length`, nil, &count)
			want := 1
			if view == "balance" {
				want = 2
			}
			if count != want {
				t.Fatalf("%s retained stale bar series: %d", view, count)
			}
		}
	}
	// An entirely uncovered season still renders both panels and lets the
	// keyboard inspect every empty xG slot.
	archive := apptest.CacheScenario(t, apptest.ScenarioSeasonTrend)
	for i := range archive {
		archive[i].Data.XGoals = nil
	}
	missingBase := exploreBaseArchive(t, archive)
	missing := explorePage(t, missingBase, Mobile, "explore/match-by-match?season=2025&team=kRQa8JOqKZ&smoothing=none")
	for _, name := range []string{"season-margin", "season-margin-xg"} {
		if err := expect.Locator(missing.Locator("[data-chart=" + name + "]")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
	}
	var allMissing bool
	evalJSON(t, missing, `() => {
   const c=Chart.getChart(document.querySelector('[data-chart="season-margin-xg"]'));
   return c.data.labels.length>0 && c.data.datasets.every(d=>d.data.every(v=>v===null));
  }`, nil, &allMissing)
	if !allMissing {
		t.Fatal("missing xG must stay null in both bar series")
	}
	if err := missing.Locator("[data-chart=season-margin-xg]").Press("End"); err != nil {
		t.Fatal(err)
	}
	if got := chartInspection(t, missing, "[data-chart=season-margin-xg]"); !strings.Contains(got.Status, "Match 26 ·") || !strings.Contains(got.Status, "xG for: Unavailable") {
		t.Fatalf("empty xG keyboard inspection: %+v", got)
	}

	page := explorePage(t, base, Mobile, "explore/match-by-match?season=2025&team=kRQa8JOqKZ&smoothing=none&penalties=exclude")
	canvas := page.Locator("[data-chart=season-margin]")
	for _, key := range []string{"Home", "ArrowRight"} {
		if err := canvas.Press(key); err != nil {
			t.Fatal(err)
		}
	}
	if got := chartInspection(t, page, "[data-chart=season-margin]"); !strings.Contains(got.Status, "1–0 · Win") || !strings.Contains(got.Status, "Non-penalty goals: 0–0") || !strings.Contains(got.Status, "npxG for:") {
		t.Fatalf("selected basis and official score: %+v", got)
	}
	if err := expect.Locator(page.Locator("[data-trend-margin-official]")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
}

func TestExploreMatchValuesSortHistory(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()
	for _, vp := range []viewport{Desktop, Mobile} {
		page := explorePage(t, base, vp, "explore/match-by-match?season=2025&trend-view=points&smoothing=5")
		click(t, page.Locator("[data-trend-values] summary"))
		click(t, page.Locator("[data-trend-sort=points-gap]"))
		click(t, page.Locator("[data-trend-sort=points-gap]"))
		assertShortfall := func() {
			t.Helper()
			if queryOf(t, page).Get("trend-sort") != "points-gap" || queryOf(t, page).Get("trend-order") == "desc" {
				t.Fatal("shortfall sort not restored")
			}
			var correct bool
			evalJSON(t, page, `() => {
     const rows = [...document.querySelectorAll('[data-trend-rows] tr')];
     const gaps = rows.map(row => Number(row.cells[10].textContent));
     const chart = Chart.getChart(document.querySelector('[data-chart=season-trend]'));
     const firstIndex = Number(rows[0].cells[0].textContent) - 1;
     const exact = chart.matchRows.map(row => row.values[3].expected == null ? null : row.values[3].actual - row.values[3].expected);
     return gaps[0] < 0 && gaps.every((v, i) => !i || v >= gaps[i-1]) && exact[firstIndex] === Math.min(...exact.filter(v => v !== null)) && document.querySelector('[data-trend-values]').open;
   }`, nil, &correct)
			if !correct {
				t.Fatal("largest per-match points shortfall must come first, including with smoothing on")
			}
		}
		assertShortfall()
		var before []string
		evalJSON(t, page, `() => [...document.querySelectorAll('[data-trend-rows] tr')].map(row => row.cells[0].textContent)`, nil, &before)
		if _, err := page.GoBack(); err != nil {
			t.Fatal(err)
		}
		if queryOf(t, page).Get("trend-order") != "desc" {
			t.Fatal("Back lost descending sort")
		}
		if _, err := page.GoForward(); err != nil {
			t.Fatal(err)
		}
		assertShortfall()
		var after []string
		evalJSON(t, page, `() => [...document.querySelectorAll('[data-trend-rows] tr')].map(row => row.cells[0].textContent)`, nil, &after)
		if !slices.Equal(before, after) {
			t.Fatal("Forward changed row order")
		}
		if vp == Mobile {
			if err := expect.Locator(page.Locator("[data-trend-values] .explore-table-scroll-hint")).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
			var scrollable bool
			evalJSON(t, page, `() => { const box = document.querySelector('[data-trend-values] .table-scroll'); box.scrollLeft = box.scrollWidth; return box.scrollWidth > box.clientWidth && box.scrollLeft > 0; }`, nil, &scrollable)
			if !scrollable {
				t.Fatal("mobile table must scroll horizontally")
			}
		}
		assertNoHorizontalOverflow(t, page)
		chooseOption(t, page, "[data-trend-view]", "difference")
		if queryOf(t, page).Has("trend-sort") || queryOf(t, page).Has("trend-order") {
			t.Fatal("changing chart kept unavailable derived sort")
		}
		click(t, page.Locator("[data-trend-values] summary"))
		click(t, page.Locator("[data-trend-sort=goal-margin]"))
		chooseOption(t, page, "[data-trend-smoothing]", "none")
		if queryOf(t, page).Get("trend-sort") != "goal-margin" {
			t.Fatal("smoothing switch lost margin sort")
		}
	}
	// Sort links also navigate and expand the table with scripts disabled.
	page := newPageWith(t, pageOptions{Viewport: Mobile, NoScript: true})
	visitStatic(t, page, base+"explore/match-by-match?season=2025&trend-view=points&smoothing=5")
	click(t, page.Locator("[data-trend-values] summary"))
	click(t, page.Locator("[data-trend-sort=points-gap]"))
	click(t, page.Locator("[data-trend-sort=points-gap]"))
	if queryOf(t, page).Get("trend-sort") != "points-gap" || queryOf(t, page).Get("trend-order") == "desc" {
		t.Fatal("native ascending sort lost")
	}
	if err := expect.Locator(page.Locator("[data-trend-sort=points-gap]").Locator("..")).ToHaveAttribute("aria-sort", "ascending"); err != nil {
		t.Fatal(err)
	}
}

func TestExploreMatchValuesStaleSort(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()
	for _, vp := range []viewport{Desktop, Mobile} {
		page := explorePage(t, base, vp, "explore/match-by-match?season=2025&trend-view=points&trend-sort=points-gap&trend-order=desc")
		for _, key := range []string{"points-gap", "scored-gap", "allowed-gap", "goal-margin", "xg-margin", "unknown"} {
			// Bypass the controls and server redirect, as restored history can.
			gotoInPage(t, page, "explore/match-by-match?season=2025&trend-view=balance&trend-sort="+key+"&trend-order=desc")
			var playedOrder bool
			evalJSON(t, page, `() => [...document.querySelectorAll('[data-trend-rows] tr')].every((row, index) => Number(row.cells[0].textContent) === index + 1)`, nil, &playedOrder)
			if !playedOrder {
				t.Fatalf("stale sort %s must fall back to played order", key)
			}
			if err := expect.Locator(page.Locator("[data-trend-sort=match]").Locator("..")).ToHaveAttribute("aria-sort", "ascending"); err != nil {
				t.Fatal(err)
			}
			for _, name := range []string{"trend-sort", "trend-order"} {
				if err := expect.Locator(page.Locator("[data-season-trend-controls] input[name=" + name + "]")).ToBeDisabled(); err != nil {
					t.Fatal(err)
				}
			}
		}
	}
}

// TestExploreSeasonTrendChartCardKeyboard steps through the Chart and Smoothing
// segments with arrow keys, and toggles the penalties switch with Space, which
// updates the status line.
func TestExploreSeasonTrendChartCardKeyboard(t *testing.T) {
	t.Parallel()
	expect := playwright.NewPlaywrightAssertions()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	for _, vp := range []viewport{Desktop, Mobile} {
		t.Run(vp.Name, func(t *testing.T) {
			page := explorePage(t, base, vp, "explore/match-by-match?season=2025")
			for _, step := range []struct{ selector, param, want string }{
				{"[data-trend-view] input[value=balance]", "trend-view", "compare"},
				{"[data-trend-smoothing] input[value='5']", "smoothing", "10"},
			} {
				if err := page.Locator(step.selector).Focus(); err != nil {
					t.Fatal(err)
				}
				if err := page.Keyboard().Press("ArrowRight"); err != nil {
					t.Fatal(err)
				}
				if got := queryOf(t, page).Get(step.param); got != step.want {
					t.Fatalf("ArrowRight from %s: %s = %q, want %q", step.selector, step.param, got, step.want)
				}
			}
			tag := page.Locator(`[data-trend-basis="non-penalty"]`)
			if err := expect.Locator(tag).ToBeHidden(); err != nil {
				t.Fatal(err)
			}
			if err := page.Locator("[data-trend-chart-card] [data-penalties-selector]").Focus(); err != nil {
				t.Fatal(err)
			}
			if err := page.Keyboard().Press("Space"); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(tag).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
			query := queryOf(t, page)
			if query.Get("penalties") != "exclude" || query.Get("trend-view") != "compare" || query.Get("smoothing") != "10" {
				t.Fatalf("penalties switch lost the selection: %s", query.Encode())
			}
			assertNoHorizontalOverflow(t, page)
		})
	}
}

// TestExploreBenchmarkLabelsFitTheChart checks that every reference line's
// end label, drawn right of the plot, ends inside the canvas.
func TestExploreBenchmarkLabelsFitTheChart(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	for _, vp := range []viewport{Desktop, Mobile} {
		for _, reference := range []string{"league", "playoff", "top-four", "shield", "best"} {
			t.Run(vp.Name+"/"+reference, func(t *testing.T) {
				page := explorePage(t, base, vp, "explore/match-by-match?season=2025&trend-view=relative&average-reference="+reference)
				var overflow []string
				evalJSON(t, page, `() => ['season-trend', 'season-trend-xg'].flatMap(name => {
					const chart = Chart.getChart(document.querySelector('[data-chart="' + name + '"]'));
					if (!chart || !chart.chartArea) return [];
					chart.ctx.save(); chart.ctx.font = '11px sans-serif';
					const late = chart.trendPlotReferences.filter(r => r.value != null)
						.map(r => ({label: r.shortLabel + ' ' + r.value.toFixed(2), end: chart.chartArea.right + 14 + chart.ctx.measureText(r.shortLabel + ' ' + r.value.toFixed(2)).width}))
						.filter(r => r.end > chart.width).map(r => name + ': ' + r.label);
					chart.ctx.restore();
					return late;
				})`, nil, &overflow)
				if len(overflow) > 0 {
					t.Fatalf("reference labels cut off at the canvas edge: %v", overflow)
				}
			})
		}
	}
}

// serverTitle is the <title> the server renders for target.
func serverTitle(t *testing.T, target string) string {
	t.Helper()
	response, err := http.Get(target) //nolint:gosec // G107: target is the local test server.
	if err != nil {
		t.Fatalf("get %s: %v", target, err)
	}
	defer response.Body.Close()
	body, err := io.ReadAll(response.Body)
	if err != nil {
		t.Fatalf("read %s: %v", target, err)
	}
	match := regexp.MustCompile(`<title>([^<]*)</title>`).FindSubmatch(body)
	if match == nil {
		t.Fatalf("%s has no title", target)
	}
	return html.UnescapeString(string(match[1]))
}

// withQuery adds query to a page path that may already have a query string.
func withQuery(path, query string) string {
	if strings.Contains(path, "?") {
		return path + "&" + query
	}
	return path + "?" + query
}

// A bare team view's links name its team's page, and the script pins them at
// load. Views shown later must link their own pages, not the one loaded, and a
// link opened in a new tab must show the same selection without a redirect.
func TestExploreLinksFollowTheViewSwitchedTo(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()
	page := explorePage(t, base, Desktop, "explore/season-by-season")
	checkInPlace := expectInPlace(t, page, "switching views and sorting")
	for _, step := range []struct{ choose, details, sort, path string }{
		{"", "[data-history-values]", `[data-history-sort="for-actual"]`, "/explore/season-by-season"},
		{"[data-view-choice=head-to-head]", "[data-panel=head-to-head] details:has([data-h2h-sort])", "[data-h2h-sort=venue]", "/explore/head-to-head"},
		{"[data-group-choice=league]", "", "", "/explore/scoring-trend"},
		{"[data-view-choice=parity]", "[data-panel=parity] details:has([data-parity-sort])", "[data-parity-sort=gap]", "/explore/parity"},
	} {
		if step.choose != "" {
			if err := page.Locator(step.choose).Click(); err != nil {
				t.Fatalf("%s: %v", step.choose, err)
			}
		}
		if step.sort != "" {
			openDetails(t, page, step.details)
			var linked string
			evalJSON(t, page, `selector => new URL(document.querySelector(selector).href).pathname`, step.sort, &linked)
			if !strings.Contains(linked, step.path) {
				t.Errorf("%s links %s, want %s", step.sort, linked, step.path)
			}
			if err := page.Locator(step.sort).Click(); err != nil {
				t.Fatalf("%s: %v", step.sort, err)
			}
		}
		if !strings.Contains(page.URL(), step.path) {
			t.Errorf("after %s %s, URL = %s, want %s", step.choose, step.sort, page.URL(), step.path)
		}
	}
	checkInPlace()
	var link string
	evalJSON(t, page, `() => document.querySelector('[data-parity-sort=spread]').href`, nil, &link)
	tab := newPage(t, Desktop)
	visit(t, tab, link)
	if tab.URL() != link {
		t.Errorf("link %s opened %s", link, tab.URL())
	}
	if err := expect.Locator(tab.Locator(`th:has([data-parity-sort="spread"])`)).ToHaveAttribute("aria-sort", "descending"); err != nil {
		t.Error(err)
	}
	for _, path := range []string{"/explore/parity", "/explore/scoring-trend"} {
		if _, err := page.GoBack(); err != nil {
			t.Fatal(err)
		}
		if !strings.Contains(page.URL(), path) {
			t.Errorf("after Back, URL = %s, want %s", page.URL(), path)
		}
	}
	if _, err := page.GoForward(); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(page.URL(), "/explore/parity") {
		t.Errorf("after Forward, URL = %s, want /explore/parity", page.URL())
	}
}

// openDetails opens the disclosure at selector, unless it is open already.
func openDetails(t *testing.T, page playwright.Page, selector string) {
	t.Helper()
	open, err := page.Locator(selector).Evaluate("element => element.open", nil)
	if err != nil {
		t.Fatalf("%s: %v", selector, err)
	}
	if open != true {
		click(t, page.Locator(selector+" > summary"))
	}
}

// A table's sort means nothing outside its view, so switching views leaves it
// behind: neither the URL nor a link takes it along.
func TestExploreViewSwitchLeavesTheSortBehind(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore?display=table&season=2026&parity-sort=gap&parity-order=asc")
	defer expectInPlace(t, page, "switching views")()
	step := func(selector string, sorts ...string) {
		t.Helper()
		click(t, page.Locator(selector))
		var got []string
		for name := range queryOf(t, page) {
			if name == "sort" || name == "order" || strings.HasSuffix(name, "-sort") || strings.HasSuffix(name, "-order") {
				got = append(got, name)
			}
		}
		slices.Sort(got)
		if !slices.Equal(got, sorts) {
			t.Errorf("after %s, URL %s has sorts %v, want %v", selector, page.URL(), got, sorts)
		}
	}
	step(`[data-team-sort="for-actual"]`, "team-order", "team-sort")
	step("[data-group-choice=league]")
	step("[data-view-choice=table]")
	step(`[data-sort="2"]`, "order", "sort")
	step("[data-view-choice=parity]")
	openDetails(t, page, "[data-panel=parity] details:has([data-parity-sort])")
	step(`[data-parity-sort="gap"]`, "parity-order", "parity-sort")
	var carried []string
	evalJSON(t, page, `() => [...document.querySelectorAll('[data-view-choice], [data-group-choice], a[data-team-display]')]
		.map(link => link.getAttribute('href')).filter(href => href && /[?&](team-|)(sort|order)=/.test(href))`, nil, &carried)
	if len(carried) != 0 {
		t.Errorf("links to other views carry sorts: %v", carried)
	}
	step("[data-group-choice=teams]")
}

// Only the shown view's selection links have URLs, so crawlers that run
// scripts don't combine every view's selections either. Every view must have
// its links whenever it is shown.
func TestExploreOnlyTheShownViewHasSelectionLinks(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, apptest.ScenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore")
	check := func(step string) {
		t.Helper()
		var links struct{ Shown, Missing, Hidden int }
		evalJSON(t, page, `() => {
			const links = [...document.querySelectorAll('[data-panel] a[rel="nofollow"], a[data-team-display]')];
			const hidden = link => !!link.closest('[data-panel][hidden], [data-group-views][hidden]');
			return {
				Shown: links.filter(link => !hidden(link) && link.hasAttribute('href')).length,
				Missing: links.filter(link => !hidden(link) && !link.hasAttribute('href')).length,
				Hidden: links.filter(link => hidden(link) && link.hasAttribute('href')).length,
			};
		}`, nil, &links)
		if links.Missing != 0 || links.Hidden != 0 {
			t.Errorf("%s: %d shown links without URLs, %d hidden links with them", step, links.Missing, links.Hidden)
		}
		// These views have no selection links.
		if !slices.Contains([]string{"team-rankings", "trend", "table"}, step) && links.Shown == 0 {
			t.Errorf("%s: no selection links", step)
		}
	}
	check("load")
	for _, group := range []struct {
		key   string
		views []string
	}{
		{"profile", []string{"team-rankings", "season-trend", "team-history", "head-to-head"}},
		{"league", []string{"trend", "distribution", "home-advantage", "parity", "thresholds", "team-seasons", "table"}},
	} {
		if err := page.Locator("[data-group-choice=" + group.key + "]").Click(); err != nil {
			t.Fatal(err)
		}
		for _, view := range group.views {
			if err := page.Locator("[data-view-choice=" + view + "]").Click(); err != nil {
				t.Fatalf("%s: %v", view, err)
			}
			check(view)
		}
	}
	if err := page.Locator("[data-group-choice=teams]").Click(); err != nil {
		t.Fatal(err)
	}
	check("teams")
	if _, err := page.GoBack(); err != nil {
		t.Fatal(err)
	}
	check("table")
}
