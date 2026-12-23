//go:build e2e

package e2e

import (
	"bytes"
	"encoding/json"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	"go.opentelemetry.io/otel/attribute"

	playwright "github.com/mxschmitt/playwright-go"
)

// viewport is a named browser window size.
type viewport struct {
	Name          string
	Width, Height int
}

// Standard viewports. Journeys run at both.
var (
	Desktop = viewport{Name: "desktop", Width: 1280, Height: 800}
	Mobile  = viewport{Name: "mobile", Width: 390, Height: 844}
)

// traceDirEnv names a directory for Playwright traces of failed tests. CI sets
// it and uploads the directory; locally it is usually unset.
const traceDirEnv = "NWSL_E2E_TRACE_DIR"

// logRequestsEnv, when non-empty, logs every page's requests, responses and
// load milestones with timestamps, plus how long visit's checks took. Run with
// -v to see the output.
const logRequestsEnv = "NWSL_E2E_LOG_REQUESTS"

// cspReporter turns CSP violations into console errors, so newPage's console
// listener fails the test on them.
const cspReporter = `document.addEventListener("securitypolicyviolation", (event) => {
	console.error("CSP violation: " + event.violatedDirective + " blocked " + event.blockedURI);
});`

// shiftDate moves a page's date by some milliseconds, for NWSL_E2E_TODAY. Playwright's
// own clock also replaces timers and animation frames, which Explore's hover tests
// depend on.
const shiftDate = `{
	const Real = Date, now = () => Real.now() + %d;
	Date = new Proxy(Real, {
		construct: (_, parts, target) => Reflect.construct(Real, parts.length ? parts : [now()], target),
		apply: () => new Real(now()).toString(),
		get: (_, name) => name === "now" ? now : Reflect.get(Real, name),
	});
}`

// clubLogoPattern matches the team logos that pages load from ASA's S3 bucket.
const clubLogoPattern = "https://american-soccer-analysis-headshots.s3.amazonaws.com/**"

// clubLogoPNG is a small opaque PNG that stands in for team logos, so the tests
// never contact the logo host.
var clubLogoPNG = func() []byte {
	img := image.NewNRGBA(image.Rect(0, 0, 8, 8))
	for y := range 8 {
		for x := range 8 {
			img.Set(x, y, color.NRGBA{R: 0x33, G: 0x66, B: 0x99, A: 0xff})
		}
	}
	var buf bytes.Buffer
	if err := png.Encode(&buf, img); err != nil {
		panic(err)
	}
	return buf.Bytes()
}()

// stubClubLogos answers every request to the club logo host from context with
// clubLogoPNG. Every context built for a test must call it, so the suite never
// depends on (or flakes with) the real network.
func stubClubLogos(t *testing.T, context playwright.BrowserContext) {
	t.Helper()
	err := context.Route(clubLogoPattern, func(route playwright.Route) {
		// A request still in flight when the test ends can fail to fulfill;
		// logging from here then would panic, so the error is ignored.
		_ = route.Fulfill(playwright.RouteFulfillOptions{
			Status: playwright.Int(200), ContentType: playwright.String("image/png"), Body: clubLogoPNG,
		})
	})
	if err != nil {
		t.Fatalf("route club logos: %v", err)
	}
}

// newPage returns a page in a fresh browser context sized to vp. The test
// fails if the page logs a console error, throws an uncaught error, has a
// same-origin request fail or return a 4xx/5xx status, or violates the CSP.
// The failures are reported when the test ends, after the page has settled, so
// errors raised just after load are caught too. Team logos are served from a
// stub (see stubClubLogos), so the page never contacts the real logo host.
func newPage(t *testing.T, vp viewport) playwright.Page {
	t.Helper()
	return newPageWith(t, pageOptions{Viewport: vp})
}

type pageOptions struct {
	Viewport viewport
	// Timezone is an IANA zone; empty keeps the machine's zone.
	Timezone string
	// NoScript disables JavaScript for the entire context.
	NoScript bool
	// OwnClock says that the test sets the page's clock, so NWSL_E2E_TODAY
	// mustn't move its date.
	OwnClock bool
	// ExpectedErrorURL permits intentional 4xx responses, such as the
	// scenario endpoint refusing an out-of-date scenario, and their browser
	// resource-error messages, for narrowly matched URLs.
	ExpectedErrorURL func(string) bool
}

// newPageWith applies the same network guards, tracing, and cleanup to every
// browser context, including contexts with JavaScript disabled.
func newPageWith(t *testing.T, opts pageOptions) playwright.Page {
	t.Helper()
	testContext(t) // start the test's span before its browser work
	vp := opts.Viewport
	contextOptions := playwright.BrowserNewContextOptions{
		Viewport: &playwright.Size{Width: vp.Width, Height: vp.Height},
		// Fix the locale so Intl output does not depend on the machine.
		Locale:          playwright.String("en-US"),
		ServiceWorkers:  playwright.ServiceWorkerPolicyBlock,
		AcceptDownloads: playwright.Bool(false),
	}
	if opts.Timezone != "" {
		contextOptions.TimezoneId = playwright.String(opts.Timezone)
	}
	if opts.NoScript {
		contextOptions.JavaScriptEnabled = playwright.Bool(false)
	}
	context, err := browser.NewContext(contextOptions)
	if err != nil {
		t.Fatalf("new browser context: %v", err)
	}
	if err := context.AddInitScript(playwright.Script{Content: playwright.String(cspReporter)}); err != nil {
		t.Fatalf("add CSP init script: %v", err)
	}
	stubClubLogos(t, context)
	if os.Getenv(e2eTodayEnv) != "" && !opts.OwnClock {
		script := fmt.Sprintf(shiftDate, time.Until(e2eToday()).Milliseconds())
		if err := context.AddInitScript(playwright.Script{Content: playwright.String(script)}); err != nil {
			t.Fatalf("set the browser's date: %v", err)
		}
	}
	// Tracing snapshots the DOM on every action, which is slow on large
	// pages, so it only runs when failed tests' traces will be kept.
	traceDir := os.Getenv(traceDirEnv)
	if traceDir != "" {
		if err := context.Tracing().Start(playwright.TracingStartOptions{
			Snapshots: playwright.Bool(true),
		}); err != nil {
			t.Fatalf("start tracing: %v", err)
		}
	}
	page, err := context.NewPage()
	if err != nil {
		t.Fatalf("new page: %v", err)
	}

	var (
		mu       sync.Mutex
		problems []string
		closed   bool
	)
	if os.Getenv(logRequestsEnv) != "" {
		began := time.Now()
		logf := func(format string, args ...any) {
			mu.Lock()
			defer mu.Unlock()
			if !closed {
				t.Logf("+%5dms %s", time.Since(began).Milliseconds(), fmt.Sprintf(format, args...))
			}
		}
		page.On("request", func(request playwright.Request) { logf("request  %s %s", request.Method(), request.URL()) })
		page.On("response", func(response playwright.Response) { logf("response %d %s", response.Status(), response.URL()) })
		page.On("domcontentloaded", func(playwright.Page) { logf("domcontentloaded") })
		page.On("load", func(playwright.Page) { logf("load") })
	}
	record := func(format string, args ...any) {
		mu.Lock()
		defer mu.Unlock()
		problems = append(problems, fmt.Sprintf(format, args...))
	}
	page.On("console", func(message playwright.ConsoleMessage) {
		if message.Type() == "error" {
			if opts.ExpectedErrorURL != nil && strings.HasPrefix(message.Text(), "Failed to load resource: the server responded with a status of 4") {
				if location := message.Location(); location != nil && opts.ExpectedErrorURL(location.URL) {
					return
				}
			}
			record("console error: %s", message.Text())
		}
	})
	page.On("pageerror", func(err error) { record("page error: %v", err) })
	page.On("requestfailed", func(request playwright.Request) {
		if sameOrigin(page, request.URL()) {
			record("request failed: %s %s: %v", request.Method(), request.URL(), request.Failure())
		}
	})
	page.On("response", func(response playwright.Response) {
		if sameOrigin(page, response.URL()) && response.Status() >= 400 {
			if response.Status() < 500 && opts.ExpectedErrorURL != nil && opts.ExpectedErrorURL(response.URL()) {
				return
			}
			record("bad response: %s %s: %d", response.Request().Method(), response.URL(), response.Status())
		}
	})

	t.Cleanup(func() {
		// Let late errors arrive before judging the page: assertions that ran
		// after visit (such as the overflow check) may have triggered some.
		// A failed settle just means the page is already gone. With JavaScript
		// off, page.Evaluate never returns, so those pages are not settled.
		if !opts.NoScript {
			_ = settle(page)
		}
		mu.Lock()
		closed = true
		for _, problem := range problems {
			t.Errorf("%s viewport: %s", vp.Name, problem)
		}
		mu.Unlock()

		switch {
		case traceDir == "":
		case t.Failed():
			if err := os.MkdirAll(traceDir, 0o750); err != nil { //nolint:gosec // G703: traceDir is the developer-set trace directory, not request input
				t.Logf("create trace directory: %v", err)
			} else if err := context.Tracing().Stop(filepath.Join(traceDir, traceName(t, vp)+".zip")); err != nil {
				t.Logf("save trace: %v", err)
			}
		default:
			if err := context.Tracing().Stop(); err != nil {
				t.Logf("stop tracing: %v", err)
			}
		}
		if err := context.Close(); err != nil {
			t.Logf("close browser context: %v", err)
		}
	})
	return page
}

var unsafeFileChars = regexp.MustCompile(`[^A-Za-z0-9._-]+`)

func traceName(t *testing.T, vp viewport) string {
	return unsafeFileChars.ReplaceAllString(t.Name()+"-"+vp.Name, "_")
}

// sameOrigin reports whether rawURL has the same scheme and host as the
// page's current document. Before the first navigation the page is
// about:blank, so nothing is same-origin and nothing is flagged.
func sameOrigin(page playwright.Page, rawURL string) bool {
	current, err := url.Parse(page.URL())
	if err != nil || current.Host == "" {
		return false
	}
	other, err := url.Parse(rawURL)
	if err != nil {
		return false
	}
	return other.Scheme == current.Scheme && other.Host == current.Host
}

// visit loads rawURL, waits for the load event (deferred scripts have run by
// then), and requires a successful status and a visible page heading.
func visit(t *testing.T, page playwright.Page, rawURL string) {
	t.Helper()
	_, end := startSpan(t, "e2e.visit", attribute.String("url.path", pagePath(rawURL)))
	defer end()
	response, err := page.Goto(rawURL, playwright.PageGotoOptions{
		WaitUntil: playwright.WaitUntilStateLoad,
	})
	if err != nil {
		t.Fatalf("goto %s: %v", rawURL, err)
	}
	// A URL that differs from the page's only in its fragment navigates
	// within the document, with no response; the page's script draws it on
	// popstate and may already have rewritten the fragment to its canonical
	// spelling, so only the part before # is compared.
	beforeFragment := func(u string) string { before, _, _ := strings.Cut(u, "#"); return before }
	fragmentOnly := response == nil && strings.Contains(rawURL, "#") && beforeFragment(page.URL()) == beforeFragment(rawURL)
	if !fragmentOnly && (response == nil || !response.Ok()) {
		status := 0
		if response != nil {
			status = response.Status()
		}
		t.Fatalf("goto %s: status %d, want 2xx", rawURL, status)
	}
	expect := playwright.NewPlaywrightAssertions()
	if err := expect.Locator(page.Locator("h1").First()).ToBeVisible(); err != nil {
		t.Fatalf("%s has no visible h1: %v", rawURL, err)
	}
	if err := settle(page); err != nil {
		t.Fatalf("%s did not settle: %v", rawURL, err)
	}
	logNavigationTiming(t, page)
}

// settle returns once Explore's script has loaded its payloads, including
// the other basis's in the background (data-loading and data-other-basis),
// and has drawn the selection its URL asks for (data-pending),
// and the page has rendered two animation frames and run its
// already-queued tasks, which is when errors thrown by load-time and
// first-paint script work have been reported. It does not wait on a timer.
// Playwright delivers events in order, so any console, pageerror or request
// event raised before settle returns is recorded before it returns.
func settle(page playwright.Page) error {
	if _, err := page.WaitForFunction(`() => !document.querySelector('[data-explore][data-loading], [data-explore][data-pending], [data-explore][data-other-basis="loading"]')`, nil); err != nil {
		return err
	}
	_, err := page.Evaluate(`() => new Promise((resolve) => {
		// The timer only bounds the wait if the browser throttles animation
		// frames for a background page; normally the frames settle first.
		setTimeout(resolve, 2000);
		requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(resolve, 0)));
	})`)
	return err
}

// logNavigationTiming logs the browser's navigation timings and the size of
// the page when logRequestsEnv is set, to show where load time goes.
func logNavigationTiming(t *testing.T, page playwright.Page) {
	t.Helper()
	if os.Getenv(logRequestsEnv) == "" {
		return
	}
	timing, err := page.Evaluate(`() => {
		const nav = performance.getEntriesByType("navigation")[0];
		const resources = performance.getEntriesByType("resource")
			.map((r) => r.name.split("/").pop() + "=" + Math.round(r.responseEnd - r.startTime) + "ms");
		return "response " + Math.round(nav.responseEnd) + "ms, domInteractive " + Math.round(nav.domInteractive) +
			"ms, domContentLoaded " + Math.round(nav.domContentLoadedEventEnd) + "ms, load " + Math.round(nav.loadEventEnd) +
			"ms; " + document.querySelectorAll("*").length + " elements, " +
			document.querySelectorAll("[data-local-time]").length + " local-time; resources: " + resources.join(" ");
	}`)
	if err != nil {
		t.Logf("navigation timing: %v", err)
		return
	}
	t.Logf("%s timing: %v", page.URL(), timing)
}

// assertNoHorizontalOverflow fails the test if the page is wider than its
// viewport, which would make it scroll sideways.
func assertNoHorizontalOverflow(t *testing.T, page playwright.Page) {
	t.Helper()
	// URL and locator assertions can succeed during a navigation. Measure only
	// after the new document's stylesheet has loaded, including without script.
	if err := page.WaitForLoadState(); err != nil {
		t.Fatalf("wait for layout on %s: %v", page.URL(), err)
	}
	result, err := page.Evaluate(`() => ({
		scroll: document.documentElement.scrollWidth,
		client: document.documentElement.clientWidth,
	})`)
	if err != nil {
		t.Fatalf("measure overflow on %s: %v", page.URL(), err)
	}
	measured, ok := result.(map[string]any)
	if !ok {
		t.Fatalf("measure overflow on %s: unexpected result %T", page.URL(), result)
	}
	scroll, scrollOK := toFloat(measured["scroll"])
	client, clientOK := toFloat(measured["client"])
	if !scrollOK || !clientOK {
		t.Fatalf("measure overflow on %s: unexpected widths %T and %T", page.URL(), measured["scroll"], measured["client"])
	}
	if scroll > client {
		t.Errorf("%s overflows horizontally: scrollWidth %.0f > clientWidth %.0f", page.URL(), scroll, client)
	}
}

func toFloat(v any) (float64, bool) {
	switch n := v.(type) {
	case int:
		return float64(n), true
	case float64:
		return n, true
	default:
		return 0, false
	}
}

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

// stagePath is a regular-season page's path. Every page path names its stage;
// the server has no stage-less routes.
func stagePath(rest string) string {
	if rest == "" {
		return "seasons/" + currentSeason + "/regular-season"
	}
	return "seasons/" + currentSeason + "/regular-season/" + rest
}

// normalizeSpace folds the narrow no-break space that Intl puts before AM/PM
// into ordinary spacing.
func normalizeSpace(s string) string { return strings.Join(strings.Fields(s), " ") }

// modelComparison is a forecast model that isn't the default.
const modelComparison = "results-poisson-home-two-seasons-v1"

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

// dataFile matches the address of the data file at path, such as /forecast/data/lab.
func dataFile(path string) *regexp.Regexp {
	return regexp.MustCompile(regexp.QuoteMeta(path) + `\.json$`)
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

// forEachViewport runs check in a subtest at the desktop and mobile widths.
func forEachViewport(t *testing.T, check func(*testing.T, viewport)) {
	t.Helper()
	for _, vp := range []viewport{Desktop, Mobile} {
		t.Run(vp.Name, func(t *testing.T) { check(t, vp) })
	}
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
