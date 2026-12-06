//go:build e2e

package e2e

import (
	"context"
	"io"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"regexp"
	"strings"
	"sync/atomic"
	"testing"
	"time"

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
func serveWithTurnstile(t *testing.T, j *journey, siteKey, secret, verifyURL string) string {
	t.Helper()
	cfg := j.cfg
	cfg.Turnstile = &config.TurnstileConfig{SiteKey: siteKey, Secret: secret}
	srv, err := server.Build(context.Background(), cfg, server.Options{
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
	mux := http.NewServeMux()
	mux.Handle(mountPrefix+"/", http.StripPrefix(mountPrefix, srv.Handler()))
	return newBrowserServer(t, mux).URL + mountPrefix + "/"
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
	if err := expect.Locator(status.Locator("[data-scenario-message]")).ToHaveText("Couldn't verify this browser. Reload the page and try again."); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"Try again", "Clear assumptions"} {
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
	j := newJourney(t, journeyConfig{playedRounds: 15})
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
			// Cloudflare's script.
			if got, err := page.Evaluate(`typeof window.turnstile`); err != nil || got != "undefined" {
				t.Errorf("Turnstile loaded before any scenario control was used: %v, %v", got, err)
			}
			before := calls.Load()
			chooseComparison(t, page)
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
		if _, err := page.WaitForFunction(`window.__turnstileExecutions > 0`, nil); err != nil {
			t.Fatal(err)
		}
		if err := page.Clock().FastForward(31 * time.Second.Milliseconds()); err != nil {
			t.Fatal(err)
		}
		requireUnverifiedBaseline(t, page)
	})
}

func toInt(value any) int {
	n, _ := toFloat(value)
	return int(n)
}
