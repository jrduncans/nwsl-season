//go:build e2e

package e2e

import (
	"database/sql"
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"net/url"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"go.opentelemetry.io/otel/attribute"

	playwright "github.com/mxschmitt/playwright-go"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/asa"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/server"
)

// visitStatic loads rawURL in a page whose JavaScript is off and requires a
// 2xx status and a visible heading. visit cannot be used there: it settles the
// page with page.Evaluate, which never returns without JavaScript.
func visitStatic(t *testing.T, page playwright.Page, rawURL string) {
	t.Helper()
	response, err := page.Goto(rawURL, playwright.PageGotoOptions{WaitUntil: playwright.WaitUntilStateLoad})
	if err != nil {
		t.Fatalf("goto %s: %v", rawURL, err)
	}
	if response == nil || !response.Ok() {
		t.Fatalf("goto %s: not 2xx", rawURL)
	}
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator("h1").First()).ToBeVisible(); err != nil {
		t.Fatalf("%s has no visible h1: %v", rawURL, err)
	}
}

// evalInto runs script in the page (with arg when non-nil) and decodes the
// JSON-serializable result into out.
func evalInto(t *testing.T, page playwright.Page, script string, arg any, out any) {
	t.Helper()
	var (
		result any
		err    error
	)
	if arg == nil {
		result, err = page.Evaluate(script)
	} else {
		result, err = page.Evaluate(script, arg)
	}
	if err != nil {
		t.Fatalf("evaluate on %s: %v", page.URL(), err)
	}
	raw, err := json.Marshal(result)
	if err != nil {
		t.Fatalf("encode result on %s: %v", page.URL(), err)
	}
	if err := json.Unmarshal(raw, out); err != nil {
		t.Fatalf("decode result on %s: %v (%s)", page.URL(), err, raw)
	}
}

// selectValue picks the option with the given value.
func selectValue(t *testing.T, locator playwright.Locator, value string) {
	t.Helper()
	if _, err := locator.SelectOption(playwright.SelectOptionValues{Values: &[]string{value}}); err != nil {
		t.Fatalf("select %q: %v", value, err)
	}
}

func click(t *testing.T, locator playwright.Locator) {
	t.Helper()
	if err := locator.Click(); err != nil {
		t.Fatalf("click: %v", err)
	}
}

func seasonPath(rest string) string { return stagePath(rest) }

// stagePath is a regular-season page's path. Every page path names its stage;
// the server has no stage-less routes.
func stagePath(rest string) string {
	if rest == "" {
		return "seasons/" + currentSeason + "/regular-season"
	}
	return "seasons/" + currentSeason + "/regular-season/" + rest
}

// TestPages browses the pages of one 16-team half-played season. The subtests
// only read the shared fixture, so they run in parallel.
func TestPages(t *testing.T) {
	t.Parallel()
	f := sharedFixture(t)
	// Parallel subtests finish before the parent's cleanups run.
	t.Cleanup(func() { assertNoASARequests(t, f.ASA) })
	cases := map[string]func(*testing.T, *fixture){
		"standings local times":     testLocalTimes,
		"standings sorting":         testStandingsSorting,
		"standings without script":  testStandingsNoScript,
		"fixture toggle no script":  testFixtureToggleNoScript,
		"forecast assumption flow":  testForecastAssumptionFlow,
		"forecast scenario URL":     testForecastScenarioURL,
		"forecast in browser":       testForecastInBrowser,
		"forecast browser failure":  testForecastBrowserFailure,
		"forecast compare model":    testForecastCompareModel,
		"forecast outlook views":    testForecastOutlookViews,
		"forecast without script":   testForecastNoScript,
		"fixtures":                  testFixturesPage,
		"match page":                testMatchPage,
		"restored form state":       testRestoredFormState,
		"schedule difficulty":       testScheduleDifficultyPage,
		"model evaluation":          testModelEvaluationPage,
		"proxy prefix on all pages": testProxyPrefix,
		"results delay notice":      testResultsDelayNotice,
	}
	names := make([]string, 0, len(cases))
	for name := range cases {
		names = append(names, name)
	}
	sort.Strings(names)
	for _, name := range names {
		run := cases[name]
		t.Run(name, func(t *testing.T) {
			t.Parallel()
			run(t, f)
		})
	}
}

// --------------------------------------------------------- results delayed

// testResultsDelayNotice checks that standings.js shows the delay notice only
// once the earliest unfinished match should have finished. The browser clock
// is fixed, so the outcome doesn't depend on when the test runs.
func testResultsDelayNotice(t *testing.T, f *fixture) {
	const dueScript = `() => document.querySelector("[data-results-due]")?.dataset.resultsDue ?? ""`
	probe := newPage(t, Desktop)
	visit(t, probe, f.URL(seasonPath("fixtures")))
	var due string
	evalInto(t, probe, dueScript, nil, &due)
	kickoff, err := time.Parse(time.RFC3339, due)
	if err != nil {
		t.Fatalf("data-results-due = %q: %v", due, err)
	}
	for _, test := range []struct {
		name   string
		at     time.Time
		hidden bool
	}{
		{"while the match may still be on", kickoff.Add(2 * time.Hour), true},
		{"once the match should have finished", kickoff.Add(3 * time.Hour), false},
	} {
		t.Run(test.name, func(t *testing.T) {
			for _, path := range []string{"", "fixtures"} {
				page := newPage(t, Desktop)
				if err := page.Clock().Install(playwright.ClockInstallOptions{Time: test.at.UnixMilli()}); err != nil {
					t.Fatalf("install clock: %v", err)
				}
				visit(t, page, f.URL(seasonPath(path)))
				var hidden bool
				evalInto(t, page, `() => document.querySelector("[data-results-due]").hidden`, nil, &hidden)
				if hidden != test.hidden {
					t.Errorf("%s at kickoff%+v: notice hidden = %v, want %v", path, test.at.Sub(kickoff), hidden, test.hidden)
				}
			}
		})
	}
}

// ---------------------------------------------------------------- local time

// expectedKickoff is how standings.js formats a UTC instant for a viewer in loc
// with the en-US locale: "Fri, Oct 2 at 4:00 AM GMT+9".
func expectedKickoff(t *testing.T, utc string, loc *time.Location) string {
	t.Helper()
	instant, err := time.Parse(time.RFC3339, utc)
	if err != nil {
		t.Fatalf("parse kickoff %q: %v", utc, err)
	}
	return normalizeSpace(localDate(instant, loc) + " at " + instant.In(loc).Format("3:04 PM") + " " + gmtLabel(instant.In(loc)))
}

func localDate(instant time.Time, loc *time.Location) string {
	return instant.In(loc).Format("Mon, Jan 2")
}

// gmtLabel is Chromium's short zone name for zones without an en-US
// abbreviation: GMT+9, GMT+5:30.
func gmtLabel(local time.Time) string {
	_, offset := local.Zone()
	sign := "+"
	if offset < 0 {
		sign, offset = "-", -offset
	}
	label := "GMT" + sign + strconv.Itoa(offset/3600)
	if minutes := offset % 3600 / 60; minutes != 0 {
		label += fmt.Sprintf(":%02d", minutes)
	}
	return label
}

// normalizeSpace folds the narrow no-break space that Intl puts before AM/PM
// into ordinary spacing.
func normalizeSpace(s string) string { return strings.Join(strings.Fields(s), " ") }

type timeStamp struct {
	UTC  string `json:"utc"`
	Text string `json:"text"`
}

const readFixtureTimesScript = `() => Array.from(document.querySelectorAll("ul.fixtures time[data-local-time]")).map((el) => ({
	utc: el.dataset.localTime, text: el.textContent,
}))`

// testLocalTimes checks that kickoffs are rewritten into the browser's time
// zone: the same page shows different text in two zones, each equal to the
// expected local rendering of the UTC instant.
func testLocalTimes(t *testing.T, f *fixture) {
	zones := []string{"Asia/Tokyo", "Asia/Kolkata"}
	texts := make(map[string][]string, len(zones))
	for _, zone := range zones {
		t.Run(zone, func(t *testing.T) {
			loc, err := time.LoadLocation(zone)
			if err != nil {
				t.Fatalf("load %s: %v", zone, err)
			}
			page := newPageWith(t, pageOptions{Viewport: Desktop, Timezone: zone})
			visit(t, page, f.URL(seasonPath("fixtures")))
			var stamps []timeStamp
			evalInto(t, page, readFixtureTimesScript, nil, &stamps)
			if len(stamps) != fixtureGames {
				t.Fatalf("kickoff times = %d, want %d", len(stamps), fixtureGames)
			}
			for _, stamp := range stamps {
				if got, want := normalizeSpace(stamp.Text), expectedKickoff(t, stamp.UTC, loc); got != want {
					t.Errorf("kickoff %s in %s = %q, want %q", stamp.UTC, zone, got, want)
				}
				texts[zone] = append(texts[zone], stamp.Text)
			}

			assertLastFetched(t, page, loc)

			// The forecast builder labels its fixture options the same way.
			visit(t, page, f.URL(seasonPath("forecast")))
			var option struct {
				UTC  string `json:"utc"`
				Text string `json:"text"`
			}
			evalInto(t, page, `() => {
				const el = document.querySelector("#forecast-fixture option");
				return { utc: el.dataset.localTime, text: el.textContent };
			}`, nil, &option)
			if want := expectedKickoff(t, option.UTC, loc); !strings.HasPrefix(normalizeSpace(option.Text), want+" · ") {
				t.Errorf("forecast fixture option = %q, want prefix %q", option.Text, want+" · ")
			}
		})
	}
	// Guard against both zones passing because nothing was localized: the
	// zones are 3.5 hours apart, so every kickoff text must differ.
	tokyo, kolkata := texts[zones[0]], texts[zones[1]]
	if len(tokyo) == 0 || len(tokyo) != len(kolkata) {
		return
	}
	for i := range tokyo {
		if tokyo[i] == kolkata[i] {
			t.Errorf("kickoff %d reads %q in both zones", i, tokyo[i])
			break
		}
	}
}

// ------------------------------------------------------------------ standing

type standingsRow struct {
	ID         string `json:"id"`
	Name       string `json:"name"`
	Position   string `json:"position"`
	Points     string `json:"points"`
	PerGame    string `json:"perGame"`
	Total      string `json:"total"`
	XGPerGame  string `json:"xgPerGame"`
	XGTotal    string `json:"xgTotal"`
	PerGamePos string `json:"perGamePos"`
	TotalPos   string `json:"totalPos"`
}

const readStandingsScript = `() => Array.from(document.querySelectorAll("table.standings tbody tr")).map((row) => {
	const points = row.querySelector("[data-standings-points]");
	const position = row.querySelector("[data-standings-position]");
	return {
		id: row.dataset.teamId,
		name: row.dataset.teamName,
		position: position.textContent.trim(),
		points: points.querySelector("[data-standings-value]").textContent.trim(),
		perGame: points.dataset.perGame,
		total: points.dataset.total,
		xgPerGame: points.dataset.xgPerGame,
		xgTotal: points.dataset.xgTotal,
		perGamePos: position.dataset.perGame,
		totalPos: position.dataset.total,
	};
})`

func readStandingsRows(t *testing.T, page playwright.Page) []standingsRow {
	t.Helper()
	var rows []standingsRow
	evalInto(t, page, readStandingsScript, nil, &rows)
	if len(rows) != fixtureTeams {
		t.Fatalf("standings rows = %d, want %d", len(rows), fixtureTeams)
	}
	return rows
}

func floatOf(t *testing.T, s string) float64 {
	t.Helper()
	v, err := strconv.ParseFloat(s, 64)
	if err != nil {
		t.Fatalf("parse number %q: %v", s, err)
	}
	return v
}

func ids(rows []standingsRow) []string {
	out := make([]string, len(rows))
	for i, row := range rows {
		out[i] = row.ID
	}
	return out
}

func sameStrings(a, b []string) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

// assertSequentialPositions requires the position cells to read 1..16 in row order.
func assertSequentialPositions(t *testing.T, label string, rows []standingsRow) {
	t.Helper()
	for i, row := range rows {
		if row.Position != strconv.Itoa(i+1) {
			t.Errorf("%s: row %d (%s) shows position %q, want %d", label, i, row.Name, row.Position, i+1)
		}
	}
}

// testStandingsSorting drives the Per game/Totals and Goals/xG toggles on the
// home standings and checks the row order, the positions and the values after
// every change.
func testStandingsSorting(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop})
	visit(t, page, f.URL(""))
	expect := playwright.NewPlaywrightAssertions()
	caption := page.Locator("[data-standings-caption]")
	modeLabel := page.Locator("[data-standings-mode-label]")
	pointsHeader := page.Locator("th[data-standings-points-label]")
	perGame := page.Locator("[data-standings-mode-value=per-game]")
	totals := page.Locator("[data-standings-mode-value=total]")
	goals := page.Locator("[data-standings-stat-value=goals]")
	xg := page.Locator("[data-standings-stat-value=xg]")
	pressed := func(option playwright.Locator, want bool) {
		t.Helper()
		if err := expect.Locator(option).ToBeChecked(playwright.LocatorAssertionsToBeCheckedOptions{Checked: playwright.Bool(want)}); err != nil {
			t.Errorf("checked should be %v: %v", want, err)
		}
	}

	// Goals, per game: the server's order.
	initial := readStandingsRows(t, page)
	assertSequentialPositions(t, "initial", initial)
	pressed(perGame, true)
	pressed(totals, false)
	pressed(goals, true)
	if err := expect.Locator(pointsHeader).ToHaveText("Pts"); err != nil {
		t.Error(err)
	}
	for _, row := range initial {
		if row.Points != row.PerGame {
			t.Errorf("initial: %s shows %q points, want per-game %q", row.Name, row.Points, row.PerGame)
		}
	}
	if got := sortedByPositionData(initial, func(r standingsRow) string { return r.PerGamePos }); !sameStrings(got, ids(initial)) {
		t.Errorf("initial order = %v, want per-game position order %v", ids(initial), got)
	}

	// Totals: values switch to totals, positions follow the total ranking.
	click(t, totals)
	pressed(totals, true)
	pressed(perGame, false)
	if err := expect.Locator(modeLabel).ToHaveText("totals"); err != nil {
		t.Error(err)
	}
	byTotals := readStandingsRows(t, page)
	assertSequentialPositions(t, "totals", byTotals)
	if got := sortedByPositionData(byTotals, func(r standingsRow) string { return r.TotalPos }); !sameStrings(got, ids(byTotals)) {
		t.Errorf("totals order = %v, want total position order %v", ids(byTotals), got)
	}
	for i, row := range byTotals {
		if row.Points != row.Total {
			t.Errorf("totals: %s shows %q points, want total %q", row.Name, row.Points, row.Total)
		}
		if i > 0 && floatOf(t, row.Total) > floatOf(t, byTotals[i-1].Total) {
			t.Errorf("totals: %s (%s points) sits below %s (%s points)", row.Name, row.Total, byTotals[i-1].Name, byTotals[i-1].Total)
		}
	}
	click(t, perGame)
	pressed(perGame, true)
	if err := expect.Locator(modeLabel).ToHaveText("per match"); err != nil {
		t.Error(err)
	}
	if got := ids(readStandingsRows(t, page)); !sameStrings(got, ids(initial)) {
		t.Errorf("per game again: order = %v, want the initial %v", got, ids(initial))
	}

	// xG: expected points order the rows, ties by team name, positions renumber.
	click(t, xg)
	pressed(xg, true)
	pressed(goals, false)
	if err := expect.Locator(pointsHeader).ToHaveText("xPts"); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(caption).ToHaveText(initialCaption(t, page, true)); err != nil {
		t.Error(err)
	}
	byXG := readStandingsRows(t, page)
	assertSequentialPositions(t, "xG per game", byXG)
	assertXGOrder(t, "xG per game", byXG, func(r standingsRow) string { return r.XGPerGame })
	for _, row := range byXG {
		if row.Points != row.XGPerGame {
			t.Errorf("xG per game: %s shows %q, want %q", row.Name, row.Points, row.XGPerGame)
		}
	}
	if sameStrings(ids(byXG), ids(initial)) {
		t.Error("xG order equals the goals order, so the fixture cannot show that the xG sort ran")
	}
	click(t, totals)
	pressed(totals, true)
	if err := expect.Locator(modeLabel).ToHaveText("totals"); err != nil {
		t.Error(err)
	}
	byXGTotal := readStandingsRows(t, page)
	assertSequentialPositions(t, "xG totals", byXGTotal)
	assertXGOrder(t, "xG totals", byXGTotal, func(r standingsRow) string { return r.XGTotal })

	// Back to goals and per game restores the server's order.
	click(t, goals)
	pressed(goals, true)
	click(t, perGame)
	pressed(perGame, true)
	if err := expect.Locator(pointsHeader).ToHaveText("Pts"); err != nil {
		t.Error(err)
	}
	if got := ids(readStandingsRows(t, page)); !sameStrings(got, ids(initial)) {
		t.Errorf("goals per game again: order = %v, want the initial %v", got, ids(initial))
	}
	assertNoHorizontalOverflow(t, page)
}

func initialCaption(t *testing.T, page playwright.Page, xg bool) string {
	t.Helper()
	attribute := "data-goals-label"
	if xg {
		attribute = "data-xg-label"
	}
	value, err := page.Locator("[data-standings-caption]").GetAttribute(attribute)
	if err != nil {
		t.Fatalf("read caption label: %v", err)
	}
	return value
}

func sortedByPositionData(rows []standingsRow, key func(standingsRow) string) []string {
	sorted := append([]standingsRow(nil), rows...)
	sort.SliceStable(sorted, func(i, j int) bool {
		a, _ := strconv.Atoi(key(sorted[i]))
		b, _ := strconv.Atoi(key(sorted[j]))
		return a < b
	})
	return ids(sorted)
}

// assertXGOrder requires rows in descending value order with ties broken by
// team name, which is how standings.js sorts the xG view.
func assertXGOrder(t *testing.T, label string, rows []standingsRow, value func(standingsRow) string) {
	t.Helper()
	for i := 1; i < len(rows); i++ {
		prev, cur := floatOf(t, value(rows[i-1])), floatOf(t, value(rows[i]))
		switch {
		case cur > prev:
			t.Errorf("%s: %s (%v) sits below %s (%v)", label, rows[i].Name, cur, rows[i-1].Name, prev)
		case cur == prev && strings.Compare(rows[i-1].Name, rows[i].Name) > 0:
			t.Errorf("%s: tied %s should come before %s", label, rows[i].Name, rows[i-1].Name)
		}
	}
}

// testStandingsNoScript checks the server-rendered standings with JavaScript
// off: the full ordered table is there and the script-only controls change
// nothing.
func testStandingsNoScript(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop, NoScript: true, Timezone: "Asia/Tokyo"})
	visitStatic(t, page, f.URL(""))
	expect := playwright.NewPlaywrightAssertions()
	rowsOf := page.Locator("table.standings tbody tr")
	readRows := func() (order []string) {
		t.Helper()
		if err := expect.Locator(rowsOf).ToHaveCount(fixtureTeams); err != nil {
			t.Fatal(err)
		}
		// One round trip reads every row.
		raw, err := rowsOf.EvaluateAll(`rows => JSON.stringify(rows.map((row) => ({
			id: row.dataset.teamId,
			position: row.querySelector('[data-standings-position]').textContent.trim(),
			shown: row.querySelector('[data-standings-points] [data-standings-value]').textContent.trim(),
			perGame: row.querySelector('[data-standings-points]').dataset.perGame,
		})))`)
		if err != nil {
			t.Fatalf("read rows: %v", err)
		}
		var rows []struct{ ID, Position, Shown, PerGame string }
		if err := json.Unmarshal([]byte(raw.(string)), &rows); err != nil {
			t.Fatalf("decode rows: %v", err)
		}
		for i, row := range rows {
			order = append(order, row.ID)
			if row.Position != strconv.Itoa(i+1) {
				t.Errorf("row %d (%s) shows position %q, want %d", i, row.ID, row.Position, i+1)
			}
			if row.Shown != row.PerGame {
				t.Errorf("row %d (%s) shows %q points, want per-game %q", i, row.ID, row.Shown, row.PerGame)
			}
		}
		return order
	}
	before := readRows()
	// The controls are present but disabled, since only the script can act.
	for _, selector := range []string{"[data-standings-mode-value=total]", "[data-standings-stat-value=xg]"} {
		if err := expect.Locator(page.Locator(selector)).ToBeDisabled(); err != nil {
			t.Errorf("%s should be disabled without script: %v", selector, err)
		}
	}
	if after := readRows(); !sameStrings(after, before) {
		t.Errorf("order changed without script: %v then %v", before, after)
	}
	if err := expect.Locator(page.Locator("[data-standings-mode-value=per-game]")).ToBeChecked(); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator("th[data-standings-points-label]")).ToHaveText("Pts"); err != nil {
		t.Error(err)
	}

	// Kickoffs keep the server's text instead of the browser's zone.
	visitStatic(t, page, f.URL(seasonPath("fixtures")))
	times := page.Locator("ul.fixtures time[data-local-time]")
	if err := expect.Locator(times).ToHaveCount(fixtureGames); err != nil {
		t.Fatal(err)
	}
	texts, err := times.AllTextContents()
	if err != nil {
		t.Fatalf("read kickoff texts: %v", err)
	}
	tokyo, _ := time.LoadLocation("Asia/Tokyo")
	fallback := regexp.MustCompile(`^[A-Z][a-z]{2} [A-Z][a-z]{2} \d{1,2}, \d{1,2}:\d{2} [AP]M \S+$`)
	for i, text := range texts {
		text = normalizeSpace(text)
		if !fallback.MatchString(text) {
			t.Errorf("kickoff %d reads %q without script, want the server's text", i, text)
		}
		// Reading each kickoff's instant is a browser round trip, and the
		// kickoffs share one template, so a spread of them is compared.
		if i%24 != 0 {
			continue
		}
		utc, err := times.Nth(i).GetAttribute("data-local-time")
		if err != nil {
			t.Fatalf("read kickoff %d: %v", i, err)
		}
		if text == expectedKickoff(t, utc, tokyo) {
			t.Errorf("kickoff %s was localized without script: %q", utc, text)
		}
	}
	// Every fixture is listed and the page carries the filter's no-script note
	// (a noscript element is never displayed in this browser setup, so it is
	// only checked for presence).
	if err := expect.Locator(page.Locator("[data-fixture-home-team]")).ToHaveCount(fixtureGames); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator("noscript p", playwright.PageLocatorOptions{HasText: "Team filtering requires JavaScript"})).ToBeAttached(); err != nil {
		t.Error(err)
	}
}

// testFixtureToggleNoScript checks that the Results/Upcoming toggle, which only
// the script can operate, stays hidden when JavaScript is off.
func testFixtureToggleNoScript(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop, NoScript: true})
	visitStatic(t, page, f.URL(seasonPath("fixtures")))
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator("[data-fixture-view-toggle]")).ToBeHidden(); err != nil {
		t.Errorf("the fixture view toggle should be hidden without JavaScript: %v", err)
	}
}

// ------------------------------------------------------------------ forecast

const (
	modelDefault    = "xg-poisson-schedule-load-v1"
	modelComparison = "results-poisson-home-two-seasons-v1"
	teamUnderTest   = "team-0"
	// remainingPerTeam is each team's unplayed games: 15 of 30.
	remainingPerTeam = fixtureTeams - 1
)

// forecastNavTimeout bounds navigations that make the server compute a
// forecast. On a loaded CI runner one took over 8s, so the 5s assertion
// default is too short; this does not change what is asserted.
const forecastNavTimeout = 30 * time.Second

// waitForecastURL waits for the page's address to match want, then for the
// page to load and its scenario to arrive from the scenario endpoint,
// allowing forecastNavTimeout for the server's computation.
func waitForecastURL(page playwright.Page, want any) error {
	expect := playwright.NewPlaywrightAssertions(forecastNavTimeout.Seconds() * 1000)
	if err := expect.Page(page).ToHaveURL(want); err != nil {
		return err
	}
	if err := page.WaitForLoadState(playwright.PageWaitForLoadStateOptions{
		State: playwright.LoadStateLoad, Timeout: playwright.Float(forecastNavTimeout.Seconds() * 1000),
	}); err != nil {
		return err
	}
	if err := expect.Locator(page.Locator("[data-scenario-root][aria-busy]")).ToHaveCount(0); err != nil {
		return err
	}
	return expect.Locator(page.Locator("[data-scenario-status]")).ToBeHidden()
}

// assumptionURL matches an address whose scenario, after #, fixes results.
var assumptionURL = regexp.MustCompile(`#(.*&)?p=`)

// fixedResults reads the forecast page's "Fixed results" count, which counts assumptions, not played games.
func fixedResults(t *testing.T, page playwright.Page) int {
	t.Helper()
	text, err := page.Locator(".forecast-meta div:has(dt:text-is('Fixed results')) dd").TextContent()
	if err != nil {
		t.Fatalf("read fixed results: %v", err)
	}
	n, err := strconv.Atoi(strings.TrimSpace(text))
	if err != nil {
		t.Fatalf("fixed results %q: %v", text, err)
	}
	return n
}

// testForecastAssumptionFlow builds a scenario with the script: filter by
// team, choose a fixture, add a result, remove one, and apply.
func testForecastAssumptionFlow(t *testing.T, f *fixture) {
	for _, vp := range []viewport{Desktop, Mobile} {
		t.Run(vp.Name, func(t *testing.T) {
			page := newPageWith(t, pageOptions{Viewport: vp})
			visit(t, page, f.URL(seasonPath("forecast")))
			expect := playwright.NewPlaywrightAssertions()
			baseline := fixedResults(t, page)
			if baseline != 0 {
				t.Fatalf("baseline fixed results = %d, want 0 (played games are not assumptions)", baseline)
			}
			fixtureOptions := page.Locator("#forecast-fixture option")
			pendingItems := page.Locator("#forecast-pending-list li")
			applyButton := page.Locator("#forecast-update-button")
			addButton := page.Locator("form[data-assumption-builder] button[type=submit]")
			expectCount := func(locator playwright.Locator, want int, what string) {
				t.Helper()
				if err := expect.Locator(locator).ToHaveCount(want); err != nil {
					t.Errorf("%s should number %d: %v", what, want, err)
				}
			}

			// Unfiltered, every unplayed game is a choice.
			expectCount(fixtureOptions, fixtureGames-fixturePlayedGames, "unfiltered fixture options")
			if err := expect.Locator(page.Locator("#forecast-pending")).ToBeHidden(); err != nil {
				t.Error(err)
			}
			if err := expect.Locator(applyButton).ToBeDisabled(); err != nil {
				t.Error(err)
			}

			// Filtering by team keeps only that team's games, labeled by venue.
			selectValue(t, page.Locator("#forecast-team"), teamUnderTest)
			expectCount(fixtureOptions, remainingPerTeam, "team-0 fixture options")
			var options []struct {
				Home, Away, Text string
			}
			evalInto(t, page, `() => Array.from(document.querySelectorAll("#forecast-fixture option")).map((o) => ({
				home: o.dataset.homeTeamId, away: o.dataset.awayTeamId, text: o.textContent,
			}))`, nil, &options)
			for _, option := range options {
				if option.Home != teamUnderTest && option.Away != teamUnderTest {
					t.Errorf("option %q is not a %s game", option.Text, teamUnderTest)
				}
				if !strings.Contains(option.Text, "Home vs") && !strings.Contains(option.Text, "Away at") {
					t.Errorf("option %q is not labeled by venue", option.Text)
				}
			}

			// Choosing a fixture relabels the result choices with its teams.
			if _, err := page.Locator("#forecast-fixture").SelectOption(playwright.SelectOptionValues{Indexes: &[]int{1}}); err != nil {
				t.Fatalf("select second fixture: %v", err)
			}
			var teams struct{ Home, Away, HomeCode, AwayCode string }
			evalInto(t, page, `() => {
				const o = document.querySelector("#forecast-fixture").selectedOptions[0];
				return { home: o.dataset.homeTeam, away: o.dataset.awayTeam, homeCode: o.dataset.homeCode, awayCode: o.dataset.awayCode };
			}`, nil, &teams)
			for selector, want := range map[string]string{
				`[data-forecast-outcome="h"] .team-full`: teams.Home,
				`[data-forecast-outcome="h"] .team-code`: teams.HomeCode,
				`[data-forecast-outcome="a"] .team-full`: teams.Away,
				`[data-forecast-outcome="a"] .team-code`: teams.AwayCode,
			} {
				if err := expect.Locator(page.Locator(selector)).ToHaveText(want); err != nil {
					t.Error(err)
				}
			}

			// Add a draw, then an away win; each takes its fixture off the list.
			if err := page.Locator("input[name=outcome][value=d]").Check(); err != nil {
				t.Fatalf("choose draw: %v", err)
			}
			click(t, addButton)
			expectCount(pendingItems, 1, "pending assumptions")
			expectCount(fixtureOptions, remainingPerTeam-1, "fixture options after one add")
			if err := expect.Locator(page.Locator("#forecast-pending-status")).ToHaveText("1 new assumption ready to apply."); err != nil {
				t.Error(err)
			}
			if err := expect.Locator(applyButton).ToHaveText("Apply scenario (1)"); err != nil {
				t.Error(err)
			}
			if err := expect.Locator(applyButton).ToBeEnabled(); err != nil {
				t.Error(err)
			}
			if err := expect.Locator(pendingItems.First()).ToContainText("Draw"); err != nil {
				t.Error(err)
			}

			var kept struct{ Home, Away string }
			evalInto(t, page, `() => {
				const o = document.querySelector("#forecast-fixture").selectedOptions[0];
				return { home: o.dataset.homeTeam, away: o.dataset.awayTeam };
			}`, nil, &kept)
			if err := page.Locator("input[name=outcome][value=a]").Check(); err != nil {
				t.Fatalf("choose away win: %v", err)
			}
			click(t, addButton)
			expectCount(pendingItems, 2, "pending assumptions")
			expectCount(fixtureOptions, remainingPerTeam-2, "fixture options after two adds")
			if err := expect.Locator(page.Locator("#forecast-pending-status")).ToHaveText("2 new assumptions ready to apply."); err != nil {
				t.Error(err)
			}
			if err := expect.Locator(applyButton).ToHaveText("Apply scenario (2)"); err != nil {
				t.Error(err)
			}

			// Removing the draw returns its fixture to the list.
			click(t, page.Locator("#forecast-pending-list button[data-remove-assumption]").First())
			expectCount(pendingItems, 1, "pending assumptions after remove")
			expectCount(fixtureOptions, remainingPerTeam-1, "fixture options after remove")
			if err := expect.Locator(pendingItems.First()).ToContainText(kept.Away + " win"); err != nil {
				t.Error(err)
			}

			// Applying navigates to the scenario, which fixes one more result.
			click(t, applyButton)
			if err := waitForecastURL(page, assumptionURL); err != nil {
				t.Fatalf("applying the scenario should put p= after #: %v", err)
			}
			if !strings.HasSuffix(strings.SplitN(page.URL(), "#", 2)[0], "/forecast") {
				t.Errorf("applying the scenario changed the page path: %s", page.URL())
			}
			if err := expect.Locator(page.Locator("h1")).ToHaveText("Forecast lab"); err != nil {
				t.Error(err)
			}
			if got := fixedResults(t, page); got != baseline+1 {
				t.Errorf("fixed results after apply = %d, want %d", got, baseline+1)
			}
			assumptions := page.Locator(".forecast-scenario .forecast-assumptions li")
			expectCount(assumptions, 1, "applied assumptions")
			if err := expect.Locator(assumptions.First()).ToContainText(kept.Away + " win"); err != nil {
				t.Error(err)
			}
			if err := expect.Locator(page.GetByText("Reset all assumptions")).ToBeVisible(); err != nil {
				t.Error(err)
			}
			assertNoHorizontalOverflow(t, page)
		})
	}
}

// testForecastScenarioURL reopens the page URL to find the same scenario.
func testForecastScenarioURL(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop})
	visit(t, page, f.URL(seasonPath("forecast")))
	selectValue(t, page.Locator("#forecast-team"), teamUnderTest)
	if err := page.Locator("input[name=outcome][value=d]").Check(); err != nil {
		t.Fatalf("choose draw: %v", err)
	}
	click(t, page.Locator("form[data-assumption-builder] button[type=submit]"))
	click(t, page.Locator("#forecast-update-button"))
	if err := waitForecastURL(page, assumptionURL); err != nil {
		t.Fatalf("applying the scenario should put p= after #: %v", err)
	}
	scenarioURL := page.URL()
	assumptionText, err := page.Locator(".forecast-scenario .forecast-assumptions").TextContent()
	if err != nil || strings.TrimSpace(assumptionText) == "" {
		t.Fatalf("applied scenario has no assumption text: %q, %v", assumptionText, err)
	}
	reopened, err := page.Context().NewPage()
	if err != nil {
		t.Fatalf("new page: %v", err)
	}
	visit(t, reopened, scenarioURL)
	got, err := reopened.Locator(".forecast-scenario .forecast-assumptions").TextContent()
	if err != nil || got != assumptionText {
		t.Errorf("reopened scenario shows assumptions %q, want %q (%v)", got, assumptionText, err)
	}
}

// testForecastInBrowser calculates a scenario in the browser worker using the
// versioned engine and season data file.
func testForecastInBrowser(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop})
	responses := recordResponses(page)
	visit(t, page, f.URL(seasonPath("forecast")))
	var match string
	evalInto(t, page, `() => document.querySelector("#forecast-fixture option").value`, nil, &match)
	query := "c=" + modelComparison + "&p=" + url.QueryEscape(match+":a")
	if _, err := page.Evaluate(`(query) => { location.hash = query; }`, query); err != nil {
		t.Fatal(err)
	}
	if err := waitForecastURL(page, regexp.MustCompile(regexp.QuoteMeta("#"+query)+"$")); err != nil {
		t.Fatal(err)
	}
	if err := playwright.NewPlaywrightAssertions().Locator(page.Locator(".forecast-comparison")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if got := fixedResults(t, page); got != 1 {
		t.Errorf("fixed results = %d, want 1", got)
	}
	var engine, data bool
	for _, response := range responses() {
		if strings.Contains(response, "/api/") {
			t.Errorf("unexpected /api/ request: %s", response)
		}
		engine = engine || regexp.MustCompile(`/static/engine\.[0-9a-f]{12}\.wasm$`).MatchString(response)
		data = data || regexp.MustCompile(`/forecast/data/lab\.[0-9a-f]{12}\.json$`).MatchString(response)
	}
	if !engine || !data {
		t.Errorf("the page loaded the engine: %t, the season's data: %t; want both, by version", engine, data)
	}
}

// testForecastBrowserFailure keeps the baseline and explains why when the
// engine can't be loaded, recovers on Try again, and restores the baseline
// when a later scenario is refused.
func testForecastBrowserFailure(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop, ExpectedErrorURL: func(raw string) bool {
		return strings.Contains(raw, "/static/engine.")
	}})
	var failEngine atomic.Bool
	failEngine.Store(true)
	if err := page.Context().Route("**/static/engine.*", func(route playwright.Route) {
		if failEngine.Load() {
			_ = route.Fulfill(playwright.RouteFulfillOptions{Status: playwright.Int(http.StatusNotFound)})
			return
		}
		_ = route.Continue()
	}); err != nil {
		t.Fatal(err)
	}
	responses := recordResponses(page)
	visit(t, page, f.URL(seasonPath("forecast")))
	click(t, page.Locator("[data-forecast-controls] > summary"))
	selectValue(t, page.Locator("#forecast-comparison"), modelComparison)
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator("[data-scenario-status]")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-scenario-message]")).ToContainText("Couldn't calculate this scenario"); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-scenario-retry]")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-scenario-clear]")).ToContainText("Clear scenario"); err != nil {
		t.Fatal(err)
	}
	if slices.ContainsFunc(responses(), func(response string) bool { return strings.Contains(response, "/api/") }) {
		t.Error("unexpected /api/ request after engine failure")
	}

	// Recover on Try again once the engine loads.
	failEngine.Store(false)
	click(t, page.Locator("[data-scenario-retry]"))
	if err := expect.Locator(page.Locator(".forecast-comparison")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-scenario-status]")).ToBeHidden(); err != nil {
		t.Fatal(err)
	}

	// Applying a refused scenario while another scenario is shown restores the
	// baseline rather than leaving the previous scenario on screen.
	if _, err := page.Evaluate(`() => { location.hash = "p=not-a-match%3Ah"; }`); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-scenario-status]")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("[data-scenario-message]")).ToContainText("Showing the page without your scenario."); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator(".forecast-comparison")).ToHaveCount(0); err != nil {
		t.Fatal(err)
	}
	click(t, page.Locator("[data-scenario-clear]"))
	if err := expect.Locator(page.Locator("[data-scenario-status]")).ToBeHidden(); err != nil {
		t.Fatal(err)
	}
}

// mustScenario reads the scenario after # in the page address raw.
func mustScenario(t *testing.T, raw string) url.Values {
	t.Helper()
	parsed, err := url.Parse(raw)
	if err != nil {
		t.Fatalf("parse %q: %v", raw, err)
	}
	values, err := url.ParseQuery(parsed.Fragment)
	if err != nil {
		t.Fatalf("parse scenario %q: %v", parsed.Fragment, err)
	}
	return values
}

// testForecastCompareModel keeps a scenario while the model and its comparison
// change.
func testForecastCompareModel(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop})
	visit(t, page, f.URL(seasonPath("forecast")))
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator(".forecast-comparison")).ToHaveCount(0); err != nil {
		t.Errorf("no comparison before one is chosen: %v", err)
	}
	selectValue(t, page.Locator("#forecast-team"), teamUnderTest)
	click(t, page.Locator("form[data-assumption-builder] button[type=submit]"))
	click(t, page.Locator("#forecast-update-button"))
	if err := waitForecastURL(page, assumptionURL); err != nil {
		t.Fatalf("applying the scenario should put p= after #: %v", err)
	}
	assumed := mustScenario(t, page.URL()).Get("p")

	// The comparison option for the selected model is disabled.
	if err := expect.Locator(page.Locator(`#forecast-comparison option[value="`+modelDefault+`"]`)).ToHaveJSProperty("disabled", true); err != nil {
		t.Error(err)
	}
	click(t, page.Locator("[data-forecast-controls] > summary"))
	selectValue(t, page.Locator("#forecast-comparison"), modelComparison)
	if err := waitForecastURL(page, regexp.MustCompile(`#c=`+modelComparison+`&`)); err != nil {
		t.Fatalf("choosing a comparison should put c= after #: %v", err)
	}
	if got := mustScenario(t, page.URL()).Get("p"); got != assumed {
		t.Errorf("comparison dropped the assumption: p=%q, want %q", got, assumed)
	}
	section := page.Locator(".forecast-comparison")
	if err := expect.Locator(section.Locator("h2")).ToHaveText(regexp.MustCompile(`^.+ vs Results Poisson$`)); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(section.Locator("table tbody tr")).ToHaveCount(fixtureTeams); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator(`#forecast-model option[value="`+modelDefault+`"]`)).ToHaveJSProperty("selected", true); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator(`#forecast-comparison option[value="`+modelComparison+`"]`)).ToHaveJSProperty("selected", true); err != nil {
		t.Error(err)
	}
	if got := fixedResults(t, page); got != 1 {
		t.Errorf("fixed results with comparison = %d, want %d", got, 1)
	}
	assertNoHorizontalOverflow(t, page)

	// Settings stays open after the comparison arrives.
	if err := expect.Locator(page.Locator("[data-forecast-controls]")).ToHaveJSProperty("open", true); err != nil {
		t.Error(err)
	}
	// Making the compared model the main model clears the comparison.
	selectValue(t, page.Locator("#forecast-model"), modelComparison)
	if err := waitForecastURL(page, regexp.MustCompile(`/forecast/`+modelComparison+`#p=`)); err != nil {
		t.Fatalf("choosing a model should open its page with the scenario after #: %v", err)
	}
	if err := expect.Locator(page.Locator(".forecast-comparison")).ToHaveCount(0); err != nil {
		t.Errorf("comparison should clear when it equals the model: %v", err)
	}
	if got := mustScenario(t, page.URL()).Get("p"); got != assumed {
		t.Errorf("model change dropped the assumption: p=%q, want %q", got, assumed)
	}
}

// testForecastNoScript checks the baseline page with JavaScript off: it
// renders, and nothing on it submits a scenario to the server.
func testForecastNoScript(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop, NoScript: true})
	visitStatic(t, page, f.URL(seasonPath("forecast")))
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator(`[data-forecast-view-panel="table"]`)).ToBeVisible(); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator(`[data-forecast-view-panel="heatmap"]`)).ToBeHidden(); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator(`input[name="forecast-view"][value="heatmap"]`)).ToBeDisabled(); err != nil {
		t.Errorf("without JavaScript the unavailable view switch should be disabled: %v", err)
	}
	// The script-only pending list stays hidden and the apply button disabled.
	if err := expect.Locator(page.Locator("#forecast-pending")).ToBeHidden(); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator("#forecast-update-button")).ToHaveJSProperty("disabled", true); err != nil {
		t.Error(err)
	}
	// No form or link asks the server for a scenario.
	if err := expect.Locator(page.Locator("main form[action], main a[href*='?']")).ToHaveCount(0); err != nil {
		t.Error(err)
	}
	if got := fixedResults(t, page); got != 0 {
		t.Errorf("fixed results = %d, want 0", got)
	}
}

// ------------------------------------------------------- plain render checks

// forEachViewport runs check in a subtest at the desktop and mobile widths.
func forEachViewport(t *testing.T, check func(*testing.T, viewport)) {
	t.Helper()
	for _, vp := range []viewport{Desktop, Mobile} {
		t.Run(vp.Name, func(t *testing.T) { check(t, vp) })
	}
}

func testFixturesPage(t *testing.T, f *fixture) {
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp})
		visit(t, page, f.URL(seasonPath("fixtures")))
		expect := playwright.NewPlaywrightAssertions()
		if err := expect.Locator(page.Locator("[data-fixture-home-team]")).ToHaveCount(fixtureGames); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)

		// The team filter narrows the list to that team's 30 games and back.
		selectValue(t, page.Locator("#fixture-team"), teamUnderTest)
		if err := expect.Locator(page.Locator("[data-fixture-filter-summary]")).ToHaveText("Showing 30 matches for Team 0 FC."); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(page.Locator("[data-fixture-home-team]:not([hidden])")).ToHaveCount(2 * (fixtureTeams - 1)); err != nil {
			t.Error(err)
		}
		selectValue(t, page.Locator("#fixture-team"), "")
		// With every team shown, the select says so; the summary stays empty.
		if err := expect.Locator(page.Locator("[data-fixture-filter-summary]")).ToHaveText(""); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)
	})
}

// testRestoredFormState covers Back reloading a page: the browser then puts
// earlier form values back after the scripts ran, without a change event.
// Setting values the same way and firing pageshow must re-sync the page.
func testRestoredFormState(t *testing.T, f *fixture) {
	page := newPageWith(t, pageOptions{Viewport: Desktop})
	visit(t, page, f.URL(seasonPath("fixtures")))
	type state struct {
		Season         string `json:"season"`
		RenderedSeason string `json:"renderedSeason"`
		Visible        int    `json:"visible"`
		ForTeam        int    `json:"forTeam"`
		Summary        string `json:"summary"`
		UpcomingShown  bool   `json:"upcomingShown"`
		ResultsHidden  bool   `json:"resultsHidden"`
	}
	var got state
	evalJSON(t, page, `(team) => {
		const season = document.querySelector('[data-season-selector]');
		const rendered = Array.from(season.options).find((option) => option.defaultSelected).value;
		season.value = Array.from(season.options).find((option) => !option.defaultSelected).value;
		document.querySelector('[data-fixture-team-filter]').value = team;
		document.querySelector('[data-fixture-view-button="upcoming"]').checked = true;
		window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: false }));
		const rows = [...document.querySelectorAll('[data-fixture-home-team]')];
		return {
			season: season.value, renderedSeason: rendered,
			visible: rows.filter((row) => !row.hidden).length,
			forTeam: rows.filter((row) => row.dataset.fixtureHomeTeam === team || row.dataset.fixtureAwayTeam === team).length,
			summary: document.querySelector('[data-fixture-filter-summary]').textContent,
			upcomingShown: !document.querySelector('[data-fixture-view="upcoming"]').hidden,
			resultsHidden: document.querySelector('[data-fixture-view="results"]').hidden,
		};
	}`, teamUnderTest, &got)
	if got.Season != got.RenderedSeason {
		t.Errorf("season picker shows %q on the %q page", got.Season, got.RenderedSeason)
	}
	if got.Visible != got.ForTeam || got.Summary == "" {
		t.Errorf("restored team filter shows %d rows (want %d) with summary %q", got.Visible, got.ForTeam, got.Summary)
	}
	if !got.UpcomingShown || !got.ResultsHidden {
		t.Errorf("restored Upcoming button shows the wrong list: %+v", got)
	}
}

// testMatchPage opens a match from anywhere on its Results row, since the
// score link is stretched over the row, and reads the as-of-kickoff page.
func testMatchPage(t *testing.T, f *fixture) {
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp})
		visit(t, page, f.URL(seasonPath("fixtures")))
		// A group with a kickoff today moves to the top of Results, so take
		// the first row with a final score, not simply the first row.
		row := page.Locator(`li.fixture-linked:visible:has(.fixture-match-link:text-matches("^\\d+–\\d+$"))`).First()
		// The kickoff time sits under the link's overlay; Force clicks that
		// spot rather than waiting for the time element itself to be hit.
		if err := row.Locator("time").Click(playwright.LocatorClickOptions{Force: playwright.Bool(true)}); err != nil {
			t.Fatalf("click row: %v", err)
		}
		if err := page.WaitForURL("**/matches/*"); err != nil {
			t.Fatal(err)
		}
		expect := playwright.NewPlaywrightAssertions()
		if err := expect.Locator(page.Locator(".match-factors")).ToHaveCount(2); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(page.Locator(".match-board")).ToContainText("Before kickoff"); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(page.Locator(".match-rank-table .match-rank-xg")).ToHaveCount(3); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)
	})
}

func testScheduleDifficultyPage(t *testing.T, f *fixture) {
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp})
		visit(t, page, f.URL(seasonPath("schedule-difficulty")))
		expect := playwright.NewPlaywrightAssertions()
		rows := page.Locator(".schedule-plot-row")
		if err := expect.Locator(rows).Not().ToHaveCount(0); err != nil {
			t.Fatalf("schedule plot has no rows: %v", err)
		}
		// Each row opens to that team's remaining matches.
		if err := rows.First().Locator("summary").Click(); err != nil {
			t.Fatalf("open first row: %v", err)
		}
		if err := expect.Locator(rows.First().Locator(".fixture-detail")).ToBeVisible(); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)

		// Switching in place shows the same rows, in the same order, as
		// opening the shared link to that measure.
		if err := page.Locator(`[data-difficulty-controls] label:has(input[value="raw"])`).Click(); err != nil {
			t.Fatalf("choose None: %v", err)
		}
		if err := page.WaitForURL("**#difficulty=raw"); err != nil {
			t.Fatal(err)
		}
		readRows := func(p playwright.Page) []string {
			var got []string
			evalJSON(t, p, `() => [...document.querySelectorAll('[data-difficulty-row]')].map((row) => [row.querySelector('.team-name')?.textContent.trim(), row.querySelector('[data-difficulty-value]')?.textContent, row.querySelector('[data-difficulty-label]')?.textContent].join(' '))`, nil, &got)
			return got
		}
		switched := readRows(page)
		shared := newPageWith(t, pageOptions{Viewport: vp})
		visit(t, shared, f.URL(seasonPath("schedule-difficulty")+"#difficulty=raw"))
		if err := expect.Locator(shared.Locator(`[data-difficulty-controls] input[value="raw"]`)).ToBeChecked(); err != nil {
			t.Error(err)
		}
		if opened := readRows(shared); fmt.Sprint(switched) != fmt.Sprint(opened) {
			t.Errorf("switched rows = %v\nshared-link rows = %v", switched, opened)
		}
	})
}

func testModelEvaluationPage(t *testing.T, f *fixture) {
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp})
		visit(t, page, f.URL("model-evaluation"))
		expect := playwright.NewPlaywrightAssertions()
		canvas := page.Locator("[data-evaluation-canvas]")
		legend := page.Locator("[data-evaluation-legend] button")
		if err := expect.Locator(legend.First()).ToBeAttached(); err != nil {
			t.Fatal(err)
		}
		type chartState struct {
			Datasets int      `json:"datasets"`
			Legend   int      `json:"legend"`
			Inks     []string `json:"inks"`
			Hidden   []bool   `json:"hidden"`
			Status   string   `json:"status"`
		}
		read := func() chartState {
			var state chartState
			evalJSON(t, page, `() => {
				const chart = Chart.getChart(document.querySelector('[data-evaluation-canvas]'));
				return {
					datasets: chart.data.datasets.length,
					legend: document.querySelectorAll('[data-evaluation-legend] button').length,
					inks: chart.data.datasets.map(dataset => dataset.borderColor),
					hidden: chart.data.datasets.map((_, index) => !chart.isDatasetVisible(index)),
					status: document.querySelector('[data-evaluation-status]').textContent,
				};
			}`, nil, &state)
			return state
		}
		state := read()
		if state.Datasets < 7 || state.Legend != state.Datasets {
			t.Fatalf("chart has %d datasets and %d legend items, want at least 7 of each", state.Datasets, state.Legend)
		}
		seen := map[string]bool{}
		for _, ink := range state.Inks {
			if seen[ink] {
				t.Errorf("two models share line colour %s: %v", ink, state.Inks)
			}
			seen[ink] = true
		}
		if err := expect.Locator(canvas).ToHaveAttribute("aria-label", "Final-points forecast error through the season, final test seasons"); err != nil {
			t.Error(err)
		}
		if err := page.Locator("[data-evaluation-controls] input[name=metric][value=position]").Check(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(canvas).ToHaveAttribute("aria-label", "Final table-position forecast error through the season, final test seasons"); err != nil {
			t.Error(err)
		}

		// The keyboard inspects every model at one stage of the season.
		if err := canvas.Focus(); err != nil {
			t.Fatal(err)
		}
		if err := page.Keyboard().Press("ArrowRight"); err != nil {
			t.Fatal(err)
		}
		if status := read().Status; !strings.HasPrefix(status, "0–20% of the regular season played.") || !strings.Contains(status, "xG Poisson (npxG strength, schedule load)") {
			t.Errorf("keyboard status = %q, want the first stage with every model", status)
		}

		// A legend item hides and restores its line.
		toggle := page.Locator(`[data-evaluation-legend] button[data-model="xg-poisson-npxg-strength-v1"]`)
		if err := toggle.Click(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(toggle).ToHaveAttribute("aria-pressed", "false"); err != nil {
			t.Error(err)
		}
		hiddenCount := 0
		for _, hidden := range read().Hidden {
			if hidden {
				hiddenCount++
			}
		}
		if hiddenCount != 1 {
			t.Errorf("hidden datasets = %d, want 1 after hiding a model", hiddenCount)
		}
		if err := toggle.Click(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(toggle).ToHaveAttribute("aria-pressed", "true"); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)
	})
}

// ---------------------------------------------------------------- clinching

// assertKeyboardDisclosures focuses the first details summary of each kind
// (its class list) on the page and checks that Enter and Space each expand
// and collapse it, showing and hiding its content. Disclosures of one kind
// share their markup, styles and script, and pages can have dozens, so one of
// each covers them. It returns how many disclosures it found.
func assertKeyboardDisclosures(t *testing.T, page playwright.Page) int {
	t.Helper()
	expect := playwright.NewPlaywrightAssertions()
	all := page.Locator("details")
	classes, err := all.EvaluateAll(`elements => elements.map((element) => element.className)`)
	if err != nil {
		t.Fatalf("read disclosure kinds: %v", err)
	}
	list, ok := classes.([]any)
	if !ok {
		t.Fatalf("read disclosure kinds: unexpected result %T", classes)
	}
	seen := map[any]bool{}
	for i, class := range list {
		if seen[class] {
			continue
		}
		seen[class] = true
		details := all.Nth(i)
		summary := details.Locator("> summary")
		name, err := summary.InnerText()
		if err != nil {
			t.Fatalf("read summary %d: %v", i, err)
		}
		if err := summary.Focus(); err != nil {
			t.Fatalf("focus %q: %v", name, err)
		}
		if err := expect.Locator(summary).ToBeFocused(); err != nil {
			t.Errorf("%q should take focus: %v", name, err)
		}
		initialOpen, err := details.Evaluate("element => element.open", nil)
		if err != nil {
			t.Fatalf("read disclosure state for %q: %v", name, err)
		}
		if initialOpen == true {
			if err := summary.Press("Enter"); err != nil {
				t.Fatalf("collapse %q: %v", name, err)
			}
		}
		for _, key := range []string{"Enter", "Space"} {
			if err := summary.Press(key); err != nil {
				t.Fatalf("press %s on %q: %v", key, name, err)
			}
			if err := expect.Locator(details).ToHaveAttribute("open", ""); err != nil {
				t.Errorf("%s should expand %q: %v", key, name, err)
			}
			// The body is shown while expanded.
			if err := expect.Locator(details.Locator("> :not(summary):not(script)").First()).ToBeVisible(); err != nil {
				t.Errorf("%q should show its content when expanded: %v", name, err)
			}
			if err := summary.Press(key); err != nil {
				t.Fatalf("press %s on %q: %v", key, name, err)
			}
			if err := expect.Locator(details).Not().ToHaveAttribute("open", ""); err != nil {
				t.Errorf("%s should collapse %q: %v", key, name, err)
			}
			if err := expect.Locator(details.Locator("> :not(summary):not(script)").First()).ToBeHidden(); err != nil {
				t.Errorf("%q should hide its content when collapsed: %v", name, err)
			}
		}
	}
	return len(list)
}

// TestPagesClinching keyboard-toggles every disclosure on the late-season clinching
// page. The late-season arrangement (see lateSeason) is decision day, when
// team-0 and team-8 have a row per own result for each open outcome.
func TestPagesClinching(t *testing.T) {
	t.Parallel()
	j := newJourney(t, lateSeason())
	path := seasonPath("clinching")
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp, Timezone: "Asia/Tokyo"})
		visit(t, page, j.URL(path))
		expect := playwright.NewPlaywrightAssertions()

		// Each contender has one card, with a section per outcome.
		card := page.Locator("article.clinching-opportunity").Filter(playwright.LocatorFilterOptions{Has: page.GetByRole("heading", playwright.PageGetByRoleOptions{Name: "Team 0 FC", Exact: playwright.Bool(true)})})
		if err := expect.Locator(card).ToHaveCount(1); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(card.Locator(".clinching-outcome h4", playwright.LocatorLocatorOptions{HasText: "Can clinch a playoff spot"})).ToBeVisible(); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(card.Locator(".clinching-answer-yes").First()).ToContainText("Clinches"); err != nil {
			t.Error(err)
		}

		// The slate's dates are written in the viewer's zone.
		var dates []timeStamp
		evalInto(t, page, `() => Array.from(document.querySelectorAll("time[data-local-date]:not([data-local-date-from])")).map((el) => ({ utc: el.dataset.localDate, text: el.textContent }))`, nil, &dates)
		tokyo, _ := time.LoadLocation("Asia/Tokyo")
		if len(dates) == 0 {
			t.Error("the slate has no local dates")
		}
		for _, date := range dates {
			instant, err := time.Parse(time.RFC3339, date.UTC)
			if err != nil {
				t.Fatalf("parse %q: %v", date.UTC, err)
			}
			if got, want := normalizeSpace(date.Text), instant.In(tokyo).Format("Jan 2"); got != want {
				t.Errorf("slate date %s = %q, want %q", date.UTC, got, want)
			}
		}

		assertKeyboardDisclosures(t, page)
		assertNoHorizontalOverflow(t, page)
	})
}

// TestPagesClinchingNeeds covers an answer that needs a rival to slip up.
// Arrangement after 29 of 30 rounds: team-1..6 are far ahead and the rest far
// behind; team-0 has 47 points, team-8 46 and team-9 44, and only their
// last-round games are unplayed, so a result for team-0 that needs help names
// them. With one round left it is decision day, so the front page shows each
// contender's answers.
func TestPagesClinchingNeeds(t *testing.T) {
	t.Parallel()
	order := []string{"team-1", "team-2", "team-3", "team-4", "team-5", "team-6",
		"team-0", "team-8", "team-9", "team-7", "team-10", "team-11", "team-12", "team-13", "team-14", "team-15"}
	rank := func(id string) int {
		for i, o := range order {
			if o == id {
				return i
			}
		}
		panic("unknown team " + id)
	}
	// Strength order decides every game except team-0 v team-8 and team-8 v
	// team-9, which are draws.
	draw := func(a, b string) bool { return (a == "team-0" && b == "team-8") || (a == "team-8" && b == "team-9") }
	cfg := lateSeason()
	cfg.score = func(g asa.Game) (int, int) {
		if draw(g.HomeTeamID, g.AwayTeamID) || draw(g.AwayTeamID, g.HomeTeamID) {
			return 1, 1
		}
		if rank(g.HomeTeamID) < rank(g.AwayTeamID) {
			return 1, 0
		}
		return 0, 1
	}
	cfg.leaveUnplayed = func(g asa.Game) bool {
		in := func(id string) bool { return id == "team-0" || id == "team-8" || id == "team-9" }
		return in(g.HomeTeamID) || in(g.AwayTeamID)
	}
	j := newJourney(t, cfg)
	table := expectedTable(j.Teams, j.Games)
	for id, want := range map[string]int{"team-0": 47, "team-8": 46, "team-9": 44} {
		if got := table[id].Points; got != want {
			t.Fatalf("%s has %d points, want %d", id, got, want)
		}
	}
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp})
		visit(t, page, j.URL(seasonPath("clinching")))
		expect := playwright.NewPlaywrightAssertions()
		needs := page.Locator(".clinching-opportunity .clinching-answer-open .clinching-result-state")
		if err := expect.Locator(needs.First()).ToContainText("Clinches if"); err != nil {
			t.Fatalf("no answer needs outside results: %v", err)
		}
		if err := expect.Locator(needs.First()).ToBeVisible(); err != nil {
			t.Error(err)
		}
		assertKeyboardDisclosures(t, page)
		assertNoHorizontalOverflow(t, page)
	})
}

// ------------------------------------------------------------------ bracket

// newBracketFixture serves a cache seeded with the teams scenario plus a 2024
// Playoffs knockout, with no ASA behind it. A knockout stage renders a bracket
// only when it has at least one concrete pairing.
func newBracketFixture(t *testing.T) *fixture {
	t.Helper()
	cfg := testConfig(t)

	ctx, end := startSpan(t, "e2e.fixture.build", attribute.String("e2e.fixture", "bracket"))
	defer end()
	db, err := cache.Open(ctx, cfg.DBPath)
	if err != nil {
		t.Fatalf("open cache: %v", err)
	}
	now := time.Now().UTC()
	// A seeded archive gives the other pages data to link to.
	apptest.Seed(t, db, apptest.ScenarioTeams)
	teams := []cache.Team{
		{ASAID: "alpha", Name: "Alpha", ShortName: "Alpha", Abbreviation: "ALP", RawJSON: "{}"},
		{ASAID: "bravo", Name: "Bravo", ShortName: "Bravo", Abbreviation: "BRV", RawJSON: "{}"},
	}
	var games []cache.Game
	for i, score := range [][2]int64{{2, 1}, {1, 1}, {0, 3}} {
		game := cache.Game{
			ASAID: fmt.Sprintf("playoff-%d", i), Season: "2024", Stage: "Playoffs", Status: fixtures.CompletedStatus,
			HomeTeamID: "alpha", AwayTeamID: "bravo", KnockoutGame: true, RawJSON: "{}",
			KickoffUTC: time.Date(2024, 11, 8+i*7, 1, 0, 0, 0, time.UTC).Format("2006-01-02 15:04:05 MST"),
			HomeScore:  sql.NullInt64{Int64: score[0], Valid: true}, AwayScore: sql.NullInt64{Int64: score[1], Valid: true},
		}
		games = append(games, game)
	}
	if _, err := db.ReplaceSeason(ctx, "2024", "Playoffs", teams, games, now); err != nil {
		t.Fatalf("seed 2024 playoffs: %v", err)
	}
	if err := db.Close(); err != nil {
		t.Fatalf("close seed cache: %v", err)
	}

	srv, err := server.Build(ctx, cfg, server.Options{
		Logger:             slog.New(slog.NewTextHandler(io.Discard, nil)),
		ASABaseURL:         "http://127.0.0.1:1", // unroutable: nothing here may reach ASA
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
	mux := http.NewServeMux()
	mux.Handle(mountPrefix+"/", http.StripPrefix(mountPrefix, srv.Handler()))
	web := newBrowserServer(t, mux)
	return &fixture{Server: srv, BaseURL: web.URL + mountPrefix + "/"}
}

func TestPagesBracket(t *testing.T) {
	t.Parallel()
	f := newBracketFixture(t)
	path := "seasons/2024/playoffs"
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp})
		visit(t, page, f.URL(path))
		expect := playwright.NewPlaywrightAssertions()
		if err := expect.Locator(page.Locator("[data-bracket-state]")).ToBeVisible(); err != nil {
			t.Errorf("the page should be a bracket: %v", err)
		}
		for _, round := range []string{"Quarterfinals", "Semifinals", "Final"} {
			if err := expect.Locator(page.Locator(".bracket-round h2", playwright.PageLocatorOptions{HasText: round}).First()).ToBeVisible(); err != nil {
				t.Errorf("bracket should show %s: %v", round, err)
			}
		}
		if err := expect.Locator(page.Locator(".bracket-match").First()).ToContainText("Alpha"); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)
	})
	t.Run("proxy prefix", func(t *testing.T) {
		assertUnderPrefix(t, Desktop, f, path, false)
	})
}

// -------------------------------------------------------------- proxy prefix

// pageLink is a URL a page references.
type pageLink struct {
	Kind   string `json:"kind"`
	Raw    string `json:"raw"`
	URL    string `json:"url"`
	Hidden bool   `json:"hidden"`
}

const collectLinksScript = `() => {
	const links = [];
	const add = (kind, selector, attribute) => document.querySelectorAll(selector).forEach((el) => {
		const raw = el.getAttribute(attribute);
		if (!raw || raw.startsWith("#") || /^(javascript|mailto|data):/.test(raw)) return;
		links.push({ kind, raw, url: new URL(raw, document.baseURI).href, hidden: el.hidden });
	});
	add("a", "a[href]", "href");
	add("link", "link[href]", "href");
	add("script", "script[src]", "src");
	add("img", "img[src]", "src");
	add("form", "form[action]", "action");
	return links;
}`

// assertUnderPrefix loads path and checks it with checkUnderPrefix.
func assertUnderPrefix(t *testing.T, vp viewport, f *fixture, path string, resolveLinks bool) {
	t.Helper()
	page := newPageWith(t, pageOptions{Viewport: vp})
	responses := recordResponses(page)
	visit(t, page, f.URL(path))
	checkUnderPrefix(t, page, f, path, responses(), resolveLinks)
}

// recordResponses starts recording the URLs of page's responses and returns
// a function that reads those recorded so far.
func recordResponses(page playwright.Page) func() []string {
	var (
		mu        sync.Mutex
		responses []string
	)
	page.On("response", func(response playwright.Response) {
		mu.Lock()
		defer mu.Unlock()
		responses = append(responses, response.URL())
	})
	return func() []string {
		mu.Lock()
		defer mu.Unlock()
		return append([]string(nil), responses...)
	}
}

// checkUnderPrefix checks that every network response seen while path loaded,
// and every link and asset of the loaded page, that stays on the app's origin
// is under the /nwsl-season/ mount, and, when resolveLinks is set, that each
// visible same-origin link answers 2xx or 3xx (newPage already fails the test
// on a 4xx/5xx response during the page load). The bracket fixture sets it
// false: its cache has no synced current season, so pages such as the home
// page legitimately error.
func checkUnderPrefix(t *testing.T, page playwright.Page, f *fixture, path string, seenResponses []string, resolveLinks bool) {
	t.Helper()
	base, err := url.Parse(f.BaseURL)
	if err != nil {
		t.Fatalf("parse base URL: %v", err)
	}
	underPrefix := func(raw string) (sameOrigin, ok bool) {
		parsed, err := url.Parse(raw)
		if err != nil || parsed.Host != base.Host {
			return false, true
		}
		return true, parsed.Path == mountPrefix || strings.HasPrefix(parsed.Path, mountPrefix+"/")
	}

	if len(seenResponses) == 0 {
		t.Errorf("%s: no network responses recorded", path)
	}
	for _, response := range seenResponses {
		if same, ok := underPrefix(response); same && !ok {
			t.Errorf("%s: response %s is outside %s/", path, response, mountPrefix)
		}
	}

	var links []pageLink
	evalInto(t, page, collectLinksScript, nil, &links)
	if len(links) == 0 {
		t.Fatalf("%s: found no links or assets", path)
	}
	unique := map[string]bool{}
	hiddenTargets := map[string]bool{}
	for _, link := range links {
		same, ok := underPrefix(link.URL)
		if !same {
			continue // external, such as the GitHub link and team logos
		}
		if !ok {
			t.Errorf("%s: %s %q resolves to %s, outside %s/", path, link.Kind, link.Raw, link.URL, mountPrefix)
			continue
		}
		parsed, _ := url.Parse(link.URL)
		parsed.Fragment = ""
		unique[parsed.String()] = true
		if link.Hidden {
			// The season and competition switchers keep a hidden link per
			// choice for the script to click. A season without the feature
			// answers 404 with the intentional "<feature> unavailable" page.
			hiddenTargets[parsed.String()] = true
		}
	}
	targets := make([]string, 0, len(unique))
	for target := range unique {
		targets = append(targets, target)
	}
	sort.Strings(targets)
	if !resolveLinks {
		return
	}
	// These targets were checked against the fixture origin above. Fetch with
	// Go and never follow redirects: Playwright's API client uses CONNECT even
	// for HTTP, and the browser proxy deliberately rejects tunnels.
	client := &http.Client{
		Timeout: 30 * time.Second,
		CheckRedirect: func(*http.Request, []*http.Request) error {
			return http.ErrUseLastResponse
		},
	}
	for _, target := range targets {
		response, err := client.Get(target)
		if err != nil {
			t.Errorf("%s: link %s: %v", path, target, err)
			continue
		}
		status := response.StatusCode
		body, readErr := io.ReadAll(response.Body)
		_ = response.Body.Close()
		if readErr != nil {
			t.Errorf("%s: read link %s: %v", path, target, readErr)
			continue
		}
		if status >= 200 && status < 400 {
			continue
		}
		if hiddenTargets[target] && status == http.StatusNotFound {
			if strings.Contains(string(body), " is unavailable for ") {
				continue
			}
		}
		t.Errorf("%s: link %s answered %d", path, target, status)
	}
}

// testProxyPrefix checks a forecast with a comparison at the desktop width.
// TestJ1CacheOnlyPages checks every other page of the season. The browser
// sees the app only under the /nwsl-season/ mount, as behind the production
// proxy.
func testProxyPrefix(t *testing.T, f *fixture) {
	assertUnderPrefix(t, Desktop, f, stagePath("forecast/"+modelComparison), true)
}

// assertLastFetched requires last-fetched.js to fill in the footer's time, in
// loc.
func assertLastFetched(t *testing.T, page playwright.Page, loc *time.Location) {
	t.Helper()
	element := page.Locator("[data-last-fetched] time")
	if err := playwright.NewPlaywrightAssertions().Locator(element).ToBeVisible(); err != nil {
		t.Fatalf("the footer on %s shows no fetch time: %v", page.URL(), err)
	}
	stamp, err := element.GetAttribute("datetime")
	if err != nil {
		t.Fatal(err)
	}
	fetched, err := time.Parse(time.RFC3339, stamp)
	if err != nil {
		t.Fatal(err)
	}
	text, err := element.TextContent()
	if err != nil {
		t.Fatal(err)
	}
	if want := fetched.In(loc).Format("Mon, Jan 2 at 3:04 PM"); !strings.HasPrefix(normalizeSpace(text), want) {
		t.Errorf("fetch time on %s = %q, want prefix %q", page.URL(), text, want)
	}
}
