//go:build e2e

package e2e

import (
	"errors"
	"io"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"regexp"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"go.opentelemetry.io/otel/attribute"

	playwright "github.com/mxschmitt/playwright-go"

	"github.com/jrduncans/nwsl-season/internal/config"
	"github.com/jrduncans/nwsl-season/internal/server"
)

// Cloudflare's published Turnstile test keys. Site keys decide what the
// widget does; secrets decide what Siteverify answers.
const (
	turnstileSiteKeyPass        = "1x00000000000000000000AA"
	turnstileSiteKeyFail        = "2x00000000000000000000AB"
	turnstileSiteKeyInteractive = "3x00000000000000000000FF"
	turnstileSecretPass         = "1x0000000000000000000000000000000AA" // #nosec G101 -- Cloudflare's public test secret.
	turnstileSecretFail         = "2x0000000000000000000000000000000AA" // #nosec G101 -- Cloudflare's public test secret.
	// turnstileSiteKeyStuck is not Cloudflare's: the stub never answers it,
	// as when Cloudflare's check hangs.
	turnstileSiteKeyStuck = "stuck-site-key"
)

// turnstileStub stands in for Cloudflare's api.js, which the sandboxed test
// browser can't load. It follows Turnstile's documented explicit-render API
// for the test site keys: the passing key answers with a dummy token and
// shows nothing, the failing key calls error-callback, and the interactive
// key shows a checkbox in the widget's container and answers once it's
// ticked. It records each execute so tests can count checks.
const turnstileStub = `(() => {
  const widgets = [];
  window.__turnstileExecutions = 0;
  window.turnstile = {
    render(container, params) {
      widgets.push({ container, params });
      return String(widgets.length - 1);
    },
    reset(id) { widgets[Number(id)].container.replaceChildren(); },
    execute(id) {
      const { container, params } = widgets[Number(id)];
      window.__turnstileExecutions++;
      const pass = () => params.callback("XXXX.DUMMY.TOKEN.XXXX");
      switch (params.sitekey) {
        case "` + turnstileSiteKeyPass + `":
          setTimeout(pass, 50);
          break;
        case "` + turnstileSiteKeyFail + `":
          setTimeout(() => params["error-callback"]("600010"), 50);
          break;
        case "` + turnstileSiteKeyInteractive + `": {
          setTimeout(() => {
            params["before-interactive-callback"]();
            const label = document.createElement("label");
            const box = document.createElement("input");
            box.type = "checkbox";
            label.append(box, " Verify you are human");
            box.addEventListener("change", () => {
              container.replaceChildren();
              params["after-interactive-callback"]();
              pass();
            });
            container.append(label);
          }, 50);
          break;
        }
      }
    },
  };
})();`

// newTurnstileSiteverify answers as Siteverify does for Cloudflare's test
// secrets and counts the calls.
func newTurnstileSiteverify(t *testing.T) (*httptest.Server, *atomic.Int64) {
	t.Helper()
	var calls atomic.Int64
	siteverify := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_ = r.ParseForm()
		w.Header().Set("Content-Type", "application/json")
		if r.PostForm.Get("secret") == turnstileSecretPass {
			_, _ = io.WriteString(w, `{"success":true,"error-codes":[]}`)
			return
		}
		_, _ = io.WriteString(w, `{"success":false,"error-codes":["invalid-input-response"]}`)
	}))
	t.Cleanup(siteverify.Close)
	return siteverify, &calls
}

// serveWithTurnstile serves j's cache from another server whose scenario
// endpoint requires Turnstile with siteKey and secret, and returns its root.
func serveWithTurnstile(t *testing.T, j *journey, siteKey, secret, verifyURL string, wrap ...func(http.Handler) http.Handler) string {
	t.Helper()
	cfg := j.cfg
	// Forecast Lab asks the endpoint only when it doesn't calculate scenarios in
	// the browser.
	cfg.BrowserScenarios = false
	cfg.Turnstile = &config.TurnstileConfig{SiteKey: siteKey, Secret: secret}
	ctx, end := startSpan(t, "e2e.fixture.build", attribute.String("e2e.fixture", "turnstile"))
	defer end()
	srv, err := server.Build(ctx, cfg, server.Options{
		Logger:             slog.New(slog.NewTextHandler(io.Discard, nil)),
		ASABaseURL:         j.ASA.URL(),
		Now:                j.Clock.Now,
		ForecastIterations: e2eForecastIterations,
		TurnstileVerifyURL: verifyURL,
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
	handler := srv.Handler()
	for _, w := range wrap {
		handler = w(handler)
	}
	mux := http.NewServeMux()
	mux.Handle(mountPrefix+"/", http.StripPrefix(mountPrefix, handler))
	return newBrowserServer(t, mux).URL + mountPrefix + "/"
}

// stripFirstScenarioSiteKey answers the first scenario request without the
// root's site key, as Cloudflare did when it served an answer it had cached
// before the check was on.
func stripFirstScenarioSiteKey(next http.Handler) http.Handler {
	var stripped atomic.Bool
	siteKey := regexp.MustCompile(` data-turnstile-sitekey="[^"]*"`)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if !strings.HasPrefix(r.URL.Path, "/api/") || stripped.Load() {
			next.ServeHTTP(w, r)
			return
		}
		recorder := httptest.NewRecorder()
		next.ServeHTTP(recorder, r)
		body := recorder.Body.Bytes()
		if recorder.Code == http.StatusOK && !stripped.Swap(true) {
			body = siteKey.ReplaceAll(body, nil)
		}
		for key, values := range recorder.Header() {
			if key != "Content-Length" {
				w.Header()[key] = values
			}
		}
		w.WriteHeader(recorder.Code)
		_, _ = w.Write(body)
	})
}

// newTurnstilePage is a page whose context loads turnstileStub in place of
// Cloudflare's script. Scenario endpoint 403s are expected where a test
// checks them.
func newTurnstilePage(t *testing.T, vp viewport) playwright.Page {
	t.Helper()
	page := newPageWith(t, pageOptions{Viewport: vp, ExpectedErrorURL: func(raw string) bool {
		return strings.Contains(raw, mountPrefix+"/api/")
	}})
	err := page.Context().Route("https://challenges.cloudflare.com/turnstile/v0/api.js*", func(route playwright.Route) {
		_ = route.Fulfill(playwright.RouteFulfillOptions{
			Status: playwright.Int(200), ContentType: playwright.String("text/javascript"), Body: turnstileStub,
		})
	})
	if err != nil {
		t.Fatalf("route Turnstile: %v", err)
	}
	return page
}

// chooseComparison applies a model comparison, an uncached scenario.
func chooseComparison(t *testing.T, page playwright.Page) {
	t.Helper()
	click(t, page.Locator("[data-forecast-controls] > summary"))
	selectValue(t, page.Locator("#forecast-comparison"), modelComparison)
}

func requireUnverifiedBaseline(t *testing.T, page playwright.Page) {
	t.Helper()
	expect := playwright.NewPlaywrightAssertions(forecastNavTimeout.Seconds() * 1000)
	status := page.Locator("[data-scenario-status]")
	if err := expect.Locator(status.Locator("[data-scenario-message]")).ToHaveText("Couldn't verify this browser. Try again, or reload the page if that doesn't work."); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"Try again", "Clear scenario"} {
		if err := expect.Locator(status.GetByRole("button", playwright.LocatorGetByRoleOptions{Name: name, Exact: playwright.Bool(true)})).ToBeVisible(); err != nil {
			t.Errorf("%s: %v", name, err)
		}
	}
	// The page keeps its baseline: no comparison arrived.
	if err := expect.Locator(page.Locator(".forecast-comparison")).ToHaveCount(0); err != nil {
		t.Error(err)
	}
	if err := expect.Locator(page.Locator("[data-scenario-root][aria-busy]")).ToHaveCount(0); err != nil {
		t.Error(err)
	}
}

func TestScenarioTurnstile(t *testing.T) {
	t.Parallel()
	// The late season fills its cache far faster than a half season, and
	// model comparisons still have games left to simulate.
	j := newJourney(t, lateSeason())
	j.ASA.ResetRequests()
	t.Cleanup(func() { assertNoASARequests(t, j.ASA) })
	siteverify, calls := newTurnstileSiteverify(t)
	comparisonURL := regexp.MustCompile(`#c=` + modelComparison + `$`)

	t.Run("passing check shows nothing", func(t *testing.T) {
		base := serveWithTurnstile(t, j, turnstileSiteKeyPass, turnstileSecretPass, siteverify.URL)
		forEachViewport(t, func(t *testing.T, vp viewport) {
			page := newTurnstilePage(t, vp)
			visit(t, page, base+seasonPath("forecast"))
			// Visitors who never use the scenario controls don't load
			// Cloudflare's script, even when they switch the view or open an
			// explainer.
			click(t, page.Locator(`input[name="forecast-view"]:not(:checked)`).First().Locator(".."))
			click(t, page.Locator("summary", playwright.PageLocatorOptions{HasText: "What this forecast considers"}))
			if got, err := page.Evaluate(`typeof window.turnstile`); err != nil || got != "undefined" {
				t.Errorf("Turnstile loaded before any scenario control was used: %v, %v", got, err)
			}
			// Opening Forecast settings starts the check, before a comparison
			// is chosen.
			click(t, page.Locator("[data-forecast-controls] > summary"))
			if err := waitForTurnstileCheck(page); err != nil {
				t.Fatalf("opening Forecast settings didn't start the check: %v", err)
			}
			before := calls.Load()
			selectValue(t, page.Locator("#forecast-comparison"), modelComparison)
			if err := waitForecastURL(page, comparisonURL); err != nil {
				t.Fatal(err)
			}
			if err := playwright.NewPlaywrightAssertions().Locator(page.Locator(".forecast-comparison")).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
			if got := calls.Load() - before; got != 1 {
				t.Errorf("Siteverify calls = %d, want 1", got)
			}
			if err := playwright.NewPlaywrightAssertions().Locator(page.Locator("[data-scenario-challenge] input")).ToHaveCount(0); err != nil {
				t.Error(err)
			}
			assertNoHorizontalOverflow(t, page)
		})
	})

	// Cloudflare can serve a scenario answer it cached before the check was
	// on, whose root names no site key, while it fetches a fresh one. The
	// next scenario must still run the check.
	t.Run("stale answer without the site key keeps the check", func(t *testing.T) {
		base := serveWithTurnstile(t, j, turnstileSiteKeyPass, turnstileSecretPass, siteverify.URL, stripFirstScenarioSiteKey)
		page := newTurnstilePage(t, Desktop)
		visit(t, page, base+seasonPath("forecast"))
		before := calls.Load()
		chooseComparison(t, page)
		if err := waitForecastURL(page, comparisonURL); err != nil {
			t.Fatal(err)
		}
		if err := playwright.NewPlaywrightAssertions().Locator(page.Locator("[data-scenario-root][data-turnstile-sitekey]")).ToHaveCount(0); err != nil {
			t.Fatalf("the first answer should have lost its site key: %v", err)
		}
		// Any other comparison is a second, uncached scenario.
		other, err := page.Locator(`#forecast-comparison option:not([value=""]):not([value="` + modelComparison + `"]):not([disabled])`).First().GetAttribute("value")
		if err != nil {
			t.Fatal(err)
		}
		selectValue(t, page.Locator("#forecast-comparison"), other)
		if err := waitForecastURL(page, regexp.MustCompile(`#c=`+regexp.QuoteMeta(other)+`$`)); err != nil {
			t.Fatal(err)
		}
		if got := calls.Load() - before; got != 2 {
			t.Errorf("Siteverify calls = %d, want one per scenario", got)
		}
	})

	t.Run("interactive check shows its checkbox in the status box", func(t *testing.T) {
		base := serveWithTurnstile(t, j, turnstileSiteKeyInteractive, turnstileSecretPass, siteverify.URL)
		forEachViewport(t, func(t *testing.T, vp viewport) {
			page := newTurnstilePage(t, vp)
			visit(t, page, base+seasonPath("forecast"))
			chooseComparison(t, page)
			expect := playwright.NewPlaywrightAssertions()
			status := page.Locator("[data-scenario-status]")
			if err := expect.Locator(status.Locator("[data-scenario-message]")).ToHaveText("Confirm you're human to load this scenario."); err != nil {
				t.Fatal(err)
			}
			checkbox := status.Locator("[data-scenario-challenge] input[type=checkbox]")
			if err := expect.Locator(checkbox).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
			assertNoHorizontalOverflow(t, page)
			// Ticking it removes it, as Cloudflare's widget does.
			click(t, checkbox)
			if err := waitForecastURL(page, comparisonURL); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(page.Locator(".forecast-comparison")).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
		})
	})

	t.Run("failed check keeps the baseline", func(t *testing.T) {
		base := serveWithTurnstile(t, j, turnstileSiteKeyFail, turnstileSecretPass, siteverify.URL)
		forEachViewport(t, func(t *testing.T, vp viewport) {
			page := newTurnstilePage(t, vp)
			visit(t, page, base+seasonPath("forecast"))
			before := calls.Load()
			chooseComparison(t, page)
			requireUnverifiedBaseline(t, page)
			if got := calls.Load() - before; got != 0 {
				t.Errorf("Siteverify calls = %d, want none without a token", got)
			}
			// Try again runs a new check.
			executions, err := page.Evaluate(`window.__turnstileExecutions`)
			if err != nil {
				t.Fatal(err)
			}
			click(t, page.Locator("[data-scenario-retry]"))
			if err := playwright.NewPlaywrightAssertions().Locator(page.Locator("[data-scenario-retry]")).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
			if again, err := page.Evaluate(`window.__turnstileExecutions`); err != nil || toInt(again) <= toInt(executions) {
				t.Errorf("Try again ran no new check: %v then %v (%v)", executions, again, err)
			}
		})
	})

	t.Run("rejected token keeps the baseline", func(t *testing.T) {
		base := serveWithTurnstile(t, j, turnstileSiteKeyPass, turnstileSecretFail, siteverify.URL)
		page := newTurnstilePage(t, Desktop)
		visit(t, page, base+seasonPath("forecast"))
		chooseComparison(t, page)
		requireUnverifiedBaseline(t, page)
		// Clearing a comparison-only scenario returns to the plain page
		// without another request, so it can't fail the same way again.
		before := calls.Load()
		click(t, page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Clear scenario", Exact: playwright.Bool(true)}))
		expect := playwright.NewPlaywrightAssertions()
		if err := expect.Page(page).ToHaveURL(regexp.MustCompile(`/forecast$`)); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(page.Locator("[data-scenario-status]")).ToBeHidden(); err != nil {
			t.Error(err)
		}
		if err := expect.Locator(page.Locator("#forecast-comparison")).ToHaveValue(""); err != nil {
			t.Error(err)
		}
		if got := calls.Load() - before; got != 0 {
			t.Errorf("Siteverify calls = %d after clearing, want none", got)
		}
	})

	t.Run("stuck check times out", func(t *testing.T) {
		base := serveWithTurnstile(t, j, turnstileSiteKeyStuck, turnstileSecretPass, siteverify.URL)
		page := newTurnstilePage(t, Desktop)
		if err := page.Clock().Install(); err != nil {
			t.Fatal(err)
		}
		visit(t, page, base+seasonPath("forecast"))
		chooseComparison(t, page)
		if err := playwright.NewPlaywrightAssertions().Locator(page.Locator("[data-scenario-message]")).ToHaveText("Loading scenario…"); err != nil {
			t.Fatal(err)
		}
		// Let the script load and the check start before time jumps.
		if err := waitForTurnstileCheck(page); err != nil {
			t.Fatal(err)
		}
		if err := page.Clock().FastForward(31 * time.Second.Milliseconds()); err != nil {
			t.Fatal(err)
		}
		requireUnverifiedBaseline(t, page)
	})
}

// waitForTurnstileCheck waits until the stub has run a check. It polls with
// Evaluate because WaitForFunction's string form is eval, which the page's
// CSP blocks.
func waitForTurnstileCheck(page playwright.Page) error {
	deadline := time.Now().Add(5 * time.Second)
	for {
		executions, err := page.Evaluate(`window.__turnstileExecutions ?? 0`)
		if err != nil {
			return err
		}
		if toInt(executions) > 0 {
			return nil
		}
		if time.Now().After(deadline) {
			return errors.New("no Turnstile check ran within 5s")
		}
		time.Sleep(50 * time.Millisecond)
	}
}

func toInt(value any) int {
	n, _ := toFloat(value)
	return int(n)
}
