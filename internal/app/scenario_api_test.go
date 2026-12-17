package app

import (
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/contrib/instrumentation/net/http/otelhttp"
)

func scenarioTestApplication(options Options) *Application {
	return NewApplication(fakeStore{season: testSeasonData()}, defaultOptions(Options{Rules: testRules(30), ForecastIterations: 20, Location: time.UTC, Turnstile: options.Turnstile, BrowserScenarios: options.BrowserScenarios}))
}

const forecastScenarioTarget = "/api/seasons/2026/regular-season/forecast?p=future-1%3Ah"

func TestScenarioEndpointRefusesRequestsFromElsewhere(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, site := range []string{"", "cross-site", "same-site", "none"} {
		request := httptest.NewRequest(http.MethodGet, forecastScenarioTarget, nil)
		if site != "" {
			request.Header.Set("Sec-Fetch-Site", site)
		}
		response := httptest.NewRecorder()
		application.ServeHTTP(response, request)
		if response.Code != http.StatusForbidden || response.Header().Get("X-Robots-Tag") != "noindex" {
			t.Errorf("Sec-Fetch-Site %q: status %d, X-Robots-Tag %q", site, response.Code, response.Header().Get("X-Robots-Tag"))
		}
	}
}

func TestScenarioEndpointServesOnlyTheScenarioRoot(t *testing.T) {
	response := httptest.NewRecorder()
	scenarioTestApplication(Options{}).ServeHTTP(response, sameOriginRequest(forecastScenarioTarget))
	if response.Code != http.StatusOK {
		t.Fatalf("status %d: %s", response.Code, response.Body.String())
	}
	body := response.Body.String()
	if response.Header().Get("X-Robots-Tag") != "noindex" {
		t.Error("scenario response is indexable")
	}
	if strings.Contains(body, "<html") || strings.Contains(body, "site-nav") {
		t.Error("scenario response rendered the whole page")
	}
	requireElements(t, body, "[data-scenario-root]", "ul.forecast-assumptions li")
	// Links inside resolve against the page, not the endpoint.
	requireAttr(t, body, "[data-scenario-root]", "data-scenario-api", "../../../api/seasons/2026/regular-season/forecast")
}

func TestScenarioEndpointRefusesEmptyAndNonCanonicalQueries(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, target := range []string{
		"/api/seasons/2026/regular-season/forecast",
		"/api/seasons/2026/regular-season/forecast?p=future-1:h",
		"/api/seasons/2026/regular-season/forecast?p=future-1%3Ah&x=1",
		"/api/seasons/2026/regular-season/forecast?p=future-2%3Ad&p=future-1%3Ah",
		"/api/seasons/2026/regular-season/forecast?v=2&p=future-1%3Ah",
	} {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, sameOriginRequest(target))
		if response.Code != http.StatusBadRequest {
			t.Errorf("%s: status %d, want 400", target, response.Code)
		}
	}
}

func TestScenarioEndpointShedsLoadWhenCalculationsAreBusy(t *testing.T) {
	application := scenarioTestApplication(Options{})
	// A calculated scenario is cached and needs no slot.
	cached := "/api/seasons/2026/regular-season/forecast?p=future-1%3Aa"
	first := httptest.NewRecorder()
	application.ServeHTTP(first, sameOriginRequest(cached))
	if first.Code != http.StatusOK {
		t.Fatalf("first calculation: status %d", first.Code)
	}
	for range cap(application.app.scenarioCalculations) {
		application.app.scenarioCalculations <- struct{}{}
	}
	response := httptest.NewRecorder()
	application.ServeHTTP(response, sameOriginRequest(forecastScenarioTarget))
	if response.Code != http.StatusServiceUnavailable || response.Header().Get("Retry-After") == "" {
		t.Fatalf("busy: status %d, Retry-After %q", response.Code, response.Header().Get("Retry-After"))
	}
	response = httptest.NewRecorder()
	application.ServeHTTP(response, sameOriginRequest(cached))
	if response.Code != http.StatusOK {
		t.Fatalf("cached scenario while busy: status %d", response.Code)
	}
	// Pages never take a scenario slot.
	response = httptest.NewRecorder()
	application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/forecast", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("baseline page while busy: status %d", response.Code)
	}
}

func TestScenarioEndpointServesOnlyScenarioPages(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, target := range []string{
		"/api/seasons/2026/regular-season?p=future-1%3Ah",
		"/api/seasons/2026/regular-season/clinching?p=future-1%3Ah",
		"/api/seasons/2026/regular-season/fixtures?p=future-1%3Ah",
	} {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, sameOriginRequest(target))
		if response.Code != http.StatusNotFound {
			t.Errorf("%s: status %d, want 404", target, response.Code)
		}
	}
}

// Cloudflare's published Turnstile test secrets. Siteverify accepts any
// token for the first and rejects every token for the second.
const (
	turnstileTestSecretPass = "1x0000000000000000000000000000000AA" // #nosec G101 -- Cloudflare's public test secret.
	turnstileTestSecretFail = "2x0000000000000000000000000000000AA" // #nosec G101 -- Cloudflare's public test secret.
)

// fakeSiteverify answers as Siteverify does for Cloudflare's test secrets,
// and with a 503 for any other secret, as during an outage.
func fakeSiteverify(t *testing.T) (*httptest.Server, *atomic.Int64) {
	t.Helper()
	var calls atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_ = r.ParseForm()
		switch r.PostForm.Get("secret") {
		case turnstileTestSecretPass:
			_, _ = w.Write([]byte(`{"success":true,"error-codes":[],"hostname":"example.com"}`))
		case turnstileTestSecretFail:
			_, _ = w.Write([]byte(`{"success":false,"error-codes":["invalid-input-response"]}`))
		default:
			http.Error(w, "unavailable", http.StatusServiceUnavailable)
		}
	}))
	t.Cleanup(server.Close)
	return server, &calls
}

func TestScenarioEndpointVerifiesTurnstileWhenConfigured(t *testing.T) {
	spans, _ := captureExploreTelemetry(t)
	siteverify, calls := fakeSiteverify(t)
	for _, test := range []struct {
		name, secret, token string
		code                int
		outcome             string
		errorCodes          []string
	}{
		{name: "missing token", secret: turnstileTestSecretPass, code: http.StatusForbidden, outcome: nwslconv.ScenarioTurnstileOutcomeMissing},
		{name: "rejected token", secret: turnstileTestSecretFail, token: "XXXX.DUMMY.TOKEN.XXXX", code: http.StatusForbidden, outcome: nwslconv.ScenarioTurnstileOutcomeRejected, errorCodes: []string{"invalid-input-response"}},
		{name: "accepted token", secret: turnstileTestSecretPass, token: "XXXX.DUMMY.TOKEN.XXXX", code: http.StatusOK, outcome: nwslconv.ScenarioTurnstileOutcomeSuccess},
		// Siteverify's outage lets the request through and is recorded.
		{name: "siteverify outage", secret: "outage-secret", token: "XXXX.DUMMY.TOKEN.XXXX", code: http.StatusOK, outcome: nwslconv.ScenarioTurnstileOutcomeSiteverifyError},
	} {
		t.Run(test.name, func(t *testing.T) {
			spans.Reset()
			calls.Store(0)
			application := scenarioTestApplication(Options{Turnstile: &TurnstileOptions{SiteKey: "test-site-key", Secret: test.secret, VerifyURL: siteverify.URL}})
			request := sameOriginRequest(forecastScenarioTarget)
			if test.token != "" {
				request.Header.Set(turnstileTokenHeader, test.token)
			}
			response := httptest.NewRecorder()
			otelhttp.NewHandler(application, "HTTP server").ServeHTTP(response, request)
			if response.Code != test.code {
				t.Errorf("status %d, want %d", response.Code, test.code)
			}
			wantCalls := int64(1)
			if test.token == "" {
				wantCalls = 0
			}
			if got := calls.Load(); got != wantCalls {
				t.Errorf("Siteverify calls = %d, want %d", got, wantCalls)
			}
			server := findSpan(t, spans.GetSpans(), "GET /api/seasons/{season}/{stage}/forecast")
			if got := spanAttributes(server)[string(nwslconv.ScenarioTurnstileOutcomeKey)].AsString(); got != test.outcome {
				t.Errorf("request span outcome = %q, want %q", got, test.outcome)
			}
			if test.token == "" {
				return
			}
			verify := spanAttributes(findSpan(t, spans.GetSpans(), nwslconv.SpanScenarioTurnstileVerify))
			if got := verify[string(nwslconv.ScenarioTurnstileOutcomeKey)].AsString(); got != test.outcome {
				t.Errorf("verify span outcome = %q, want %q", got, test.outcome)
			}
			if got := verify[string(nwslconv.ScenarioTurnstileErrorCodesKey)].AsStringSlice(); !slices.Equal(got, test.errorCodes) {
				t.Errorf("error codes = %q, want %q", got, test.errorCodes)
			}
			if got := verify["nwsl.error.code"].AsString(); (test.outcome == nwslconv.ScenarioTurnstileOutcomeSiteverifyError) != (got == nwslconv.ErrorCodeScenarioTurnstileVerify) {
				t.Errorf("nwsl.error.code = %q for outcome %q", got, test.outcome)
			}
		})
	}
}

// A query that can't be a scenario is refused before Siteverify is asked:
// the call can take seconds and the answer wouldn't change the refusal.
func TestScenarioEndpointRefusesMalformedQueriesBeforeSiteverify(t *testing.T) {
	siteverify, calls := fakeSiteverify(t)
	application := scenarioTestApplication(Options{Turnstile: &TurnstileOptions{SiteKey: "test-site-key", Secret: turnstileTestSecretPass, VerifyURL: siteverify.URL}})
	for _, target := range []string{
		"/api/seasons/2026/regular-season/forecast",
		"/api/seasons/2026/regular-season/forecast?p=future-1:h",
		"/api/seasons/2026/regular-season/forecast?v=2&p=future-1%3Ah",
		"/api/seasons/2026/regular-season/forecast?p=future-1%3Ah;x=1",
	} {
		calls.Store(0)
		request := sameOriginRequest(target)
		request.Header.Set(turnstileTokenHeader, "XXXX.DUMMY.TOKEN.XXXX")
		response := httptest.NewRecorder()
		application.ServeHTTP(response, request)
		if response.Code != http.StatusBadRequest {
			t.Errorf("%s: status %d, want 400", target, response.Code)
		}
		if got := calls.Load(); got != 0 {
			t.Errorf("%s: Siteverify calls = %d, want 0", target, got)
		}
	}
}

// Siteverify's form carries the Turnstile secret, and a 307 would send it
// again to wherever the redirect points; only Cloudflare's host may get it.
func TestSiteverifyRedirectToAnotherHostIsNotFollowed(t *testing.T) {
	var elsewhereCalls atomic.Int64
	elsewhere := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		elsewhereCalls.Add(1)
		_, _ = w.Write([]byte(`{"success":true}`))
	}))
	t.Cleanup(elsewhere.Close)
	siteverify := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, elsewhere.URL, http.StatusTemporaryRedirect)
	}))
	t.Cleanup(siteverify.Close)
	application := scenarioTestApplication(Options{Turnstile: &TurnstileOptions{SiteKey: "test-site-key", Secret: turnstileTestSecretPass, VerifyURL: siteverify.URL}})
	request := sameOriginRequest(forecastScenarioTarget)
	request.Header.Set(turnstileTokenHeader, "XXXX.DUMMY.TOKEN.XXXX")
	application.ServeHTTP(httptest.NewRecorder(), request)
	if got := elsewhereCalls.Load(); got != 0 {
		t.Errorf("the other host got %d requests", got)
	}
}

func TestSiteverifyInternalErrorFailsOpen(t *testing.T) {
	siteverify := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte(`{"success":false,"error-codes":["internal-error"]}`))
	}))
	defer siteverify.Close()
	application := scenarioTestApplication(Options{Turnstile: &TurnstileOptions{SiteKey: "test-site-key", Secret: turnstileTestSecretPass, VerifyURL: siteverify.URL}})
	request := sameOriginRequest(forecastScenarioTarget)
	request.Header.Set(turnstileTokenHeader, "XXXX.DUMMY.TOKEN.XXXX")
	response := httptest.NewRecorder()
	application.ServeHTTP(response, request)
	if response.Code != http.StatusOK {
		t.Errorf("status %d, want 200", response.Code)
	}
}

// An answer below 500 that isn't a Siteverify verdict, such as a rate-limit
// or block page, isn't an outage: the request may not go on.
func TestSiteverifyUnreadableAnswerIsRejected(t *testing.T) {
	spans, _ := captureExploreTelemetry(t)
	for _, test := range []struct {
		name, contentType, body string
		status                  int
	}{
		{name: "rate-limit page", status: http.StatusTooManyRequests, contentType: "text/html", body: "<html>rate limited</html>"},
		{name: "block page", status: http.StatusForbidden, contentType: "text/html", body: "<html>blocked</html>"},
		{name: "empty success", status: http.StatusOK},
	} {
		t.Run(test.name, func(t *testing.T) {
			spans.Reset()
			siteverify := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
				if test.contentType != "" {
					w.Header().Set("Content-Type", test.contentType)
				}
				w.WriteHeader(test.status)
				_, _ = w.Write([]byte(test.body))
			}))
			defer siteverify.Close()
			application := scenarioTestApplication(Options{Turnstile: &TurnstileOptions{SiteKey: "test-site-key", Secret: turnstileTestSecretPass, VerifyURL: siteverify.URL}})
			request := sameOriginRequest(forecastScenarioTarget)
			request.Header.Set(turnstileTokenHeader, "XXXX.DUMMY.TOKEN.XXXX")
			response := httptest.NewRecorder()
			otelhttp.NewHandler(application, "HTTP server").ServeHTTP(response, request)
			if response.Code != http.StatusForbidden {
				t.Errorf("status %d, want 403", response.Code)
			}
			server := findSpan(t, spans.GetSpans(), "GET /api/seasons/{season}/{stage}/forecast")
			if got := spanAttributes(server)[string(nwslconv.ScenarioTurnstileOutcomeKey)].AsString(); got != nwslconv.ScenarioTurnstileOutcomeRejected {
				t.Errorf("request span outcome = %q, want %q", got, nwslconv.ScenarioTurnstileOutcomeRejected)
			}
		})
	}
}

func TestScenarioPagesCarryTheTurnstileSiteKey(t *testing.T) {
	application := scenarioTestApplication(Options{Turnstile: &TurnstileOptions{SiteKey: "test-site-key", Secret: turnstileTestSecretPass}})
	page := httptest.NewRecorder()
	application.ServeHTTP(page, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/forecast", nil))
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-turnstile-sitekey", "test-site-key")
	if csp := page.Header().Get("Content-Security-Policy"); !strings.Contains(csp, turnstileOrigin) {
		t.Errorf("CSP %q does not allow Turnstile", csp)
	}
}

func TestScenarioPagesHaveNoLinksThatCalculate(t *testing.T) {
	application := scenarioTestApplication(Options{})
	for _, target := range []string{
		"/seasons/2026/regular-season/forecast",
		"/seasons/2026/regular-season/clinching",
	} {
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status %d", target, response.Code)
		}
		for _, link := range find(t, response.Body.String(), "a") {
			if href := attr(link, "href"); strings.Contains(href, "?") || strings.Contains(href, "api/") {
				t.Errorf("%s: link %q", target, href)
			}
		}
		forbidElements(t, response.Body.String(), "form[action]")
	}
}
