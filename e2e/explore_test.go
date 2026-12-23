//go:build e2e

package e2e

import (
	"encoding/json"
	"fmt"
	"html"
	"io"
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
)

// exploreBase serves a scenario and returns the site's root with a trailing slash.
func exploreBase(t *testing.T, scenario string) string {
	t.Helper()
	return startStaticSite(t, scenario, t.TempDir()) + "/"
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

// exploreSlugs maps each Explore view to its page, /explore/<slug>; the
// default view, teams, is bare /explore.
var exploreSlugs = map[string]string{
	"teams": "", "team-rankings": "rankings", "season-trend": "match-by-match", "team-history": "season-by-season",
	"head-to-head": "head-to-head", "trend": "scoring-trend", "distribution": "goal-distribution",
	"home-advantage": "home-advantage", "parity": "parity", "thresholds": "playoff-thresholds",
	"team-seasons": "team-seasons", "table": "scoring-table",
}

// explorePath turns a selection written as a query, with its view as
// view=<key>, into that view's page relative to the site root: the view and
// the teams with fixed slugs in the path, every other choice in the fragment,
// as explore.js reads them.
func explorePath(query string) string {
	values, _ := url.ParseQuery(query)
	key := values.Get("view")
	if key == "" {
		key = "teams"
	}
	slug, ok := exploreSlugs[key]
	if !ok {
		return "explore#" + query
	}
	values.Del("view")
	path := "explore"
	if slug != "" {
		path += "/" + slug
	}
	for _, name := range []string{"team", "opponent"} {
		teamSlug, ok := exploreTeamSlugByID[values.Get(name)]
		if !ok || !exploreTeamViews[key] || (name == "opponent" && key != "head-to-head") {
			break
		}
		path += "/" + teamSlug
		values.Del(name)
	}
	if len(values) == 0 {
		return path
	}
	return path + "#" + values.Encode()
}

// exploreTeamViews are the views whose path names their teams.
var exploreTeamViews = map[string]bool{"team-rankings": true, "season-trend": true, "team-history": true, "head-to-head": true}

// exploreTeamSlugs has the address of each team, as publisher/src/catalog.rs does.
var exploreTeamSlugs = map[string]string{
	"angel-city": "kRQa8JOqKZ", "bay-fc": "315VnJ759x", "boston-breakers": "4wM4Ezg5jB",
	"boston-legacy": "odMX2OJqYL", "chicago-stars": "KPqjw8PQ6v", "denver-summit": "2lqRn34qr0",
	"fc-kansas-city": "kRQaWa15KZ", "houston-dash": "4JMAk47qKg", "kansas-city-current": "4wM4rZdqjB",
	"gotham-fc": "raMyrr25d2", "north-carolina-courage": "zeQZeazqKw", "orlando-pride": "XVqKeVKM01",
	"portland-thorns": "Pk5LeeNqOW", "racing-louisville": "eV5DR6YQKn", "san-diego-wave": "7VqG1lYMvW",
	"seattle-reign": "7vQ7BBzqD1", "utah-royals": "eV5D2w9QKn", "washington-spirit": "aDQ0lzvQEv",
	"western-new-york-flash": "xW5pwDBMg1",
}

// exploreTeamSlugByID maps each fixed team ID to its slug.
var exploreTeamSlugByID = func() map[string]string {
	slugs := make(map[string]string, len(exploreTeamSlugs))
	for slug, id := range exploreTeamSlugs {
		slugs[id] = slug
	}
	return slugs
}()

// queryOf returns the page's current selection the way explore.js reads it:
// the view its path names, as view; the team, opponent and season the path
// names; the choices in the fragment; and the choices kept in history state
// (table sorts and choices the view doesn't read).
func queryOf(t *testing.T, page playwright.Page) url.Values {
	t.Helper()
	var current struct {
		Href  string `json:"href"`
		State string `json:"state"`
	}
	evalJSON(t, page, `() => ({href: location.href, state: history.state?.explore || ''})`, nil, &current)
	query := addressOf(t, current.Href)
	state, _ := url.ParseQuery(current.State)
	for key, values := range state {
		if !query.Has(key) {
			query[key] = values
		}
	}
	return query
}

// addressOf returns the selection a URL alone carries: the view, teams and
// season in its path and the choices in its fragment.
func addressOf(t *testing.T, raw string) url.Values {
	t.Helper()
	parsed, err := url.Parse(raw)
	if err != nil {
		t.Fatalf("parse %s: %v", raw, err)
	}
	query, _ := url.ParseQuery(parsed.Fragment)
	segments := strings.Split(strings.TrimSuffix(parsed.Path, "/"), "/")
	root := slices.Index(segments, "explore")
	if root < 0 {
		return query
	}
	after := segments[root+1:]
	if last := len(after) - 1; last >= 0 && seasonSegment.MatchString(after[last]) {
		query.Set("season", after[last])
		after = after[:last]
	}
	key := "teams"
	if len(after) > 0 {
		for view, slug := range exploreSlugs {
			if slug != "" && slug == after[0] {
				key = view
			}
		}
		after = after[1:]
	}
	query.Set("view", key)
	for index, name := range []string{"team", "opponent"} {
		if len(after) > index {
			query.Set(name, exploreTeamSlugs[after[index]])
		}
	}
	return query
}

var seasonSegment = regexp.MustCompile(`^\d{4}$`)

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

// setPenalties checks or clears the Exclude penalties checkbox at selector,
// firing the same change event a person's click does.
func setPenalties(t *testing.T, page playwright.Page, selector string, exclude bool) {
	t.Helper()
	if err := page.Locator(selector).SetChecked(exclude); err != nil {
		t.Fatalf("set %s to %v: %v", selector, exclude, err)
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
			name: "team-seasons", scenario: scenarioTeamHistory,
			path:     "explore/team-seasons",
			controls: []string{"[data-segmented=team-seasons-measure]", "[data-segmented=team-seasons-rank-by]"},
			steps: []exploreStep{
				{selector: "[data-segmented=team-seasons-measure]", value: "for", param: "team-seasons-measure"},
				{selector: "[data-segmented=team-seasons-rank-by]", value: "expected", param: "team-seasons-rank-by"},
				{selector: "[data-segmented=team-seasons-measure]", value: "points", param: "team-seasons-measure"},
			},
		},
		{
			name: "team-quadrants", scenario: scenarioSeasonTrend,
			path:     "explore#display=quadrant",
			controls: []string{"[data-team-season]", "[data-panel=teams] [data-segmented=units]", "[data-segmented=quadrant-data]"},
			steps: []exploreStep{
				{selector: "[data-team-season]", value: "2025", param: "season"},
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
			name: "team-rankings", scenario: scenarioSeasonTrend,
			path: "explore/rankings",
			controls: []string{
				"[data-team-rankings-controls] [name=season]", "[data-team-rankings-controls] [name=team]", "[data-panel=team-rankings] [data-segmented=units]",
			},
			steps: []exploreStep{
				{selector: "[data-team-rankings-controls] [name=season]", value: "2025", param: "season"},
				{selector: "[data-team-rankings-controls] [name=team]", value: teamGotham, param: "team"},
				{selector: "[data-panel=team-rankings] [data-segmented=units]", value: "total", param: "units"},
				{selector: "[data-team-rankings-controls] [name=team]", value: teamPortland, param: "team"},
			},
		},
		{
			name: "team-history", scenario: scenarioTeamHistory,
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
			name: "season-trend", scenario: scenarioSeasonTrend,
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
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore#display=chart")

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

// isVersionedIcon reports whether p is /static/<name>.<hash><ext>.
func isVersionedIcon(p, name, ext string) bool {
	_, file, _ := strings.Cut(p, "/static/"+name+".")
	hash, ok := strings.CutSuffix(file, ext)
	return ok && len(hash) == 12
}

// isSiteIcon reports whether rawURL is one of the icons every page links.
func isSiteIcon(rawURL string) bool {
	parsed, err := url.Parse(rawURL)
	return err == nil && (isVersionedIcon(parsed.Path, "favicon", ".svg") || isVersionedIcon(parsed.Path, "apple-touch-icon", ".png") || parsed.Path == "/favicon.ico")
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

// gotoInPage moves an open Explore page to another Explore URL the way Back
// and Forward do: it pushes the URL onto the history and fires popstate, so
// the script re-renders from its payloads without a reload. It is
// cheaper than a fresh page, and the script's own URL handling is the code
// under test either way.
func gotoInPage(t *testing.T, page playwright.Page, path string) {
	t.Helper()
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
		};
	}`, canvas, &state)
	return state
}

// TestExploreSortsScoringAndHistoryTablesInBothDirections sorts the Scoring
// table and the Season by season table in the browser by clicking their
// headers.
func TestExploreSortsScoringAndHistoryTablesInBothDirections(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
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

// TestExploreScoringGapPillsFollowTheSign checks that every Goals − xG cell
// gets the pill matching its sign.
func TestExploreScoringGapPillsFollowTheSign(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore/scoring-table")
	var result struct {
		Positive   int      `json:"positive"`
		Mismatches []string `json:"mismatches"`
	}
	evalJSON(t, page, `() => {
		const out = {positive: 0, mismatches: []};
		document.querySelectorAll('[data-panel="table"] .explore-gap').forEach((cell) => {
			const raw = cell.dataset.value;
			if (raw === '') return;
			const value = Number(raw);
			const want = value > 0 ? 'positive' : value < 0 ? 'negative' : 'zero';
			if (value > 0) out.positive++;
			if (cell.dataset.direction !== want) out.mismatches.push(cell.textContent.trim() + ' -> ' + cell.dataset.direction);
		});
		return out;
	}`, nil, &result)
	// The season-trend fixture has only positive gaps, so the negative branch
	// is not exercised here; the direction comes from data-value either way.
	if result.Positive == 0 {
		t.Fatalf("fixture has no positive gap cells; the pill check has nothing to test")
	}
	if len(result.Mismatches) > 0 {
		t.Errorf("gap cells with the wrong pill: %v", result.Mismatches)
	}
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
	base := exploreBase(t, scenarioSeasonTrend)
	expect := playwright.NewPlaywrightAssertions()

	t.Run("chart shares match the table counts", func(t *testing.T) {
		t.Parallel()
		page := explorePage(t, base, Desktop, "explore/goal-distribution#distribution-sort=season&distribution-order=asc")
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
		done := expectInPlace(t, page, "sorting the distribution table")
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

		done()

		// Reloading a sorted table restores it open and sorted.
		if _, err := page.GoForward(); err != nil {
			t.Fatalf("forward: %v", err)
		}
		if _, err := page.Reload(); err != nil {
			t.Fatalf("reload: %v", err)
		}
		if err := settle(page); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("[data-distribution-values]")).ToHaveAttribute("open", ""); err != nil {
			t.Errorf("disclosure of a reloaded sorted table: %v", err)
		}
		if got := distributionSeasons(t, page); got != "2025,2026" {
			t.Errorf("reloaded sorted table shows seasons %s, want 2025,2026", got)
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
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore/scoring-trend")
	for _, chart := range []struct{ name, path, canvas, text string }{
		{"scoring trend", "explore/scoring-trend", `[data-chart="trend"]`, "per match"},
		{"home advantage goals", "explore/home-advantage", `[data-chart="home-goals"]`, "home minus away"},
		{"home advantage points", "explore/home-advantage", `[data-chart="home-points"]`, "home minus away"},
		{"parity", "explore/parity", `[data-chart="parity"]`, "chance level"},
		{"actual vs expected", "explore#display=chart&season=2025", `[data-chart="teams"]`, "played"},
		{"gap to expected", "explore#display=gap&season=2025", `[data-chart="team-gap"]`, "Gap:"},
		{"match by match", "explore/match-by-match#season=2025", `[data-chart="season-trend"]`, ""},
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
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore#display=chart&season=2025")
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
	base := exploreBase(t, scenarioTeamHistory)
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

// TestExploreWithoutScriptShowsEachPathsDefault turns scripts off: each path
// shows its default selection, a past season's path shows that season, and
// no control offers a submit the server would ignore.
func TestExploreWithoutScriptShowsEachPathsDefault(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
	page := newPageWith(t, pageOptions{Viewport: Desktop, NoScript: true})
	expect := playwright.NewPlaywrightAssertions()

	visitStatic(t, page, base+"explore/2025")
	if err := expect.Locator(page.Locator("[data-team-season]")).ToHaveValue("2025"); err != nil {
		t.Errorf("season path select: %v", err)
	}
	if err := expect.Page(page).ToHaveTitle(regexp.MustCompile(`^2025 NWSL`)); err != nil {
		t.Errorf("season path title: %v", err)
	}

	visitStatic(t, page, base+"explore/season-by-season")
	if got := historyTableSeasons(t, page); len(got) != 2 || got[0] != "2026" || got[1] != "2025" {
		t.Errorf("default season order = %v, want newest first", got)
	}

	visitStatic(t, page, base+"explore/parity")
	if err := expect.Locator(page.Locator("[data-parity-strip-title]")).ToHaveText("Teams in 2025"); err != nil {
		t.Errorf("default strip: %v", err)
	}
	if err := expect.Locator(page.Locator(".explore-parity-list li")).ToHaveCount(14); err != nil {
		t.Errorf("server-rendered strip: %v", err)
	}
	if count, err := page.Locator("form button[type=submit]").Count(); err != nil || count != 0 {
		t.Errorf("Explore offers %d submit buttons (%v); the server ignores the query they would send", count, err)
	}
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
	base := exploreBase(t, scenarioOverview)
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
	base := exploreBase(t, scenarioOverview)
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

// TestExplorePointsOnlySwitchKeepsPenaltiesForLater switches Compare teams to
// points with penalties excluded: the control hides and the choice leaves the
// address, then comes back, checked, when the measure can use it.
func TestExplorePointsOnlySwitchKeepsPenaltiesForLater(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore#measure=for&penalties=exclude")
	expect := playwright.NewPlaywrightAssertions()
	defer expectInPlace(t, page, "switching measures with penalties excluded")()
	chooseOption(t, page, "[data-panel=teams] [data-segmented=measure]", "points")
	if err := page.WaitForURL("**measure=points**"); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-panel=teams] .penalties-select")).ToBeHidden(); err != nil {
		t.Fatal(err)
	}
	if addressOf(t, page.URL()).Has("penalties") {
		t.Errorf("points-only address carries penalties: %s", page.URL())
	}
	if got := queryOf(t, page); got.Get("penalties") != "exclude" {
		t.Errorf("points dropped the visit's penalties choice: %v", got)
	}
	if err := expect.Locator(page.Locator("[data-points-note=teams]")).ToBeHidden(); err != nil {
		t.Fatal(err)
	}
	chooseOption(t, page, "[data-panel=teams] [data-segmented=measure]", "for")
	if got := addressOf(t, page.URL()); got.Get("penalties") != "exclude" {
		t.Errorf("goals address lost penalties: %s", page.URL())
	}
	if err := expect.Locator(page.Locator("[data-panel=teams] .penalties-select")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-panel=teams] [data-penalties-selector]")).ToBeChecked(); err != nil {
		t.Fatal(err)
	}
}

func TestExplorePointsOnlyNavigationRestoresMixedViewPenaltyControls(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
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
	gotoInPage(t, page, "explore#display=table")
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
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore")
	expect := playwright.NewPlaywrightAssertions()
	for _, selection := range explorePointsOnlyCases() {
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

// A bare team view's links name its team's page, and the script pins them at
// load. Views shown later must link their own pages, not the one loaded, and a
// link opened in a new tab must show the same selection without a redirect.
func TestExploreLinksFollowTheViewSwitchedTo(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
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
	// Sorts live in history state, so a link opened in a new tab shows the
	// default sort.
	if err := expect.Locator(tab.Locator(`th:has([data-parity-sort="spread"])`)).Not().ToHaveAttribute("aria-sort", "descending"); err != nil {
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
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore#display=table&season=2026&parity-sort=gap&parity-order=asc")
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

// Every link explore.js shows or keeps carries choices only in its fragment,
// so crawlers that run scripts find no query permutations, and every view
// that has selection links shows them.
func TestExploreLinksCarryNoQuery(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore")
	check := func(step string) {
		t.Helper()
		var links struct {
			Shown   int
			Queried []string
		}
		evalJSON(t, page, `() => {
			const links = [...document.querySelectorAll('[data-explore] a[href]')];
			const shown = link => !!link.closest('[data-panel]') && !link.closest('[data-panel][hidden], [data-group-views][hidden]');
			return {
				Shown: links.filter(shown).length,
				Queried: links.filter(link => new URL(link.href).search !== '' && !link.href.includes('/static/')).map(link => link.getAttribute('href')),
			};
		}`, nil, &links)
		if len(links.Queried) != 0 {
			t.Errorf("%s: links with a query: %v", step, links.Queried)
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
